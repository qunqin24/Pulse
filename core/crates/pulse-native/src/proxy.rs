//! The proxy choice, shared by requests and by the tools Pulse starts, and the
//! rules for reading the Windows system proxy.
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::{collections::HashMap, net::IpAddr, net::Ipv6Addr};
use url::{Host, Url};

/// Swift's `NetworkProxyMode`, spelled the same on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyMode {
    Direct,
    #[default]
    System,
    /// The system proxy, or no connection at all when there is none.
    SystemRequired,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    #[default]
    Http,
    Socks5,
}

/// Swift's `NetworkProxySettings`. Holds no user name or password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    pub kind: ProxyKind,
    pub host: String,
    pub port: Option<u16>,
}

// Read by hand: a saved value this build does not understand must end up
// refusing to connect rather than failing to load and being replaced by a
// default that may connect directly.
impl<'de> Deserialize<'de> for ProxySettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = Value::deserialize(deserializer)?;
        let mut unknown = !saved.is_object();
        let mut settings = ProxySettings::default();
        if let Some(mode) = saved.get("mode") {
            match ProxyMode::deserialize(mode) {
                Ok(mode) => settings.mode = mode,
                Err(_) => unknown = true,
            }
        }
        if let Some(kind) = saved.get("kind") {
            match ProxyKind::deserialize(kind) {
                Ok(kind) => settings.kind = kind,
                // Only a custom proxy depends on the type.
                Err(_) => unknown |= settings.mode == ProxyMode::Manual,
            }
        }
        if let Some(host) = saved.get("host").and_then(Value::as_str) {
            settings.host = host.to_owned();
        }
        settings.port = saved
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|port| u16::try_from(port).ok());
        if unknown {
            settings.mode = ProxyMode::SystemRequired;
        }
        Ok(settings)
    }
}

const PROXY_VARIABLES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];

impl ProxySettings {
    /// The custom proxy, when the mode is custom and both parts are usable.
    pub fn endpoint(&self) -> Option<(String, u16)> {
        if self.mode != ProxyMode::Manual {
            return None;
        }
        let host = Self::valid_host(&self.host)?;
        let port = self.port.filter(|port| *port > 0)?;
        Some((host, port))
    }

    /// An incomplete custom proxy becomes System Proxy Only, so it is never
    /// left to connect directly. The other fields stay so they can be completed.
    pub fn recovered(&self) -> Self {
        let mut settings = self.clone();
        if self.mode == ProxyMode::Manual && self.endpoint().is_none() {
            settings.mode = ProxyMode::SystemRequired;
        }
        settings
    }

    /// Just a host: no scheme, credentials, path or port. IPv6 loses its brackets.
    pub fn valid_host(value: &str) -> Option<String> {
        let host = value.trim();
        if host.contains(':') {
            let address = host
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .unwrap_or(host);
            return address
                .parse::<Ipv6Addr>()
                .is_ok()
                .then(|| address.to_owned());
        }
        let plain = host.chars().any(char::is_alphanumeric)
            && host
                .chars()
                .all(|c| c.is_alphanumeric() || ".-_".contains(c));
        plain.then(|| host.to_owned())
    }

    pub fn valid_port(value: &str) -> Option<u16> {
        let port = value.trim().parse::<u16>().ok()?;
        (port > 0).then_some(port)
    }

    /// The whole environment for a tool Pulse starts, or `None` to let it
    /// inherit. Names are compared without case, as Windows does.
    pub fn process_environment(
        &self,
        base: &HashMap<String, String>,
    ) -> Option<HashMap<String, String>> {
        let settings = self.recovered();
        // Tools are not held to System Proxy Only; they inherit what they would have.
        if matches!(settings.mode, ProxyMode::System | ProxyMode::SystemRequired) {
            return None;
        }
        let mut environment = base.clone();
        // No Proxy also clears what a shell exported.
        environment.retain(|name, _| {
            !PROXY_VARIABLES
                .iter()
                .any(|proxy| name.eq_ignore_ascii_case(proxy))
        });
        if settings.mode == ProxyMode::Direct {
            return Some(environment);
        }
        let (host, port) = settings.endpoint()?;
        let authority = authority(&host, port);
        match settings.kind {
            ProxyKind::Http => {
                let proxy = format!("http://{authority}");
                environment.insert("HTTP_PROXY".into(), proxy.clone());
                environment.insert("HTTPS_PROXY".into(), proxy);
            }
            ProxyKind::Socks5 => {
                environment.insert("ALL_PROXY".into(), format!("socks5://{authority}"));
            }
        }
        environment.insert("NO_PROXY".into(), "localhost,127.0.0.1,::1".into());
        Some(environment)
    }
}

