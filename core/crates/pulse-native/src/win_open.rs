//! Opens an address in the default browser. `browser` has checked it.
#![allow(unsafe_code)]
use std::ptr::null;
use windows_sys::Win32::{
    System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub(crate) fn open(address: &str) -> bool {
    let (verb, address) = (wide("open"), wide(address));
    // The shell may hand the address to a COM object, which wants a thread of
    // its own kind.
    std::thread::spawn(move || {
        let mode = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        // SAFETY: a new thread that has not used COM; undone below if it worked.
        let ready = unsafe { CoInitializeEx(null(), mode) } >= 0;
        // SAFETY: both texts end in a zero and outlive the call; the address is
        // one argument and never a command line.
        let answer = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                address.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if ready {
            // SAFETY: pairs with the call above, on the same thread.
            unsafe { CoUninitialize() };
        }
        // Not a handle: anything above 32 means that it worked.
        answer as isize > 32
    })
    .join()
    .unwrap_or(false)
}
