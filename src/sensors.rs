//! Sensor providers with strict per-hardware domain classification.
//!
//! - **macOS**: Reads AppleSMC directly via IOKit FFI (Intel + Apple Silicon key
//!   sets), revealing per-subsystem temperatures and `F<n>Ac` fan speeds.
//! - **Windows**: Reads ACPI thermal zones from `ROOT\CIMV2` / `ROOT\WMI`,
//!   NVIDIA NVAPI/NVML GPU thermals (including Hot Spot, fan RPM, voltage),
//!   direct Storage IOCTL drive thermals & NVMe SMART logs, PDH live boost
//!   clocks, and optional local telemetry bridges.
//! - **Linux**: Reads `/sys/class/hwmon` directly without root privileges
//!   (Intel/AMD CPU core/die/CCD temps, AMD/NVIDIA/Intel GPU edge/junction/mem
//!   temps, NVMe/SATA drive temps, DIMM temps, board voltages, power draw, fans).
//!
//! Every reading is tagged with its raw provider key, provenance source, and
//! [`HardwareDomain`] so CPU readings stay under CPU, GPU under GPU, storage
//! under Storage, and motherboard under Motherboard.

#[cfg(any(target_os = "windows", test))]
pub mod amd_gpu;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub mod cpuid;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod hwinfo;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod lhm;
pub mod nvapi;
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub mod nvml;
pub mod pawnio;
#[cfg(target_os = "windows")]
pub mod win_perf;
pub mod win_storage;
#[cfg(target_os = "windows")]
mod win_wmi;

use serde::{Deserialize, Serialize};

/// Hardware subsystem that owns a sensor reading.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum HardwareDomain {
    Cpu,
    Gpu,
    Memory,
    Storage,
    Motherboard,
    Battery,
    Network,
    #[default]
    Other,
}

