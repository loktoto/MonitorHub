//! Native Windows PDH samplers (`pdh.dll`) requiring zero administrator rights:
//!
//! 1. **Per-core CPU boost clocks (`CpuClockReader`)**: reads
//!    `\Processor Information(*)\% Processor Performance` + `Processor Frequency`.
//! 2. **Live GPU Engine utilization & Dedicated/Shared VRAM (`GpuPerfReader`)**:
//!    reads `\GPU Engine(*)\Utilization Percentage`,
//!    `\GPU Adapter Memory(*)\Dedicated Usage`, and `\GPU Adapter Memory(*)\Shared Usage`,
//!    keyed by exact DXGI `AdapterLuid` so AMD, Intel, and NVIDIA GPUs all report
//!    real-time utilization and VRAM usage without vendor SDKs.
//! 3. **ACPI Thermal Zones (`AcpiThermalReader`)**: reads
//!    `\Thermal Zone Information(*)\High Precision Temperature` and `Temperature`.

use std::collections::HashMap;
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

fn add_counter(query: PdhHquery, path: &str) -> Option<PdhHcounter> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut counter = std::ptr::null_mut();
    let rc = unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) };
    (rc == 0 && !counter.is_null()).then_some(counter)
}

// ============================================================================
// 1. Live per-core CPU boost clocks
// ============================================================================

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
        let Some(perf_counter) =
            add_counter(query, r"\Processor Information(*)\% Processor Performance")
        else {
            unsafe { PdhCloseQuery(query) };
            return None;
        };
        let Some(freq_counter) =
            add_counter(query, r"\Processor Information(*)\Processor Frequency")
        else {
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

// ============================================================================
// 2. Live GPU Engine utilization & Dedicated/Shared VRAM keyed by DXGI LUID
// ============================================================================

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuPerfSample {
    pub util_gpu_pct: Option<u32>,
    pub util_encoder_pct: Option<u32>,
    pub util_decoder_pct: Option<u32>,
    pub vram_used_bytes: Option<u64>,
    pub shared_used_bytes: Option<u64>,
}

pub struct GpuPerfReader {
    query: PdhHquery,
    engine_counter: Option<PdhHcounter>,
    dedicated_counter: Option<PdhHcounter>,
    shared_counter: Option<PdhHcounter>,
    has_baseline: bool,
}

unsafe impl Send for GpuPerfReader {}

impl GpuPerfReader {
    pub fn open() -> Option<Self> {
        let mut query = std::ptr::null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 || query.is_null() {
            return None;
        }
        let engine_counter = add_counter(query, r"\GPU Engine(*)\Utilization Percentage");
        let dedicated_counter = add_counter(query, r"\GPU Adapter Memory(*)\Dedicated Usage");
        let shared_counter = add_counter(query, r"\GPU Adapter Memory(*)\Shared Usage");
        if engine_counter.is_none() && dedicated_counter.is_none() && shared_counter.is_none() {
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        let _ = unsafe { PdhCollectQueryData(query) };
        Some(Self {
            query,
            engine_counter,
            dedicated_counter,
            shared_counter,
            has_baseline: false,
        })
    }

    /// Samples live GPU engine load and adapter memory usage keyed by packed DXGI LUID.
    pub fn sample(&mut self) -> HashMap<u64, GpuPerfSample> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return HashMap::new();
        }
        let rate_ready = self.has_baseline;
        self.has_baseline = true;
        let mut out: HashMap<u64, GpuPerfSample> = HashMap::new();

        if let Some(counter) = self.dedicated_counter {
            for (name, val) in read_counter_array(counter) {
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                if let Some(luid) = parse_luid_from_instance(&name) {
                    let bytes = val.round() as u64;
                    let entry = out.entry(luid).or_default();
                    entry.vram_used_bytes = Some(entry.vram_used_bytes.unwrap_or(0).max(bytes));
                }
            }
        }
        if let Some(counter) = self.shared_counter {
            for (name, val) in read_counter_array(counter) {
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                if let Some(luid) = parse_luid_from_instance(&name) {
                    let bytes = val.round() as u64;
                    let entry = out.entry(luid).or_default();
                    entry.shared_used_bytes = Some(entry.shared_used_bytes.unwrap_or(0).max(bytes));
                }
            }
        }
        if rate_ready {
            if let Some(counter) = self.engine_counter {
                // Aggregate per (luid, engine_type) across all processes, matching Task Manager.
                let mut by_engine: HashMap<(u64, String), f64> = HashMap::new();
                for (name, val) in read_counter_array(counter) {
                    if !val.is_finite() || val < 0.0 {
                        continue;
                    }
                    let Some(luid) = parse_luid_from_instance(&name) else {
                        continue;
                    };
                    let eng = parse_engine_type(&name)
                        .unwrap_or("3d")
                        .to_ascii_lowercase();
                    *by_engine.entry((luid, eng)).or_insert(0.0) += val;
                }
                for ((luid, eng), sum) in by_engine {
                    let pct = sum.clamp(0.0, 100.0).round() as u32;
                    let entry = out.entry(luid).or_default();
                    entry.util_gpu_pct = Some(entry.util_gpu_pct.unwrap_or(0).max(pct));
                    if eng.contains("videoencode") {
                        entry.util_encoder_pct = Some(entry.util_encoder_pct.unwrap_or(0).max(pct));
                    } else if eng.contains("videodecode") {
                        entry.util_decoder_pct = Some(entry.util_decoder_pct.unwrap_or(0).max(pct));
                    }
                }
            }
        }
        out
    }
}

