//! Programs this user is running that listen on this computer: their files,
//! ports and command lines.
//!
//! The command line comes from `Win32_Process`, Windows' documented way to
//! ask for it. Reading it out of the other process's memory would rest on
//! structures Microsoft says may change, and would show the environment too.
#![allow(unsafe_code)]
// One of the calls below, as Microsoft defines it.
#![allow(clippy::too_many_arguments)]
use pulse_platform::LocalServer;
use std::{
    collections::BTreeMap,
    ffi::c_void,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_core::{BSTR, HRESULT, IUnknown, IUnknown_Vtbl, Interface, interface};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        },
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Threading::{
            GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        Variant::{VARIANT, VT_BSTR, VT_I4, VariantClear},
        Wmi::{WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator},
    },
};

/// Milliseconds the management service may take over one answer.
const PATIENCE: i32 = 3000;

pub(crate) fn find(name: &str) -> Vec<LocalServer> {
    let found: Vec<(u32, PathBuf)> = processes(name)
        .into_iter()
        .filter(|process| same_session(*process))
        .filter_map(|process| Some((process, file(process)?)))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let ports = listening();
    let ids: Vec<u32> = found.iter().map(|(process, _)| *process).collect();
    let mut lines = command_lines(&ids);
    found
        .into_iter()
        .map(|(process, program)| LocalServer {
            id: process,
            program,
            command_line: lines.remove(&process),
            ports: ports.get(&process).cloned().unwrap_or_default(),
        })
        .collect()
}

fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|unit| *unit == 0).next().unwrap_or_default())
}

fn processes(name: &str) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: takes no pointers; the result is checked before it is owned.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return found;
    }
    // SAFETY: just returned as valid, and nothing else closes it.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot is open and `entry` is writable with its size set.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        if text(&entry.szExeFile)
            .to_ascii_lowercase()
            .starts_with(name)
        {
            found.push(entry.th32ProcessID);
        }
        // SAFETY: as for `Process32FirstW`.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    found
}

/// Another user signed in to this computer has a session of their own.
fn same_session(process: u32) -> bool {
    let (mut theirs, mut ours) = (0, 0);
    // SAFETY: both results are writable; neither call keeps them.
    unsafe {
        ProcessIdToSessionId(process, &mut theirs) != 0
            && ProcessIdToSessionId(GetCurrentProcessId(), &mut ours) != 0
            && theirs == ours
    }
}

fn file(process: u32) -> Option<PathBuf> {
    // SAFETY: takes no pointers; the result is checked before it is owned.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: just returned as valid, and nothing else closes it.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut path = vec![0u16; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: the handle is open with the right it asks for, and `path` is
    // writable for `length` characters.
    let done = unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
    };
    (done != 0).then(|| text(&path).into())
}

/// The listening ports of every process, of both kinds of address.
fn listening() -> BTreeMap<u32, Vec<u16>> {
    let mut found = BTreeMap::<u32, Vec<u16>>::new();
    let mut add = |process: u32, port: u32| {
        // The low half, in the network's byte order.
        let port = u16::from_be(port as u16);
        let ports = found.entry(process).or_default();
        if port != 0 && !ports.contains(&port) {
            ports.push(port);
        }
    };
    for row in table::<MIB_TCPROW_OWNER_PID>(AF_INET.into()) {
        add(row.dwOwningPid, row.dwLocalPort);
    }
    for row in table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.into()) {
        add(row.dwOwningPid, row.dwLocalPort);
    }
    found
}

