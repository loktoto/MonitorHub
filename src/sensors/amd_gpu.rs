//! Native zero-admin AMD Radeon GPU telemetry via dynamic `atiadlxx.dll` (ADL2) loading.
//!
//! Dynamically resolves `ADL2_Main_Control_Create`, `ADL2_Adapter_NumberOfAdapters_Get`,
//! `ADL2_Adapter_AdapterInfo_Get`, `ADL2_New_QueryPMLogData_Get`, and legacy OverdriveN
//! fallbacks from the official signed AMD graphics driver. Gracefully returns `None` on
//! systems without an AMD Radeon driver installed.

#[derive(Clone, Debug, Default)]
pub struct AmdGpuReading {
    pub name: String,
    pub pci_bus: i32,
    pub pci_device: i32,
    pub temp_edge_c: Option<f32>,
    pub temp_hotspot_c: Option<f32>,
    pub temp_memory_c: Option<f32>,
    pub fan_rpm: Option<u32>,
    pub fan_duty_pct: Option<u32>,
    pub clock_gfx_mhz: Option<u32>,
    pub clock_mem_mhz: Option<u32>,
    pub clock_video_mhz: Option<u32>,
    pub power_w: Option<f32>,
    pub voltage_mv: Option<f32>,
    pub util_gpu_pct: Option<u32>,
    pub util_mem_pct: Option<u32>,
}

// Official ADL_PMLOG_SENSORS indices from AMD Display Library SDK (adl_defines.h)
const PMLOG_CLK_GFXCLK: usize = 1;
const PMLOG_CLK_MEMCLK: usize = 2;
const PMLOG_CLK_VCNCLK: usize = 7;
const PMLOG_TEMPERATURE_EDGE: usize = 8;
const PMLOG_TEMPERATURE_MEM: usize = 9;
const PMLOG_FAN_RPM: usize = 14;
const PMLOG_FAN_PERCENTAGE: usize = 15;
const PMLOG_INFO_ACTIVITY_GFX: usize = 19;
const PMLOG_INFO_ACTIVITY_MEM: usize = 20;
const PMLOG_GFX_VOLTAGE: usize = 21;
const PMLOG_ASIC_POWER: usize = 23;
const PMLOG_TEMPERATURE_HOTSPOT: usize = 27;
const PMLOG_BOARD_POWER: usize = 73;
const ADL_PMLOG_MAX_SENSORS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct AdlSingleSensor {
    pub supported: i32,
    pub value: i32,
}

