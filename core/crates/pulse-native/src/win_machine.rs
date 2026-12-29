//! The calls behind `machine`, none of which needs administrator rights.
#![allow(unsafe_code)]

use crate::{
    machine::{
        Adapter, Available, Battery, BluetoothNode, CpuTimes, Gpu, Machine, Memory, Process,
    },
    win_apps::Apps,
    win_bluetooth,
    win_gpu::Counters,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE},
    NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2},
    System::{
        Memory::{
            CreateMemoryResourceNotification, LowMemoryResourceNotification,
            QueryMemoryResourceNotification,
        },
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

/// `BatteryFlag`: no system battery, and unknown.
const NO_BATTERY: u8 = 128;
const UNKNOWN: u8 = 255;
const CHARGING: u8 = 8;
/// The IANA interface types that are cable, Wi-Fi and mobile broadband.
const CARRIERS: [u32; 4] = [6, 71, 243, 244];
/// `HardwareInterface` and `FilterInterface` of `InterfaceAndOperStatusFlags`.
const HARDWARE: u8 = 1;
const FILTER: u8 = 2;

#[derive(Default)]
pub(crate) struct Pc {
    gpu: Option<Option<Counters>>,
    apps: Apps,
    low: Option<LowMemory>,
}

struct LowMemory(HANDLE);

impl Drop for LowMemory {
    fn drop(&mut self) {
        // SAFETY: the handle was returned to us and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn power() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is writable for the call.
    (unsafe { GetSystemPowerStatus(&mut status) } != 0).then_some(status)
}

fn has_battery(status: &SYSTEM_POWER_STATUS) -> bool {
    status.BatteryFlag != UNKNOWN && status.BatteryFlag & NO_BATTERY == 0
}

pub(crate) fn available() -> Available {
    Available {
        battery: power().is_some_and(|status| has_battery(&status)),
        gpu: Counters::open().is_some_and(|mut counters| counters.has_adapter()),
    }
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

impl Machine for Pc {
    fn battery(&mut self) -> Option<Battery> {
        let status = power()?;
        if !has_battery(&status) {
            return None;
        }
        Some(Battery {
            charge: (status.BatteryLifePercent <= 100)
                .then(|| f64::from(status.BatteryLifePercent) / 100.),
            plugged_in: status.ACLineStatus == 1,
            charging: status.BatteryFlag & CHARGING != 0,
            // All ones while unknown, and on mains power.
            seconds_left: (status.BatteryLifeTime != u32::MAX)
                .then(|| u64::from(status.BatteryLifeTime)),
        })
    }

    fn cpu(&mut self) -> Option<CpuTimes> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut idle, mut kernel, mut user) = (zero, zero, zero);
        // SAFETY: the three are writable for the call.
        let read = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        (read != 0).then(|| CpuTimes {
            idle: ticks(idle),
            kernel: ticks(kernel),
            user: ticks(user),
        })
    }

    fn memory(&mut self) -> Option<Memory> {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is writable and states its own size.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return None;
        }
        if self.low.is_none() {
            // SAFETY: takes no pointers.
            let handle = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) };
            self.low = (!handle.is_null()).then_some(LowMemory(handle));
        }
        let low = self.low.as_ref().and_then(|notification| {
            let mut state = 0;
            // SAFETY: the handle is open and `state` is writable.
            let asked = unsafe { QueryMemoryResourceNotification(notification.0, &mut state) };
            (asked != 0).then_some(state != 0)
        });
        Some(Memory {
            total: status.ullTotalPhys,
            available: status.ullAvailPhys,
            low,
        })
    }

    fn gpu(&mut self) -> Option<Gpu> {
        match &mut self.gpu {
            // Opening makes the first collection, and a share of time needs
            // the second to come a while after it.
            None => {
                self.gpu = Some(Counters::open());
                None
            }
            Some(counters) => counters.as_mut()?.read(),
        }
    }

    fn network(&mut self) -> Option<Vec<Adapter>> {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        // SAFETY: `table` receives a table that is freed below.
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
            return None;
        }
        // SAFETY: the call succeeded, so the table holds `NumEntries` rows that
        // lie one after another from `Table`.
        let rows = unsafe {
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
        };
        let adapters = rows
            .iter()
            .filter(|row| {
                let flags = row.InterfaceAndOperStatusFlags._bitfield;
                flags & HARDWARE != 0 && flags & FILTER == 0 && CARRIERS.contains(&row.Type)
            })
            .map(|row| Adapter {
                // SAFETY: every bit pattern of the union is its `Value`.
                id: unsafe { row.InterfaceLuid.Value },
                down: row.InOctets,
                up: row.OutOctets,
            })
            .collect();
        // SAFETY: the table came from GetIfTable2 and `rows` is not used again.
        unsafe { FreeMibTable(table.cast()) };
        Some(adapters)
    }

    fn processes(&mut self) -> Vec<Process> {
        self.apps.read()
    }

    fn bluetooth(&mut self) -> Vec<BluetoothNode> {
        win_bluetooth::nodes()
    }
}
