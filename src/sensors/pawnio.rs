//! Optional Windows Ring-0 hardware telemetry through the Microsoft WHQL-signed
//! open-source PawnIO driver (`PawnIOLib.dll` + signed LGPL-2.1 modules).
//!
//! Strictly read-only telemetry:
//! - **AMD Zen (Family 17h–1Ah)** via `AMDFamily17.bin`: Package `Tctl/Tdie`,
//!   `CCD1..CCD8` temperatures, `SVI2 TFN` Core/SoC voltages, per-core `VID`,
//!   and RAPL Package + per-core power (W).
//! - **Intel Core** via `IntelMSR.bin`: per-core DTS temperatures, Package
//!   temperature, RAPL Package / IA Cores / GT / DRAM power (W), and per-core `VID`.
//! - **Motherboard Super-I/O** via `LpcIO.bin`: ITE (`IT8688E`, `IT8686E`, `IT8689E`,
//!   `IT8728F`, `IT8792E`, …) and Nuvoton (`NCT6775`–`NCT6799`) board voltages,
//!   temperatures, fan tachometers (RPM), and PWM duty cycles (%).
//!
//! Never bypasses Windows access controls: if `PawnIOLib.dll` is installed but
//! the process is running as a standard user, reports [`PawnIoStatus::NeedsElevation`]
//! so the user can explicitly choose standard Windows UAC elevation.

#[cfg(target_os = "windows")]
use super::{HardwareDomain, PawnIoStatus, Sensor, Unit};

/// Sample output from one PawnIO polling cycle.
#[cfg(target_os = "windows")]
#[derive(Default)]
pub struct PawnIoSample {
    pub temps: Vec<Sensor>,
    pub fans: Vec<Sensor>,
    pub metrics: Vec<Sensor>,
    /// Per-physical-core temperatures indexed by physical core id (when available).
    pub physical_core_temps: Vec<Option<f32>>,
}

// ---------------------------------------------------------------- Pure hardware decoders (tested on all platforms)

/// Decode AMD Family 17h–1Ah `F17H_M01H_THM_TCON_CUR_TMP` (`SMN 0x00059800`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_amd_tctl_tdie(raw: u32, cpu_brand: &str) -> Option<f32> {
    if raw == 0 || raw == u32::MAX {
        return None;
    }
    let mut temp = ((raw >> 21) & 0x7FF) as f32 * 0.125;
    if (raw & 0x80000) != 0 {
        temp -= 49.0;
    }
    // Apply known AMD first/second-gen X-series Tctl offset to obtain true Tdie.
    let upper = cpu_brand.to_ascii_uppercase();
    let offset = if upper.contains("THREADRIPPER 19") || upper.contains("THREADRIPPER 29") {
        -27.0
    } else if upper.contains("1600X") || upper.contains("1700X") || upper.contains("1800X") {
        -20.0
    } else if upper.contains("2700X") {
        -10.0
    } else {
        0.0
    };
    let c = temp + offset;
    (-20.0..=140.0).contains(&c).then_some(c)
}

/// Decode AMD Zen `CCD` die temperature SMN register.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_amd_ccd_temp(raw: u32) -> Option<f32> {
    if (raw & 0x800) == 0 {
        return None;
    }
    let c = (raw & 0x7FF) as f32 * 0.125 - 49.0;
    (-20.0..=140.0).contains(&c).then_some(c)
}

/// Decode AMD SVI2 TFN voltage telemetry (`SMN 0x0005A000 + offset`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_amd_svi2_voltage(raw: u32) -> Option<f32> {
    if raw == 0 || raw == u32::MAX {
        return None;
    }
    let vid = (raw >> 16) & 0xFF;
    let volts = 1.550 - 0.00625 * (vid as f32);
    (0.25..=2.10).contains(&volts).then_some(volts)
}

/// Decode AMD `MSR_HARDWARE_PSTATE_STATUS` (`0xC0010293`) core VID in Volts.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_amd_pstate_vid(msr: u64) -> Option<f32> {
    if msr == 0 || msr == u64::MAX {
        return None;
    }
    let vid = ((msr >> 14) & 0xFF) as u32;
    let volts = 1.550 - 0.00625 * (vid as f32);
    (0.25..=2.10).contains(&volts).then_some(volts)
}

/// Decode RAPL energy counter delta into average power (Watts) for both AMD and Intel.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_rapl_watts(
    prev_raw: u32,
    cur_raw: u32,
    energy_unit_joules: f64,
    dt_secs: f64,
) -> Option<f32> {
    if dt_secs <= 0.02
        || dt_secs > 30.0
        || !energy_unit_joules.is_finite()
        || energy_unit_joules <= 0.0
    {
        return None;
    }
    let delta = cur_raw.wrapping_sub(prev_raw) as f64;
    let watts = (delta * energy_unit_joules / dt_secs) as f32;
    (watts.is_finite() && (0.0..=1500.0).contains(&watts)).then_some(watts)
}

/// Decode RAPL energy unit in Joules from AMD `0xC0010299` or Intel `0x606`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_rapl_energy_unit(msr: u64) -> Option<f64> {
    let shift = ((msr >> 8) & 0x1F) as i32;
    if shift == 0 || shift > 24 {
        return None;
    }
    Some(0.5_f64.powi(shift))
}

/// Decode Intel Digital Thermal Sensor (`MSR_IA32_THERM_STATUS` `0x19C` or `0x1B1`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_intel_dts_temp(msr: u64, tjmax: f32) -> Option<f32> {
    if (msr & (1u64 << 31)) == 0 {
        return None;
    }
    let delta = ((msr >> 16) & 0x7F) as f32;
    let c = tjmax - delta;
    (-20.0..=140.0).contains(&c).then_some(c)
}

/// Decode Intel `MSR_IA32_PERF_STATUS` (`0x198`) core VID in Volts.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_intel_vid(msr: u64) -> Option<f32> {
    let raw = ((msr >> 32) & 0xFFFF) as f32;
    let volts = raw / 8192.0;
    (0.25..=2.10).contains(&volts).then_some(volts)
}

/// Decode ITE 16-bit fan tachometer pair `(low, high)` into RPM.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_ite_fan_16bit(low: u8, high: u8) -> Option<f32> {
    let count = u16::from(low) | (u16::from(high) << 8);
    if count == 0 || count == 0xFFFF || count > 0x3FFF {
        return None;
    }
    let rpm = 1_350_000.0 / (f32::from(count) * 2.0);
    (50.0..=18_000.0).contains(&rpm).then_some(rpm)
}

/// Decode ITE extended PWM duty byte (`0..=255`) into percentage (`0..=100`).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_ite_pwm_pct(raw: u8) -> f32 {
    (f32::from(raw) * 100.0 / 255.0).round().clamp(0.0, 100.0)
}

/// Decode Nuvoton signed half-degree temperature register pair.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn decode_nct_temp(int_reg: u8, half_reg: u8, half_bit: i8) -> Option<f32> {
    let signed = int_reg as i8;
    if signed == -128 || signed == 127 {
        return None;
    }
    let mut doubled = i32::from(signed) << 1;
    if half_bit >= 0 {
        doubled |= i32::from((half_reg >> (half_bit as u8)) & 1);
    }
    let c = doubled as f32 * 0.5;
    (1.0..=124.0).contains(&c).then_some(c)
}