fn authority(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// This computer's own addresses, which never go through a proxy.
pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(name)) => {
            let name = name.to_ascii_lowercase();
            name == "localhost" || name.ends_with(".localhost")
        }
        None => false,
    }
}

/// What the system's proxy settings say about one address.
#[derive(Clone, PartialEq, Eq)]
pub enum Route {
    /// No proxy is set up for this address.
    Unconfigured,
    /// A proxy is set up, and its own rules send this address directly.
    Direct,
    /// Through this proxy, written as a URL.
    Via(String),
    /// A proxy is set for this address but cannot be understood.
    Unusable,
}

/// The current user's proxy settings, as Windows stores them.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct SystemConfig {
    pub auto_detect: bool,
    pub script: Option<String>,
    pub proxy: Option<String>,
    pub bypass: Option<String>,
}

/// Where an automatic configuration script comes from.
#[derive(Clone, Copy)]
pub enum Script<'a> {
    Detected,
    At(&'a str),
}

/// Browsers' order: the detected script, then the named one, then the fixed
/// proxy. `ask` returns `None` when a script cannot be found or run.
pub fn system_route(
    config: &SystemConfig,
    url: &Url,
    mut ask: impl FnMut(Script<'_>) -> Option<Route>,
) -> Route {
    if config.auto_detect {
        if let Some(route) = ask(Script::Detected) {
            return route;
        }
    }
    if let Some(script) = config.script.as_deref().filter(|s| !s.is_empty()) {
        if let Some(route) = ask(Script::At(script)) {
            return route;
        }
    }
    static_route(
        config.proxy.as_deref().unwrap_or_default(),
        config.bypass.as_deref().unwrap_or_default(),
        url,
    )
}

/// A Windows proxy string such as `http=a:80;https=b:81;socks=c:1080`, or one
/// `host:port` for every protocol, with its bypass list.
pub fn static_route(proxies: &str, bypass: &str, url: &Url) -> Route {
    let entries: Vec<(Option<String>, &str)> = proxies
        .split(|c: char| c == ';' || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .map(|entry| match entry.split_once('=') {
            Some((protocol, server)) => (Some(protocol.to_ascii_lowercase()), server),
            None => (None, entry),
        })
        .collect();
    if entries.is_empty() {
        return Route::Unconfigured;
    }
    if bypasses(bypass, url) {
        return Route::Direct;
    }
    let find = |wanted: Option<&str>| {
        entries
            .iter()
            .find(|(protocol, _)| protocol.as_deref() == wanted)
            .map(|(_, server)| *server)
    };
    let chosen = find(Some(url.scheme()))
        .map(|server| (server, "http"))
        .or_else(|| find(None).map(|server| (server, "http")))
        // The proxy resolves names, so none are looked up on this computer.
        .or_else(|| find(Some("socks")).map(|server| (server, "socks5h")));
    match chosen {
        Some((server, scheme)) => proxy_url(server, scheme).map_or(Route::Unusable, Route::Via),
        None => Route::Unconfigured,
    }
}

fn proxy_url(server: &str, default_scheme: &str) -> Option<String> {
    let (scheme, rest) = match server.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => (default_scheme.to_owned(), server),
    };
    let (scheme, default_port) = match scheme.as_str() {
        "http" => ("http", 80),
        "https" => ("https", 443),
        "socks" | "socks5" | "socks5h" => ("socks5h", 1080),
        "socks4" => ("socks4", 1080),
        _ => return None,
    };
    let rest = rest.trim_end_matches('/');
    let (host, port) = if let Some(bracketed) = rest.strip_prefix('[') {
        let (host, after) = bracketed.split_once(']')?;
        (host, after.strip_prefix(':'))
    } else {
        match rest.split_once(':') {
            // Two colons without brackets is a bare IPv6 address.
            Some((_, after)) if after.contains(':') => (rest, None),
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        }
    };
    let host = ProxySettings::valid_host(host)?;
    let port = match port {
        Some(port) => ProxySettings::valid_port(port)?,
        None => default_port,
    };
    Some(format!("{scheme}://{}", authority(&host, port)))
}

/// Whether the bypass list names this address: `<local>` for names without a
/// dot, `*` wildcards, and entries with an optional scheme or port.
pub fn bypasses(list: &str, url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    list.split(|c: char| c == ';' || c == ',' || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let entry = entry.to_ascii_lowercase();
            if entry == "<local>" {
                return !host.contains('.') && host.parse::<IpAddr>().is_err();
            }
            let entry = match entry.split_once("://") {
                Some((scheme, _)) if scheme != url.scheme() => return false,
                Some((_, rest)) => rest,
                None => entry.as_str(),
            };
            let entry = entry.trim_end_matches('/');
            let (pattern, port) = if let Some(bracketed) = entry.strip_prefix('[') {
                match bracketed.split_once(']') {
                    Some((pattern, after)) => (pattern, after.strip_prefix(':')),
                    None => return false,
                }
            } else {
                match entry.split_once(':') {
                    Some((_, after)) if after.contains(':') => (entry, None),
                    Some((pattern, port)) => (pattern, Some(port)),
                    None => (entry, None),
                }
            };
            if port.is_some_and(|port| port.parse().ok() != url.port_or_known_default()) {
                return false;
            }
            if pattern.starts_with('.') {
                host.ends_with(pattern)
            } else {
                wildcard(pattern, &host)
            }
        })
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = parts.next().and_then(|first| text.strip_prefix(first)) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(mode: ProxyMode, kind: ProxyKind, host: &str, port: Option<u16>) -> ProxySettings {
        ProxySettings {
            mode,
            kind,
            host: host.into(),
            port,
        }
    }
    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }
    fn via(route: Route) -> String {
        match route {
            Route::Via(proxy) => proxy,
            Route::Direct => "direct".into(),
            Route::Unconfigured => "unconfigured".into(),
            Route::Unusable => "unusable".into(),
        }
    }

    // NetworkProxyTests.endpointValidation
    #[test]
    fn endpoint_validation() {
        for (host, port, valid) in [
            ("", "7897", false),
            ("   ", "7897", false),
            ("127.0.0.1", "0", false),
            ("127.0.0.1", "65536", false),
            ("127.0.0.1", "1.5", false),
            ("http://proxy.local", "8080", false),
            ("proxy.local:8000", "8080", false),
            ("proxy.local/path", "8080", false),
            ("person@proxy.local", "8080", false),
            ("proxy local", "8080", false),
            ("[::1]", "8080", true),
            (" proxy.local ", " 443 ", true),
        ] {
            let parsed = ProxySettings::valid_host(host).is_some()
                && ProxySettings::valid_port(port).is_some();
            assert_eq!(parsed, valid, "{host} {port}");
        }
        assert_eq!(ProxySettings::valid_host("[::1]").unwrap(), "::1");
    }

    #[test]
    fn incomplete_manual_is_recovered() {
        let incomplete = settings(ProxyMode::Manual, ProxyKind::Socks5, "proxy.local", None);
        let recovered = incomplete.recovered();
        assert_eq!(recovered.mode, ProxyMode::SystemRequired);
        assert_eq!(recovered.host, "proxy.local");
        assert_eq!(recovered.kind, ProxyKind::Socks5);
        let complete = settings(ProxyMode::Manual, ProxyKind::Http, "::1", Some(1));
        assert_eq!(complete.recovered(), complete);
        assert_eq!(complete.endpoint(), Some(("::1".into(), 1)));
    }

    #[test]
    fn saved_values_never_turn_into_direct() {
        let read = |text: &str| {
            serde_json::from_str::<ProxySettings>(text)
                .unwrap()
                .recovered()
                .mode
        };
        assert_eq!(read(r#"{"mode":"later"}"#), ProxyMode::SystemRequired);
        assert_eq!(read(r#"{"mode":7}"#), ProxyMode::SystemRequired);
        assert_eq!(read(r#""text""#), ProxyMode::SystemRequired);
        for port in ["70000", "-1", "0", r#""80""#] {
            let text = format!(r#"{{"mode":"manual","host":"a","port":{port}}}"#);
            assert_eq!(read(&text), ProxyMode::SystemRequired, "{port}");
        }
        assert_eq!(
            read(r#"{"mode":"manual","kind":"quic","host":"a","port":1}"#),
            ProxyMode::SystemRequired
        );
        assert_eq!(read("{}"), ProxyMode::System);
        let saved = settings(ProxyMode::Manual, ProxyKind::Socks5, "a", Some(9));
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(serde_json::from_str::<ProxySettings>(&text).unwrap(), saved);
    }

    #[test]
    fn process_environments() {
        let base: HashMap<String, String> = [
            ("Path", "bin"),
            ("Http_Proxy", "http://shell:9"),
            ("no_proxy", "x"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into();
        let environment = |s: ProxySettings| s.process_environment(&base);
        for mode in [ProxyMode::System, ProxyMode::SystemRequired] {
            assert!(environment(settings(mode, ProxyKind::Http, "", None)).is_none());
        }
        assert!(environment(settings(ProxyMode::Manual, ProxyKind::Http, "", None)).is_none());
        let direct = environment(settings(ProxyMode::Direct, ProxyKind::Http, "", None)).unwrap();
        assert_eq!(direct.len(), 1);
        let http = settings(
            ProxyMode::Manual,
            ProxyKind::Http,
            "proxy.local",
            Some(8080),
        );
        let http = environment(http).unwrap();
        assert_eq!(http.len(), 4);
        assert_eq!(http["HTTP_PROXY"], "http://proxy.local:8080");
        assert_eq!(http["HTTPS_PROXY"], "http://proxy.local:8080");
        assert_eq!(http["NO_PROXY"], "localhost,127.0.0.1,::1");
        let socks = settings(ProxyMode::Manual, ProxyKind::Socks5, "::1", Some(1080));
        let socks = environment(socks).unwrap();
        assert_eq!(socks.len(), 3);
        assert_eq!(socks["ALL_PROXY"], "socks5://[::1]:1080");
    }

    #[test]
    fn loopback() {
        for text in [
            "http://127.0.0.1:1",
            "http://127.9.9.9",
            "http://[::1]:4000",
            "https://LOCALHOST/x",
            "http://a.localhost",
        ] {
            assert!(is_loopback(&url(text)), "{text}");
        }
        for text in ["http://127.example.com", "http://10.0.0.1"] {
            assert!(!is_loopback(&url(text)), "{text}");
        }
    }

    #[test]
    fn proxy_strings() {
        let https = url("https://api.example.com/x");
        let http = url("http://api.example.com/x");
        let list = "http=a:80;https=b:81;socks=c:1080";
        assert_eq!(via(static_route(list, "", &http)), "http://a:80");
        assert_eq!(via(static_route(list, "", &https)), "http://b:81");
        assert_eq!(
            via(static_route("socks=c:1080", "", &https)),
            "socks5h://c:1080"
        );
        assert_eq!(via(static_route("p:3128", "", &https)), "http://p:3128");
        assert_eq!(via(static_route("p;q:1", "", &https)), "http://p:80");
        assert_eq!(
            via(static_route("HTTPS=https://p", "", &https)),
            "https://p:443"
        );
        assert_eq!(
            via(static_route("[fe80::2]:8", "", &https)),
            "http://[fe80::2]:8"
        );
        assert_eq!(via(static_route("http=a:80", "", &https)), "unconfigured");
        assert_eq!(via(static_route(" ; ", "", &https)), "unconfigured");
        assert_eq!(via(static_route("user@p:1", "", &https)), "unusable");
        assert_eq!(via(static_route("p:99999", "", &https)), "unusable");
    }

    #[test]
    fn bypass_lists() {
        let hit = |list: &str, address: &str| bypasses(list, &url(address));
        assert!(hit("<local>", "http://nas/x"));
        assert!(!hit("<local>", "http://nas.lan/x"));
        assert!(!hit("<local>", "http://[fe80::1]/x"));
        assert!(hit("a;*.Example.com", "https://API.example.COM"));
        assert!(!hit("*.example.com", "https://example.com"));
        assert!(!hit("*.example.com", "https://example.com.evil.org"));
        assert!(hit(".example.com", "https://api.example.com"));
        assert!(hit("192.168.*", "http://192.168.1.2"));
        assert!(hit("*corp*", "http://my.corp.net"));
        assert!(hit("a*b*c", "http://axxbyyc"));
        assert!(!hit("a*b*b", "http://ab"));
        assert!(!hit("example.com", "https://api.example.com"));
        assert!(hit("example.com:443", "https://example.com"));
        assert!(!hit("example.com:80", "https://example.com"));
        assert!(!hit("http://example.com", "https://example.com"));
        assert!(hit("https://example.com", "https://example.com"));
        assert!(hit("[fe80::1]", "http://[fe80::1]:9"));
        assert!(!hit("", "https://example.com"));
    }

    #[test]
    fn script_order_and_fallback() {
        let target = url("https://api.example.com");
        let config = SystemConfig {
            auto_detect: true,
            script: Some("http://wpad/x.pac".into()),
            proxy: Some("fixed:1".into()),
            bypass: None,
        };
        let detected = system_route(&config, &target, |_| Some(Route::Direct));
        assert_eq!(via(detected), "direct");
        let named = system_route(&config, &target, |script| match script {
            Script::Detected => None,
            Script::At(at) => Some(Route::Via(at.to_owned())),
        });
        assert_eq!(via(named), "http://wpad/x.pac");
        let fixed = system_route(&config, &target, |_| None);
        assert_eq!(via(fixed), "http://fixed:1");
        // Automatic detection is on by default in Windows; finding nothing is
        // not a proxy.
        let detect_only = SystemConfig {
            auto_detect: true,
            ..SystemConfig::default()
        };
        let none = system_route(&detect_only, &target, |_| None);
        assert_eq!(via(none), "unconfigured");
    }
}
