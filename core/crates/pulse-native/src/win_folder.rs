//! Waits for changes under a folder, on a thread of its own.
#![allow(unsafe_code)]
use crate::folders::{Tell, names};
use std::{
    io, mem,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Arc,
    thread::JoinHandle,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING, ReadDirectoryChangesW,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects},
    },
};

const WANTED: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    | FILE_NOTIFY_CHANGE_SIZE;
/// 32 KB, in the units the call wants it aligned to.
const ROOM: usize = 8 * 1024;

pub(crate) struct Folder {
    stop: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: just returned to us as valid, and nothing else closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Stays set until it is reset, and starts unset.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: both pointers may be null, for an event without a name.
    owned(unsafe { CreateEventW(null(), 1, 0, null()) })
}

impl Folder {
    pub(crate) fn open(folder: &Path, tell: Tell) -> io::Result<Self> {
        let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the path ends in a zero and outlives the call.
        let handle = owned(unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_LIST_DIRECTORY,
                // The tool may still rename and delete what is in it.
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        })?;
        let stop = Arc::new(event()?);
        let changed = event()?;
        let (stopped, folder) = (stop.clone(), folder.to_owned());
        let thread = std::thread::Builder::new()
            .name("pulse-folder".into())
            .spawn(move || listen(&handle, &stopped, &changed, &folder, &tell))?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    pub(crate) fn is_over(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // SAFETY: the event is open for as long as `stop` is.
        unsafe { SetEvent(self.stop.as_raw_handle()) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    handle: &OwnedHandle,
    stop: &OwnedHandle,
    changed: &OwnedHandle,
    folder: &Path,
    tell: &Tell,
) {
    let mut buffer = vec![0_u32; ROOM];
    loop {
        // SAFETY: the event is open.
        unsafe { ResetEvent(changed.as_raw_handle()) };
        // SAFETY: all zeros is how this structure is meant to begin.
        let mut request: OVERLAPPED = unsafe { mem::zeroed() };
        request.hEvent = changed.as_raw_handle();
        // SAFETY: the buffer and `request` are left alone, and stay where they
        // are, until the request has ended below.
        let asked = unsafe {
            ReadDirectoryChangesW(
                handle.as_raw_handle(),
                buffer.as_mut_ptr().cast(),
                mem::size_of_val(buffer.as_slice()) as u32,
                1,
                WANTED,
                null_mut(),
                &mut request,
                None,
            )
        };
        if asked == 0 {
            // The folder is gone, or is of a kind that tells nothing.
            tell(None);
            return;
        }
        let events = [stop.as_raw_handle(), changed.as_raw_handle()];
        // SAFETY: two open events.
        let which = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) };
        let ends = which != WAIT_OBJECT_0 + 1;
        if ends {
            // SAFETY: the request is ours and still where it was.
            unsafe { CancelIoEx(handle.as_raw_handle(), &request) };
        }
        let mut length = 0;
        // SAFETY: as above. It waits, so afterwards nothing is written any more.
        let fine =
            unsafe { GetOverlappedResult(handle.as_raw_handle(), &request, &mut length, 1) } != 0;
        if ends {
            return;
        }
        if !fine {
            tell(None);
            return;
        }
        // Nothing at all means that there was more than fits.
        let written = buffer
            .iter()
            .take((length as usize).div_ceil(4))
            .flat_map(|unit| unit.to_le_bytes())
            .collect::<Vec<u8>>();
        let paths: Vec<PathBuf> = names(&written)
            .iter()
            .map(|name| folder.join(name))
            .collect();
        tell((!paths.is_empty()).then_some(paths));
    }
}
