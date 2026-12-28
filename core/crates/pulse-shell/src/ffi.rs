//! The C interface: open, send, close, and one question that needs no service. All text is UTF-8 with its length.
//!
//! There is one service per process, held here rather than handed out as a
//! pointer, so a call after closing does nothing.
#![allow(unsafe_code)]

use crate::{
    placement,
    service::{Options, Service},
};
use std::{
    io::Write,
    panic::{self, catch_unwind},
    sync::{Mutex, Once, PoisonError},
};

static OPEN: Mutex<Option<Service>> = Mutex::new(None);

/// Notes where a thread of the core gave up, in the file that the window
/// program writes of itself (windows/Pulse/Trouble.cs). Only the place: what was
/// being worked on can be somebody's account.
fn note_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        panic::set_hook(Box::new(|gone| {
            let place = gone.location().map(ToString::to_string);
            let file = std::env::temp_dir().join("Pulse-error.txt");
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file);
            if let Ok(mut file) = file {
                let _ = writeln!(
                    file,
                    "Pulse {} core: {}",
                    crate::updates::VERSION,
                    place.unwrap_or_default()
                );
            }
        }));
    });
}

/// Receives the picture as JSON. The text is only valid during the call, which
/// comes on Pulse's own thread, or for a frame of a robot (`{"robot":`) on the
/// robots' thread, so two calls may come at once. It must not call back into
/// this interface.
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
        note_panics();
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

/// Works out where the rail or its card goes (`placement`). The answer comes
/// through `tell` before this returns, and only when it is true. It can be asked
/// at any time, also when Pulse is not open.
///
/// # Safety
/// `ask` must point to `length` bytes of JSON.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulse_place(ask: *const u8, length: usize, tell: Option<Tell>) -> bool {
    // SAFETY: passed on from this function's own requirements.
    let Some(ask) = (unsafe { borrowed(ask, length) }) else {
        return false;
    };
    let Some(tell) = tell else { return false };
    catch_unwind(|| {
        let answer = serde_json::from_slice(ask)
            .ok()
            .and_then(|ask| placement::answer(&ask))
            .and_then(|answer| serde_json::to_vec(&answer).ok());
        let Some(answer) = answer else { return false };
        // SAFETY: the text outlives the call, which the caller lets us make.
        unsafe { tell(answer.as_ptr(), answer.len()) };
        true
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
