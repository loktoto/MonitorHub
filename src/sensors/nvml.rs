//! Lightweight dynamic NVML loader (`nvml.dll` on Windows, `libnvidia-ml.so.1`
//! on Linux).
//!
//! Resolves only the ~25 telemetry symbols Monitor Hub actually queries instead
//! of binding all 400+ CUDA/vGPU/Fabric NVML entry points, saving ~95 KiB of
//! binary size while preserving 100% of live NVIDIA GPU telemetry.

#![cfg(any(target_os = "windows", target_os = "linux"))]

use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr};

type NvmlReturn = c_int;
type NvmlDevice = *mut c_void;

const NVML_SUCCESS: NvmlReturn = 0;

pub const TEMP_GPU: u32 = 0;
pub const TEMP_THRESHOLD_SHUTDOWN: u32 = 0;
pub const TEMP_THRESHOLD_SLOWDOWN: u32 = 1;

pub const CLOCK_GRAPHICS: u32 = 0;
pub const CLOCK_SM: u32 = 1;
pub const CLOCK_MEM: u32 = 2;
pub const CLOCK_VIDEO: u32 = 3;

pub const PCIE_UTIL_TX_BYTES: u32 = 0;
pub const PCIE_UTIL_RX_BYTES: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct RawPciInfo {
    bus_id_legacy: [c_char; 16],
    domain: c_uint,
    bus: c_uint,
    device: c_uint,
    pci_device_id: c_uint,
    pci_sub_system_id: c_uint,
    bus_id: [c_char; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Utilization {
    pub gpu: u32,
    pub memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MemoryInfo {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

#[derive(Clone, Debug)]
pub struct PciInfo {
    pub bus: u32,
    pub device: u32,
    pub pci_device_id: u32,
    pub bus_id: String,
}

#[cfg(target_os = "windows")]
mod dynlib {
    use std::ffi::{c_char, c_void};

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *const c_void;
    }

    pub struct Lib(*mut c_void);
    unsafe impl Send for Lib {}

    impl Lib {
        pub fn open() -> Option<Self> {
            let mut candidates = vec!["nvml.dll".to_owned()];
            if let Ok(pf) = std::env::var("ProgramFiles") {
                candidates.push(format!("{pf}\\NVIDIA Corporation\\NVSMI\\nvml.dll"));
            }
            for path in candidates {
                let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
                let h = unsafe { LoadLibraryW(wide.as_ptr()) };
                if !h.is_null() {
                    return Some(Self(h));
                }
            }
            None
        }

        pub unsafe fn sym<T: Copy>(&self, name: &[u8]) -> Option<T> {
            debug_assert!(name.ends_with(&[0]));
            let ptr = GetProcAddress(self.0, name.as_ptr() as *const c_char);
            if ptr.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy(&ptr))
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { FreeLibrary(self.0) };
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod dynlib {
    use std::ffi::{c_char, c_int, c_void};

    const RTLD_LAZY: c_int = 1;

    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *const c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    pub struct Lib(*mut c_void);
    unsafe impl Send for Lib {}

    impl Lib {
        pub fn open() -> Option<Self> {
            for name in [c"libnvidia-ml.so.1", c"libnvidia-ml.so"] {
                let h = unsafe { dlopen(name.as_ptr(), RTLD_LAZY) };
                if !h.is_null() {
                    return Some(Self(h));
                }
            }
            None
        }

        pub unsafe fn sym<T: Copy>(&self, name: &[u8]) -> Option<T> {
            debug_assert!(name.ends_with(&[0]));
            let ptr = dlsym(self.0, name.as_ptr() as *const c_char);
            if ptr.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy(&ptr))
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { dlclose(self.0) };
            }
        }
    }
}

type FnInit = unsafe extern "C" fn() -> NvmlReturn;
type FnShutdown = unsafe extern "C" fn() -> NvmlReturn;
type FnDriverVer = unsafe extern "C" fn(*mut c_char, c_uint) -> NvmlReturn;
type FnGetCount = unsafe extern "C" fn(*mut c_uint) -> NvmlReturn;
type FnGetHandle = unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> NvmlReturn;
type FnDevStr = unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> NvmlReturn;
type FnDevPci = unsafe extern "C" fn(NvmlDevice, *mut RawPciInfo) -> NvmlReturn;
type FnDevUtil = unsafe extern "C" fn(NvmlDevice, *mut Utilization) -> NvmlReturn;
type FnDevU32U32 = unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut c_uint) -> NvmlReturn;
type FnDevU32ArgU32Out = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> NvmlReturn;
type FnDevMem = unsafe extern "C" fn(NvmlDevice, *mut MemoryInfo) -> NvmlReturn;
type FnDevU32Out = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;
type FnDevU64Out = unsafe extern "C" fn(NvmlDevice, *mut c_ulonglong) -> NvmlReturn;
type FnDevI32I32 = unsafe extern "C" fn(NvmlDevice, *mut c_int, *mut c_int) -> NvmlReturn;

pub struct Nvml {
    _lib: dynlib::Lib,
    shutdown: Option<FnShutdown>,
    sys_driver_version: Option<FnDriverVer>,
    device_get_count: FnGetCount,
    device_get_handle: FnGetHandle,
    device_get_name: Option<FnDevStr>,
    device_get_pci: Option<FnDevPci>,
    device_get_util: Option<FnDevUtil>,
    device_get_enc_util: Option<FnDevU32U32>,
    device_get_dec_util: Option<FnDevU32U32>,
    device_get_temp: Option<FnDevU32ArgU32Out>,
    device_get_temp_threshold: Option<FnDevU32ArgU32Out>,
    device_get_clock: Option<FnDevU32ArgU32Out>,
    device_get_max_clock: Option<FnDevU32ArgU32Out>,
    device_get_memory: Option<FnDevMem>,
    device_get_power: Option<FnDevU32Out>,
    device_get_enforced_power_limit: Option<FnDevU32Out>,
    device_get_power_limit: Option<FnDevU32Out>,
    device_get_power_default: Option<FnDevU32Out>,
    device_get_num_fans: Option<FnDevU32Out>,
    device_get_fan_speed_v2: Option<FnDevU32ArgU32Out>,
    device_get_fan_speed: Option<FnDevU32Out>,
    device_get_pcie_gen: Option<FnDevU32Out>,
    device_get_max_pcie_gen: Option<FnDevU32Out>,
    device_get_pcie_width: Option<FnDevU32Out>,
    device_get_max_pcie_width: Option<FnDevU32Out>,
    device_get_pcie_throughput: Option<FnDevU32ArgU32Out>,
    device_get_pstate: Option<FnDevU32Out>,
    device_get_throttle_reasons: Option<FnDevU64Out>,
    device_get_vbios: Option<FnDevStr>,
    device_get_arch: Option<FnDevU32Out>,
    device_get_cuda_cc: Option<FnDevI32I32>,
}

impl Nvml {
    pub fn init() -> Option<Self> {
        let lib = dynlib::Lib::open()?;
        unsafe {
            let init_fn: FnInit = lib
                .sym(b"nvmlInit_v2\0")
                .or_else(|| lib.sym(b"nvmlInit\0"))?;
            if init_fn() != NVML_SUCCESS {
                return None;
            }
            let shutdown: Option<FnShutdown> = lib.sym(b"nvmlShutdown\0");
            let Some(device_get_count) = lib
                .sym(b"nvmlDeviceGetCount_v2\0")
                .or_else(|| lib.sym(b"nvmlDeviceGetCount\0"))
            else {
                if let Some(f) = shutdown {
                    let _ = f();
                }
                return None;
            };
            let Some(device_get_handle) = lib
                .sym(b"nvmlDeviceGetHandleByIndex_v2\0")
                .or_else(|| lib.sym(b"nvmlDeviceGetHandleByIndex\0"))
            else {
                if let Some(f) = shutdown {
                    let _ = f();
                }
                return None;
            };
            Some(Self {
                sys_driver_version: lib.sym(b"nvmlSystemGetDriverVersion\0"),
                device_get_count,
                device_get_handle,
                device_get_name: lib.sym(b"nvmlDeviceGetName\0"),
                device_get_pci: lib
                    .sym(b"nvmlDeviceGetPciInfo_v3\0")
                    .or_else(|| lib.sym(b"nvmlDeviceGetPciInfo_v2\0")),
                device_get_util: lib.sym(b"nvmlDeviceGetUtilizationRates\0"),
                device_get_enc_util: lib.sym(b"nvmlDeviceGetEncoderUtilization\0"),
                device_get_dec_util: lib.sym(b"nvmlDeviceGetDecoderUtilization\0"),
                device_get_temp: lib.sym(b"nvmlDeviceGetTemperature\0"),
                device_get_temp_threshold: lib.sym(b"nvmlDeviceGetTemperatureThreshold\0"),
                device_get_clock: lib.sym(b"nvmlDeviceGetClockInfo\0"),
                device_get_max_clock: lib.sym(b"nvmlDeviceGetMaxClockInfo\0"),
                device_get_memory: lib.sym(b"nvmlDeviceGetMemoryInfo\0"),
                device_get_power: lib.sym(b"nvmlDeviceGetPowerUsage\0"),
                device_get_enforced_power_limit: lib.sym(b"nvmlDeviceGetEnforcedPowerLimit\0"),
                device_get_power_limit: lib.sym(b"nvmlDeviceGetPowerManagementLimit\0"),
                device_get_power_default: lib.sym(b"nvmlDeviceGetPowerManagementDefaultLimit\0"),
                device_get_num_fans: lib.sym(b"nvmlDeviceGetNumFans\0"),
                device_get_fan_speed_v2: lib.sym(b"nvmlDeviceGetFanSpeed_v2\0"),
                device_get_fan_speed: lib.sym(b"nvmlDeviceGetFanSpeed\0"),
                device_get_pcie_gen: lib.sym(b"nvmlDeviceGetCurrPcieLinkGeneration\0"),
                device_get_max_pcie_gen: lib.sym(b"nvmlDeviceGetMaxPcieLinkGeneration\0"),
                device_get_pcie_width: lib.sym(b"nvmlDeviceGetCurrPcieLinkWidth\0"),
                device_get_max_pcie_width: lib.sym(b"nvmlDeviceGetMaxPcieLinkWidth\0"),
                device_get_pcie_throughput: lib.sym(b"nvmlDeviceGetPcieThroughput\0"),
                device_get_pstate: lib.sym(b"nvmlDeviceGetPerformanceState\0"),
                device_get_throttle_reasons: lib
                    .sym(b"nvmlDeviceGetCurrentClocksThrottleReasons\0"),
                device_get_vbios: lib.sym(b"nvmlDeviceGetVbiosVersion\0"),
                device_get_arch: lib.sym(b"nvmlDeviceGetArchitecture\0"),
                device_get_cuda_cc: lib.sym(b"nvmlDeviceGetCudaComputeCapability\0"),
                shutdown,
                _lib: lib,
            })
        }
    }

    pub fn sys_driver_version(&self) -> Option<String> {
        let f = self.sys_driver_version?;
        let mut buf = [0 as c_char; 80];
        if unsafe { f(buf.as_mut_ptr(), buf.len() as u32) } == NVML_SUCCESS {
            c_buf_to_string(&buf)
        } else {
            None
        }
    }

    pub fn device_count(&self) -> Option<u32> {
        let mut count = 0u32;
        (unsafe { (self.device_get_count)(&mut count) } == NVML_SUCCESS).then_some(count)
    }

    pub fn device_by_index(&self, index: u32) -> Option<Device<'_>> {
        let mut raw: NvmlDevice = std::ptr::null_mut();
        if unsafe { (self.device_get_handle)(index, &mut raw) } == NVML_SUCCESS && !raw.is_null() {
            Some(Device { nvml: self, raw })
        } else {
            None
        }
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = self.shutdown {
            unsafe {
                let _ = f();
            }
        }
    }
}

pub struct Device<'a> {
    nvml: &'a Nvml,
    raw: NvmlDevice,
}