/// The rows of a table that starts with their number. Both row types are plain
/// numbers and need no more than a number's alignment.
fn table<Row: Copy>(family: u32) -> Vec<Row> {
    let mut size = 0u32;
    // It may grow between the two questions.
    for _ in 0..4 {
        let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
        let place = if buffer.is_empty() {
            null_mut()
        } else {
            buffer.as_mut_ptr().cast::<c_void>()
        };
        // SAFETY: `place` is writable for `size` bytes, or null with a size of
        // zero, which only asks for the size.
        let answer = unsafe {
            GetExtendedTcpTable(place, &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        if answer == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        let Some((count, rows)) = buffer.split_first().filter(|_| answer == 0) else {
            return Vec::new();
        };
        let count = (*count as usize).min(size_of_val(rows) / size_of::<Row>());
        return (0..count)
            // SAFETY: `count` whole rows fit in `rows`, any bytes make a row,
            // and the read does not rest on its alignment.
            .map(|at| unsafe { rows.as_ptr().cast::<Row>().add(at).read_unaligned() })
            .collect();
    }
    Vec::new()
}

// Only what is called has its real arguments. The others hold their places.

#[interface("dc12a687-737f-11cf-884d-00aa004b2e24")]
unsafe trait IWbemLocator: IUnknown {
    unsafe fn connect_server(
        &self,
        namespace: *const u16,
        user: *const u16,
        password: *const u16,
        locale: *const u16,
        flags: i32,
        authority: *const u16,
        context: *mut c_void,
        services: *mut *mut c_void,
    ) -> HRESULT;
}

#[interface("9556dc99-828c-11cf-a37e-00aa003240c7")]
unsafe trait IWbemServices: IUnknown {
    unsafe fn open_namespace(&self) -> HRESULT;
    unsafe fn cancel_async_call(&self) -> HRESULT;
    unsafe fn query_object_sink(&self) -> HRESULT;
    unsafe fn get_object(&self) -> HRESULT;
    unsafe fn get_object_async(&self) -> HRESULT;
    unsafe fn put_class(&self) -> HRESULT;
    unsafe fn put_class_async(&self) -> HRESULT;
    unsafe fn delete_class(&self) -> HRESULT;
    unsafe fn delete_class_async(&self) -> HRESULT;
    unsafe fn create_class_enum(&self) -> HRESULT;
    unsafe fn create_class_enum_async(&self) -> HRESULT;
    unsafe fn put_instance(&self) -> HRESULT;
    unsafe fn put_instance_async(&self) -> HRESULT;
    unsafe fn delete_instance(&self) -> HRESULT;
    unsafe fn delete_instance_async(&self) -> HRESULT;
    unsafe fn create_instance_enum(&self) -> HRESULT;
    unsafe fn create_instance_enum_async(&self) -> HRESULT;
    unsafe fn exec_query(
        &self,
        language: *const u16,
        query: *const u16,
        flags: i32,
        context: *mut c_void,
        found: *mut *mut c_void,
    ) -> HRESULT;
}

#[interface("027947e1-d731-11ce-a357-000000000001")]
unsafe trait IEnumWbemClassObject: IUnknown {
    unsafe fn reset(&self) -> HRESULT;
    unsafe fn next(
        &self,
        patience: i32,
        count: u32,
        objects: *mut *mut c_void,
        returned: *mut u32,
    ) -> HRESULT;
}

#[interface("dc12a681-737f-11cf-884d-00aa004b2e24")]
unsafe trait IWbemClassObject: IUnknown {
    unsafe fn get_qualifier_set(&self) -> HRESULT;
    unsafe fn get(
        &self,
        name: *const u16,
        flags: i32,
        value: *mut VARIANT,
        kind: *mut i32,
        flavour: *mut i32,
    ) -> HRESULT;
}

fn command_lines(processes: &[u32]) -> BTreeMap<u32, String> {
    let processes = processes.to_vec();
    // A thread of its own, since COM is set up for one thread at a time.
    std::thread::spawn(move || {
        // SAFETY: a new thread that has not used COM; undone below if it worked.
        let ready = unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) } >= 0;
        let lines = ready.then(|| ask(&processes)).flatten();
        if ready {
            // SAFETY: pairs with the call above, on the same thread, after
            // everything `ask` held has been released.
            unsafe { CoUninitialize() };
        }
        lines.unwrap_or_default()
    })
    .join()
    .unwrap_or_default()
}

/// Lets the service act as this user, which it needs to look at processes.
fn trusted(proxy: &impl Interface) -> bool {
    // SAFETY: the proxy is alive for the call, and the null texts mean "none".
    unsafe {
        CoSetProxyBlanket(
            proxy.as_raw(),
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            null(),
            EOAC_NONE as u32,
        ) >= 0
    }
}