// ---------------------------------------------------------------- Windows implementation

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::{
        ffi::c_void,
        path::{Path, PathBuf},
        time::Instant,
    };

    const E_ACCESSDENIED: i32 = 0x8007_0005u32 as i32;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_ABANDONED: u32 = 0x0000_0080;

    type FnOpen = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    type FnLoad = unsafe extern "system" fn(*mut c_void, *const u8, usize) -> i32;
    type FnExecute = unsafe extern "system" fn(
        *mut c_void,
        *const u8,
        *const u64,
        usize,
        *mut u64,
        usize,
        *mut usize,
    ) -> i32;
    type FnClose = unsafe extern "system" fn(*mut c_void) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(
            module: *mut c_void,
            proc_name: *const std::os::raw::c_char,
        ) -> *const c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadAffinityMask(thread: *mut c_void, mask: usize) -> usize;
        fn CreateMutexW(sec: *mut c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn ReleaseMutex(handle: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(proc: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
        fn GetTokenInformation(
            token: *mut c_void,
            class: u32,
            info: *mut c_void,
            len: u32,
            ret_len: *mut u32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }

    fn wide_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Returns `true` when the current process has Windows Administrator elevation.
    pub fn is_elevated() -> bool {
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION: u32 = 20;
        let mut token: *mut c_void = std::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
            || token.is_null()
        {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut ret_len: u32 = 0;
        let ok = unsafe {
            GetTokenInformation(
                token,
                TOKEN_ELEVATION,
                (&mut elevated as *mut u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
                &mut ret_len,
            )
        };
        unsafe { CloseHandle(token) };
        ok != 0 && elevated != 0
    }

    /// Trigger the standard documented Windows UAC consent prompt to relaunch
    /// Monitor Hub elevated so WHQL PawnIO can expose Ring-0 sensors.
    pub fn relaunch_elevated() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("locate exe: {e}"))?;
        let exe_str = exe.to_string_lossy();
        let op = wide_z("runas");
        let file = wide_z(&exe_str);
        let dir = exe
            .parent()
            .map(|p| wide_z(&p.to_string_lossy()))
            .unwrap_or_else(|| wide_z(""));
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                dir.as_ptr(),
                1, // SW_SHOWNORMAL
            )
        };
        if res > 32 {
            Ok(())
        } else {
            Err("Elevation cancelled or declined by user.".into())
        }
    }

    struct GlobalMutex {
        handle: *mut c_void,
        locked: bool,
    }

    impl GlobalMutex {
        fn lock(name: &str, timeout_ms: u32) -> Option<Self> {
            let w = wide_z(name);
            let h = unsafe { CreateMutexW(std::ptr::null_mut(), 0, w.as_ptr()) };
            if h.is_null() {
                return None;
            }
            let r = unsafe { WaitForSingleObject(h, timeout_ms) };
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                Some(Self {
                    handle: h,
                    locked: true,
                })
            } else {
                unsafe { CloseHandle(h) };
                None
            }
        }
    }

    impl Drop for GlobalMutex {
        fn drop(&mut self) {
            unsafe {
                if self.locked {
                    ReleaseMutex(self.handle);
                }
                CloseHandle(self.handle);
            }
        }
    }

    struct PawnLib {
        module: *mut c_void,
        open: FnOpen,
        load: FnLoad,
        execute: FnExecute,
        close: FnClose,
    }

    unsafe impl Send for PawnLib {}

    impl PawnLib {
        fn load_dll() -> Option<Self> {
            let mut candidates: Vec<PathBuf> = Vec::new();
            // 1. Registry InstallLocation (official PawnIO installer)
            if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
                .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO")
            {
                if let Ok(dir) = key.get_value::<String, _>("InstallLocation") {
                    candidates.push(PathBuf::from(dir).join("PawnIOLib.dll"));
                }
            }
            // 2. Default Program Files location
            if let Ok(pf) = std::env::var("ProgramFiles") {
                candidates.push(PathBuf::from(pf).join("PawnIO").join("PawnIOLib.dll"));
            }
            candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
            candidates.push(PathBuf::from("PawnIOLib.dll"));

            let mut module: *mut c_void = std::ptr::null_mut();
            for path in candidates {
                if path.components().count() > 1 && !path.is_file() {
                    continue;
                }
                let w = wide_z(&path.to_string_lossy());
                let h = unsafe { LoadLibraryW(w.as_ptr()) };
                if !h.is_null() {
                    module = h;
                    break;
                }
            }
            if module.is_null() {
                return None;
            }
            let sym = |name: &[u8]| unsafe { GetProcAddress(module, name.as_ptr().cast()) };
            let p_open = sym(b"pawnio_open\0");
            let p_load = sym(b"pawnio_load\0");
            let p_exec = sym(b"pawnio_execute\0");
            let p_close = sym(b"pawnio_close\0");
            if p_open.is_null() || p_load.is_null() || p_exec.is_null() || p_close.is_null() {
                unsafe { FreeLibrary(module) };
                return None;
            }
            Some(Self {
                module,
                open: unsafe { std::mem::transmute::<*const c_void, FnOpen>(p_open) },
                load: unsafe { std::mem::transmute::<*const c_void, FnLoad>(p_load) },
                execute: unsafe { std::mem::transmute::<*const c_void, FnExecute>(p_exec) },
                close: unsafe { std::mem::transmute::<*const c_void, FnClose>(p_close) },
            })
        }

        fn open_handle(&self) -> Result<*mut c_void, i32> {
            let mut h: *mut c_void = std::ptr::null_mut();
            let hr = unsafe { (self.open)(&mut h) };
            if hr >= 0 && !h.is_null() {
                Ok(h)
            } else {
                Err(hr)
            }
        }

        fn load_module(&self, blob: &[u8]) -> Result<*mut c_void, i32> {
            let h = self.open_handle()?;
            let hr = unsafe { (self.load)(h, blob.as_ptr(), blob.len()) };
            if hr >= 0 {
                Ok(h)
            } else {
                unsafe { (self.close)(h) };
                Err(hr)
            }
        }

        fn exec(
            &self,
            handle: *mut c_void,
            name_z: &[u8],
            input: &[u64],
            output: &mut [u64],
        ) -> bool {
            let mut ret_len: usize = 0;
            let hr = unsafe {
                (self.execute)(
                    handle,
                    name_z.as_ptr(),
                    if input.is_empty() {
                        std::ptr::null()
                    } else {
                        input.as_ptr()
                    },
                    input.len(),
                    if output.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        output.as_mut_ptr()
                    },
                    output.len(),
                    &mut ret_len,
                )
            };
            hr >= 0
        }

        fn close_handle(&self, handle: *mut c_void) {
            if !handle.is_null() {
                unsafe { (self.close)(handle) };
            }
        }
    }

    impl Drop for PawnLib {
        fn drop(&mut self) {
            unsafe { FreeLibrary(self.module) };
        }
    }

    fn find_module_blob(filename: &str) -> Option<Vec<u8>> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.join("pawnio"));
                dirs.push(dir.join("assets").join("pawnio"));
                if let Some(p1) = dir.parent() {
                    dirs.push(p1.join("assets").join("pawnio"));
                    if let Some(p2) = p1.parent() {
                        dirs.push(p2.join("assets").join("pawnio"));
                    }
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd.join("assets").join("pawnio"));
            dirs.push(cwd.join("pawnio"));
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("monitor-hub").join("pawnio"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(PathBuf::from(pf).join("PawnIO").join("modules"));
        }
        for dir in dirs {
            let path = dir.join(filename);
            if path.is_file() {
                if let Ok(bytes) = std::fs::read(&path) {
                    if !bytes.is_empty() && bytes.len() <= 512 * 1024 {
                        return Some(bytes);
                    }
                }
            }
        }
        None
    }

    fn read_board_identity() -> (String, String) {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS");
        let Ok(key) = key else {
            return (String::new(), String::new());
        };
        let vendor = key
            .get_value::<String, _>("BaseBoardManufacturer")
            .unwrap_or_default()
            .trim()
            .to_owned();
        let product = key
            .get_value::<String, _>("BaseBoardProduct")
            .unwrap_or_default()
            .trim()
            .to_owned();
        (vendor, product)
    }

    /// Run `f` pinned to logical CPU index `logical_cpu` (0..63), restoring affinity afterward.
    fn on_logical_cpu<T>(logical_cpu: usize, f: impl FnOnce() -> T) -> Option<T> {
        if logical_cpu >= usize::BITS as usize {
            return None;
        }
        let mask = 1usize << logical_cpu;
        let thread = unsafe { GetCurrentThread() };
        let prev = unsafe { SetThreadAffinityMask(thread, mask) };
        if prev == 0 {
            return None;
        }
        let result = f();
        unsafe {
            SetThreadAffinityMask(thread, prev);
        }
        Some(result)
    }

    // ---------------------------------------------------------------- CPU backends

    struct AmdZenBackend {
        handle: *mut c_void,
        family: u32,
        model: u32,
        brand: String,
        physical_cores: usize,
        smt_stride: usize,
        energy_unit: Option<f64>,
        last_pkg_energy: Option<(u32, Instant)>,
        last_core_energy: Vec<Option<(u32, Instant)>>,
    }

    struct IntelMsrBackend {
        handle: *mut c_void,
        brand: String,
        tjmax: f32,
        physical_cores: usize,
        smt_stride: usize,
        energy_unit: Option<f64>,
        last_pkg: Option<(u32, Instant)>,
        last_pp0: Option<(u32, Instant)>,
        last_pp1: Option<(u32, Instant)>,
        last_dram: Option<(u32, Instant)>,
    }

    enum CpuBackend {
        AmdZen(AmdZenBackend),
        Intel(IntelMsrBackend),
    }

    impl CpuBackend {
        fn name(&self) -> &'static str {
            match self {
                Self::AmdZen(_) => "AMD Zen MSR/SMN",
                Self::Intel(_) => "Intel Core MSR",
            }
        }
    }

    // ---------------------------------------------------------------- Super-I/O backend

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum IteChip {
        It8688e,
        It8686e,
        It8689e,
        It8696e,
        It8620e,
        It8625e,
        It8628e,
        It8655e,
        It8665e,
        It8721f,
        It8728f,
        It8771e,
        It8772e,
        It8792e,
    }

    impl IteChip {
        fn from_id(id: u16) -> Option<Self> {
            Some(match id {
                0x8688 => Self::It8688e,
                0x8686 => Self::It8686e,
                0x8689 => Self::It8689e,
                0x8696 => Self::It8696e,
                0x8620 => Self::It8620e,
                0x8625 => Self::It8625e,
                0x8628 => Self::It8628e,
                0x8655 => Self::It8655e,
                0x8665 => Self::It8665e,
                0x8721 => Self::It8721f,
                0x8728 => Self::It8728f,
                0x8771 => Self::It8771e,
                0x8772 => Self::It8772e,
                0x8733 => Self::It8792e,
                _ => return None,
            })
        }

        fn name(self) -> &'static str {
            match self {
                Self::It8688e => "ITE IT8688E",
                Self::It8686e => "ITE IT8686E",
                Self::It8689e => "ITE IT8689E",
                Self::It8696e => "ITE IT8696E",
                Self::It8620e => "ITE IT8620E",
                Self::It8625e => "ITE IT8625E",
                Self::It8628e => "ITE IT8628E",
                Self::It8655e => "ITE IT8655E",
                Self::It8665e => "ITE IT8665E",
                Self::It8721f => "ITE IT8721F",
                Self::It8728f => "ITE IT8728F",
                Self::It8771e => "ITE IT8771E",
                Self::It8772e => "ITE IT8772E",
                Self::It8792e => "ITE IT8792E",
            }
        }

        fn voltage_gain(self) -> f32 {
            match self {
                Self::It8625e | Self::It8792e => 0.011,
                Self::It8655e | Self::It8665e => 0.0109,
                _ => 0.012,
            }
        }

        fn counts(self) -> (usize, usize, usize) {
            match self {
                Self::It8688e => (9, 6, 6),
                Self::It8686e => (9, 6, 6),
                Self::It8689e | Self::It8696e | Self::It8628e => (9, 6, 6),
                Self::It8665e => (9, 6, 6),
                Self::It8655e => (9, 6, 3),
                Self::It8620e => (9, 3, 5),
                Self::It8625e => (7, 3, 6),
                _ => (9, 3, 5),
            }
        }

        fn has_ext_pwm(self) -> bool {
            !matches!(self, Self::It8721f | Self::It8728f | Self::It8771e)
        }
    }

    struct IteSuperIo {
        handle: *mut c_void,
        chip: IteChip,
        addr_port: u16,
        data_port: u16,
        board_name: String,
        gigabyte_x570_profile: bool,
        gigabyte_board: bool,
    }

    struct NctSuperIo {
        handle: *mut c_void,
        chip_name: &'static str,
        addr_port: u16,
        data_port: u16,
        board_name: String,
        modern_bank: bool,
    }

    enum SuperIoBackend {
        Ite(IteSuperIo),
        Nct(NctSuperIo),
    }

    impl SuperIoBackend {
        fn chip_name(&self) -> String {
            match self {
                Self::Ite(i) => i.chip.name().to_owned(),
                Self::Nct(n) => n.chip_name.to_owned(),
            }
        }
    }

    pub struct Engine {
        lib: PawnLib,
        cpu: Option<CpuBackend>,
        superio: Option<SuperIoBackend>,
        status: PawnIoStatus,
    }

    unsafe impl Send for Engine {}

    impl Engine {
        pub fn init(
            cpu_brand: &str,
            physical_cores: usize,
            logical_cores: usize,
        ) -> (PawnIoStatus, Option<Self>) {
            let Some(lib) = PawnLib::load_dll() else {
                return (PawnIoStatus::NotInstalled, None);
            };
            // Quick permission probe before loading modules
            match lib.open_handle() {
                Ok(h) => lib.close_handle(h),
                Err(E_ACCESSDENIED) => return (PawnIoStatus::NeedsElevation, None),
                Err(_) => {
                    if !is_elevated() {
                        return (PawnIoStatus::NeedsElevation, None);
                    }
                    return (PawnIoStatus::NotInstalled, None);
                }
            }

            let smt_stride = if physical_cores > 0 && physical_cores * 2 == logical_cores {
                2
            } else {
                1
            };
            let phys_count = physical_cores.clamp(1, 64);
            let cpu = Self::init_cpu(&lib, cpu_brand, phys_count, smt_stride);
            let superio = Self::init_superio(&lib);

            if cpu.is_none() && superio.is_none() {
                return (PawnIoStatus::MissingModules, None);
            }

            let status = PawnIoStatus::Active {
                cpu_backend: cpu.as_ref().map_or("OS", CpuBackend::name),
                superio_chip: superio.as_ref().map(SuperIoBackend::chip_name),
            };
            (
                status.clone(),
                Some(Self {
                    lib,
                    cpu,
                    superio,
                    status,
                }),
            )
        }

        pub fn status(&self) -> PawnIoStatus {
            self.status.clone()
        }

        fn init_cpu(
            lib: &PawnLib,
            cpu_brand: &str,
            physical_cores: usize,
            smt_stride: usize,
        ) -> Option<CpuBackend> {
            #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
            {
                let _ = (lib, cpu_brand, physical_cores, smt_stride);
                None
            }
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            {
                let info = crate::sensors::cpuid::probe();
                if info.vendor == "AuthenticAMD" && (0x17..=0x1A).contains(&info.family) {
                    let blob = find_module_blob("AMDFamily17.bin")?;
                    let handle = lib.load_module(&blob).ok()?;
                    let mut out = [0u64; 1];
                    let energy_unit = lib
                        .exec(handle, b"ioctl_read_msr\0", &[0xC001_0299], &mut out)
                        .then(|| decode_rapl_energy_unit(out[0]))
                        .flatten();
                    return Some(CpuBackend::AmdZen(AmdZenBackend {
                        handle,
                        family: info.family,
                        model: info.model,
                        brand: cpu_brand.to_owned(),
                        physical_cores,
                        smt_stride,
                        energy_unit,
                        last_pkg_energy: None,
                        last_core_energy: vec![None; physical_cores],
                    }));
                }
                if info.vendor == "GenuineIntel" {
                    let blob = find_module_blob("IntelMSR.bin")?;
                    let handle = lib.load_module(&blob).ok()?;
                    let mut out = [0u64; 1];
                    let tjmax = lib
                        .exec(handle, b"ioctl_read_msr\0", &[0x1A2], &mut out)
                        .then(|| ((out[0] >> 16) & 0xFF) as f32)
                        .filter(|t| (60.0..=125.0).contains(t))
                        .unwrap_or(100.0);
                    let energy_unit = lib
                        .exec(handle, b"ioctl_read_msr\0", &[0x606], &mut out)
                        .then(|| decode_rapl_energy_unit(out[0]))
                        .flatten();
                    return Some(CpuBackend::Intel(IntelMsrBackend {
                        handle,
                        brand: cpu_brand.to_owned(),
                        tjmax,
                        physical_cores,
                        smt_stride,
                        energy_unit,
                        last_pkg: None,
                        last_pp0: None,
                        last_pp1: None,
                        last_dram: None,
                    }));
                }
                None
            }
        }

        fn init_superio(lib: &PawnLib) -> Option<SuperIoBackend> {
            let blob = find_module_blob("LpcIO.bin")?;
            let (vendor, product) = read_board_identity();
            let board_name = if !product.is_empty() {
                product.clone()
            } else if !vendor.is_empty() {
                vendor.clone()
            } else {
                "Motherboard".into()
            };
            let vendor_low = vendor.to_ascii_lowercase();
            let product_low = product.to_ascii_lowercase();
            let gigabyte_board = vendor_low.contains("gigabyte");
            let gigabyte_x570_profile = gigabyte_board
                && (product_low.contains("x570")
                    || product_low.contains("b550")
                    || product_low.contains("b450")
                    || product_low.contains("aorus"));

            let _guard = GlobalMutex::lock(r"Global\Access_ISABUS.HTP.Method", 50);

            for slot in [0u64, 1u64] {
                let reg_port: u16 = if slot == 0 { 0x2E } else { 0x4E };
                let val_port: u16 = reg_port + 1;

                // 1. Try ITE Super-I/O
                if let Ok(h) = lib.load_module(&blob) {
                    if lib.exec(h, b"ioctl_select_slot\0", &[slot], &mut []) {
                        // IT87Enter: 0x87, 0x01, 0x55, (0x55 if 0x2E else 0xAA)
                        let last = if reg_port == 0x4E { 0xAAu64 } else { 0x55u64 };
                        for b in [0x87u64, 0x01, 0x55, last] {
                            let _ = lib.exec(
                                h,
                                b"ioctl_pio_outb\0",
                                &[u64::from(reg_port), b],
                                &mut [],
                            );
                        }
                        let mut id_out = [0u64; 1];
                        let ok_id = lib.exec(h, b"ioctl_superio_inw\0", &[0x20], &mut id_out);
                        if ok_id {
                            if let Some(chip) = IteChip::from_id(id_out[0] as u16) {
                                // Discover allowed BARs inside PawnIO sandbox
                                let bars_ok = lib.exec(h, b"ioctl_find_bars\0", &[], &mut []);
                                // Select LDN 0x04 (Environment Controller)
                                let _ =
                                    lib.exec(h, b"ioctl_superio_outb\0", &[0x07, 0x04], &mut []);
                                let mut bar_out = [0u64; 1];
                                let bar_ok =
                                    lib.exec(h, b"ioctl_superio_inw\0", &[0x60], &mut bar_out);
                                // IT87Exit on primary slot 0x2E
                                if reg_port != 0x4E {
                                    let _ = lib.exec(
                                        h,
                                        b"ioctl_pio_outb\0",
                                        &[u64::from(reg_port), 0x02],
                                        &mut [],
                                    );
                                    let _ = lib.exec(
                                        h,
                                        b"ioctl_pio_outb\0",
                                        &[u64::from(val_port), 0x02],
                                        &mut [],
                                    );
                                }
                                let base = (bar_out[0] as u16) & 0xFFF8;
                                if bars_ok && bar_ok && base >= 0x100 && base != 0xFFF8 {
                                    return Some(SuperIoBackend::Ite(IteSuperIo {
                                        handle: h,
                                        chip,
                                        addr_port: base + 5,
                                        data_port: base + 6,
                                        board_name,
                                        gigabyte_x570_profile,
                                        gigabyte_board,
                                    }));
                                }
                            } else if reg_port != 0x4E {
                                let _ = lib.exec(
                                    h,
                                    b"ioctl_pio_outb\0",
                                    &[u64::from(reg_port), 0x02],
                                    &mut [],
                                );
                                let _ = lib.exec(
                                    h,
                                    b"ioctl_pio_outb\0",
                                    &[u64::from(val_port), 0x02],
                                    &mut [],
                                );
                            }
                        }
                    }
                    lib.close_handle(h);
                }

                // 2. Try Nuvoton NCT677x / NCT679x Super-I/O
                if let Ok(h) = lib.load_module(&blob) {
                    if lib.exec(h, b"ioctl_select_slot\0", &[slot], &mut []) {
                        // WinbondNuvotonEnter: 0x87, 0x87
                        let _ = lib.exec(
                            h,
                            b"ioctl_pio_outb\0",
                            &[u64::from(reg_port), 0x87],
                            &mut [],
                        );
                        let _ = lib.exec(
                            h,
                            b"ioctl_pio_outb\0",
                            &[u64::from(reg_port), 0x87],
                            &mut [],
                        );
                        let mut id_out = [0u64; 1];
                        let ok_id = lib.exec(h, b"ioctl_superio_inw\0", &[0x20], &mut id_out);
                        if ok_id {
                            if let Some((chip_name, modern_bank)) =
                                classify_nct_chip(id_out[0] as u16)
                            {
                                let bars_ok = lib.exec(h, b"ioctl_find_bars\0", &[], &mut []);
                                // LDN 0x0B = Hardware Monitor
                                let _ =
                                    lib.exec(h, b"ioctl_superio_outb\0", &[0x07, 0x0B], &mut []);
                                let mut bar_out = [0u64; 1];
                                let bar_ok =
                                    lib.exec(h, b"ioctl_superio_inw\0", &[0x60], &mut bar_out);
                                // Exit Winbond/Nuvoton config mode
                                let _ = lib.exec(
                                    h,
                                    b"ioctl_pio_outb\0",
                                    &[u64::from(reg_port), 0xAA],
                                    &mut [],
                                );
                                let base = (bar_out[0] as u16) & 0xFFF8;
                                if bars_ok && bar_ok && base >= 0x100 && base != 0xFFF8 {
                                    return Some(SuperIoBackend::Nct(NctSuperIo {
                                        handle: h,
                                        chip_name,
                                        addr_port: base + 5,
                                        data_port: base + 6,
                                        board_name,
                                        modern_bank,
                                    }));
                                }
                            } else {
                                let _ = lib.exec(
                                    h,
                                    b"ioctl_pio_outb\0",
                                    &[u64::from(reg_port), 0xAA],
                                    &mut [],
                                );
                            }
                        }
                    }
                    lib.close_handle(h);
                }
            }
            None
        }

        pub fn sample(&mut self) -> PawnIoSample {
            let mut out = PawnIoSample::default();
            if let Some(cpu) = &mut self.cpu {
                match cpu {
                    CpuBackend::AmdZen(amd) => sample_amd_zen(&self.lib, amd, &mut out),
                    CpuBackend::Intel(intel) => sample_intel_msr(&self.lib, intel, &mut out),
                }
            }
            if let Some(sio) = &self.superio {
                match sio {
                    SuperIoBackend::Ite(ite) => sample_ite(&self.lib, ite, &mut out),
                    SuperIoBackend::Nct(nct) => sample_nct(&self.lib, nct, &mut out),
                }
            }
            out
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            if let Some(cpu) = &self.cpu {
                match cpu {
                    CpuBackend::AmdZen(a) => self.lib.close_handle(a.handle),
                    CpuBackend::Intel(i) => self.lib.close_handle(i.handle),
                }
            }
            if let Some(sio) = &self.superio {
                match sio {
                    SuperIoBackend::Ite(i) => self.lib.close_handle(i.handle),
                    SuperIoBackend::Nct(n) => self.lib.close_handle(n.handle),
                }
            }
        }
    }

    fn classify_nct_chip(id_rev: u16) -> Option<(&'static str, bool)> {
        let high = (id_rev >> 8) as u8;
        let low = (id_rev & 0xFF) as u8;
        match high {
            0xB4 => Some(("Nuvoton NCT6775F", false)),
            0xC3 => Some(("Nuvoton NCT6776F", false)),
            0xC5 => Some(("Nuvoton NCT6779D", false)),
            0xC8 => Some(("Nuvoton NCT6791D", false)),
            0xC9 => Some(("Nuvoton NCT6792D", false)),
            0xD1 => Some(("Nuvoton NCT6793D", false)),
            0xD3 => Some(("Nuvoton NCT6795D", false)),
            0xD4 if low == 0x2B => Some(("Nuvoton NCT6798D", true)),
            0xD4 if (low & 0xF0) == 0x20 => Some(("Nuvoton NCT6796D", true)),
            0xD4 if (low & 0xF0) == 0x50 => Some(("Nuvoton NCT6797D", true)),
            0xD8 => Some(("Nuvoton NCT6799D", true)),
            _ => None,
        }
    }

    fn sample_amd_zen(lib: &PawnLib, amd: &mut AmdZenBackend, out: &mut PawnIoSample) {
        let now = Instant::now();
        let dev = amd.brand.clone();

        // 1. SMN reads (Tctl/Tdie, CCD1..8, SVI2 TFN Core & SoC Voltage) under PCI mutex
        if let Some(_pci_guard) = GlobalMutex::lock(r"Global\Access_PCI", 25) {
            let mut smn = [0u64; 1];
            if lib.exec(amd.handle, b"ioctl_read_smn\0", &[0x0005_9800], &mut smn) {
                if let Some(c) = decode_amd_tctl_tdie(smn[0] as u32, &amd.brand) {
                    out.temps.push(Sensor {
                        key: "pawnio:amd:package".into(),
                        label: "CPU Package (Tctl/Tdie)".into(),
                        source: "SMU",
                        domain: HardwareDomain::Cpu,
                        device: dev.clone(),
                        value: Some(c),
                        unit: Unit::Celsius,
                        cpu_core: true,
                        hot_spot: false,
                    });
                }
            }

            // CCD die temperatures
            let ccd_base: Option<u64> = if amd.family == 0x1A {
                Some(0x0005_99F0)
            } else if amd.family == 0x19 && amd.model >= 0x60 {
                Some(0x0005_9B08)
            } else if (amd.family == 0x17 && amd.model >= 0x30) || amd.family == 0x19 {
                Some(0x0005_9954)
            } else {
                None
            };
            if let Some(base) = ccd_base {
                for idx in 0..8u64 {
                    if lib.exec(amd.handle, b"ioctl_read_smn\0", &[base + idx * 4], &mut smn) {
                        if let Some(c) = decode_amd_ccd_temp(smn[0] as u32) {
                            out.temps.push(Sensor {
                                key: format!("pawnio:amd:ccd{idx}"),
                                label: format!("CPU CCD{} (Tdie)", idx + 1),
                                source: "SMU",
                                domain: HardwareDomain::Cpu,
                                device: dev.clone(),
                                value: Some(c),
                                unit: Unit::Celsius,
                                cpu_core: true,
                                hot_spot: false,
                            });
                        }
                    }
                }
            }

            // SVI2 TFN Core VDD and SoC Voltage (Zen 1 / Zen+ / Zen 2 / Zen 3)
            let is_zen4_plus = amd.family >= 0x1A
                || (amd.family == 0x19 && matches!(amd.model, 0x61 | 0x44 | 0x74));
            if !is_zen4_plus && lib.exec(amd.handle, b"ioctl_read_smn\0", &[0x0005_A008], &mut smn)
            {
                let tfn = smn[0] as u32;
                let (p0_off, p1_off) = match amd.model {
                    0x31 => (0x0005_A014u64, 0x0005_A010u64),
                    0x71 => (0x0005_A010u64, 0x0005_A00Cu64),
                    _ => (0x0005_A00Cu64, 0x0005_A010u64),
                };
                if (tfn & 0x01) == 0
                    && lib.exec(amd.handle, b"ioctl_read_smn\0", &[p0_off], &mut smn)
                {
                    if let Some(v) = decode_amd_svi2_voltage(smn[0] as u32) {
                        out.metrics.push(Sensor {
                            key: "pawnio:amd:vdd_core".into(),
                            label: "CPU VDD (Core SVI2)".into(),
                            source: "SMU",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(v),
                            unit: Unit::Volts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }
                if ((tfn & 0x02) == 0 || matches!(amd.model, 0x11 | 0x21 | 0x31 | 0x71))
                    && lib.exec(amd.handle, b"ioctl_read_smn\0", &[p1_off], &mut smn)
                {
                    if let Some(v) = decode_amd_svi2_voltage(smn[0] as u32) {
                        out.metrics.push(Sensor {
                            key: "pawnio:amd:vdd_soc".into(),
                            label: "CPU SoC (SVI2)".into(),
                            source: "SMU",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(v),
                            unit: Unit::Volts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }
            }
        }

        // 2. Package Power via RAPL MSR 0xC001029B
        let mut msr = [0u64; 1];
        if let Some(unit_j) = amd.energy_unit {
            if lib.exec(amd.handle, b"ioctl_read_msr\0", &[0xC001_029B], &mut msr) {
                let raw = msr[0] as u32;
                if let Some((prev, prev_at)) = amd.last_pkg_energy {
                    let dt = now.duration_since(prev_at).as_secs_f64();
                    if let Some(w) = decode_rapl_watts(prev, raw, unit_j, dt) {
                        out.metrics.push(Sensor {
                            key: "pawnio:amd:pwr_pkg".into(),
                            label: "CPU Package Power".into(),
                            source: "MSR",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(w),
                            unit: Unit::Watts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }
                amd.last_pkg_energy = Some((raw, now));
            }
        }

        // 3. Per-physical-core VID (0xC0010293) and Core Power (0xC001029A)
        for core_idx in 0..amd.physical_cores {
            let logical = core_idx * amd.smt_stride;
            let _ = on_logical_cpu(logical, || {
                let mut val = [0u64; 1];
                if lib.exec(amd.handle, b"ioctl_read_msr\0", &[0xC001_0293], &mut val) {
                    if let Some(vid) = decode_amd_pstate_vid(val[0]) {
                        out.metrics.push(Sensor {
                            key: format!("pawnio:amd:vid:{core_idx:03}"),
                            label: format!("VID #{core_idx}"),
                            source: "MSR",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(vid),
                            unit: Unit::Volts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }
                if let Some(unit_j) = amd.energy_unit {
                    if lib.exec(amd.handle, b"ioctl_read_msr\0", &[0xC001_029A], &mut val) {
                        let raw = val[0] as u32;
                        if let Some((prev, prev_at)) = amd.last_core_energy[core_idx] {
                            let dt = now.duration_since(prev_at).as_secs_f64();
                            if let Some(w) = decode_rapl_watts(prev, raw, unit_j, dt) {
                                out.metrics.push(Sensor {
                                    key: format!("pawnio:amd:pwr_core:{core_idx:03}"),
                                    label: format!("Core #{core_idx} Power"),
                                    source: "MSR",
                                    domain: HardwareDomain::Cpu,
                                    device: dev.clone(),
                                    value: Some(w),
                                    unit: Unit::Watts,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                        }
                        amd.last_core_energy[core_idx] = Some((raw, now));
                    }
                }
            });
        }
    }

    fn sample_intel_msr(lib: &PawnLib, intel: &mut IntelMsrBackend, out: &mut PawnIoSample) {
        let now = Instant::now();
        let dev = intel.brand.clone();
        let mut msr = [0u64; 1];

        // Package temperature (0x1B1)
        if lib.exec(intel.handle, b"ioctl_read_msr\0", &[0x1B1], &mut msr) {
            if let Some(c) = decode_intel_dts_temp(msr[0], intel.tjmax) {
                out.temps.push(Sensor {
                    key: "pawnio:intel:package".into(),
                    label: "CPU Package".into(),
                    source: "MSR",
                    domain: HardwareDomain::Cpu,
                    device: dev.clone(),
                    value: Some(c),
                    unit: Unit::Celsius,
                    cpu_core: true,
                    hot_spot: false,
                });
            }
        }

        // Per-physical-core DTS temperature (0x19C) + VID (0x198)
        out.physical_core_temps = vec![None; intel.physical_cores];
        for core_idx in 0..intel.physical_cores {
            let logical = core_idx * intel.smt_stride;
            let _ = on_logical_cpu(logical, || {
                let mut val = [0u64; 1];
                if lib.exec(intel.handle, b"ioctl_read_msr\0", &[0x19C], &mut val) {
                    if let Some(c) = decode_intel_dts_temp(val[0], intel.tjmax) {
                        out.physical_core_temps[core_idx] = Some(c);
                        out.temps.push(Sensor {
                            key: format!("pawnio:intel:core:{core_idx:03}"),
                            label: format!("Core #{core_idx}"),
                            source: "MSR",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(c),
                            unit: Unit::Celsius,
                            cpu_core: true,
                            hot_spot: false,
                        });
                    }
                }
                if lib.exec(intel.handle, b"ioctl_read_msr\0", &[0x198], &mut val) {
                    if let Some(v) = decode_intel_vid(val[0]) {
                        out.metrics.push(Sensor {
                            key: format!("pawnio:intel:vid:{core_idx:03}"),
                            label: format!("VID #{core_idx}"),
                            source: "MSR",
                            domain: HardwareDomain::Cpu,
                            device: dev.clone(),
                            value: Some(v),
                            unit: Unit::Volts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }
            });
        }

        // Intel RAPL domains
        if let Some(unit_j) = intel.energy_unit {
            type RaplDomain<'a> = (
                &'static str,
                &'static str,
                u64,
                &'a mut Option<(u32, Instant)>,
            );
            let rapl_domains: [RaplDomain<'_>; 4] = [
                (
                    "pawnio:intel:pwr_pkg",
                    "CPU Package Power",
                    0x611,
                    &mut intel.last_pkg,
                ),
                (
                    "pawnio:intel:pwr_pp0",
                    "CPU Cores Power",
                    0x639,
                    &mut intel.last_pp0,
                ),
                (
                    "pawnio:intel:pwr_pp1",
                    "CPU Graphics Power",
                    0x641,
                    &mut intel.last_pp1,
                ),
                (
                    "pawnio:intel:pwr_dram",
                    "DRAM RAPL Power",
                    0x619,
                    &mut intel.last_dram,
                ),
            ];
            for (key, label, addr, slot) in rapl_domains {
                if lib.exec(intel.handle, b"ioctl_read_msr\0", &[addr], &mut msr) {
                    let raw = msr[0] as u32;
                    if let Some((prev, prev_at)) = *slot {
                        let dt = now.duration_since(prev_at).as_secs_f64();
                        if let Some(w) = decode_rapl_watts(prev, raw, unit_j, dt) {
                            out.metrics.push(Sensor {
                                key: key.into(),
                                label: label.into(),
                                source: "MSR",
                                domain: if addr == 0x619 {
                                    HardwareDomain::Memory
                                } else {
                                    HardwareDomain::Cpu
                                },
                                device: dev.clone(),
                                value: Some(w),
                                unit: Unit::Watts,
                                cpu_core: false,
                                hot_spot: false,
                            });
                        }
                    }
                    *slot = Some((raw, now));
                }
            }
        }
    }

    fn ite_read_reg(lib: &PawnLib, ite: &IteSuperIo, reg: u8) -> Option<u8> {
        let mut out = [0u64; 1];
        if !lib.exec(
            lib_handle_ite(ite),
            b"ioctl_pio_outb\0",
            &[u64::from(ite.addr_port), u64::from(reg)],
            &mut [],
        ) {
            return None;
        }
        if !lib.exec(
            lib_handle_ite(ite),
            b"ioctl_pio_inb\0",
            &[u64::from(ite.data_port)],
            &mut out,
        ) {
            return None;
        }
        // IT8688E does not echo back the address register on read; verify others.
        if ite.chip != IteChip::It8688e {
            let mut verify = [0u64; 1];
            if lib.exec(
                lib_handle_ite(ite),
                b"ioctl_pio_inb\0",
                &[u64::from(ite.addr_port)],
                &mut verify,
            ) && (verify[0] as u8) != reg
            {
                return None;
            }
        }
        Some(out[0] as u8)
    }

    fn lib_handle_ite(ite: &IteSuperIo) -> *mut c_void {
        ite.handle
    }

    fn sample_ite(lib: &PawnLib, ite: &IteSuperIo, out: &mut PawnIoSample) {
        let Some(_guard) = GlobalMutex::lock(r"Global\Access_ISABUS.HTP.Method", 25) else {
            return;
        };
        let (v_cnt, t_cnt, f_cnt) = ite.chip.counts();
        let gain = ite.chip.voltage_gain();
        let dev = format!("{} ({})", ite.board_name, ite.chip.name());

        const VIN_REGS: [u8; 9] = [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28];
        // Gigabyte X570/B550/B450/AORUS IT8688E / IT8686E calibrated divider profile
        const GBT_X570_VOLTS: [(&str, f32); 9] = [
            ("CPU VCORE", 1.0),
            ("+3.3V", (29.4 + 45.3) / 45.3),
            ("+12V", (10.0 + 2.0) / 2.0),
            ("+5V", (15.0 + 10.0) / 10.0),
            ("CPU SoC", 1.0),
            ("VDDP", 1.0),
            ("DRAM", 1.0),
            ("+3V Standby", 2.0),
            ("VBAT", 2.0),
        ];

        for i in 0..v_cnt.min(VIN_REGS.len()) {
            let Some(raw) = ite_read_reg(lib, ite, VIN_REGS[i]) else {
                continue;
            };
            if raw == 0 || raw == 0xFF {
                continue;
            }
            let (label, mult) = if ite.gigabyte_x570_profile {
                GBT_X570_VOLTS[i]
            } else if i == 8 {
                ("VBAT", 2.0)
            } else {
                ("", 1.0)
            };
            let volts = f32::from(raw) * gain * mult;
            if !(0.10..=16.0).contains(&volts) {
                continue;
            }
            let final_label = if label.is_empty() {
                format!("VIN{i}")
            } else {
                label.to_owned()
            };
            out.metrics.push(Sensor {
                key: format!("pawnio:sio:vin{i}"),
                label: final_label,
                source: "Super-I/O",
                domain: HardwareDomain::Motherboard,
                device: dev.clone(),
                value: Some(volts),
                unit: Unit::Volts,
                cpu_core: false,
                hot_spot: false,
            });
        }

        const GBT_TEMPS: [&str; 6] = [
            "System 1",
            "External 1",
            "CPU (Socket)",
            "PCIEX16_1",
            "VRM MOS",
            "PCH / Chipset",
        ];
        for (i, &gbt_label) in GBT_TEMPS.iter().enumerate().take(t_cnt.min(6)) {
            let Some(raw) = ite_read_reg(lib, ite, 0x29 + i as u8) else {
                continue;
            };
            let c = f32::from(raw as i8);
            // Filter open/disconnected NTC channels (0 °C, negative, or 125+ °C saturation)
            if !(1.0..=120.0).contains(&c) {
                continue;
            }
            let label = if ite.gigabyte_board {
                gbt_label.to_owned()
            } else {
                format!("Board Temp #{}", i + 1)
            };
            out.temps.push(Sensor {
                key: format!("pawnio:sio:temp{i}"),
                label,
                source: "Super-I/O",
                domain: HardwareDomain::Motherboard,
                device: dev.clone(),
                value: Some(c),
                unit: Unit::Celsius,
                cpu_core: false,
                hot_spot: false,
            });
        }

        const FAN_LO: [u8; 6] = [0x0D, 0x0E, 0x0F, 0x80, 0x82, 0x4C];
        const FAN_HI: [u8; 6] = [0x18, 0x19, 0x1A, 0x81, 0x83, 0x4D];
        const FAN_LO_ALT: [u8; 6] = [0x0D, 0x0E, 0x0F, 0x80, 0x82, 0x93];
        const FAN_HI_ALT: [u8; 6] = [0x18, 0x19, 0x1A, 0x81, 0x83, 0x94];
        let alt6 = matches!(ite.chip, IteChip::It8665e | IteChip::It8625e);
        for i in 0..f_cnt.min(6) {
            let lo_reg = if alt6 { FAN_LO_ALT[i] } else { FAN_LO[i] };
            let hi_reg = if alt6 { FAN_HI_ALT[i] } else { FAN_HI[i] };
            let (Some(lo), Some(hi)) = (
                ite_read_reg(lib, ite, lo_reg),
                ite_read_reg(lib, ite, hi_reg),
            ) else {
                continue;
            };
            if let Some(rpm) = decode_ite_fan_16bit(lo, hi) {
                out.fans.push(Sensor {
                    key: format!("pawnio:sio:fan{i}"),
                    label: format!("FANIN{}", i + 1),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(rpm),
                    unit: Unit::Rpm,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }

        // Fan PWM duty (%)
        const PWM_EXT: [u8; 6] = [0x63, 0x6B, 0x73, 0x7B, 0xA3, 0xAB];
        const PWM_CTRL: [u8; 6] = [0x15, 0x16, 0x17, 0x7F, 0xA7, 0xAF];
        let pwm_count = f_cnt.min(if ite.chip == IteChip::It8792e { 3 } else { 5 });
        for i in 0..pwm_count {
            let pct = if ite.chip.has_ext_pwm() {
                ite_read_reg(lib, ite, PWM_EXT[i]).map(decode_ite_pwm_pct)
            } else {
                ite_read_reg(lib, ite, PWM_CTRL[i]).and_then(|v| {
                    ((v & 0x80) == 0).then(|| (f32::from(v & 0x7F) * 100.0 / 127.0).round())
                })
            };
            if let Some(p) = pct {
                out.metrics.push(Sensor {
                    key: format!("pawnio:sio:fan_pwm_{i}"),
                    label: format!("FANPWM{i}"),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(p),
                    unit: Unit::Percent,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }
    }

    fn nct_read_reg(lib: &PawnLib, nct: &NctSuperIo, addr: u16) -> Option<u8> {
        let bank = (addr >> 8) as u8;
        let reg = (addr & 0xFF) as u8;
        let mut out = [0u64; 1];
        // Bank select register 0x4E
        let _ = lib.exec(
            nct.handle,
            b"ioctl_pio_outb\0",
            &[u64::from(nct.addr_port), 0x4E],
            &mut [],
        );
        let _ = lib.exec(
            nct.handle,
            b"ioctl_pio_outb\0",
            &[u64::from(nct.data_port), u64::from(bank)],
            &mut [],
        );
        let _ = lib.exec(
            nct.handle,
            b"ioctl_pio_outb\0",
            &[u64::from(nct.addr_port), u64::from(reg)],
            &mut [],
        );
        lib.exec(
            nct.handle,
            b"ioctl_pio_inb\0",
            &[u64::from(nct.data_port)],
            &mut out,
        )
        .then_some(out[0] as u8)
    }

    fn sample_nct(lib: &PawnLib, nct: &NctSuperIo, out: &mut PawnIoSample) {
        let Some(_guard) = GlobalMutex::lock(r"Global\Access_ISABUS.HTP.Method", 25) else {
            return;
        };
        let dev = format!("{} ({})", nct.board_name, nct.chip_name);

        // Standard Nuvoton NCT6779/679x voltage bank 0x480..0x48E (8 mV/LSB, AVCC/3VCC/3VSB/VBAT 2x internal)
        const NCT_VOLTS: [(&str, u16, f32); 9] = [
            ("CPU VCORE", 0x480, 0.008),
            ("VIN1", 0x481, 0.008),
            ("AVCC", 0x482, 0.016),
            ("+3.3V", 0x483, 0.016),
            ("VIN4", 0x484, 0.008),
            ("VIN5", 0x485, 0.008),
            ("VIN6", 0x486, 0.008),
            ("3VSB", 0x487, 0.016),
            ("VBAT", 0x488, 0.016),
        ];
        for (i, &(label, reg, scale)) in NCT_VOLTS.iter().enumerate() {
            let Some(raw) = nct_read_reg(lib, nct, reg) else {
                continue;
            };
            if raw == 0 || raw == 0xFF {
                continue;
            }
            let volts = f32::from(raw) * scale;
            if (0.10..=16.0).contains(&volts) {
                out.metrics.push(Sensor {
                    key: format!("pawnio:sio:nct_vin{i}"),
                    label: label.into(),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(volts),
                    unit: Unit::Volts,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }

        // Standard Nuvoton temperatures
        let temps: &[(&str, u16, u16, i8)] = if nct.modern_bank {
            &[
                ("CPU (Socket)", 0x073, 0x074, 7),
                ("System", 0x075, 0x076, 7),
                ("Aux 0", 0x077, 0x078, 7),
                ("Aux 1", 0x079, 0x07A, 7),
                ("Aux 2", 0x07B, 0x07C, 7),
                ("Aux 3", 0x07D, 0x07E, 7),
            ]
        } else {
            &[
                ("CPU (Socket)", 0x073, 0x074, 7),
                ("System", 0x075, 0x076, 7),
                ("Aux 0", 0x077, 0x078, 7),
                ("Aux 1", 0x079, 0x07A, 7),
                ("Aux 2", 0x07B, 0x07C, 7),
            ]
        };
        for (i, &(label, int_r, half_r, hbit)) in temps.iter().enumerate() {
            let (Some(iv), Some(hv)) = (
                nct_read_reg(lib, nct, int_r),
                nct_read_reg(lib, nct, half_r),
            ) else {
                continue;
            };
            if let Some(c) = decode_nct_temp(iv, hv, hbit) {
                out.temps.push(Sensor {
                    key: format!("pawnio:sio:nct_temp{i}"),
                    label: label.into(),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(c),
                    unit: Unit::Celsius,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }

        // Standard Nuvoton 16-bit RPM registers (0x4C0..0x4CD)
        const NCT_FANS: [u16; 7] = [0x4C0, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA, 0x4CC];
        for (i, &reg) in NCT_FANS.iter().enumerate() {
            let (Some(hi), Some(lo)) =
                (nct_read_reg(lib, nct, reg), nct_read_reg(lib, nct, reg + 1))
            else {
                continue;
            };
            let rpm = (u16::from(hi) << 8) | u16::from(lo);
            if (50..=18_000).contains(&rpm) {
                out.fans.push(Sensor {
                    key: format!("pawnio:sio:nct_fan{i}"),
                    label: format!("FANIN{}", i + 1),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(f32::from(rpm)),
                    unit: Unit::Rpm,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }

        // Nuvoton Fan PWM duty registers (0x001, 0x003, 0x011, 0x013, 0x015, 0x017, 0x019)
        const NCT_PWMS: [u16; 7] = [0x001, 0x003, 0x011, 0x013, 0x015, 0x017, 0x019];
        for (i, &reg) in NCT_PWMS.iter().enumerate() {
            if let Some(raw) = nct_read_reg(lib, nct, reg) {
                out.metrics.push(Sensor {
                    key: format!("pawnio:sio:nct_pwm_{i}"),
                    label: format!("FANPWM{i}"),
                    source: "Super-I/O",
                    domain: HardwareDomain::Motherboard,
                    device: dev.clone(),
                    value: Some(decode_ite_pwm_pct(raw)),
                    unit: Unit::Percent,
                    cpu_core: false,
                    hot_spot: false,
                });
            }
        }
    }

    #[allow(dead_code)]
    fn _ensure_path_import(_: &Path) {}
}

#[cfg(target_os = "windows")]
pub use imp::{is_elevated, relaunch_elevated, Engine};

#[cfg(not(target_os = "windows"))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn relaunch_elevated() -> Result<(), String> {
    Err("UAC elevation is Windows-only.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_amd_zen_tctl_ccd_svi2_vid_and_rapl() {
        // 70.0 °C = 560 * 0.125 -> (560 << 21)
        let raw_70 = 560u32 << 21;
        assert_eq!(
            decode_amd_tctl_tdie(raw_70, "AMD Ryzen 7 3700X"),
            Some(70.0)
        );
        // Range bit 19 (-49 °C): 952 * 0.125 - 49 = 70.0 °C
        let raw_range = (952u32 << 21) | 0x80000;
        assert_eq!(
            decode_amd_tctl_tdie(raw_range, "AMD Ryzen 7 3700X"),
            Some(70.0)
        );
        // 2700X applies -10 °C Tctl offset
        assert_eq!(
            decode_amd_tctl_tdie(raw_70, "AMD Ryzen 7 2700X"),
            Some(60.0)
        );

        // CCD temp: (952 & 0x7FF) | 0x800 -> 70.0 °C
        assert_eq!(decode_amd_ccd_temp(952 | 0x800), Some(70.0));
        assert_eq!(decode_amd_ccd_temp(952), None); // invalid without bit 11

        // AMD VID: 1.550 - 0.00625 * 28 = 1.375 V (matches Ryzen 7 3700X screenshot!)
        let msr_vid = 28u64 << 14;
        assert!((decode_amd_pstate_vid(msr_vid).unwrap() - 1.375).abs() < 0.0005);
        assert!((decode_amd_svi2_voltage(28u32 << 16).unwrap() - 1.375).abs() < 0.0005);

        // AMD RAPL unit shift=16 -> 1/65536 J; delta=3_044_800 in 1.0 s -> 46.46 W
        let unit = decode_rapl_energy_unit(16u64 << 8).unwrap();
        let w = decode_rapl_watts(1_000, 1_000 + 3_044_800, unit, 1.0).unwrap();
        assert!((w - 46.46).abs() < 0.02);
    }

    #[test]
    fn decodes_intel_dts_and_vid() {
        // TjMax = 100, delta = 32 -> 68 °C
        let msr_therm = (1u64 << 31) | (32u64 << 16);
        assert_eq!(decode_intel_dts_temp(msr_therm, 100.0), Some(68.0));
        assert_eq!(decode_intel_dts_temp(32u64 << 16, 100.0), None);
        // VID = 1.250 V -> 10240 << 32
        let msr_perf = 10_240u64 << 32;
        assert!((decode_intel_vid(msr_perf).unwrap() - 1.25).abs() < 0.001);
    }

    #[test]
    fn decodes_ite_16bit_fan_pwm_and_nuvoton_temp() {
        // 2064 RPM on IT8688E: count = 1_350_000 / (2064 * 2) ≈ 327
        let count: u16 = 327;
        let rpm = decode_ite_fan_16bit((count & 0xFF) as u8, (count >> 8) as u8).unwrap();
        assert!((rpm - 2064.2).abs() < 1.0);
        assert_eq!(decode_ite_fan_16bit(0xFF, 0xFF), None);
        assert_eq!(decode_ite_pwm_pct(128), 50.0);
        assert_eq!(decode_ite_pwm_pct(0), 0.0);

        // Nuvoton 64.5 °C
        assert_eq!(decode_nct_temp(64, 0x80, 7), Some(64.5));
        assert_eq!(decode_nct_temp(0x80, 0x00, 7), None);
    }
}
