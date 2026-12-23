//! The current user's Windows proxy settings, read with WinHTTP. Every call
//! here can block, so `route` must run on a blocking thread.
#![allow(unsafe_code)]
use crate::proxy::{Route, Script, SystemConfig, static_route, system_route};
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr::null,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use url::Url;
use windows_sys::Win32::{
    Foundation::{GetLastError, GlobalFree},
    Networking::WinHttp::{
        ERROR_WINHTTP_LOGIN_FAILURE, WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
        WINHTTP_AUTO_DETECT_TYPE_DHCP, WINHTTP_AUTO_DETECT_TYPE_DNS_A,
        WINHTTP_AUTOPROXY_AUTO_DETECT, WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS,
        WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO, WinHttpCloseHandle,
        WinHttpGetIEProxyConfigForCurrentUser, WinHttpGetProxyForUrl, WinHttpOpen,
        WinHttpSetTimeouts,
    },
};

/// How long a script's answer is kept, so a slow or missing script is not
/// run for every request. The settings themselves are read every time.
const ANSWER_LIFE: Duration = Duration::from_secs(60);

type Key = (SystemConfig, String);
static ANSWERS: LazyLock<Mutex<HashMap<Key, (Instant, Route)>>> = LazyLock::new(Mutex::default);

pub(crate) fn route(url: &Url) -> Route {
    let config = read_config();
    // A script sees only the server: paths and queries can hold private values.
    let mut server = url.clone();
    server.set_path("/");
    server.set_query(None);
    server.set_fragment(None);
    if !config.auto_detect && config.script.is_none() {
        return system_route(&config, &server, |_| None);
    }
    let key = (config, server.to_string());
    if let Some((at, route)) = ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        if at.elapsed() < ANSWER_LIFE {
            return route.clone();
        }
    }
    let route = system_route(&key.0, &server, |script| run_script(script, &server));
    let mut answers = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    if answers.len() >= 256 {
        answers.clear();
    }
    answers.insert(key, (Instant::now(), route.clone()));
    route
}

fn read_config() -> SystemConfig {
    let mut raw = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: `raw` is a valid, writable structure for the whole call.
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut raw) } == 0 {
        return SystemConfig::default();
    }
    SystemConfig {
        auto_detect: raw.fAutoDetect != 0,
        script: take(raw.lpszAutoConfigUrl),
        proxy: take(raw.lpszProxy),
        bypass: take(raw.lpszProxyBypass),
    }
}

/// Copy a string Windows allocated, then free it.
fn take(text: *mut u16) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let mut length = 0;
    // SAFETY: Windows returns a NUL-terminated string, and reading stops there.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` units before the terminator were just read.
    let copy = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    // SAFETY: WinHTTP allocated this with GlobalAlloc, and it is freed once.
    unsafe { GlobalFree(text.cast()) };
    (!copy.is_empty()).then_some(copy)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Session(*mut c_void);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHttpOpen and is closed only here.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn run_script(script: Script<'_>, server: &Url) -> Option<Route> {
    // SAFETY: null strings are allowed when no proxy is named.
    let handle = unsafe { WinHttpOpen(null(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0) };
    if handle.is_null() {
        return None;
    }
    let session = Session(handle);
    // SAFETY: the session handle is open. A failure leaves the defaults.
    unsafe { WinHttpSetTimeouts(session.0, 5_000, 5_000, 5_000, 5_000) };

    let script_url = match script {
        Script::Detected => None,
        Script::At(at) => Some(wide(at)),
    };
    let mut options = WINHTTP_AUTOPROXY_OPTIONS::default();
    match &script_url {
        Some(at) => {
            options.dwFlags = WINHTTP_AUTOPROXY_CONFIG_URL;
            options.lpszAutoConfigUrl = at.as_ptr();
        }
        None => {
            options.dwFlags = WINHTTP_AUTOPROXY_AUTO_DETECT;
            options.dwAutoDetectFlags =
                WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
        }
    }
    let target = wide(server.as_str());
    let mut ask = |sign_in: bool| {
        options.fAutoLogonIfChallenged = i32::from(sign_in);
        let mut info = WINHTTP_PROXY_INFO::default();
        // SAFETY: the handle is open, and the strings and structures outlive the call.
        let done = unsafe {
            WinHttpGetProxyForUrl(session.0, target.as_ptr(), &mut options, &mut info) != 0
        };
        if done {
            return Ok(info);
        }
        // SAFETY: reads this thread's error from the call just made.
        Err(unsafe { GetLastError() })
    };
    // Microsoft's advice: offer the Windows sign-in only when the script's
    // server asks for it.
    let info = match ask(false) {
        Err(ERROR_WINHTTP_LOGIN_FAILURE) => ask(true),
        answer => answer,
    }
    .ok()?;

    let kind = info.dwAccessType;
    let proxy = take(info.lpszProxy);
    let bypass = take(info.lpszProxyBypass);
    Some(match proxy {
        Some(proxy) if kind == WINHTTP_ACCESS_TYPE_NAMED_PROXY => {
            static_route(&proxy, bypass.as_deref().unwrap_or_default(), server)
        }
        _ => Route::Direct,
    })
}
