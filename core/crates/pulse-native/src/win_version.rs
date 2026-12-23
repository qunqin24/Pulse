//! The real Windows version. `GetVersionEx` reports an older one to a program
//! without a manifest, and `RtlGetVersion` does not.
#![allow(unsafe_code)]
use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion, Win32::System::SystemInformation::OSVERSIONINFOW,
};

pub(crate) fn current() -> Option<String> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is writable for the whole call and states its own size.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status == 0).then(|| {
        format!(
            "{}.{}.{}",
            info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
        )
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_names_a_supported_windows() {
        let version = super::current().unwrap();
        assert!(version.starts_with("10.0."), "{version}");
    }
}
