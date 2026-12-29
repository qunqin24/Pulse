//! The GPU counters Task Manager is drawn from, through PDH. They are there
//! from Windows 10 1709 with a WDDM 2 driver. Their English names are used:
//! the others are translated with Windows.
#![allow(unsafe_code)]

use crate::machine::Gpu;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};

pub(crate) struct Counters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: the query was opened by us and is closed once, which also
        // releases its counters.
        unsafe { PdhCloseQuery(self.query) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Counters {
    pub(crate) fn open() -> Option<Self> {
        let mut query: PDH_HQUERY = null_mut();
        // SAFETY: a null source means the live counters; `query` is writable.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Self {
            query,
            engines: null_mut(),
            dedicated: null_mut(),
            shared: null_mut(),
        };
        let add = |path: &str| {
            let path = wide(path);
            let mut counter: PDH_HCOUNTER = null_mut();
            // SAFETY: the query is open, the path ends in a zero and outlives
            // the call, and `counter` is writable.
            let added = unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) };
            (added == 0).then_some(counter)
        };
        // A wildcard counter takes up new processes at each collection.
        counters.engines = add(r"\GPU Engine(*)\Utilization Percentage")?;
        counters.dedicated = add(r"\GPU Adapter Memory(*)\Dedicated Usage")?;
        counters.shared = add(r"\GPU Adapter Memory(*)\Shared Usage")?;
        // The first of the two collections a share of time needs.
        counters.collect();
        Some(counters)
    }

    fn collect(&mut self) -> bool {
        // SAFETY: the query is open.
        unsafe { PdhCollectQueryData(self.query) == 0 }
    }

    /// An adapter has memory counters from the first collection on.
    pub(crate) fn has_adapter(&mut self) -> bool {
        !values(self.dedicated, PDH_FMT_LARGE, large).is_empty()
    }

    pub(crate) fn read(&mut self) -> Option<Gpu> {
        if !self.collect() {
            return None;
        }
        let mut memory = values(self.dedicated, PDH_FMT_LARGE, large);
        for (name, bytes) in values(self.shared, PDH_FMT_LARGE, large) {
            match memory.iter_mut().find(|(known, _)| *known == name) {
                Some((_, sum)) => *sum += bytes,
                None => memory.push((name, bytes)),
            }
        }
        Some(Gpu {
            engines: values(self.engines, PDH_FMT_DOUBLE, double),
            memory: memory
                .into_iter()
                .map(|(name, bytes)| (name, bytes.max(0) as u64))
                .collect(),
        })
    }
}

fn double(item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> f64 {
    // SAFETY: the array was formatted with PDH_FMT_DOUBLE.
    unsafe { item.FmtValue.Anonymous.doubleValue }
}

fn large(item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> i64 {
    // SAFETY: the array was formatted with PDH_FMT_LARGE.
    unsafe { item.FmtValue.Anonymous.largeValue }
}

/// Every instance of a counter that has a valid value, by its name.
fn values<T>(
    counter: PDH_HCOUNTER,
    format: PDH_FMT,
    value: fn(&PDH_FMT_COUNTERVALUE_ITEM_W) -> T,
) -> Vec<(String, T)> {
    // Instances may be added between asking for the size and reading.
    for _ in 0..3 {
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: with a size of zero only the size and count are written.
        let asked = unsafe {
            PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, null_mut())
        };
        if asked != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // Of u64 for the items' alignment; the names follow them in it.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the buffer is at least `size` bytes and aligned for the items.
        let read =
            unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, items) };
        if read == PDH_MORE_DATA {
            continue;
        }
        if read != 0 {
            return Vec::new();
        }
        // SAFETY: the call wrote `count` items at the start of the buffer.
        let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
        return items
            .iter()
            .filter(|item| {
                matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                )
            })
            .map(|item| (text(item.szName), value(item)))
            .collect();
    }
    Vec::new()
}

fn text(name: *const u16) -> String {
    if name.is_null() {
        return String::new();
    }
    let mut length = 0;
    // SAFETY: PDH's names end in a zero, inside the buffer that is still held.
    while unsafe { *name.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` units before the zero were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, length) })
}