/// Pure decoder for `ADLPMLogDataOutput.sensors` values into an [`AmdGpuReading`].
pub(crate) fn decode_pmlog(
    name: String,
    pci_bus: i32,
    pci_device: i32,
    sensors: &[AdlSingleSensor],
) -> AmdGpuReading {
    let get = |idx: usize| -> Option<i32> {
        let s = sensors.get(idx)?;
        (s.supported != 0).then_some(s.value)
    };
    let temp = |idx: usize| -> Option<f32> {
        let v = get(idx)? as f32;
        (-20.0..=150.0).contains(&v).then_some(v)
    };
    let clock = |idx: usize| -> Option<u32> {
        let v = get(idx)?;
        (1..=12_000).contains(&v).then_some(v as u32)
    };
    let pct = |idx: usize| -> Option<u32> {
        let v = get(idx)?;
        (0..=100).contains(&v).then_some(v as u32)
    };
    let power_w = get(PMLOG_BOARD_POWER)
        .or_else(|| get(PMLOG_ASIC_POWER))
        .map(|w| w as f32)
        .filter(|w| (0.0..=2_000.0).contains(w));
    let voltage_mv = get(PMLOG_GFX_VOLTAGE)
        .map(|mv| mv as f32)
        .filter(|mv| (100.0..=3_000.0).contains(mv));
    let fan_rpm = get(PMLOG_FAN_RPM)
        .filter(|&r| (0..=20_000).contains(&r))
        .map(|r| r as u32);

    AmdGpuReading {
        name,
        pci_bus,
        pci_device,
        temp_edge_c: temp(PMLOG_TEMPERATURE_EDGE),
        temp_hotspot_c: temp(PMLOG_TEMPERATURE_HOTSPOT),
        temp_memory_c: temp(PMLOG_TEMPERATURE_MEM),
        fan_rpm,
        fan_duty_pct: pct(PMLOG_FAN_PERCENTAGE),
        clock_gfx_mhz: clock(PMLOG_CLK_GFXCLK),
        clock_mem_mhz: clock(PMLOG_CLK_MEMCLK),
        clock_video_mhz: clock(PMLOG_CLK_VCNCLK),
        power_w,
        voltage_mv,
        util_gpu_pct: pct(PMLOG_INFO_ACTIVITY_GFX),
        util_mem_pct: pct(PMLOG_INFO_ACTIVITY_MEM),
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;

    const ADL_MAX_PATH: usize = 256;
    const ADL_OK: i32 = 0;

    #[repr(C)]
    struct AdlAdapterInfo {
        size: i32,
        adapter_index: i32,
        udid: [u8; ADL_MAX_PATH],
        bus_number: i32,
        device_number: i32,
        function_number: i32,
        vendor_id: i32,
        adapter_name: [u8; ADL_MAX_PATH],
        display_name: [u8; ADL_MAX_PATH],
        present: i32,
        exist: i32,
        driver_path: [u8; ADL_MAX_PATH],
        driver_path_ext: [u8; ADL_MAX_PATH],
        pnp_string: [u8; ADL_MAX_PATH],
        os_display_index: i32,
    }

    #[repr(C)]
    struct AdlPmLogDataOutput {
        size: i32,
        sensors: [AdlSingleSensor; ADL_PMLOG_MAX_SENSORS],
    }

    type AdlAlloc = unsafe extern "C" fn(i32) -> *mut c_void;
    type FnMainControlCreate = unsafe extern "C" fn(AdlAlloc, i32, *mut *mut c_void) -> i32;
    type FnMainControlDestroy = unsafe extern "C" fn(*mut c_void) -> i32;
    type FnNumAdapters = unsafe extern "C" fn(*mut c_void, *mut i32) -> i32;
    type FnAdapterInfo = unsafe extern "C" fn(*mut c_void, *mut AdlAdapterInfo, i32) -> i32;
    type FnQueryPmLog = unsafe extern "C" fn(*mut c_void, i32, *mut AdlPmLogDataOutput) -> i32;
    type FnOdnTemp = unsafe extern "C" fn(*mut c_void, i32, i32, *mut i32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(
            module: *mut c_void,
            proc_name: *const std::os::raw::c_char,
        ) -> *const c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn LocalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    }

    unsafe extern "C" fn adl_malloc(size: i32) -> *mut c_void {
        if size <= 0 {
            return std::ptr::null_mut();
        }
        // LMEM_FIXED | LMEM_ZEROINIT = 0x0040
        LocalAlloc(0x0040, size as usize)
    }

    struct AdapterEntry {
        index: i32,
        name: String,
        bus: i32,
        device: i32,
    }

    pub struct Client {
        module: *mut c_void,
        context: *mut c_void,
        destroy: FnMainControlDestroy,
        query_pmlog: Option<FnQueryPmLog>,
        odn_temp: Option<FnOdnTemp>,
        adapters: Vec<AdapterEntry>,
    }

    unsafe impl Send for Client {}

    impl Client {
        pub fn open() -> Option<Self> {
            let wide: Vec<u16> = "atiadlxx.dll\0".encode_utf16().collect();
            let module = unsafe { LoadLibraryW(wide.as_ptr()) };
            if module.is_null() {
                return None;
            }
            let sym = |name: &[u8]| -> *const c_void {
                unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            };
            let p_create = sym(b"ADL2_Main_Control_Create\0");
            let p_destroy = sym(b"ADL2_Main_Control_Destroy\0");
            let p_num = sym(b"ADL2_Adapter_NumberOfAdapters_Get\0");
            let p_info = sym(b"ADL2_Adapter_AdapterInfo_Get\0");
            if p_create.is_null() || p_destroy.is_null() || p_num.is_null() || p_info.is_null() {
                unsafe { FreeLibrary(module) };
                return None;
            }

            let create =
                unsafe { std::mem::transmute::<*const c_void, FnMainControlCreate>(p_create) };
            let destroy =
                unsafe { std::mem::transmute::<*const c_void, FnMainControlDestroy>(p_destroy) };
            let num_fn = unsafe { std::mem::transmute::<*const c_void, FnNumAdapters>(p_num) };
            let info_fn = unsafe { std::mem::transmute::<*const c_void, FnAdapterInfo>(p_info) };

            let p_pmlog = sym(b"ADL2_New_QueryPMLogData_Get\0");
            let query_pmlog = (!p_pmlog.is_null())
                .then(|| unsafe { std::mem::transmute::<*const c_void, FnQueryPmLog>(p_pmlog) });
            let p_odn = sym(b"ADL2_OverdriveN_Temperature_Get\0");
            let odn_temp = (!p_odn.is_null())
                .then(|| unsafe { std::mem::transmute::<*const c_void, FnOdnTemp>(p_odn) });

            let mut context: *mut c_void = std::ptr::null_mut();
            if unsafe { create(adl_malloc, 1, &mut context) } != ADL_OK || context.is_null() {
                unsafe { FreeLibrary(module) };
                return None;
            }

            let mut count = 0i32;
            if unsafe { num_fn(context, &mut count) } != ADL_OK || count <= 0 || count > 64 {
                unsafe {
                    destroy(context);
                    FreeLibrary(module);
                }
                return None;
            }

            let mut raw: Vec<AdlAdapterInfo> = (0..count as usize)
                .map(|_| unsafe { std::mem::zeroed() })
                .collect();
            let buf_bytes = (raw.len() * std::mem::size_of::<AdlAdapterInfo>()) as i32;
            if unsafe { info_fn(context, raw.as_mut_ptr(), buf_bytes) } != ADL_OK {
                unsafe {
                    destroy(context);
                    FreeLibrary(module);
                }
                return None;
            }

            // Deduplicate by (bus, device) since ADL reports one adapter per display output.
            let mut seen_pci = Vec::new();
            let mut adapters = Vec::new();
            for item in &raw {
                let udid = cstr(&item.udid);
                let is_amd =
                    item.vendor_id == 0x1002 || udid.to_ascii_uppercase().contains("VEN_1002");
                if !is_amd || item.exist == 0 {
                    continue;
                }
                let slot = (item.bus_number, item.device_number);
                if seen_pci.contains(&slot) {
                    continue;
                }
                seen_pci.push(slot);
                let name = cstr(&item.adapter_name);
                adapters.push(AdapterEntry {
                    index: item.adapter_index,
                    name: if name.is_empty() {
                        format!("AMD Radeon GPU {}", adapters.len())
                    } else {
                        name
                    },
                    bus: item.bus_number,
                    device: item.device_number,
                });
            }

            if adapters.is_empty() {
                unsafe {
                    destroy(context);
                    FreeLibrary(module);
                }
                return None;
            }

            Some(Self {
                module,
                context,
                destroy,
                query_pmlog,
                odn_temp,
                adapters,
            })
        }

        pub fn sample(&self) -> Vec<AmdGpuReading> {
            let mut out = Vec::with_capacity(self.adapters.len());
            for a in &self.adapters {
                let mut reading = AmdGpuReading {
                    name: a.name.clone(),
                    pci_bus: a.bus,
                    pci_device: a.device,
                    ..Default::default()
                };
                if let Some(pmlog_fn) = self.query_pmlog {
                    let mut data = AdlPmLogDataOutput {
                        size: std::mem::size_of::<AdlPmLogDataOutput>() as i32,
                        sensors: [AdlSingleSensor::default(); ADL_PMLOG_MAX_SENSORS],
                    };
                    if unsafe { pmlog_fn(self.context, a.index, &mut data) } == ADL_OK {
                        reading = decode_pmlog(a.name.clone(), a.bus, a.device, &data.sensors);
                    }
                }
                // Fallback to OverdriveN thermal sensors if PMLog did not populate edge/hotspot
                if let Some(odn_fn) = self.odn_temp {
                    if reading.temp_edge_c.is_none() {
                        let mut milli = 0i32;
                        if unsafe { odn_fn(self.context, a.index, 1, &mut milli) } == ADL_OK {
                            let c = milli as f32 / 1000.0;
                            if (-20.0..=150.0).contains(&c) {
                                reading.temp_edge_c = Some(c);
                            }
                        }
                    }
                    if reading.temp_hotspot_c.is_none() {
                        let mut milli = 0i32;
                        if unsafe { odn_fn(self.context, a.index, 7, &mut milli) } == ADL_OK {
                            let c = milli as f32 / 1000.0;
                            if (-20.0..=150.0).contains(&c) {
                                reading.temp_hotspot_c = Some(c);
                            }
                        }
                    }
                }
                out.push(reading);
            }
            out
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            unsafe {
                (self.destroy)(self.context);
                FreeLibrary(self.module);
            }
        }
    }

    fn cstr(buf: &[u8]) -> String {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).trim().to_owned()
    }
}