impl HardwareDomain {
    pub const ALL: [Self; 8] = [
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Storage,
        Self::Motherboard,
        Self::Battery,
        Self::Network,
        Self::Other,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Memory => "Memory",
            Self::Storage => "Storage",
            Self::Motherboard => "Motherboard",
            Self::Battery => "Battery",
            Self::Network => "Network",
            Self::Other => "System",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExternalThermals {
    #[default]
    Disabled,
    Unavailable,
    Connected,
}

/// Live status of the optional WHQL-signed PawnIO kernel telemetry engine on Windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PawnIoStatus {
    /// Not applicable on this OS (macOS uses AppleSMC, Linux uses hwmon directly).
    #[default]
    NotApplicable,
    /// `PawnIOLib.dll` is not installed on this Windows machine.
    NotInstalled,
    /// `PawnIOLib.dll` is installed, but the process is not elevated (needs standard UAC Run as Administrator).
    NeedsElevation,
    /// PawnIO driver opened, but signed hardware modules (`AMDFamily17.bin` / `IntelMSR.bin` / `LpcIO.bin`) were not found.
    MissingModules,
    /// Actively reading hardware MSR/SMN and/or Super-I/O registers through PawnIO.
    Active {
        cpu_backend: &'static str,
        superio_chip: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Celsius,
    Rpm,
    Volts,
    Watts,
    Mhz,
    Percent,
    /// Binary hardware limit / throttle status (`0` = Clear, `1` = Active).
    Flag,
}

impl Unit {
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Rpm => "RPM",
            Self::Volts => "V",
            Self::Watts => "W",
            Self::Mhz => "MHz",
            Self::Percent => "%",
            Self::Flag => "flag",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sensor {
    /// Raw provider key, shown so an unfamiliar sensor is still traceable.
    pub key: String,
    pub label: String,
    /// Short neutral provenance tag (e.g. `SMC`, `ACPI`, `hwmon`, `NVML`, `NVAPI`, `NVMe`, `Sensor Bus`, `Local Feed`).
    pub source: &'static str,
    /// Hardware subsystem owning this reading.
    pub domain: HardwareDomain,
    /// Parent hardware device name (e.g. GPU model, drive model, board name).
    pub device: String,
    pub value: Option<f32>,
    pub unit: Unit,
    /// Identified as an individual CPU core or die thermal channel.
    pub cpu_core: bool,
    /// Identified as a junction / hot spot thermal channel.
    pub hot_spot: bool,
}

#[derive(Default, Debug)]
pub struct Readings {
    pub temps: Vec<Sensor>,
    pub fans: Vec<Sensor>,
    pub metrics: Vec<Sensor>,
    #[cfg(target_os = "linux")]
    core_temps: std::collections::HashMap<(u32, u32), Option<f32>>,
}

/// Deterministic hardware-domain classifier using device path, device name, label, and key.
pub fn classify_domain(device: &str, label: &str, key: &str) -> HardwareDomain {
    let dev = device.to_ascii_lowercase();
    let lbl = label.to_ascii_lowercase();
    let k = key.to_ascii_lowercase();

    // 1. Explicit device path / provider prefixes (highest precision)
    if k.starts_with("nvml:") || k.starts_with("nvapi:") || k.contains("/gpu-") {
        return HardwareDomain::Gpu;
    }
    if k.starts_with("nvme:")
        || k.starts_with("storage:")
        || k.contains("/nvme/")
        || k.contains("/hdd/")
        || k.contains("/ssd/")
    {
        return HardwareDomain::Storage;
    }
    if k.contains("/intelcpu/") || k.contains("/amdcpu/") || k.starts_with("cpu:") {
        return HardwareDomain::Cpu;
    }
    if k.contains("/ram/") || k.contains("/memory/") {
        return HardwareDomain::Memory;
    }
    if k.contains("/lpc/")
        || k.contains("/mainboard/")
        || k.contains("/motherboard/")
        || k.starts_with("\\_tz")
        || k.starts_with("acpi\\")
    {
        return HardwareDomain::Motherboard;
    }
    if k.contains("/battery/") {
        return HardwareDomain::Battery;
    }
    if k.contains("/nic/") {
        return HardwareDomain::Network;
    }

    // 2. Device name classification
    if dev.starts_with("cpu [#")
        || dev.contains("ryzen")
        || dev.contains("epyc")
        || dev.contains("threadripper")
        || dev.contains("athlon")
        || dev.contains("intel core")
        || dev.contains("intel(r) core")
        || dev.contains("xeon")
        || dev.contains("pentium")
        || dev.contains("celeron")
        || dev.contains("intel cpu")
        || dev.contains("amd cpu")
        || dev == "cpu"
    {
        return HardwareDomain::Cpu;
    }
    if dev.starts_with("gpu [#")
        || dev.contains("geforce")
        || dev.contains("radeon")
        || dev.contains("quadro")
        || dev.contains("nvidia")
        || dev.contains("rtx ")
        || dev.contains("gtx ")
        || dev.contains("intel arc")
        || dev.contains("uhd graphics")
        || dev.contains("iris")
        || dev.contains("amd gpu")
        || dev.contains("nvidia gpu")
        || dev == "gpu"
    {
        return HardwareDomain::Gpu;
    }
    if dev.contains("s.m.a.r.t.")
        || dev.contains("nvme")
        || dev.contains("ssd")
        || dev.contains("hdd")
        || dev.contains("sata drive")
        || dev.contains("drive ")
        || dev.contains("samsung 9")
        || dev.contains("samsung 8")
        || dev.contains("crucial")
        || dev.contains("mx500")
        || dev.contains("bx500")
        || dev.contains("sx8200")
        || dev.contains("wdc ")
        || dev.contains("wd_black")
        || dev.contains("seagate")
        || dev.contains("kioxia")
        || dev.contains("sabrent")
        || dev.contains("solidigm")
    {
        return HardwareDomain::Storage;
    }
    if dev.contains("dimm")
        || dev.contains("ddr3")
        || dev.contains("ddr4")
        || dev.contains("ddr5")
        || dev.contains("lpddr")
        || dev.contains("memory")
        || dev.contains("ram")
        || dev.contains("spd")
    {
        return HardwareDomain::Memory;
    }
    if dev.contains("battery") || dev.starts_with("bat") {
        return HardwareDomain::Battery;
    }
    if dev.contains("wi-fi")
        || dev.contains("wifi")
        || dev.contains("ethernet")
        || dev.contains("network")
        || dev.contains("wlan")
        || dev.contains("iwlwifi")
    {
        return HardwareDomain::Network;
    }
    if dev.contains("motherboard")
        || dev.contains("mainboard")
        || dev.contains("board")
        || dev.contains("chipset")
        || dev.contains("nuvoton")
        || dev.contains("ite ")
        || dev.contains("super-i/o")
        || dev.contains("acpi")
        || dev.contains("asus")
        || dev.contains("gigabyte")
        || dev.contains("msi ")
        || dev.contains("asrock")
    {
        return HardwareDomain::Motherboard;
    }

    // 3. Label fallback
    if lbl.contains("gpu")
        || lbl.contains("vram")
        || lbl.contains("hot spot")
        || lbl.contains("hotspot")
        || lbl.contains("junction")
    {
        return HardwareDomain::Gpu;
    }
    if lbl.contains("cpu")
        || lbl.contains("tctl")
        || lbl.contains("tdie")
        || lbl.contains("ccd")
        || lbl.contains("p-core")
        || lbl.contains("e-core")
        || lbl.starts_with("core #")
        || lbl.starts_with("core ")
        || lbl.contains("package")
    {
        return HardwareDomain::Cpu;
    }
    if lbl.contains("nvme")
        || lbl.contains("ssd")
        || lbl.contains("hdd")
        || lbl.contains("drive")
        || lbl.contains("nand")
    {
        return HardwareDomain::Storage;
    }
    if lbl.contains("dimm") || lbl.contains("dram") || lbl.contains("memory") || lbl.contains("spd")
    {
        return HardwareDomain::Memory;
    }
    if lbl.contains("battery") {
        return HardwareDomain::Battery;
    }
    if lbl.contains("wi-fi") || lbl.contains("wireless") || lbl.contains("nic") {
        return HardwareDomain::Network;
    }
    if lbl.contains("acpi")
        || lbl.contains("pch")
        || lbl.contains("chipset")
        || lbl.contains("vrm")
        || lbl.contains("mos")
        || lbl.contains("motherboard")
        || lbl.contains("mainboard")
        || lbl.contains("ambient")
        || lbl.contains("chassis")
        || lbl.contains("system")
        || lbl.contains("northbridge")
        || lbl.contains("heatsink")
    {
        return HardwareDomain::Motherboard;
    }

    HardwareDomain::Other
}

/// Returns true if a sensor label represents a Hot Spot / Junction sensor.
pub fn is_hotspot_label(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    lower.contains("hot spot") || lower.contains("hotspot") || lower.contains("junction")
}

pub struct Reader {
    #[cfg(target_os = "macos")]
    inner: mac::Smc,
    #[cfg(target_os = "macos")]
    keys: Vec<KeyEntry>,
    #[cfg(target_os = "windows")]
    inner: win::Wmi,
    #[cfg(target_os = "linux")]
    inner: linux::Hwmon,
}

/// Opens the platform sensor provider, if one is available to an unprivileged app.
pub fn open() -> Option<Reader> {
    #[cfg(target_os = "macos")]
    {
        let mut smc = mac::Smc::open()?;
        // A wrong count means the connection answered but not with SMC data, so
        // refuse to interpret the rest rather than decode garbage later.
        let count = smc.read_number("#KEY")?;
        if !(50.0..=5000.0).contains(&count) {
            return None;
        }
        let keys = enumerate(&mut smc, count as usize);
        if keys.is_empty() {
            return None;
        }
        Some(Reader { inner: smc, keys })
    }
    #[cfg(target_os = "windows")]
    {
        win::Wmi::open().map(|inner| Reader { inner })
    }
    #[cfg(target_os = "linux")]
    {
        linux::Hwmon::open().map(|inner| Reader { inner })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

impl Reader {
    pub fn core_temperatures(
        &self,
        readings: &Readings,
        cpus: &[sysinfo::Cpu],
    ) -> Vec<Option<f32>> {
        #[cfg(target_os = "linux")]
        {
            self.inner.core_temperatures(readings, cpus)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (readings, cpus);
            Vec::new()
        }
    }

    pub fn readings(&mut self) -> Readings {
        #[cfg(target_os = "windows")]
        {
            self.inner.readings()
        }
        #[cfg(target_os = "linux")]
        {
            self.inner.readings()
        }
        #[cfg(target_os = "macos")]
        {
            let mut out = Readings::default();
            for entry in &self.keys {
                let Some(value) = self.inner.read_number(&entry.key) else {
                    continue;
                };
                let plausible = match entry.unit {
                    Unit::Celsius => (-20.0..=150.0).contains(&value),
                    Unit::Rpm => (0.0..=20_000.0).contains(&value),
                    _ => false,
                };
                if !plausible {
                    continue;
                }
                let domain = smc_domain(&entry.key, entry.unit);
                let sensor = Sensor {
                    key: entry.key.clone(),
                    label: entry.label.clone(),
                    source: "SMC",
                    domain,
                    device: domain.label().to_owned(),
                    value: Some(value as f32),
                    unit: entry.unit,
                    cpu_core: entry.unit == Unit::Celsius && apple_core_key(&entry.key),
                    hot_spot: false,
                };
                match entry.unit {
                    Unit::Celsius => out.temps.push(sensor),
                    Unit::Rpm => out.fans.push(sensor),
                    _ => out.metrics.push(sensor),
                }
            }
            #[cfg(target_arch = "x86_64")]
            suppress_unavailable_intel_cpu_smc_zeros(&mut out.temps);
            out.temps.sort_by(|a, b| a.key.cmp(&b.key));
            out.fans.sort_by(|a, b| a.key.cmp(&b.key));
            out
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Readings::default()
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn apple_core_key(key: &str) -> bool {
    matches!(key.as_bytes(), [b'T', b'p' | b'e', a, b] if a.is_ascii_digit() && b.is_ascii_digit())
}

#[cfg(any(target_os = "macos", test))]
fn smc_domain(key: &str, unit: Unit) -> HardwareDomain {
    if unit == Unit::Rpm {
        return HardwareDomain::Motherboard;
    }
    match key.get(..2) {
        Some("TC" | "Tp" | "Te" | "TD") => HardwareDomain::Cpu,
        Some("TG" | "Tg") => HardwareDomain::Gpu,
        Some("Tm" | "TM") => HardwareDomain::Memory,
        Some("TR") => HardwareDomain::Storage,
        Some("TB") => HardwareDomain::Battery,
        Some("TW") => HardwareDomain::Network,
        Some("TA" | "TN" | "TH" | "TV" | "TP" | "TI" | "Ts" | "TL" | "Tf") => {
            HardwareDomain::Motherboard
        }
        _ => HardwareDomain::Other,
    }
}

/// On affected Intel AppleSMC hardware, TC0G and TC0J can return a successful
/// all-zero payload next to a warm CPU reading. Keep the channels visible but
/// treat those placeholders as unavailable. Do not generalize to other
/// sensor keys, cold systems, or stopped fans.
#[cfg(any(all(target_os = "macos", target_arch = "x86_64"), test))]
fn suppress_unavailable_intel_cpu_smc_zeros(temps: &mut [Sensor]) {
    if !temps.iter().any(|sensor| {
        sensor.domain == HardwareDomain::Cpu
            && !matches!(sensor.key.as_str(), "TC0G" | "TC0J")
            && sensor.value.is_some_and(|value| value >= 20.0)
    }) {
        return;
    }
    for sensor in temps {
        if matches!(sensor.key.as_str(), "TC0G" | "TC0J") && sensor.value == Some(0.0) {
            sensor.value = None;
        }
    }
}

/// `MSAcpi_ThermalZoneTemperature` reports tenths of a degree Kelvin.
#[cfg(any(target_os = "windows", test))]
fn tenths_kelvin_to_celsius(raw: u32) -> f32 {
    raw as f32 / 10.0 - 273.15
}

/// The `Thermal Zone Information` performance counter's plain value is kelvin.
#[cfg(test)]
fn kelvin_to_celsius(raw: u32) -> f32 {
    raw as f32 - 273.15
}

/// `ACPI\ThermalZone\TZ01_0` is shown as `ACPI zone TZ01`; the raw instance
/// name stays as the tooltip key. Performance-counter instances are named
/// `\_TZ.TZ01`, so both separators are handled.
#[cfg(any(target_os = "windows", test))]
fn thermal_zone_label(instance_name: &str) -> String {
    let leaf = instance_name
        .rsplit(['\\', '.'])
        .next()
        .unwrap_or(instance_name);
    let zone = leaf.split('_').next().unwrap_or(leaf);
    if zone.is_empty() {
        instance_name.to_owned()
    } else {
        format!("ACPI zone {zone}")
    }
}

/// Parse a Linux `hwmon` `temp*_input` value (millidegrees Celsius) into Celsius.
#[cfg(any(target_os = "linux", test))]
fn parse_hwmon_millidegrees(text: &str) -> Option<f32> {
    let milli: i64 = text.trim().parse().ok()?;
    let celsius = milli as f32 / 1000.0;
    (-20.0..=150.0).contains(&celsius).then_some(celsius)
}

/// Parse a Linux `hwmon` `fan*_input` value (RPM).
#[cfg(any(target_os = "linux", test))]
fn parse_hwmon_rpm(text: &str) -> Option<f32> {
    let rpm: f32 = text.trim().parse().ok()?;
    (0.0..=20_000.0).contains(&rpm).then_some(rpm)
}

/// Parse a Linux `hwmon` `in*_input` value (millivolts -> Volts).
#[cfg(any(target_os = "linux", test))]
fn parse_hwmon_millivolts(text: &str) -> Option<f32> {
    let mv: i64 = text.trim().parse().ok()?;
    let volts = mv as f32 / 1000.0;
    (0.0..=25.0).contains(&volts).then_some(volts)
}

/// Parse a Linux `hwmon` `power*_average` / `power*_input` value (microwatts -> Watts).
#[cfg(any(target_os = "linux", test))]
fn parse_hwmon_microwatts(text: &str) -> Option<f32> {
    let uw: i64 = text.trim().parse().ok()?;
    let watts = uw as f32 / 1_000_000.0;
    (0.0..=2000.0).contains(&watts).then_some(watts)
}

/// Friendly chip label for common Linux `hwmon` drivers.
#[cfg(any(target_os = "linux", test))]
fn hwmon_chip_label(driver: &str) -> &str {
    let d = driver.trim();
    match d {
        "coretemp" => "Intel CPU",
        "k10temp" | "zenpower" | "zenpower3" => "AMD CPU",
        "amdgpu" | "radeon" => "AMD GPU",
        "nouveau" => "NVIDIA GPU",
        "i915" | "xe" => "Intel GPU",
        "nvme" => "NVMe SSD",
        "drivetemp" => "SATA Drive",
        "spd5118" | "jc42" => "Memory DIMM",
        "iwlwifi_1" | "iwlwifi" => "Wi-Fi",
        "acpitz" => "ACPI Thermal",
        "BAT0" | "BAT1" => "Battery",
        "asus_ec_sensors" | "asus-ec-sensors" => "ASUS EC",
        "dell_smm" => "Dell SMM",
        "thinkpad" => "ThinkPad EC",
        "applesmc" => "Apple SMC",
        "corsaircpro" | "corsairpsu" => "Corsair",
        other if other.starts_with("nct67") => "Nuvoton Super-I/O",
        other if other.starts_with("it87") || other.starts_with("it86") => "ITE Super-I/O",
        other => other,
    }
}

#[cfg(any(target_os = "linux", test))]
fn hwmon_chip_domain(driver: &str) -> HardwareDomain {
    let d = driver.trim();
    match d {
        "coretemp" | "k10temp" | "zenpower" | "zenpower3" | "amd_energy" => HardwareDomain::Cpu,
        "amdgpu" | "radeon" | "nouveau" | "i915" | "xe" => HardwareDomain::Gpu,
        "nvme" | "drivetemp" => HardwareDomain::Storage,
        "spd5118" | "jc42" => HardwareDomain::Memory,
        "iwlwifi_1" | "iwlwifi" => HardwareDomain::Network,
        "BAT0" | "BAT1" => HardwareDomain::Battery,
        "acpitz" | "asus_ec_sensors" | "asus-ec-sensors" | "dell_smm" | "thinkpad" => {
            HardwareDomain::Motherboard
        }
        other
            if other.starts_with("nct67")
                || other.starts_with("it87")
                || other.starts_with("it86") =>
        {
            HardwareDomain::Motherboard
        }
        _ => HardwareDomain::Other,
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{
        hwmon_chip_domain, hwmon_chip_label, is_hotspot_label, parse_hwmon_microwatts,
        parse_hwmon_millidegrees, parse_hwmon_millivolts, parse_hwmon_rpm, HardwareDomain,
        Readings, Sensor, Unit,
    };
    use std::{
        collections::HashMap,
        fs,
        path::{Path, PathBuf},
    };

    struct HwmonEntry {
        key: String,
        label: String,
        device: String,
        domain: HardwareDomain,
        input_path: PathBuf,
        unit: Unit,
        physical_core: Option<(u32, u32)>,
        cpu_core_channel: bool,
        hot_spot: bool,
    }

    pub struct Hwmon {
        entries: Vec<HwmonEntry>,
        topology: HashMap<String, (u32, u32)>,
    }

    impl Hwmon {
        pub fn open() -> Option<Hwmon> {
            let root = Path::new("/sys/class/hwmon");
            let mut entries = Vec::new();
            let dirs = fs::read_dir(root).ok()?;
            for dir in dirs.flatten() {
                let path = dir.path();
                let dir_name = dir.file_name().to_string_lossy().into_owned();
                let chip = fs::read_to_string(path.join("name"))
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_else(|_| dir_name.clone());
                let chip_friendly = hwmon_chip_label(&chip).to_owned();
                let domain = hwmon_chip_domain(&chip);
                let package = (chip == "coretemp")
                    .then(|| number_label(&path.join("temp1_label"), "Package id "))
                    .flatten();
                let Ok(files) = fs::read_dir(&path) else {
                    continue;
                };
                for file in files.flatten() {
                    let fname = file.file_name().to_string_lossy().into_owned();
                    let (stem, unit) = if let Some(stem) = fname.strip_suffix("_input") {
                        let unit = if stem.starts_with("temp") {
                            Unit::Celsius
                        } else if stem.starts_with("fan") {
                            Unit::Rpm
                        } else if stem.starts_with("in") {
                            Unit::Volts
                        } else if stem.starts_with("power") {
                            Unit::Watts
                        } else {
                            continue;
                        };
                        (stem, unit)
                    } else if let Some(stem) = fname.strip_suffix("_average") {
                        if stem.starts_with("power") {
                            (stem, Unit::Watts)
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    };
                    let label_path = path.join(format!("{stem}_label"));
                    let sub_label = fs::read_to_string(label_path)
                        .ok()
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    let physical_core = package.zip(
                        sub_label
                            .as_deref()
                            .and_then(|label| label.strip_prefix("Core "))
                            .and_then(|n| n.parse().ok()),
                    );
                    let amd_die_core =
                        matches!(chip.as_str(), "k10temp" | "zenpower" | "zenpower3")
                            && unit == Unit::Celsius
                            && sub_label.as_deref().is_some_and(|l| {
                                let low = l.to_ascii_lowercase();
                                low.starts_with("tccd") || low == "tdie" || low == "tctl"
                            });
                    let hot_spot =
                        unit == Unit::Celsius && sub_label.as_deref().is_some_and(is_hotspot_label);
                    let label = match sub_label {
                        Some(sub) => format!("{chip_friendly} · {sub}"),
                        None => format!("{chip_friendly} ({stem})"),
                    };
                    entries.push(HwmonEntry {
                        key: format!("{dir_name}:{chip}:{stem}"),
                        label,
                        device: chip_friendly.clone(),
                        domain,
                        input_path: file.path(),
                        unit,
                        physical_core,
                        cpu_core_channel: physical_core.is_some() || amd_die_core,
                        hot_spot,
                    });
                }
            }
            if entries.is_empty() {
                return None;
            }
            entries.sort_by(|a, b| a.key.cmp(&b.key));
            entries.dedup_by(|a, b| a.key == b.key);
            let topology = if entries.iter().any(|entry| entry.physical_core.is_some()) {
                cpu_topology(Path::new("/sys/devices/system/cpu"))
            } else {
                HashMap::new()
            };
            Some(Hwmon { entries, topology })
        }

        pub fn core_temperatures(
            &self,
            readings: &Readings,
            cpus: &[sysinfo::Cpu],
        ) -> Vec<Option<f32>> {
            if readings.core_temps.is_empty() {
                return Vec::new();
            }
            cpus.iter()
                .map(|cpu| {
                    let ids = self.topology.get(cpu.name())?;
                    readings.core_temps.get(ids).copied().flatten()
                })
                .collect()
        }

        pub fn readings(&mut self) -> Readings {
            let mut out = Readings::default();
            for entry in &self.entries {
                let Ok(raw) = fs::read_to_string(&entry.input_path) else {
                    continue;
                };
                let value = match entry.unit {
                    Unit::Celsius => parse_hwmon_millidegrees(&raw),
                    Unit::Rpm => parse_hwmon_rpm(&raw),
                    Unit::Volts => parse_hwmon_millivolts(&raw),
                    Unit::Watts => parse_hwmon_microwatts(&raw),
                    _ => None,
                };
                let Some(value) = value else {
                    continue;
                };
                if let Some(ids) = entry.physical_core {
                    out.core_temps
                        .entry(ids)
                        .and_modify(|value| *value = None)
                        .or_insert(Some(value));
                }
                let sensor = Sensor {
                    key: entry.key.clone(),
                    label: entry.label.clone(),
                    source: "hwmon",
                    domain: entry.domain,
                    device: entry.device.clone(),
                    value: Some(value),
                    unit: entry.unit,
                    cpu_core: entry.cpu_core_channel,
                    hot_spot: entry.hot_spot,
                };
                match entry.unit {
                    Unit::Celsius => out.temps.push(sensor),
                    Unit::Rpm => out.fans.push(sensor),
                    _ => out.metrics.push(sensor),
                }
            }
            out
        }
    }

    fn number_label(path: &Path, prefix: &str) -> Option<u32> {
        fs::read_to_string(path)
            .ok()?
            .trim()
            .strip_prefix(prefix)?
            .parse()
            .ok()
    }

    fn cpu_topology(root: &Path) -> HashMap<String, (u32, u32)> {
        let Ok(dirs) = fs::read_dir(root) else {
            return HashMap::new();
        };
        dirs.flatten()
            .filter_map(|dir| {
                let name = dir.file_name().into_string().ok()?;
                name.strip_prefix("cpu")?.parse::<u32>().ok()?;
                let topology = dir.path().join("topology");
                Some((
                    name,
                    (
                        number_label(&topology.join("physical_package_id"), "")?,
                        number_label(&topology.join("core_id"), "")?,
                    ),
                ))
            })
            .collect()
    }
}

/// Windows exposes firmware ACPI thermal zones through `MSAcpi_ThermalZoneTemperature`
/// (elevated) and the `Thermal Zone Information` PDH performance counter (standard user).
/// These belong to the Motherboard/ACPI firmware domain, not individual CPU cores.
#[cfg(target_os = "windows")]
mod win {
    use super::{
        tenths_kelvin_to_celsius, thermal_zone_label, win_perf::AcpiThermalReader,
        win_wmi::WmiNamespace, HardwareDomain, Readings, Sensor, Unit,
    };

    pub struct Wmi {
        acpi: Option<WmiNamespace>,
        pdh: Option<AcpiThermalReader>,
        bridge: Option<WmiNamespace>,
    }

    impl Wmi {
        pub fn open() -> Option<Wmi> {
            let acpi = WmiNamespace::connect("ROOT\\WMI").filter(|c| {
                matches!(
                    c.query("SELECT InstanceName, CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                    Some(rows) if !rows.is_empty()
                )
            });
            let pdh = AcpiThermalReader::open();
            let bridge = ["ROOT\\LibreHardwareMonitor", "ROOT\\OpenHardwareMonitor"]
                .into_iter()
                .find_map(|ns| {
                    WmiNamespace::connect(ns).filter(|c| {
                        matches!(
                            c.query("SELECT Identifier FROM Sensor"),
                            Some(rows) if !rows.is_empty()
                        )
                    })
                });
            (acpi.is_some() || pdh.is_some() || bridge.is_some()).then_some(Wmi {
                acpi,
                pdh,
                bridge,
            })
        }

        pub fn readings(&mut self) -> Readings {
            let mut out = Readings::default();
            if let Some(connection) = &self.acpi {
                if let Some(zones) = connection.query(
                    "SELECT InstanceName, CurrentTemperature FROM MSAcpi_ThermalZoneTemperature",
                ) {
                    for row in zones {
                        let (Some(instance_name), Some(raw)) =
                            (row.string("InstanceName"), row.u32("CurrentTemperature"))
                        else {
                            continue;
                        };
                        push_temp(&mut out, instance_name, tenths_kelvin_to_celsius(raw));
                    }
                }
            }
            if out.temps.is_empty() {
                if let Some(pdh) = self.pdh.as_mut() {
                    for (name, celsius) in pdh.sample() {
                        push_temp(&mut out, name, celsius);
                    }
                }
            }
            if let Some(connection) = &self.bridge {
                let hw_names: std::collections::HashMap<String, String> = connection
                    .query("SELECT Identifier, Name FROM Hardware")
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|row| Some((row.string("Identifier")?, row.string("Name")?)))
                    .collect();
                if let Some(rows) = connection
                    .query("SELECT Identifier, Name, Parent, SensorType, Value FROM Sensor")
                {
                    for row in rows {
                        let (Some(identifier), Some(name), Some(parent), Some(sensor_type)) = (
                            row.string("Identifier"),
                            row.string("Name"),
                            row.string("Parent"),
                            row.string("SensorType"),
                        ) else {
                            continue;
                        };
                        let unit = match sensor_type.as_str() {
                            "Temperature" => Unit::Celsius,
                            "Fan" => Unit::Rpm,
                            "Voltage" => Unit::Volts,
                            "Power" => Unit::Watts,
                            "Clock" => Unit::Mhz,
                            "Load" | "Control" => Unit::Percent,
                            _ => continue,
                        };
                        let lower_name = name.to_ascii_lowercase();
                        if lower_name.contains("distance to tjmax") {
                            continue;
                        }
                        let value = row.f32("Value").filter(|v| {
                            v.is_finite()
                                && match unit {
                                    Unit::Celsius => (-20.0..=150.0).contains(v),
                                    Unit::Rpm => (0.0..=20_000.0).contains(v),
                                    Unit::Volts => (0.0..=25.0).contains(v),
                                    Unit::Watts => (0.0..=2_000.0).contains(v),
                                    Unit::Mhz => (0.0..=12_000.0).contains(v),
                                    Unit::Percent => (0.0..=100.0).contains(v),
                                    Unit::Flag => (0.0..=1.0).contains(v),
                                }
                        });
                        let device = hw_names.get(&parent).cloned().unwrap_or(parent);
                        let key = format!("wmi-bus:{identifier}");
                        let domain = super::classify_domain(&device, &name, &identifier);
                        let cpu_core = unit == Unit::Celsius
                            && domain == HardwareDomain::Cpu
                            && super::lhm::is_cpu_core_channel(&identifier, &name);
                        let hot_spot = unit == Unit::Celsius && super::is_hotspot_label(&name);
                        let sensor = Sensor {
                            key,
                            label: name,
                            source: "Sensor Bus",
                            domain,
                            device,
                            value,
                            unit,
                            cpu_core,
                            hot_spot,
                        };
                        match unit {
                            Unit::Celsius => out.temps.push(sensor),
                            Unit::Rpm => out.fans.push(sensor),
                            _ => out.metrics.push(sensor),
                        }
                    }
                }
            }
            out.temps.sort_by(|a, b| a.key.cmp(&b.key));
            out.fans.sort_by(|a, b| a.key.cmp(&b.key));
            out
        }
    }

    fn push_temp(out: &mut Readings, instance_name: String, celsius: f32) {
        if !(-20.0..=150.0).contains(&celsius) {
            return;
        }
        out.temps.push(Sensor {
            label: thermal_zone_label(&instance_name),
            key: instance_name,
            source: "ACPI",
            domain: HardwareDomain::Motherboard,
            device: "ACPI Firmware".into(),
            value: Some(celsius),
            unit: Unit::Celsius,
            cpu_core: false,
            hot_spot: false,
        });
    }
}

#[cfg(target_os = "macos")]
struct KeyEntry {
    key: String,
    label: String,
    unit: Unit,
}

/// Reads every key the SMC exposes and keeps the temperature and fan ones.
/// Supports both Intel (`sp78` / `fpe2`) and Apple Silicon (`flt ` / `sp78`)
/// SMC encodings.
#[cfg(target_os = "macos")]
fn enumerate(smc: &mut mac::Smc, count: usize) -> Vec<KeyEntry> {
    let mut found = Vec::new();
    for index in 0..count.min(3000) {
        let Some(key) = smc.key_at(index) else {
            continue;
        };
        let Some((kind, size)) = smc.key_info(&key) else {
            continue;
        };
        let unit = match (kind.as_str(), key.as_str()) {
            ("sp78", _) if key.starts_with('T') => Unit::Celsius,
            ("fpe2", _) if is_fan_key(&key) => Unit::Rpm,
            ("flt ", _) if is_fan_key(&key) => Unit::Rpm,
            ("flt ", _) if key.starts_with('T') => Unit::Celsius,
            _ => continue,
        };
        if size != 2 && !(kind == "flt " && size == 4) {
            continue;
        }
        found.push(KeyEntry {
            label: label_for(&key, unit),
            key,
            unit,
        });
    }
    found
}

#[cfg(target_os = "macos")]
fn is_fan_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    bytes.len() == 4
        && bytes[0] == b'F'
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'A'
        && bytes[3] == b'c'
}

/// SMC keys are four characters: the first two identify the subsystem.
pub fn label_for(key: &str, unit: Unit) -> String {
    if unit == Unit::Rpm {
        let number = key.as_bytes().get(1).copied().unwrap_or(b'0');
        return format!("Fan {}", number.saturating_sub(b'0'));
    }
    let prefix = match key.get(..2) {
        Some(p) => p,
        None => return key.to_owned(),
    };
    let area = match prefix {
        "TC" => "CPU",
        "Tp" => "CPU P-core",
        "Te" => "CPU E-core",
        "TG" | "Tg" => "GPU",
        "TB" => "Battery",
        "TA" => "Ambient",
        "Tm" | "TM" => "Memory",
        "TN" => "Northbridge",
        "TH" => "Heatsink",
        "TR" => "Storage NAND",
        "Ts" => "Palm rest",
        "TP" => "Power supply",
        "TW" => "Wireless",
        "TI" => "Thunderbolt",
        "Tf" => "Fan",
        "TL" => "Display",
        "TV" => "VRM",
        "TD" => "SoC die",
        _ => return key.to_owned(),
    };
    let suffix = key.chars().last().unwrap_or('0');
    format!("{area} ({suffix})")
}

#[cfg(target_os = "macos")]
mod mac {
    use std::os::raw::{c_char, c_int, c_void};

    const KERNEL_INDEX_SMC: u32 = 2;
    const CMD_READ_BYTES: u8 = 5;
    const CMD_READ_INDEX: u8 = 8;
    const CMD_READ_KEYINFO: u8 = 9;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Vers {
        major: u8,
        minor: u8,
        build: u8,
        reserved: u8,
        release: u16,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PLimit {
        version: u16,
        length: u16,
        cpu_plimit: u32,
        gpu_plimit: u32,
        mem_plimit: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct KeyInfo {
        data_size: u32,
        data_type: u32,
        data_attributes: u8,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct KeyData {
        key: u32,
        vers: Vers,
        p_limit: PLimit,
        key_info: KeyInfo,
        result: u8,
        status: u8,
        data8: u8,
        data32: u32,
        bytes: [u8; 32],
    }

    const STRUCT_SIZE: usize = std::mem::size_of::<KeyData>();

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IOServiceOpen(service: u32, owning_task: u32, kind: u32, connection: *mut u32) -> c_int;
        fn IOServiceClose(connection: u32) -> c_int;
        fn IOConnectCallStructMethod(
            connection: u32,
            selector: u32,
            input: *const c_void,
            input_size: usize,
            output: *mut c_void,
            output_size: *mut usize,
        ) -> c_int;
        fn mach_task_self() -> u32;
    }

    pub struct Smc {
        connection: u32,
    }

    impl Smc {
        pub fn open() -> Option<Smc> {
            unsafe {
                let matching = IOServiceMatching(c"AppleSMC".as_ptr());
                if matching.is_null() {
                    return None;
                }
                let service = IOServiceGetMatchingService(0, matching);
                if service == 0 {
                    return None;
                }
                let mut connection = 0u32;
                if IOServiceOpen(service, mach_task_self(), 0, &mut connection) != 0 {
                    return None;
                }
                Some(Smc { connection })
            }
        }

        fn call(&self, input: KeyData) -> Option<KeyData> {
            let mut output = KeyData::default();
            let mut size = STRUCT_SIZE;
            let result = unsafe {
                IOConnectCallStructMethod(
                    self.connection,
                    KERNEL_INDEX_SMC,
                    &input as *const KeyData as *const c_void,
                    STRUCT_SIZE,
                    &mut output as *mut KeyData as *mut c_void,
                    &mut size,
                )
            };
            (result == 0).then_some(output)
        }

        pub fn key_at(&mut self, index: usize) -> Option<String> {
            let input = KeyData {
                data8: CMD_READ_INDEX,
                data32: index as u32,
                ..KeyData::default()
            };
            let output = self.call(input)?;
            Some(fourcc_to_string(output.key))
        }

        pub fn key_info(&mut self, key: &str) -> Option<(String, u32)> {
            let code = fourcc(key)?;
            let input = KeyData {
                key: code,
                data8: CMD_READ_KEYINFO,
                ..KeyData::default()
            };
            let output = self.call(input)?;
            Some((
                fourcc_to_string(output.key_info.data_type),
                output.key_info.data_size,
            ))
        }

        pub fn read_number(&mut self, key: &str) -> Option<f64> {
            let code = fourcc(key)?;
            let info = KeyData {
                key: code,
                data8: CMD_READ_KEYINFO,
                ..KeyData::default()
            };
            let info = self.call(info)?;
            let size = info.key_info.data_size as usize;
            if size == 0 || size > 32 {
                return None;
            }
            let read = KeyData {
                key: code,
                key_info: KeyInfo {
                    data_size: size as u32,
                    ..KeyInfo::default()
                },
                data8: CMD_READ_BYTES,
                ..KeyData::default()
            };
            let read = self.call(read)?;
            decode(
                &read.bytes[..size],
                &fourcc_to_string(info.key_info.data_type),
            )
        }
    }

    impl Drop for Smc {
        fn drop(&mut self) {
            unsafe {
                IOServiceClose(self.connection);
            }
        }
    }

    fn fourcc(key: &str) -> Option<u32> {
        let bytes = key.as_bytes();
        (bytes.len() == 4).then(|| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn fourcc_to_string(code: u32) -> String {
        String::from_utf8_lossy(&code.to_be_bytes()).into_owned()
    }

    fn decode(bytes: &[u8], kind: &str) -> Option<f64> {
        match (kind, bytes.len()) {
            ("sp78", 2) => Some(i16::from_be_bytes([bytes[0], bytes[1]]) as f64 / 256.0),
            ("fpe2", 2) => Some(u16::from_be_bytes([bytes[0], bytes[1]]) as f64 / 4.0),
            ("flt ", 4) => {
                #[cfg(target_arch = "aarch64")]
                let val = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64;
                #[cfg(not(target_arch = "aarch64"))]
                let val = f32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64;
                Some(val)
            }
            ("ui8 ", 1) => Some(bytes[0] as f64),
            ("ui16", 2) => Some(u16::from_be_bytes([bytes[0], bytes[1]]) as f64),
            ("ui32", 4) => {
                Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64)
            }
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn fixed_point_values_decode() {
            assert_eq!(decode(&[0x49, 0x00], "sp78"), Some(73.0));
            assert_eq!(decode(&[0x12, 0xC0], "fpe2"), Some(1200.0));
            assert_eq!(decode(&[0x00, 0x00], "sp78"), Some(0.0));
            assert_eq!(decode(&[0x01], "ui8 "), Some(1.0));
        }

        #[test]
        fn key_struct_matches_apple_smc_abi() {
            assert_eq!(STRUCT_SIZE, 80);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smc_zero_placeholders_are_unavailable_only_with_a_warm_cpu_reference() {
        let sensor = |key: &str, value| Sensor {
            key: key.to_owned(),
            label: label_for(key, Unit::Celsius),
            source: "SMC",
            domain: smc_domain(key, Unit::Celsius),
            device: String::new(),
            value: Some(value),
            unit: Unit::Celsius,
            cpu_core: false,
            hot_spot: false,
        };
        let mut temps = [
            sensor("TC0G", 0.0),
            sensor("TC0J", 0.0),
            sensor("TC0P", 63.0),
            sensor("TA0P", 0.0),
            sensor("TC0D", 0.0),
        ];
        suppress_unavailable_intel_cpu_smc_zeros(&mut temps);
        assert_eq!(
            temps.map(|sensor| sensor.value),
            [None, None, Some(63.0), Some(0.0), Some(0.0)]
        );

        let mut cold = [
            sensor("TC0P", 4.0),
            sensor("TC0G", 0.0),
            sensor("TC0J", 3.0),
        ];
        suppress_unavailable_intel_cpu_smc_zeros(&mut cold);
        assert_eq!(
            cold.map(|sensor| sensor.value),
            [Some(4.0), Some(0.0), Some(3.0)]
        );
        let mut normal = [
            sensor("TC0P", 63.0),
            sensor("TC0G", 56.0),
            sensor("TC0J", 57.0),
        ];
        suppress_unavailable_intel_cpu_smc_zeros(&mut normal);
        assert_eq!(
            normal.map(|sensor| sensor.value),
            [Some(63.0), Some(56.0), Some(57.0)]
        );
    }

    #[test]
    fn domains_strictly_separate_cpu_gpu_ram_storage_and_board() {
        assert_eq!(
            classify_domain("CPU [#0]: AMD Ryzen 7 3700X", "Core 0", "bus:0"),
            HardwareDomain::Cpu
        );
        assert_eq!(
            classify_domain(
                "NVIDIA GeForce RTX 2080 Ti",
                "GPU Hot Spot",
                "nvapi:gpu0:hotspot"
            ),
            HardwareDomain::Gpu
        );
        assert_eq!(
            classify_domain(
                "ADATA SX8200PNP",
                "Composite Temperature",
                "nvme:disk2:temp"
            ),
            HardwareDomain::Storage
        );
        assert_eq!(
            classify_domain(
                "DDR4 DIMM 1",
                "SPD Hub Temperature",
                "feed:/ram/0/temperature/0"
            ),
            HardwareDomain::Memory
        );
        assert_eq!(
            classify_domain("ACPI Firmware", "ACPI zone TZ10", "\\_TZ.TZ10"),
            HardwareDomain::Motherboard
        );
        assert_eq!(
            classify_domain(
                "Gigabyte X570 I AORUS PRO WIFI",
                "VRM MOS",
                "feed:/lpc/it8688e/temperature/2"
            ),
            HardwareDomain::Motherboard
        );
        assert!(is_hotspot_label("GPU Hot Spot"));
        assert!(is_hotspot_label("AMD GPU · junction"));
        assert!(!is_hotspot_label("GPU Core"));
    }

    #[test]
    fn labels_cover_common_subsystems() {
        assert_eq!(label_for("TC0P", Unit::Celsius), "CPU (P)");
        assert_eq!(label_for("Tp01", Unit::Celsius), "CPU P-core (1)");
        assert_eq!(label_for("Te05", Unit::Celsius), "CPU E-core (5)");
        assert_eq!(label_for("Tg0f", Unit::Celsius), "GPU (f)");
        assert_eq!(label_for("TR0b", Unit::Celsius), "Storage NAND (b)");
        assert_eq!(label_for("TB0T", Unit::Celsius), "Battery (T)");
        assert_eq!(label_for("F0Ac", Unit::Rpm), "Fan 0");
        assert_eq!(label_for("ZZZZ", Unit::Celsius), "ZZZZ");
        assert_eq!(label_for("éa", Unit::Celsius), "éa");
        assert!(apple_core_key("Tp01"));
        assert!(apple_core_key("Te05"));
        assert!(!apple_core_key("TC0P"));
        assert_eq!(smc_domain("TC0P", Unit::Celsius), HardwareDomain::Cpu);
        assert_eq!(smc_domain("Tg0f", Unit::Celsius), HardwareDomain::Gpu);
        assert_eq!(smc_domain("TR0b", Unit::Celsius), HardwareDomain::Storage);
        assert_eq!(smc_domain("Tm0P", Unit::Celsius), HardwareDomain::Memory);
    }

    #[test]
    fn acpi_thermal_zone_conversion_matches_firmware_units() {
        assert!((tenths_kelvin_to_celsius(3152) - 42.05).abs() < 0.01);
        assert!((kelvin_to_celsius(315) - 41.85).abs() < 0.01);
        assert_eq!(
            thermal_zone_label(r"ACPI\ThermalZone\TZ01_0"),
            "ACPI zone TZ01"
        );
        assert_eq!(thermal_zone_label(r"\_TZ.TZ01"), "ACPI zone TZ01");
        assert_eq!(thermal_zone_label("custom"), "ACPI zone custom");
    }

    #[test]
    fn linux_hwmon_parsers_validate_ranges_and_labels() {
        assert_eq!(parse_hwmon_millidegrees("45250\n"), Some(45.25));
        assert_eq!(parse_hwmon_millidegrees("999000"), None);
        assert_eq!(parse_hwmon_rpm("1450\n"), Some(1450.0));
        assert_eq!(parse_hwmon_rpm("99999"), None);
        assert_eq!(parse_hwmon_millivolts("1250\n"), Some(1.25));
        assert_eq!(parse_hwmon_microwatts("65000000\n"), Some(65.0));
        assert_eq!(hwmon_chip_label("coretemp"), "Intel CPU");
        assert_eq!(hwmon_chip_label("k10temp"), "AMD CPU");
        assert_eq!(hwmon_chip_label("nvme"), "NVMe SSD");
        assert_eq!(hwmon_chip_label("nct6798"), "Nuvoton Super-I/O");
        assert_eq!(hwmon_chip_domain("coretemp"), HardwareDomain::Cpu);
        assert_eq!(hwmon_chip_domain("amdgpu"), HardwareDomain::Gpu);
        assert_eq!(hwmon_chip_domain("nvme"), HardwareDomain::Storage);
        assert_eq!(hwmon_chip_domain("spd5118"), HardwareDomain::Memory);
        assert_eq!(hwmon_chip_domain("nct6798"), HardwareDomain::Motherboard);
    }
}