fn ask(processes: &[u32]) -> Option<BTreeMap<u32, String>> {
    let mut found = null_mut();
    let locator = IWbemLocator::IID;
    // SAFETY: the two identifiers are readable and `found` is writable.
    let made = unsafe {
        CoCreateInstance(
            &WbemLocator,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            (&raw const locator).cast(),
            &mut found,
        )
    };
    if made < 0 || found.is_null() {
        return None;
    }
    // SAFETY: a successful call gave us this interface, with a count of ours.
    let locator = unsafe { IWbemLocator::from_raw(found) };

    let namespace = BSTR::from(r"ROOT\CIMV2");
    let mut found = null_mut();
    // SAFETY: the namespace outlives the call; null means this computer, this
    // user and the defaults; `found` is writable.
    let connected = unsafe {
        locator.connect_server(
            namespace.as_ptr(),
            null(),
            null(),
            null(),
            0,
            null(),
            null_mut(),
            &mut found,
        )
    };
    if connected.is_err() || found.is_null() {
        return None;
    }
    // SAFETY: as for the locator.
    let services = unsafe { IWbemServices::from_raw(found) };
    if !trusted(&services) {
        return None;
    }

    let wanted: Vec<String> = processes
        .iter()
        .map(|process| format!("ProcessId = {process}"))
        .collect();
    let query = BSTR::from(format!(
        "SELECT ProcessId, CommandLine FROM Win32_Process WHERE {}",
        wanted.join(" OR ")
    ));
    let language = BSTR::from("WQL");
    let mut found = null_mut();
    // SAFETY: both texts outlive the call and `found` is writable.
    let asked = unsafe {
        services.exec_query(
            language.as_ptr(),
            query.as_ptr(),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            null_mut(),
            &mut found,
        )
    };
    if asked.is_err() || found.is_null() {
        return None;
    }
    // SAFETY: as for the locator.
    let answers = unsafe { IEnumWbemClassObject::from_raw(found) };
    if !trusted(&answers) {
        return None;
    }

    let mut lines = BTreeMap::new();
    for _ in processes {
        let (mut object, mut returned) = (null_mut(), 0);
        // SAFETY: room for the one object asked for, and for their number.
        let next = unsafe { answers.next(PATIENCE, 1, &mut object, &mut returned) };
        if next.is_err() || returned == 0 || object.is_null() {
            break;
        }
        // SAFETY: as for the locator.
        let object = unsafe { IWbemClassObject::from_raw(object) };
        let process = property(&object, "ProcessId", |value| {
            // SAFETY: the kind is checked before the value is read as it.
            unsafe {
                let value = &value.Anonymous.Anonymous;
                (value.vt == VT_I4).then_some(value.Anonymous.lVal as u32)
            }
        });
        let line = property(&object, "CommandLine", |value| {
            // SAFETY: the kind is checked before the value is read as it; the
            // text belongs to the value and is only copied.
            unsafe {
                let value = &value.Anonymous.Anonymous;
                let text = value.Anonymous.bstrVal;
                (value.vt == VT_BSTR && !text.is_null()).then(|| {
                    let mut length = 0;
                    while *text.add(length) != 0 {
                        length += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
                })
            }
        });
        if let (Some(process), Some(line)) = (process, line) {
            lines.insert(process, line);
        }
    }
    Some(lines)
}

fn property<T>(
    object: &IWbemClassObject,
    name: &str,
    read: impl FnOnce(&VARIANT) -> Option<T>,
) -> Option<T> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = VARIANT::default();
    // SAFETY: the name ends in a zero, `value` is an empty value to write to,
    // and the last two results are not wanted.
    let got = unsafe { object.get(name.as_ptr(), 0, &mut value, null_mut(), null_mut()) };
    if got.is_err() {
        return None;
    }
    let found = read(&value);
    // SAFETY: the value was filled by the call above and is not used again.
    unsafe { VariantClear(&mut value) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This test's own process stands in for the server.
    #[test]
    fn a_listening_program_is_found_with_its_port_and_command_line() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let program = std::env::current_exe().unwrap();
        let name = program.file_name().unwrap().to_str().unwrap();
        let found = find(&name.to_ascii_lowercase());
        let own = found
            .iter()
            .find(|server| server.ports.contains(&port))
            .unwrap();
        assert_eq!(own.program, program);
        assert!(own.command_line.as_ref().unwrap().contains(name));
        assert!(find("no-program-has-this-name").is_empty());
    }
}
