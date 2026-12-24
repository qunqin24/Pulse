//! `Http` over a real network connection.
//!
//! It answers as the Mac app's transport does: one exchange, no redirect, no
//! cookie store, and the choice made in Settings about the proxy.
use crate::proxy::{ProxyKind, ProxyMode, ProxySettings, Route, is_loopback};
use async_trait::async_trait;
use pulse_model::Unavailability;
use pulse_platform::{Headers, Http, Request, Response};
use reqwest::{
    Client, Method, Proxy,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT},
    redirect,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use url::Url;

/// The release this build belongs to, sent when a request names no agent.
const VERSION: &str = include_str!("../../../../VERSION");
/// Far above any real reply; it only stops a broken or hostile server from
/// filling memory, including through compression.
const BODY_CEILING: usize = 64 * 1024 * 1024;

/// Looks up the system proxy for one address. May block.
type SystemLookup = Arc<dyn Fn(&Url) -> Route + Send + Sync>;

/// A client is made for one route: its proxy, and whether it accepts the
/// certificate a server on this computer signed itself.
pub(crate) type ClientKey = (Option<String>, bool);

pub struct NativeHttp {
    settings: Mutex<ProxySettings>,
    clients: Mutex<HashMap<ClientKey, Client>>,
    changed: watch::Sender<()>,
    system: SystemLookup,
    ceiling: usize,
    /// Lets a test reach its own server under a name that is not loopback.
    #[cfg(test)]
    reach: Option<std::net::SocketAddr>,
}

impl NativeHttp {
    pub fn new(proxy: ProxySettings) -> Self {
        Self::with_system(proxy, Arc::new(system_lookup))
    }

    fn with_system(proxy: ProxySettings, system: SystemLookup) -> Self {
        Self {
            settings: Mutex::new(proxy.recovered()),
            clients: Mutex::default(),
            changed: watch::Sender::new(()),
            system,
            ceiling: BODY_CEILING,
            #[cfg(test)]
            reach: None,
        }
    }

    /// Requests still running under the old choice are cancelled, so none
    /// finishes over a route the user has just turned off.
    pub fn set_proxy(&self, proxy: ProxySettings) {
        let proxy = proxy.recovered();
        {
            let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            if *settings == proxy {
                return;
            }
            *settings = proxy;
        }
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.changed.send_replace(());
    }

