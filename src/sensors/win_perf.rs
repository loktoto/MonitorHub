//! Native Windows PDH sampler for real live per-core CPU boost clocks (MHz).
//!
//! Standard `sysinfo` only reports the static nominal base frequency on Windows.
//! Reading `\Processor Information(*)\% Processor Performance` through `pdh.dll`
//! returns the actual live boost/throttle frequency for every logical core with
//! zero administrator privileges and near-zero CPU overhead.

use std::ffi::c_void;

type PdhHquery = *mut c_void;
type PdhHcounter = *mut c_void;

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCountervalue {
    cstatus: u32,
    double_value: f64,
}

#[repr(C)]
struct PdhFmtCountervalueItemW {
    name: *mut u16,
    fmt_value: PdhFmtCountervalue,
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut PdhHquery) -> u32;
    fn PdhAddEnglishCounterW(
        query: PdhHquery,
        path: *const u16,
        user_data: usize,
        counter: *mut PdhHcounter,
    ) -> u32;
    fn PdhCollectQueryData(query: PdhHquery) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: PdhHcounter,
        format: u32,
        buffer_size: *mut u32,
        item_count: *mut u32,
        item_buffer: *mut PdhFmtCountervalueItemW,
    ) -> u32;
    fn PdhCloseQuery(query: PdhHquery) -> u32;
}

pub struct CpuClockReader {
    query: PdhHquery,
    perf_counter: PdhHcounter,
    freq_counter: PdhHcounter,
    primed: bool,
}

unsafe impl Send for CpuClockReader {}

impl CpuClockReader {
    pub fn open() -> Option<Self> {
        let mut query = std::ptr::null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 || query.is_null() {
            return None;
        }
        let add = |path: &str| -> Option<PdhHcounter> {
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let mut counter = std::ptr::null_mut();
            let rc = unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) };
            (rc == 0 && !counter.is_null()).then_some(counter)
        };
        let Some(perf_counter) = add(r"\Processor Information(*)\% Processor Performance") else {
            unsafe { PdhCloseQuery(query) };
            return None;
        };
        let Some(freq_counter) = add(r"\Processor Information(*)\Processor Frequency") else {
            unsafe { PdhCloseQuery(query) };
            return None;
        };
        // First collect establishes the counter baseline.
        let _ = unsafe { PdhCollectQueryData(query) };
        Some(Self {
            query,
            perf_counter,
            freq_counter,
            primed: true,
        })
    }

    /// Returns live per-logical-core boost frequency in MHz (indexed 0..logical_count).
    /// Falls back to empty if the performance counter has no valid reading yet.
    pub fn sample(&mut self, logical_count: usize) -> Vec<u64> {
        if logical_count == 0 || !self.primed {
            return Vec::new();
        }
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return Vec::new();
        }
        let perf_items = read_counter_array(self.perf_counter);
        let freq_items = read_counter_array(self.freq_counter);
        if perf_items.is_empty() || freq_items.is_empty() {
            return Vec::new();
        }

        // Parse instance names like "0,0", "0,1", ..., "0,15" (group,cpu_index).
        let mut base_by_core: Vec<f64> = vec![0.0; logical_count];
        let mut fallback_base: f64 = 0.0;
        for (name, val) in &freq_items {
            if !val.is_finite() || *val <= 0.0 {
                continue;
            }
            if name == "_Total" {
                fallback_base = *val;
                continue;
            }
            if let Some(idx) = parse_cpu_instance(name, logical_count) {
                base_by_core[idx] = *val;
            }
        }
        let mut out = vec![0u64; logical_count];
        let mut any = false;
        for (name, pct) in &perf_items {
            if !pct.is_finite() || *pct <= 0.0 || *pct > 400.0 {
                continue;
            }
            if let Some(idx) = parse_cpu_instance(name, logical_count) {
                let base = if base_by_core[idx] > 0.0 {
                    base_by_core[idx]
                } else {
                    fallback_base
                };
                if base > 0.0 {
                    let mhz = (base * (*pct / 100.0)).round() as u64;
                    if (200..=10_000).contains(&mhz) {
                        out[idx] = mhz;
                        any = true;
                    }
                }
            }
        }
        if any {
            out
        } else {
            Vec::new()
        }
    }
}

impl Drop for CpuClockReader {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

fn parse_cpu_instance(name: &str, logical_count: usize) -> Option<usize> {
    if name.contains("_Total") {
        return None;
    }
    let (group_s, core_s) = name.split_once(',')?;
    let group: usize = group_s.parse().ok()?;
    let core: usize = core_s.parse().ok()?;
    let idx = group.saturating_mul(64).saturating_add(core);
    (idx < logical_count).then_some(idx)
}

fn read_counter_array(counter: PdhHcounter) -> Vec<(String, f64)> {
    let mut buf_size = 0u32;
    let mut count = 0u32;
    let rc = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    if rc != PDH_MORE_DATA || buf_size == 0 || buf_size > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let mut buffer = vec![0u8; buf_size as usize];
    let items_ptr = buffer.as_mut_ptr() as *mut PdhFmtCountervalueItemW;
    let rc = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut count,
            items_ptr,
        )
    };
    if rc != 0 || count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count as usize);
    let items = unsafe { std::slice::from_raw_parts(items_ptr, count as usize) };
    for item in items {
        if item.name.is_null() || item.fmt_value.cstatus != 0 {
            continue;
        }
        let mut len = 0usize;
        unsafe {
            while len < 128 && *item.name.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(item.name, len);
            let name = String::from_utf16_lossy(slice);
            out.push((name, item.fmt_value.double_value));
        }
    }
    out
}
