//! Direct runtime NVAPI (`nvapi64.dll`) bridge for NVIDIA GPUs on Windows.
//!
//! Dynamically loaded via `LoadLibraryW` so non-NVIDIA machines pay zero cost
//! and never fail to start. Works without administrator privileges and supplies:
//! - Sub-degree GPU Core temperature & **GPU Hot Spot** temperature
//! - Per-fan tachometer RPM, current duty %, and min/max %
//! - Live GPU Core voltage (mV)
//! - VRAM memory type (`GDDR6`, `GDDR6X`, `GDDR7`, `HBM2`, …), bus width (bits),
//!   VRAM chip manufacturer (`Samsung`, `Micron`, `SK Hynix`, …), and CUDA core count.

#[derive(Clone, Debug, Default)]
pub struct NvApiFan {
    pub id: u32,
    pub rpm: Option<u32>,
    pub duty_pct: Option<u32>,
    pub min_pct: Option<u32>,
    pub max_pct: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct NvApiGpuInfo {
    pub index: usize,
    pub pci_bus: Option<u32>,
    pub pci_slot: Option<u32>,
    pub temp_core_c: Option<f32>,
    pub temp_hotspot_c: Option<f32>,
    pub voltage_mv: Option<f32>,
    pub vram_type: &'static str,
    pub vram_bus_width: Option<u32>,
    pub vram_vendor: &'static str,
    pub cuda_cores: Option<u32>,
    pub fans: Vec<NvApiFan>,
}

pub fn decode_ram_type(code: u32) -> &'static str {
    match code {
        1 => "SDRAM",
        2 => "DDR1",
        3 => "DDR2",
        4 => "GDDR2",
        5 => "GDDR3",
        6 => "GDDR4",
        7 => "DDR3",
        8 => "GDDR5",
        9 => "LPDDR2",
        10 => "GDDR5X",
        11 => "LPDDR3",
        12 => "LPDDR4",
        13 => "LPDDR5",
        14 => "GDDR6",
        15 => "GDDR6X",
        16 => "GDDR7",
        17 => "HBM1",
        18 => "HBM2",
        19 => "HBM2E",
        20 => "HBM3",
        _ => "",
    }
}

