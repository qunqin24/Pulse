//! The running processes, with what Windows lets this user ask about each.
//! Other users' and protected processes give their names only.
#![allow(unsafe_code)]

use crate::machine::Process;
use std::{
    collections::HashMap,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

/// What is kept of each process so that its file is asked about once.
#[derive(Clone)]
struct Known {
    started: u64,
    path: Option<String>,
    description: Option<String>,
}

#[derive(Default)]
pub(crate) struct Apps {
    known: HashMap<u32, Known>,
    described: HashMap<String, Option<String>>,
}

fn owned(handle: HANDLE) -> Option<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: just returned to us as valid, and nothing else closes it.
    Some(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn until_zero(units: &[u16]) -> String {
    let length = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(units.get(..length).unwrap_or_default())
}

impl Apps {
    pub(crate) fn read(&mut self) -> Vec<Process> {
        // SAFETY: takes no pointers.
        let Some(snapshot) = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
        else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut processes = Vec::new();
        // SAFETY: the snapshot is open and `entry` states its own size.
        let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
        while more != 0 {
            // 0 is the idle process, which is what nothing takes.
            if entry.th32ProcessID != 0 {
                processes.push(self.look(
                    entry.th32ProcessID,
                    entry.th32ParentProcessID,
                    until_zero(&entry.szExeFile),
                ));
            }
            // SAFETY: as for the first.
            more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
        }
        self.known
            .retain(|pid, _| processes.iter().any(|process| process.pid == *pid));
        processes
    }

    fn look(&mut self, pid: u32, parent: u32, exe: String) -> Process {
        let mut process = Process {
            pid,
            parent,
            exe,
            ..Process::default()
        };
        // SAFETY: takes no pointers.
        let Some(handle) = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })
        else {
            return process;
        };
        let handle = handle.as_raw_handle();
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: the handle is open and the four are writable.
        if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) }
            != 0
        {
            let ticks = |time: FILETIME| {
                u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
            };
            process.started = Some(ticks(created));
            process.busy = Some(ticks(kernel) + ticks(user));
        }
        process.memory = memory(handle);
        let started = process.started.unwrap_or_default();
        let known = match self.known.get(&pid) {
            Some(known) if known.started == started => known.clone(),
            _ => {
                let path = image(handle);
                let description = path.as_ref().and_then(|path| {
                    self.described
                        .entry(path.clone())
                        .or_insert_with(|| description(path))
                        .clone()
                });
                let known = Known {
                    started,
                    path,
                    description,
                };
                self.known.insert(pid, known.clone());
                known
            }
        };
        process.path = known.path;
        process.description = known.description;
        process
    }
}

/// The private working set, which Task Manager calls Memory. Where Windows does
/// not report it, the private commit.
fn memory(handle: HANDLE) -> Option<u64> {
    let mut newer = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure begins as PROCESS_MEMORY_COUNTERS and states its own
    // size, which is all the call writes.
    let read = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            (&raw mut newer).cast::<PROCESS_MEMORY_COUNTERS>(),
            newer.cb,
        )
    };
    if read != 0 {
        return Some(newer.PrivateWorkingSetSize as u64);
    }
    let mut older = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: as above, with the older structure.
    let read = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            (&raw mut older).cast::<PROCESS_MEMORY_COUNTERS>(),
            older.cb,
        )
    };
    (read != 0).then_some(older.PrivateUsage as u64)
}

fn image(handle: HANDLE) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `length` says how much room `path` has.
    let read = unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length) };
    (read != 0).then(|| until_zero(&path))
}

/// The `FileDescription` of the file's version resource, in its first language.
fn description(path: &str) -> Option<String> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: the path ends in a zero; the second argument may be null.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), null_mut()) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: `data` has at least `size` bytes.
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let query = |name: &str| {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let (mut at, mut length) = (null_mut(), 0u32);
        // SAFETY: `data` holds the version information just read, the name ends
        // in a zero, and the two receive a place inside `data`.
        let found =
            unsafe { VerQueryValueW(data.as_ptr().cast(), name.as_ptr(), &mut at, &mut length) };
        (found != 0 && !at.is_null() && length > 0).then_some((at.cast::<u16>(), length as usize))
    };
    // The length is in bytes here, and in characters for a string.
    let (languages, bytes) = query(r"\VarFileInfo\Translation")?;
    if bytes < 4 {
        return None;
    }
    // SAFETY: at least two units are there, as just checked.
    let (language, codepage) = unsafe { (*languages, *languages.add(1)) };
    let (text, length) = query(&format!(
        r"\StringFileInfo\{language:04x}{codepage:04x}\FileDescription"
    ))?;
    // SAFETY: the string has `length` units inside `data`.
    let text = until_zero(unsafe { std::slice::from_raw_parts(text, length) });
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
