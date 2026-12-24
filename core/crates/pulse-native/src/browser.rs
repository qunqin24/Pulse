//! Opening a page in the user's own browser, for a sign-in.
use url::Url;

/// Only a web page over TLS, on a named server and without a name or password
/// in its address, is handed to Windows: the same call would start a program.
pub fn is_page(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|host| !host.is_empty())
            && url.username().is_empty()
            && url.password().is_none()
    })
}

/// May block for a moment. False when nothing was opened.
pub fn open(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    // As it was parsed, so that what was checked is what is opened.
    is_page(url.as_str()) && show(url.as_str())
}

#[cfg(windows)]
fn show(address: &str) -> bool {
    crate::win_open::open(address)
}

#[cfg(not(windows))]
fn show(_address: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_web_page_is_opened() {
        assert!(is_page("https://claude.com/cai/oauth/authorize?code=true"));
        for refused in [
            "http://claude.com/",
            "file:///C:/Windows/System32/calc.exe",
            r"C:\Windows\System32\calc.exe",
            "calc.exe",
            "ms-settings:",
            "javascript:alert(1)",
            "https://name:word@claude.com/",
            "https://",
            "",
        ] {
            assert!(!is_page(refused), "{refused}");
            assert!(!open(refused), "{refused}");
        }
    }
}