impl Drop for GpuPerfReader {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

// ============================================================================
// 3. Live ACPI Thermal Zone reader via PDH (standard-user, zero WMI overhead)
// ============================================================================

pub struct AcpiThermalReader {
    query: PdhHquery,
    hi_prec: Option<PdhHcounter>,
    kelvin: Option<PdhHcounter>,
}

unsafe impl Send for AcpiThermalReader {}

impl AcpiThermalReader {
    pub fn open() -> Option<Self> {
        let mut query = std::ptr::null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 || query.is_null() {
            return None;
        }
        let hi_prec = add_counter(
            query,
            r"\Thermal Zone Information(*)\High Precision Temperature",
        );
        let kelvin = add_counter(query, r"\Thermal Zone Information(*)\Temperature");
        if hi_prec.is_none() && kelvin.is_none() {
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        let _ = unsafe { PdhCollectQueryData(query) };
        Some(Self {
            query,
            hi_prec,
            kelvin,
        })
    }

    /// Returns `(instance_name, celsius)` pairs for valid ACPI thermal zones.
    pub fn sample(&mut self) -> Vec<(String, f32)> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return Vec::new();
        }
        let mut by_name: HashMap<String, f32> = HashMap::new();
        if let Some(counter) = self.hi_prec {
            for (name, val) in read_counter_array(counter) {
                if val.is_finite() && val > 1000.0 {
                    let c = (val as f32) / 10.0 - 273.15;
                    if (-20.0..=150.0).contains(&c) {
                        by_name.insert(name, c);
                    }
                }
            }
        }
        if let Some(counter) = self.kelvin {
            for (name, val) in read_counter_array(counter) {
                if by_name.contains_key(&name) {
                    continue;
                }
                if val.is_finite() && val > 100.0 {
                    let c = (val as f32) - 273.15;
                    if (-20.0..=150.0).contains(&c) {
                        by_name.insert(name, c);
                    }
                }
            }
        }
        let mut out: Vec<(String, f32)> = by_name.into_iter().collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

impl Drop for AcpiThermalReader {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

// ============================================================================
// Shared parsing & PDH buffer helpers
// ============================================================================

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

pub(crate) fn parse_luid_from_instance(name: &str) -> Option<u64> {
    let lower = name.to_ascii_lowercase();
    let idx = lower.find("luid_0x")?;
    let rest = &lower[idx + 7..];
    let (hi_s, tail) = rest.split_once("_0x")?;
    let lo_s = tail.split('_').next()?;
    let hi = u32::from_str_radix(hi_s, 16).ok()?;
    let lo = u32::from_str_radix(lo_s, 16).ok()?;
    Some((u64::from(hi) << 32) | u64::from(lo))
}

pub(crate) fn parse_engine_type(name: &str) -> Option<&str> {
    let lower = name.to_ascii_lowercase();
    let idx = lower.find("engtype_")?;
    let start = idx + 8;
    let rest = &name[start..];
    (!rest.is_empty()).then_some(rest)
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
    if rc != PDH_MORE_DATA || buf_size == 0 || buf_size > 4 * 1024 * 1024 {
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
            while len < 256 && *item.name.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(item.name, len);
            let name = String::from_utf16_lossy(slice);
            out.push((name, item.fmt_value.double_value));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dxgi_luid_and_engine_type_from_pdh_names() {
        assert_eq!(
            parse_luid_from_instance("luid_0x00000000_0x00011555_phys_0"),
            Some(0x0001_1555)
        );
        assert_eq!(
            parse_luid_from_instance("pid_1132_luid_0x00000001_0x00011555_phys_0_eng_0_engtype_3D"),
            Some((1u64 << 32) | 0x0001_1555)
        );
        assert_eq!(
            parse_engine_type(
                "pid_1132_luid_0x00000000_0x00011555_phys_0_eng_2_engtype_VideoDecode"
            ),
            Some("VideoDecode")
        );
    }
}