    /// The proxy URL for this address, `None` to connect directly, or an error
    /// when nothing may be sent.
    pub(crate) async fn route(
        &self,
        settings: &ProxySettings,
        url: &Url,
    ) -> Result<Option<String>, Unavailability> {
        if settings.mode == ProxyMode::Direct || is_loopback(url) {
            return Ok(None);
        }
        if let Some((host, port)) = settings.endpoint() {
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host
            };
            // The proxy resolves names, as it does for the Mac app.
            let scheme = match settings.kind {
                ProxyKind::Http => "http",
                ProxyKind::Socks5 => "socks5h",
            };
            return Ok(Some(format!("{scheme}://{host}:{port}")));
        }
        let system = self.system.clone();
        let target = url.clone();
        let route = tokio::task::spawn_blocking(move || system(&target))
            .await
            .map_err(|_| Unavailability::Unreachable)?;
        match route {
            Route::Via(proxy) => Ok(Some(proxy)),
            Route::Direct => Ok(None),
            Route::Unconfigured if settings.mode == ProxyMode::System => Ok(None),
            Route::Unconfigured | Route::Unusable => Err(Unavailability::Unreachable),
        }
    }

    /// The proxy choice as it is now, and what says that it has changed.
    pub(crate) fn chosen(&self) -> (watch::Receiver<()>, ProxySettings) {
        // Subscribed before the settings are read, so no change is missed.
        let changed = self.changed.subscribe();
        let settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        (changed, settings.clone())
    }

    pub(crate) fn client(&self, key: ClientKey) -> Result<Client, Unavailability> {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = clients.get(&key) {
            return Ok(client.clone());
        }
        let mut builder = Client::builder()
            // Never the proxy named in environment variables.
            .no_proxy()
            .redirect(redirect::Policy::none())
            .referer(false)
            .danger_accept_invalid_certs(key.1);
        #[cfg(test)]
        if let Some(address) = self.reach {
            builder = builder.resolve("pulse.invalid", address);
        }
        if let Some(proxy) = &key.0 {
            let proxy = Proxy::all(proxy).map_err(|_| Unavailability::Unreachable)?;
            builder = builder.proxy(proxy);
        }
        let client = builder.build().map_err(|_| Unavailability::Unreachable)?;
        // A script can name many proxies over time.
        if clients.len() >= 16 {
            clients.clear();
        }
        clients.insert(key, client.clone());
        Ok(client)
    }

    async fn exchange(
        &self,
        settings: ProxySettings,
        request: Request,
    ) -> Result<Response, Unavailability> {
        let failed = Unavailability::Unreachable;
        let url = Url::parse(&request.url).map_err(|_| failed)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(failed);
        }
        let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| failed)?;
        let mut headers = HeaderMap::new();
        for (name, value) in &request.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| failed)?;
            let value = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| failed)?;
            headers.append(name, value);
        }
        // What URLSession adds by itself and some servers require.
        if !headers.contains_key(USER_AGENT) {
            let agent = format!("Pulse/{}", VERSION.trim());
            headers.insert(USER_AGENT, agent.parse().map_err(|_| failed)?);
        }
        if request.body.is_some() {
            headers
                .entry(CONTENT_TYPE)
                .or_insert(HeaderValue::from_static(
                    "application/x-www-form-urlencoded",
                ));
        }

        let proxy = self.route(&settings, &url).await?;
        // Antigravity's own server on this computer signs its certificate
        // itself. The Mac app excepts exactly this address and no other.
        let self_signed = url.scheme() == "https" && url.host_str() == Some("127.0.0.1");
        let mut outgoing = self
            .client((proxy, self_signed))?
            .request(method, url)
            .headers(headers);
        if let Some(body) = request.body {
            outgoing = outgoing.body(body);
        }
        // Errors carry the URL, so they are dropped here and never reported.
        let mut reply = outgoing.send().await.map_err(|_| failed)?;

        let status = reply.status().as_u16();
        let mut headers = Headers::new();
        for (name, value) in reply.headers() {
            // Header bytes are Latin-1, and repeats are joined, as on the Mac.
            let value: String = value.as_bytes().iter().map(|&b| char::from(b)).collect();
            headers
                .entry(name.as_str().to_owned())
                .and_modify(|joined| {
                    joined.push_str(", ");
                    joined.push_str(&value);
                })
                .or_insert(value);
        }
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| failed)? {
            if chunk.len() > self.ceiling.saturating_sub(body.len()) {
                return Err(failed);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

#[cfg(windows)]
fn system_lookup(url: &Url) -> Route {
    crate::win_proxy::route(url)
}

/// This crate runs only on Windows; elsewhere there is no system proxy to read.
#[cfg(not(windows))]
fn system_lookup(_: &Url) -> Route {
    Route::Unconfigured
}

#[async_trait]
impl Http for NativeHttp {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        // Subscribed before the settings are read, so no change is missed.
        let mut changed = self.changed.subscribe();
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let timeout = request.timeout;
        tokio::select! {
            biased;
            _ = changed.changed() => Err(Unavailability::Unreachable),
            reply = tokio::time::timeout(timeout, self.exchange(settings, request)) => {
                reply.unwrap_or(Err(Unavailability::Unreachable))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };

    /// A name that resolves nowhere: it can only be reached through a proxy.
    const AWAY: &str = "http://pulse.invalid/usage";

    fn direct() -> ProxySettings {
        mode(ProxyMode::Direct)
    }
    fn mode(mode: ProxyMode) -> ProxySettings {
        ProxySettings {
            mode,
            ..ProxySettings::default()
        }
    }
    fn manual(kind: ProxyKind, port: u16) -> ProxySettings {
        ProxySettings {
            mode: ProxyMode::Manual,
            kind,
            host: "127.0.0.1".into(),
            port: Some(port),
        }
    }
    fn system(settings: ProxySettings, route: Route) -> NativeHttp {
        NativeHttp::with_system(settings, Arc::new(move |_| route.clone()))
    }
    fn ok(body: &[u8], extra: &str) -> Vec<u8> {
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend_from_slice(body);
        reply
    }

    async fn read_head(stream: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).await.unwrap() == 1 {
            head.push(byte[0]);
        }
        String::from_utf8(head).unwrap().to_ascii_lowercase()
    }

    /// Answers every connection with `reply` and hands back each request head.
    async fn serve(reply: Vec<u8>) -> (u16, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen, heads) = mpsc::channel();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (reply, seen) = (reply.clone(), seen.clone());
                tokio::spawn(async move {
                    let head = read_head(&mut stream).await;
                    // Closing with a body unread resets the connection on Windows.
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .map_or(0, |length| length.parse().unwrap());
                    stream.read_exact(&mut vec![0; length]).await.unwrap();
                    seen.send(head).unwrap();
                    let _ = stream.write_all(&reply).await;
                });
            }
        });
        (port, heads)
    }

    /// A SOCKS5 proxy that answers one request itself and reports the name it
    /// was asked to reach.
    async fn socks() -> (u16, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen, names) = mpsc::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut greeting = [0; 2];
            stream.read_exact(&mut greeting).await.unwrap();
            let mut methods = vec![0; usize::from(greeting[1])];
            stream.read_exact(&mut methods).await.unwrap();
            stream.write_all(&[5, 0]).await.unwrap();
            let mut connect = [0; 5];
            stream.read_exact(&mut connect).await.unwrap();
            assert_eq!(connect[3], 3, "the name is left to the proxy");
            let mut name = vec![0; usize::from(connect[4]) + 2];
            stream.read_exact(&mut name).await.unwrap();
            name.truncate(usize::from(connect[4]));
            seen.send(String::from_utf8(name).unwrap()).unwrap();
            stream
                .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
            read_head(&mut stream).await;
            stream.write_all(&ok(b"socks", "")).await.unwrap();
        });
        (port, names)
    }

    async fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }
    fn local(port: u16) -> Request {
        Request::get(format!("http://127.0.0.1:{port}/usage"))
    }
    async fn body(http: &NativeHttp, request: Request) -> Option<Vec<u8>> {
        http.send(request).await.ok().map(|reply| reply.body)
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let (target, followed) = serve(ok(b"", "")).await;
        let (port, _heads) = serve(
            format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{target}/\r\nContent-Length: 0\r\n\r\n"
            )
            .into_bytes(),
        )
        .await;
        let reply = NativeHttp::new(direct()).send(local(port)).await;
        let reply = reply.ok().unwrap();
        assert_eq!(reply.status, 302);
        assert!(reply.headers.contains_key("location"));
        assert!(followed.try_recv().is_err());
    }

    #[tokio::test]
    async fn cookies_are_neither_kept_nor_merged_away() {
        let (port, heads) = serve(ok(b"", "Set-Cookie: a=1\r\nSet-Cookie: b=2\r\n")).await;
        let http = NativeHttp::new(direct());
        for _ in 0..2 {
            let reply = http.send(local(port)).await.ok().unwrap();
            assert_eq!(reply.headers["set-cookie"], "a=1, b=2");
            let head = heads.recv().unwrap();
            assert!(!head.contains("cookie:"));
            assert!(!head.contains("referer:"));
            assert!(head.contains("user-agent: pulse/"));
        }
    }

    #[tokio::test]
    async fn the_request_is_sent_as_given() {
        let (port, heads) = serve(ok(b"", "")).await;
        let mut request = local(port);
        request.method = "POST".into();
        request.body = Some(b"a=1".to_vec());
        request.headers.insert("User-Agent".into(), "tool".into());
        request.headers.insert("Cookie".into(), "s=1".into());
        assert!(NativeHttp::new(direct()).send(request).await.is_ok());
        let head = heads.recv().unwrap();
        assert!(head.starts_with("post /usage "));
        assert!(head.contains("user-agent: tool\r\n"));
        assert!(head.contains("cookie: s=1\r\n"));
        assert!(head.contains("content-type: application/x-www-form-urlencoded\r\n"));
        assert!(head.contains("content-length: 3\r\n"));
    }

    #[tokio::test]
    async fn the_timeout_covers_the_whole_exchange() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        // Sends the head and part of the body, then stalls.
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            read_head(&mut stream).await;
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc")
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let mut request = local(port);
        request.timeout = Duration::from_millis(300);
        let reply = NativeHttp::new(direct()).send(request).await;
        assert!(matches!(reply, Err(Unavailability::Unreachable)));
    }

    #[tokio::test]
    async fn gzip_is_unpacked_and_the_ceiling_counts_unpacked_bytes() {
        // "hello" sixty-four times, gzipped.
        const PACKED: &[u8] = &[
            31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 203, 72, 205, 201, 201, 207, 24, 37, 200, 37, 0, 76,
            154, 247, 152, 64, 1, 0, 0,
        ];
        let (port, heads) = serve(ok(PACKED, "Content-Encoding: gzip\r\n")).await;
        let mut http = NativeHttp::new(direct());
        assert_eq!(body(&http, local(port)).await.unwrap(), b"hello".repeat(64));
        assert!(heads.recv().unwrap().contains("gzip"));
        http.ceiling = 320;
        assert!(body(&http, local(port)).await.is_some());
        http.ceiling = 319;
        assert!(body(&http, local(port)).await.is_none());
    }

    #[tokio::test]
    async fn loopback_never_uses_a_proxy() {
        let (port, _heads) = serve(ok(b"here", "")).await;
        let down = closed_port().await;
        let settings = manual(ProxyKind::Http, down);
        assert_eq!(
            body(&NativeHttp::new(settings), local(port)).await.unwrap(),
            b"here"
        );
        let required = system(mode(ProxyMode::SystemRequired), Route::Unconfigured);
        let named = Request::get(format!("http://localhost:{port}/"));
        assert_eq!(body(&required, named).await.unwrap(), b"here");
    }

    #[tokio::test]
    async fn a_custom_http_proxy_receives_the_request() {
        let (port, heads) = serve(ok(b"proxied", "")).await;
        let http = NativeHttp::new(manual(ProxyKind::Http, port));
        assert_eq!(body(&http, Request::get(AWAY)).await.unwrap(), b"proxied");
        assert!(
            heads
                .recv()
                .unwrap()
                .starts_with("get http://pulse.invalid/usage ")
        );
        // HTTPS goes through a tunnel, which this server only pretends to open.
        let secure = Request::get("https://pulse.invalid/");
        assert!(body(&http, secure).await.is_none());
        assert!(
            heads
                .recv()
                .unwrap()
                .starts_with("connect pulse.invalid:443 ")
        );
    }

    #[tokio::test]
    async fn a_custom_socks_proxy_receives_the_connection() {
        let (port, names) = socks().await;
        let http = NativeHttp::new(manual(ProxyKind::Socks5, port));
        assert_eq!(body(&http, Request::get(AWAY)).await.unwrap(), b"socks");
        assert_eq!(names.recv().unwrap(), "pulse.invalid");
    }

    /// Gives `http` a direct way to the server, so a fallback would succeed.
    fn reachable(mut http: NativeHttp, port: u16) -> (NativeHttp, Request) {
        http.reach = Some(([127, 0, 0, 1], port).into());
        let request = Request::get(format!("http://pulse.invalid:{port}/"));
        (http, request)
    }

    #[tokio::test]
    async fn a_proxy_that_is_down_is_never_skipped() {
        let (port, heads) = serve(ok(b"direct", "")).await;
        let down = closed_port().await;
        for kind in [ProxyKind::Http, ProxyKind::Socks5] {
            let (http, request) = reachable(NativeHttp::new(manual(kind, down)), port);
            assert!(body(&http, request).await.is_none());
        }
        let route = Route::Via(format!("http://127.0.0.1:{down}"));
        let (http, request) = reachable(system(mode(ProxyMode::System), route), port);
        assert!(body(&http, request).await.is_none());
        assert!(heads.try_recv().is_err());
        let (http, request) = reachable(NativeHttp::new(direct()), port);
        assert_eq!(body(&http, request).await.unwrap(), b"direct");
    }

    #[tokio::test]
    async fn without_a_system_proxy_required_sends_nothing() {
        let (port, heads) = serve(ok(b"direct", "")).await;
        let incomplete = ProxySettings {
            mode: ProxyMode::Manual,
            ..ProxySettings::default()
        };
        for settings in [mode(ProxyMode::SystemRequired), incomplete] {
            let (http, request) = reachable(system(settings, Route::Unconfigured), port);
            assert!(body(&http, request).await.is_none());
        }
        for broken in [mode(ProxyMode::System), mode(ProxyMode::SystemRequired)] {
            let (http, request) = reachable(system(broken, Route::Unusable), port);
            assert!(body(&http, request).await.is_none());
        }
        assert!(heads.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_system_proxy_and_its_direct_rule_are_followed() {
        let (proxy, _proxied) = serve(ok(b"proxied", "")).await;
        let route = Route::Via(format!("http://127.0.0.1:{proxy}"));
        for choice in [ProxyMode::System, ProxyMode::SystemRequired] {
            let http = system(mode(choice), route.clone());
            assert_eq!(body(&http, Request::get(AWAY)).await.unwrap(), b"proxied");
        }
        let (port, _heads) = serve(ok(b"direct", "")).await;
        let required = system(mode(ProxyMode::SystemRequired), Route::Direct);
        let (http, request) = reachable(required, port);
        assert_eq!(body(&http, request).await.unwrap(), b"direct");
    }

    #[tokio::test]
    async fn a_new_choice_takes_effect_and_cancels_what_is_running() {
        let (first, _a) = serve(ok(b"first", "")).await;
        let (second, _b) = serve(ok(b"second", "")).await;
        let http = Arc::new(NativeHttp::new(manual(ProxyKind::Http, first)));
        assert_eq!(body(&http, Request::get(AWAY)).await.unwrap(), b"first");
        http.set_proxy(manual(ProxyKind::Http, second));
        assert_eq!(body(&http, Request::get(AWAY)).await.unwrap(), b"second");

        let stalled = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = stalled.local_addr().unwrap().port();
        let running = tokio::spawn({
            let http = http.clone();
            async move { body(&http, local(port)).await }
        });
        let _held = stalled.accept().await.unwrap();
        http.set_proxy(direct());
        let cancelled = tokio::time::timeout(Duration::from_secs(5), running).await;
        assert!(cancelled.unwrap().unwrap().is_none());
    }
}