#[cfg(target_os = "windows")]
pub use imp::Client;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_amd_pmlog_edge_hotspot_power_clocks_and_fan() {
        let mut sensors = [AdlSingleSensor::default(); ADL_PMLOG_MAX_SENSORS];
        sensors[PMLOG_CLK_GFXCLK] = AdlSingleSensor {
            supported: 1,
            value: 2450,
        };
        sensors[PMLOG_CLK_MEMCLK] = AdlSingleSensor {
            supported: 1,
            value: 2500,
        };
        sensors[PMLOG_TEMPERATURE_EDGE] = AdlSingleSensor {
            supported: 1,
            value: 58,
        };
        sensors[PMLOG_TEMPERATURE_HOTSPOT] = AdlSingleSensor {
            supported: 1,
            value: 74,
        };
        sensors[PMLOG_TEMPERATURE_MEM] = AdlSingleSensor {
            supported: 1,
            value: 66,
        };
        sensors[PMLOG_FAN_RPM] = AdlSingleSensor {
            supported: 1,
            value: 1620,
        };
        sensors[PMLOG_FAN_PERCENTAGE] = AdlSingleSensor {
            supported: 1,
            value: 44,
        };
        sensors[PMLOG_GFX_VOLTAGE] = AdlSingleSensor {
            supported: 1,
            value: 1125,
        };
        sensors[PMLOG_BOARD_POWER] = AdlSingleSensor {
            supported: 1,
            value: 235,
        };
        sensors[PMLOG_INFO_ACTIVITY_GFX] = AdlSingleSensor {
            supported: 1,
            value: 92,
        };
        let r = decode_pmlog("AMD Radeon RX 7900 XTX".into(), 3, 0, &sensors);
        assert_eq!(r.temp_edge_c, Some(58.0));
        assert_eq!(r.temp_hotspot_c, Some(74.0));
        assert_eq!(r.temp_memory_c, Some(66.0));
        assert_eq!(r.fan_rpm, Some(1620));
        assert_eq!(r.fan_duty_pct, Some(44));
        assert_eq!(r.clock_gfx_mhz, Some(2450));
        assert_eq!(r.clock_mem_mhz, Some(2500));
        assert_eq!(r.power_w, Some(235.0));
        assert_eq!(r.voltage_mv, Some(1125.0));
        assert_eq!(r.util_gpu_pct, Some(92));
    }
}
