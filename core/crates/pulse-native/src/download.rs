//! A large file over the network, handed on as it arrives, for the update's
//! installer. The proxy chosen in Settings applies, as to every request.
//! Unlike `Http`, a redirect is followed, but only to an address the caller
//! allows.
use crate::http::NativeHttp;
use reqwest::header::{ACCEPT, LOCATION, USER_AGENT};
use std::{fs::File, io, path::Path, time::Duration};
use url::Url;

const HOPS: usize = 3;
/// The longest wait for an answer, or for the next part of one.
const STALL: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum Failed {
    /// An address that is not allowed, or too many redirects.
    Refused,
    /// Not reached, refused by the server, or cut off.
    Unreachable,
    TooLarge,
    /// The caller could not take what arrived.
    Sink,
}

/// Opens a file to be read while nothing can write, rename or delete it
/// (Windows keeps to this; it is why a checked installer is run while the
/// handle is still held).
pub fn hold(file: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ only.
        options.share_mode(1);
    }
    options.open(file)
}

impl NativeHttp {
    /// Fetches `address` and hands each part to `sink` with the length the
    /// server announced. No cookie, no referrer, nothing about the user.
    pub async fn download(
        &self,
        address: &str,
        allowed: &(dyn Fn(&Url) -> bool + Send + Sync),
        ceiling: u64,
        sink: &mut (dyn FnMut(&[u8], Option<u64>) -> bool + Send),
    ) -> Result<(), Failed> {
        let (mut changed, settings) = self.chosen();
        let work = async {
            let mut url = Url::parse(address).map_err(|_| Failed::Refused)?;
            for _ in 0..=HOPS {
                if !allowed(&url) || !url.username().is_empty() || url.password().is_some() {
                    return Err(Failed::Refused);
                }
                let proxy = self
                    .route(&settings, &url)
                    .await
                    .map_err(|_| Failed::Unreachable)?;
                let client = self
                    .client((proxy, false))
                    .map_err(|_| Failed::Unreachable)?;
                let request = client
                    .get(url.clone())
                    .header(USER_AGENT, "Pulse")
                    .header(ACCEPT, "application/octet-stream");
                let mut reply = tokio::time::timeout(STALL, request.send())
                    .await
                    .map_err(|_| Failed::Unreachable)?
                    .map_err(|_| Failed::Unreachable)?;
                if matches!(reply.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                    let next = reply
                        .headers()
                        .get(LOCATION)
                        .and_then(|value| value.to_str().ok())
                        .ok_or(Failed::Refused)?;
                    url = url.join(next).map_err(|_| Failed::Refused)?;
                    continue;
                }
                if reply.status().as_u16() != 200 {
                    return Err(Failed::Unreachable);
                }
                let length = reply.content_length();
                if length.is_some_and(|length| length > ceiling) {
                    return Err(Failed::TooLarge);
                }
                let mut taken: u64 = 0;
                loop {
                    let chunk = tokio::time::timeout(STALL, reply.chunk())
                        .await
                        .map_err(|_| Failed::Unreachable)?
                        .map_err(|_| Failed::Unreachable)?;
                    let Some(chunk) = chunk else {
                        return Ok(());
                    };
                    taken = taken.saturating_add(chunk.len() as u64);
                    if taken > ceiling {
                        return Err(Failed::TooLarge);
                    }
                    if !sink(&chunk, length) {
                        return Err(Failed::Sink);
                    }
                }
            }
            Err(Failed::Refused)
        };
        tokio::select! {
            biased;
            _ = changed.changed() => Err(Failed::Unreachable),
            done = work => done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyMode, ProxySettings};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    fn direct() -> NativeHttp {
        NativeHttp::new(ProxySettings {
            mode: ProxyMode::Direct,
            ..ProxySettings::default()
        })
    }

    async fn serve(reply: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).await.unwrap() == 1 {
                    head.push(byte[0]);
                }
                let _ = stream.write_all(&reply).await;
            }
        });
        format!("http://127.0.0.1:{port}/file")
    }

    fn ok(body: &[u8], length: usize) -> Vec<u8> {
        let mut reply =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")
                .into_bytes();
        reply.extend_from_slice(body);
        reply
    }

    fn moved(to: &str) -> Vec<u8> {
        // The connection ends here, and unsaid the next request may be sent into it.
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .into_bytes()
    }

    async fn fetch(
        address: &str,
        allowed: &(dyn Fn(&Url) -> bool + Send + Sync),
        ceiling: u64,
    ) -> (Result<(), Failed>, Vec<u8>) {
        let mut body = Vec::new();
        let done = direct()
            .download(address, allowed, ceiling, &mut |part, _| {
                body.extend_from_slice(part);
                true
            })
            .await;
        (done, body)
    }

    fn here(url: &Url) -> bool {
        url.host_str() == Some("127.0.0.1")
    }

    #[tokio::test]
    async fn a_redirect_is_followed_only_where_allowed() {
        let target = serve(ok(b"setup", 5)).await;
        let first = serve(moved(&target)).await;
        assert_eq!(fetch(&first, &here, 100).await, (Ok(()), b"setup".to_vec()));
        for elsewhere in ["http://example.invalid/x", "file:///etc/passwd"] {
            let first = serve(moved(elsewhere)).await;
            assert_eq!(fetch(&first, &here, 100).await.0, Err(Failed::Refused));
        }
        assert_eq!(
            fetch(&target, &|_| false, 100).await.0,
            Err(Failed::Refused)
        );
        let around = serve(moved("/again")).await;
        assert_eq!(fetch(&around, &here, 100).await.0, Err(Failed::Refused));
    }

    #[tokio::test]
    async fn too_large_and_cut_off_are_told_apart() {
        let large = serve(ok(&[7; 40], 40)).await;
        assert_eq!(fetch(&large, &here, 39).await.0, Err(Failed::TooLarge));
        let cut = serve(ok(&[7; 10], 40)).await;
        assert_eq!(fetch(&cut, &here, 100).await.0, Err(Failed::Unreachable));
        let gone = serve(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        assert_eq!(fetch(&gone, &here, 100).await.0, Err(Failed::Unreachable));
        let refused = direct()
            .download(&large, &here, 100, &mut |_, _| false)
            .await;
        assert_eq!(refused, Err(Failed::Sink));
    }
}