impl Device<'_> {
    pub fn name(&self) -> Option<String> {
        let f = self.nvml.device_get_name?;
        let mut buf = [0 as c_char; 96];
        (unsafe { f(self.raw, buf.as_mut_ptr(), buf.len() as u32) } == NVML_SUCCESS)
            .then(|| c_buf_to_string(&buf))
            .flatten()
    }

    pub fn pci_info(&self) -> Option<PciInfo> {
        let f = self.nvml.device_get_pci?;
        let mut raw: RawPciInfo = unsafe { std::mem::zeroed() };
        if unsafe { f(self.raw, &mut raw) } != NVML_SUCCESS {
            return None;
        }
        let bus_id = c_buf_to_string(&raw.bus_id)
            .or_else(|| c_buf_to_string(&raw.bus_id_legacy))
            .unwrap_or_default();
        Some(PciInfo {
            bus: raw.bus,
            device: raw.device,
            pci_device_id: raw.pci_device_id,
            bus_id,
        })
    }

    pub fn utilization_rates(&self) -> Option<Utilization> {
        let f = self.nvml.device_get_util?;
        let mut u = Utilization::default();
        (unsafe { f(self.raw, &mut u) } == NVML_SUCCESS).then_some(u)
    }

    pub fn encoder_utilization(&self) -> Option<u32> {
        let f = self.nvml.device_get_enc_util?;
        let (mut util, mut period) = (0u32, 0u32);
        (unsafe { f(self.raw, &mut util, &mut period) } == NVML_SUCCESS).then_some(util)
    }

    pub fn decoder_utilization(&self) -> Option<u32> {
        let f = self.nvml.device_get_dec_util?;
        let (mut util, mut period) = (0u32, 0u32);
        (unsafe { f(self.raw, &mut util, &mut period) } == NVML_SUCCESS).then_some(util)
    }

    pub fn temperature(&self, sensor: u32) -> Option<u32> {
        let f = self.nvml.device_get_temp?;
        let mut val = 0u32;
        (unsafe { f(self.raw, sensor, &mut val) } == NVML_SUCCESS).then_some(val)
    }

    pub fn temperature_threshold(&self, kind: u32) -> Option<u32> {
        let f = self.nvml.device_get_temp_threshold?;
        let mut val = 0u32;
        (unsafe { f(self.raw, kind, &mut val) } == NVML_SUCCESS).then_some(val)
    }

    pub fn memory_info(&self) -> Option<MemoryInfo> {
        let f = self.nvml.device_get_memory?;
        let mut m = MemoryInfo::default();
        (unsafe { f(self.raw, &mut m) } == NVML_SUCCESS).then_some(m)
    }

    pub fn clock_info(&self, kind: u32) -> Option<u32> {
        let f = self.nvml.device_get_clock?;
        let mut val = 0u32;
        (unsafe { f(self.raw, kind, &mut val) } == NVML_SUCCESS).then_some(val)
    }

    pub fn max_clock_info(&self, kind: u32) -> Option<u32> {
        let f = self.nvml.device_get_max_clock?;
        let mut val = 0u32;
        (unsafe { f(self.raw, kind, &mut val) } == NVML_SUCCESS).then_some(val)
    }

    pub fn power_usage(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_power)
    }

    pub fn enforced_power_limit(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_enforced_power_limit)
    }

    pub fn power_management_limit(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_power_limit)
    }

    pub fn power_management_limit_default(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_power_default)
    }

    pub fn num_fans(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_num_fans)
    }

    pub fn fan_speed(&self, fan: u32) -> Option<u32> {
        if let Some(f) = self.nvml.device_get_fan_speed_v2 {
            let mut val = 0u32;
            if unsafe { f(self.raw, fan, &mut val) } == NVML_SUCCESS {
                return Some(val);
            }
        }
        if fan == 0 {
            return self.call_u32(self.nvml.device_get_fan_speed);
        }
        None
    }

    pub fn current_pcie_link_gen(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_pcie_gen)
    }

    pub fn max_pcie_link_gen(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_max_pcie_gen)
    }

    pub fn current_pcie_link_width(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_pcie_width)
    }

    pub fn max_pcie_link_width(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_max_pcie_width)
    }

    pub fn pcie_throughput(&self, counter: u32) -> Option<u32> {
        let f = self.nvml.device_get_pcie_throughput?;
        let mut val = 0u32;
        (unsafe { f(self.raw, counter, &mut val) } == NVML_SUCCESS).then_some(val)
    }

    pub fn performance_state(&self) -> Option<u32> {
        self.call_u32(self.nvml.device_get_pstate)
    }

    pub fn current_throttle_reasons(&self) -> Option<u64> {
        let f = self.nvml.device_get_throttle_reasons?;
        let mut mask = 0u64;
        (unsafe { f(self.raw, &mut mask) } == NVML_SUCCESS).then_some(mask)
    }

    pub fn vbios_version(&self) -> Option<String> {
        let f = self.nvml.device_get_vbios?;
        let mut buf = [0 as c_char; 32];
        (unsafe { f(self.raw, buf.as_mut_ptr(), buf.len() as u32) } == NVML_SUCCESS)
            .then(|| c_buf_to_string(&buf))
            .flatten()
    }

    pub fn architecture(&self) -> Option<&'static str> {
        let arch = self.call_u32(self.nvml.device_get_arch)?;
        Some(match arch {
            2 => "Kepler",
            3 => "Maxwell",
            4 => "Pascal",
            5 => "Volta",
            6 => "Turing",
            7 => "Ampere",
            8 => "Ada",
            9 => "Hopper",
            10 => "Blackwell",
            11 => "T23x",
            _ => return None,
        })
    }

    pub fn cuda_compute_capability(&self) -> Option<(i32, i32)> {
        let f = self.nvml.device_get_cuda_cc?;
        let (mut major, mut minor) = (0i32, 0i32);
        (unsafe { f(self.raw, &mut major, &mut minor) } == NVML_SUCCESS).then_some((major, minor))
    }

    fn call_u32(&self, sym: Option<FnDevU32Out>) -> Option<u32> {
        let f = sym?;
        let mut val = 0u32;
        (unsafe { f(self.raw, &mut val) } == NVML_SUCCESS).then_some(val)
    }
}

fn c_buf_to_string(buf: &[c_char]) -> Option<String> {
    let nul = buf.iter().position(|&c| c == 0)?;
    let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, nul + 1) };
    CStr::from_bytes_with_nul(bytes)
        .ok()
        .and_then(|s| s.to_str().ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
