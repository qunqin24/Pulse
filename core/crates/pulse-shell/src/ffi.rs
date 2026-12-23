//! The C interface: open, send, close. All text is UTF-8 with its length.
//!
//! There is one service per process, held here rather than handed out as a
//! pointer, so a call after closing does nothing.
#![allow(unsafe_code)]

use crate::service::{Options, Service};
use std::{
    panic::catch_unwind,
    sync::{Mutex, PoisonError},
};

static OPEN: Mutex<Option<Service>> = Mutex::new(None);

/// Receives the picture as JSON. The text is only valid during the call, which
/// comes on Pulse's own thread. It must not call back into this interface.
pub type Tell = unsafe extern "C" fn(text: *const u8, length: usize);

/// # Safety
/// `text` must point to `length` readable bytes, or be null.
unsafe fn borrowed<'a>(text: *const u8, length: usize) -> Option<&'a [u8]> {
    if text.is_null() || length > isize::MAX as usize {
        return None;
    }
    // SAFETY: as this function requires; null and oversized were refused.
    Some(unsafe { std::slice::from_raw_parts(text, length) })
}

/// Starts Pulse. False when it is already open or could not start.
///
/// # Safety
/// `options` must point to `length` bytes of JSON, and `tell` must stay
/// callable from any thread until `pulse_close` has returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulse_open(options: *const u8, length: usize, tell: Option<Tell>) -> bool {
    // SAFETY: passed on from this function's own requirements.
    let Some(options) = (unsafe { borrowed(options, length) }) else {
        return false;
    };
    let Some(tell) = tell else { return false };
    catch_unwind(|| {
        let Ok(options) = serde_json::from_slice::<Options>(options) else {
            return false;
        };
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if open.is_some() {
            return false;
        }
        *open = Service::start(options, move |text| {
            // SAFETY: the text outlives the call, and the caller promised that
            // `tell` can be called until the service has been closed.
            unsafe { tell(text.as_ptr(), text.len()) }
        });
        open.is_some()
    })
    .unwrap_or(false)
}

/// Passes on one command. False when it was not understood or Pulse is closed.
///
/// # Safety
/// `command` must point to `length` bytes of JSON.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulse_send(command: *const u8, length: usize) -> bool {
    // SAFETY: passed on from this function's own requirements.
    let Some(command) = (unsafe { borrowed(command, length) }) else {
        return false;
    };
    catch_unwind(|| {
        let Ok(command) = serde_json::from_slice(command) else {
            return false;
        };
        OPEN.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|service| service.send(command))
    })
    .unwrap_or(false)
}

/// Stops Pulse. Nothing is told after this returns.
#[unsafe(no_mangle)]
pub extern "C" fn pulse_close() {
    let _ = catch_unwind(|| {
        let service = OPEN.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(service);
    });
}