pub fn decode_ram_vendor(code: u32) -> &'static str {
    match code {
        1 => "Samsung",
        2 => "Qimonda",
        3 => "Elpida",
        4 => "Etron",
        5 => "Nanya",
        6 => "SK Hynix",
        7 => "Mosel",
        8 => "Winbond",
        9 => "Elite",
        10 => "Micron",
        _ => "",
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{decode_ram_type, decode_ram_vendor, NvApiFan, NvApiGpuInfo};
    use std::ffi::c_void;

    type QueryInterfaceFn = unsafe extern "C" fn(u32) -> *const c_void;
    type InitFn = unsafe extern "C" fn() -> i32;
    type EnumGpusFn = unsafe extern "C" fn(*mut *mut c_void, *mut u32) -> i32;
    type BufFn = unsafe extern "C" fn(*mut c_void, *mut u8) -> i32;
    type U32Fn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const i8) -> *const c_void;
    }

    pub struct Client {
        handles: Vec<*mut c_void>,
        valid_therm_masks: Vec<u32>,
        static_specs: Vec<StaticGpuSpec>,
        fn_therm_sensors: Option<BufFn>,
        fn_fan_status: Option<BufFn>,
        fn_voltage: Option<BufFn>,
    }

    #[derive(Clone, Default)]
    struct StaticGpuSpec {
        pci_bus: Option<u32>,
        pci_slot: Option<u32>,
        vram_type: &'static str,
        vram_bus_width: Option<u32>,
        vram_vendor: &'static str,
        cuda_cores: Option<u32>,
    }

    // NVAPI physical GPU handles are process-global opaque pointers valid across threads.
    unsafe impl Send for Client {}

    impl Client {
        pub fn open() -> Option<Self> {
            let dll: Vec<u16> = "nvapi64.dll\0".encode_utf16().collect();
            let module = unsafe { LoadLibraryW(dll.as_ptr()) };
            if module.is_null() {
                return None;
            }
            let qi_raw = unsafe { GetProcAddress(module, c"nvapi_QueryInterface".as_ptr()) };
            if qi_raw.is_null() {
                return None;
            }
            let qi: QueryInterfaceFn = unsafe { std::mem::transmute(qi_raw) };

            let init_ptr = unsafe { qi(0x0150_E828) };
            let enum_ptr = unsafe { qi(0xE5AC_921F) };
            if init_ptr.is_null() || enum_ptr.is_null() {
                return None;
            }
            let init: InitFn = unsafe { std::mem::transmute(init_ptr) };
            let enum_gpus: EnumGpusFn = unsafe { std::mem::transmute(enum_ptr) };
            if unsafe { init() } != 0 {
                return None;
            }
            let mut raw_handles = [std::ptr::null_mut(); 64];
            let mut count = 0u32;
            if unsafe { enum_gpus(raw_handles.as_mut_ptr(), &mut count) } != 0 || count == 0 {
                return None;
            }
            let handles: Vec<*mut c_void> = raw_handles[..(count as usize).min(64)]
                .iter()
                .copied()
                .filter(|p| !p.is_null())
                .collect();
            if handles.is_empty() {
                return None;
            }

            let get_buf_fn = |id: u32| -> Option<BufFn> {
                let p = unsafe { qi(id) };
                (!p.is_null()).then(|| unsafe { std::mem::transmute(p) })
            };
            let get_u32_fn = |id: u32| -> Option<U32Fn> {
                let p = unsafe { qi(id) };
                (!p.is_null()).then(|| unsafe { std::mem::transmute(p) })
            };

            let fn_therm_sensors = get_buf_fn(0x65FE_3AAD);
            let fn_fan_status = get_buf_fn(0x35AE_D5E8);
            let fn_voltage = get_buf_fn(0x465F_9BCF);
            let fn_ram_type = get_u32_fn(0x57F7_CAAC);
            let fn_ram_bus = get_u32_fn(0x7975_C581);
            let fn_ram_maker = get_u32_fn(0x42AE_A16A);
            let fn_cores = get_u32_fn(0xC702_6A87);
            let fn_bus_id = get_u32_fn(0x1BE0_B8E5);
            let fn_slot_id = get_u32_fn(0x2A0A_350F);

            let mut valid_therm_masks = Vec::with_capacity(handles.len());
            let mut static_specs = Vec::with_capacity(handles.len());

            for &gpu in &handles {
                // Probe thermal channel mask bits 0 (Core) and 1 (Hot Spot) once at startup.
                let mut mask = 0u32;
                if let Some(f) = fn_therm_sensors {
                    for bit in [0u32, 1u32] {
                        let mut buf = [0u8; 0xA8];
                        buf[0..4].copy_from_slice(&0x0002_00A8u32.to_le_bytes());
                        buf[4..8].copy_from_slice(&(1u32 << bit).to_le_bytes());
                        if unsafe { f(gpu, buf.as_mut_ptr()) } == 0 {
                            mask |= 1u32 << bit;
                        }
                    }
                }
                valid_therm_masks.push(mask);

                let call_u32 = |f: Option<U32Fn>| -> Option<u32> {
                    let f = f?;
                    let mut val = 0u32;
                    (unsafe { f(gpu, &mut val) } == 0).then_some(val)
                };

                static_specs.push(StaticGpuSpec {
                    pci_bus: call_u32(fn_bus_id),
                    pci_slot: call_u32(fn_slot_id),
                    vram_type: call_u32(fn_ram_type).map(decode_ram_type).unwrap_or(""),
                    vram_bus_width: call_u32(fn_ram_bus).filter(|&b| b > 0 && b <= 8192),
                    vram_vendor: call_u32(fn_ram_maker).map(decode_ram_vendor).unwrap_or(""),
                    cuda_cores: call_u32(fn_cores).filter(|&c| c > 0),
                });
            }

            Some(Self {
                handles,
                valid_therm_masks,
                static_specs,
                fn_therm_sensors,
                fn_fan_status,
                fn_voltage,
            })
        }

        pub fn sample(&self) -> Vec<NvApiGpuInfo> {
            let mut out = Vec::with_capacity(self.handles.len());
            for (index, &gpu) in self.handles.iter().enumerate() {
                let spec = &self.static_specs[index];
                let mut info = NvApiGpuInfo {
                    index,
                    pci_bus: spec.pci_bus,
                    pci_slot: spec.pci_slot,
                    vram_type: spec.vram_type,
                    vram_bus_width: spec.vram_bus_width,
                    vram_vendor: spec.vram_vendor,
                    cuda_cores: spec.cuda_cores,
                    ..Default::default()
                };

                // 1. Sub-degree GPU Core (bit 0) & GPU Hot Spot (bit 1)
                let mask = self.valid_therm_masks[index];
                if mask != 0 {
                    if let Some(f) = self.fn_therm_sensors {
                        let mut buf = [0u8; 0xA8];
                        buf[0..4].copy_from_slice(&0x0002_00A8u32.to_le_bytes());
                        buf[4..8].copy_from_slice(&mask.to_le_bytes());
                        if unsafe { f(gpu, buf.as_mut_ptr()) } == 0 {
                            let read_slot = |slot: usize| -> Option<f32> {
                                let off = 40 + slot * 4;
                                let raw = i32::from_le_bytes([
                                    buf[off],
                                    buf[off + 1],
                                    buf[off + 2],
                                    buf[off + 3],
                                ]);
                                if raw == 0 {
                                    return None;
                                }
                                let c = raw as f32 / 256.0;
                                (-20.0..=150.0).contains(&c).then_some(c)
                            };
                            if (mask & 1) != 0 {
                                info.temp_core_c = read_slot(0);
                            }
                            if (mask & 2) != 0 {
                                info.temp_hotspot_c = read_slot(1);
                            }
                        }
                    }
                }

                // 2. Per-fan tachometer RPM and duty cycle
                if let Some(f) = self.fn_fan_status {
                    let mut buf = vec![0u8; 1704];
                    let ver = (1u32 << 16) | 1704u32;
                    buf[0..4].copy_from_slice(&ver.to_le_bytes());
                    if unsafe { f(gpu, buf.as_mut_ptr()) } == 0 {
                        let count =
                            u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]).min(32) as usize;
                        for i in 0..count {
                            let off = 40 + i * 52;
                            if off + 20 > buf.len() {
                                break;
                            }
                            let u32_at = |o: usize| {
                                u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]])
                            };
                            let id = u32_at(off);
                            let rpm = u32_at(off + 4);
                            let min_pct = u32_at(off + 8);
                            let max_pct = u32_at(off + 12);
                            let cur_pct = u32_at(off + 16);
                            info.fans.push(NvApiFan {
                                id,
                                rpm: (rpm <= 20_000).then_some(rpm),
                                duty_pct: (cur_pct <= 100).then_some(cur_pct),
                                min_pct: (min_pct <= 100).then_some(min_pct),
                                max_pct: (max_pct <= 100).then_some(max_pct),
                            });
                        }
                    }
                }

                // 3. GPU Core voltage (microvolts -> millivolts)
                if let Some(f) = self.fn_voltage {
                    let mut buf = [0u8; 76];
                    let ver = (1u32 << 16) | 76u32;
                    buf[0..4].copy_from_slice(&ver.to_le_bytes());
                    if unsafe { f(gpu, buf.as_mut_ptr()) } == 0 {
                        let uv = u32::from_le_bytes([buf[40], buf[41], buf[42], buf[43]]);
                        if (100_000..=2_500_000).contains(&uv) {
                            info.voltage_mv = Some(uv as f32 / 1000.0);
                        }
                    }
                }

                out.push(info);
            }
            out
        }
    }
}

#[cfg(target_os = "windows")]
pub use imp::Client;

#[cfg(not(target_os = "windows"))]
pub struct Client;

#[cfg(not(target_os = "windows"))]
impl Client {
    pub fn open() -> Option<Self> {
        None
    }
    pub fn sample(&self) -> Vec<NvApiGpuInfo> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_vram_types_and_vendors() {
        assert_eq!(decode_ram_type(14), "GDDR6");
        assert_eq!(decode_ram_type(15), "GDDR6X");
        assert_eq!(decode_ram_type(16), "GDDR7");
        assert_eq!(decode_ram_type(18), "HBM2");
        assert_eq!(decode_ram_vendor(1), "Samsung");
        assert_eq!(decode_ram_vendor(6), "SK Hynix");
        assert_eq!(decode_ram_vendor(10), "Micron");
    }
}
