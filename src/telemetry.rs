pub use crate::sensors::HardwareDomain;
use crate::sensors::{ExternalThermals, Sensor, Unit};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use sysinfo::{
    Components, Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System, ThreadKind,
};

#[derive(Clone, Default)]
pub struct Disk {
    pub name: String,
    pub mount: String,
    pub kind: String,
    pub total: u64,
    pub available: u64,
    pub read: u64,
    pub written: u64,
}
#[derive(Clone, Default)]
pub struct Network {
    pub name: String,
    pub received: u64,
    pub transmitted: u64,
}
fn should_include_process(thread_kind: Option<ThreadKind>) -> bool {
    !matches!(thread_kind, Some(ThreadKind::Userland))
}

#[derive(Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub memory: u64,
}
#[derive(Clone, Default)]
pub struct Gpu {
    pub name: String,
    pub detail: String,
}
#[derive(Clone, Debug, Default)]
pub struct GpuFanTelemetry {
    pub index: u32,
    pub rpm: Option<u32>,
    pub duty_pct: Option<u32>,
}
/// Structured live telemetry and hardware properties for one GPU.
#[derive(Clone, Debug, Default)]
pub struct GpuTelemetry {
    pub name: String,
    pub backend: String,
    pub software: bool,
    pub vendor_id: u32,
    pub device_id: u32,
    pub pci_bus_id: String,
    pub architecture: String,
    pub driver_version: String,
    pub vbios_version: String,
    pub cuda_compute: String,
    pub cuda_cores: Option<u32>,
    pub vram_total_bytes: Option<u64>,
    pub vram_used_bytes: Option<u64>,
    pub vram_free_bytes: Option<u64>,
    pub shared_memory_bytes: Option<u64>,
    pub vram_type: String,
    pub vram_bus_width: Option<u32>,
    pub vram_vendor: String,
    pub vram_bandwidth_gbps: Option<f32>,
    pub temp_core_c: Option<f32>,
    pub temp_hotspot_c: Option<f32>,
    pub temp_memory_c: Option<f32>,
    pub temp_slowdown_c: Option<u32>,
    pub temp_shutdown_c: Option<u32>,
    pub clock_graphics_mhz: Option<u32>,
    pub clock_sm_mhz: Option<u32>,
    pub clock_memory_mhz: Option<u32>,
    pub clock_video_mhz: Option<u32>,
    pub clock_max_graphics_mhz: Option<u32>,
    pub clock_max_memory_mhz: Option<u32>,
    pub util_gpu_pct: Option<u32>,
    pub util_memory_pct: Option<u32>,
    pub util_encoder_pct: Option<u32>,
    pub util_decoder_pct: Option<u32>,
    pub power_draw_w: Option<f32>,
    pub power_limit_w: Option<f32>,
    pub power_default_limit_w: Option<f32>,
    pub voltage_mv: Option<f32>,
    pub pcie_gen_current: Option<u32>,
    pub pcie_gen_max: Option<u32>,
    pub pcie_width_current: Option<u32>,
    pub pcie_width_max: Option<u32>,
    pub pcie_tx_kbps: Option<u32>,
    pub pcie_rx_kbps: Option<u32>,
    pub pstate: String,
    pub throttle_reasons: Vec<String>,
    pub throttle_reasons_mask: u64,
    pub fans: Vec<GpuFanTelemetry>,
}
#[derive(Clone)]
pub struct Adapter {
    pub handle: crate::gpu_backend::AdapterHandle,
    pub name: String,
    pub backend: String,
    pub software: bool,
    /// Driver and PCI identifiers, shown in the specification sheet.
    pub driver: String,
    pub driver_info: String,
    pub vendor_id: u32,
    pub device_id: u32,
}
#[derive(Clone, Default)]
pub struct Temperature {
    /// Provider key, so an unfamiliar sensor stays traceable.
    pub key: String,
    pub label: String,
    /// Short neutral provenance tag (`SMC`, `ACPI`, `hwmon`, `NVML`, `NVAPI`, `Windows Storage`, `Sensor Bus`, `Local Feed`).
    pub source: &'static str,
    pub domain: HardwareDomain,
    pub device: String,
    pub celsius: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// Arithmetic mean of valid samples since the last reset.
    pub average: Option<f32>,
    pub cpu_core: bool,
    pub hot_spot: bool,
}
#[derive(Clone, Default)]
pub struct Fan {
    pub key: String,
    pub label: String,
    /// Short provenance tag (`SMC`, `hwmon`, `NVAPI`, `Sensor Bus`, `Local Feed`).
    pub source: &'static str,
    pub domain: HardwareDomain,
    pub device: String,
    pub rpm: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
}
/// Non-thermal live sensor metric (voltage, power draw, clock speed).
#[derive(Clone, Debug)]
pub struct MetricReading {
    pub key: String,
    pub label: String,
    pub source: &'static str,
    pub domain: HardwareDomain,
    pub device: String,
    pub value: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub unit: &'static str,
}
/// All-time low/high observed since the app started or the last reset.
#[derive(Clone, Default)]
pub struct Range {
    pub min: Option<f32>,
    pub max: Option<f32>,
}
#[derive(Clone, Default)]
pub struct Snapshot {
    pub cpu_name: String,
    /// Preferred graphics API for this platform, shown in the interface.
    pub gpu_backend: String,
    pub cpu_usage: f32,
    pub cores: Vec<f32>,
    /// Per-logical-core live frequency in MHz (PDH boost clock on Windows, OS clock elsewhere).
    pub core_mhz: Vec<u64>,
    /// Sensors associated with a physical core behind each logical CPU.
    pub core_celsius: Vec<Option<f32>>,
    pub memory_total: u64,
    pub memory_used: u64,
    pub memory_available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub disks: Vec<Disk>,
    pub drive_health: Vec<crate::sensors::win_storage::DriveLiveHealth>,
    pub networks: Vec<Network>,
    pub network_interval_seconds: Option<f64>,
    pub processes: Vec<Process>,
    pub gpus: Vec<Gpu>,
    pub gpu_telemetry: Vec<GpuTelemetry>,
    pub adapters: Vec<Adapter>,
    pub temperatures: Vec<Temperature>,
    pub external_thermals: ExternalThermals,
    pub hwinfo_thermals: ExternalThermals,
    pub pawnio_status: crate::sensors::PawnIoStatus,
    pub fans: Vec<Fan>,
    pub metrics: Vec<MetricReading>,
    pub cpu_range: Range,
    pub memory_range: Range,
    pub updated_at: Option<Instant>,
    pub ready: bool,
}

impl Snapshot {
    pub fn advisory_temperature(&self, sensor_key: &str, hottest: Option<f32>) -> Option<f32> {
        if sensor_key.is_empty() {
            return hottest;
        }
        self.temperatures
            .iter()
            .find(|sensor| sensor.key == sensor_key)
            .and_then(|sensor| sensor.celsius)
            .filter(|value| value.is_finite())
    }
}

const fn backend_label() -> &'static str {
    crate::gpu_backend::preferred_backend_label()
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn init_nvml() -> Option<crate::sensors::nvml::Nvml> {
    crate::sensors::nvml::Nvml::init()
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn match_nvapi_gpu<'a>(
    nvapi_gpus: &'a [crate::sensors::nvapi::NvApiGpuInfo],
    nvml_slots: &[(u32, u32)],
    slot: (u32, u32),
) -> Option<&'a crate::sensors::nvapi::NvApiGpuInfo> {
    // NVAPI has no PCI domain in this identity. Reject collisions between
    // domains and do not assume that the two APIs enumerate in the same order.
    if nvml_slots
        .iter()
        .filter(|&&candidate| candidate == slot)
        .count()
        != 1
    {
        return None;
    }
    let mut candidates = nvapi_gpus
        .iter()
        .filter(|gpu| gpu.pci_bus == Some(slot.0) && gpu.pci_slot == Some(slot.1));
    let gpu = candidates.next()?;
    candidates.next().is_none().then_some(gpu)
}

#[cfg(any(target_os = "windows", target_os = "linux", test))]
fn match_nvml_adapter(
    pci_id: u32,
    nvml_ids: impl Iterator<Item = Option<u32>>,
    adapters: impl Iterator<Item = (usize, u32, u32)>,
) -> Option<usize> {
    let vendor = pci_id & 0xffff;
    let device = pci_id >> 16;
    // A model ID can identify a card only when both inventories have one
    // candidate. Missing PCI IDs could hide another instance of the same card.
    if vendor != 0x10de
        || device == 0
        || nvml_ids
            .filter(|id| id.is_none_or(|id| id == 0 || id == pci_id))
            .count()
            != 1
    {
        return None;
    }
    let mut candidates = adapters.filter(|&(_, v, d)| v == vendor && d == device);
    let (index, _, _) = candidates.next()?;
    candidates.next().is_none().then_some(index)
}

#[cfg(target_os = "macos")]
fn is_synthetic_volume(mount: &str) -> bool {
    mount.starts_with("/System/Volumes/")
}
#[cfg(not(target_os = "macos"))]
fn is_synthetic_volume(_mount: &str) -> bool {
    false
}

pub(crate) fn discover_adapters() -> Vec<Adapter> {
    crate::gpu_backend::discover_adapters()
}

/// Native DXGI adapter identity and reported video memory limits.
#[cfg(target_os = "windows")]
pub(crate) fn dxgi_adapter_details(
    adapter: &crate::gpu_backend::AdapterHandle,
) -> Option<(u64, u64, u64)> {
    adapter.dxgi_details()
}

fn describe_adapters(adapters: &[Adapter]) -> Vec<Gpu> {
    adapters
        .iter()
        .enumerate()
        .map(|(index, adapter)| {
            #[cfg(target_os = "windows")]
            let detail = format!(
                "DXGI device {index} · {}{} · native Direct3D",
                adapter.backend,
                if adapter.software { " · software" } else { "" }
            );
            #[cfg(not(target_os = "windows"))]
            let detail = format!(
                "wgpu device {index} · {}{} · wgpu inventory",
                adapter.backend,
                if adapter.software { " · software" } else { "" }
            );
            #[cfg(target_os = "windows")]
            let detail = if let Some((_, dedicated, shared)) = dxgi_adapter_details(&adapter.handle)
            {
                let gib = (1024 * 1024 * 1024) as f64;
                format!(
                    "{detail} · DXGI {:.2} GiB dedicated / {:.2} GiB shared",
                    dedicated as f64 / gib,
                    shared as f64 / gib
                )
            } else {
                detail
            };
            Gpu {
                name: adapter.name.clone(),
                detail,
            }
        })
        .collect()
}

fn merge_gpu_lists(adapters: Vec<Gpu>, nvml: Vec<Gpu>) -> Vec<Gpu> {
    let mut a_counts = HashMap::<String, usize>::new();
    let mut n_counts = HashMap::<String, usize>::new();
    for g in &adapters {
        *a_counts.entry(g.name.to_lowercase()).or_default() += 1;
    }
    for g in &nvml {
        *n_counts.entry(g.name.to_lowercase()).or_default() += 1;
    }
    let mut merged = Vec::new();
    for mut g in adapters {
        let key = g.name.to_lowercase();
        if a_counts.get(&key) == Some(&1) && n_counts.get(&key) == Some(&1) {
            if let Some(n) = nvml.iter().find(|n| n.name.eq_ignore_ascii_case(&g.name)) {
                g.detail = format!("{} · {} · name match only (unverified)", g.detail, n.detail);
            }
        } else if n_counts.contains_key(&key) {
            g.detail
                .push_str(" · NVML mapping ambiguous; see separate sensors");
        }
        merged.push(g);
    }
    for mut n in nvml {
        let key = n.name.to_lowercase();
        if a_counts.get(&key) == Some(&1) && n_counts.get(&key) == Some(&1) {
            continue;
        }
        if a_counts.contains_key(&key) {
            n.detail.push_str(" · adapter mapping ambiguous");
        } else if !a_counts.is_empty() {
            n.detail
                .push_str(" · not matched by name; may overlap an adapter");
        }
        n.name = format!("NVML sensor source: {}", n.name);
        merged.push(n);
    }
    merged
}

#[cfg(any(target_os = "macos", test))]
fn parse_ioreg_gpu(text: &str) -> Vec<Gpu> {
    let mut name = String::new();
    let mut result = Vec::new();
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("+-o ") {
            name = rest
                .split_whitespace()
                .next()
                .unwrap_or("accelerator")
                .to_owned();
        }
        let line = line.trim();
        if !line.starts_with("\"PerformanceStatistics\" = {") {
            continue;
        }
        let mut values = Vec::new();
        for key in [
            "Device Utilization %",
            "Device Utilization % at cur p-state",
        ] {
            let prefix = format!("\"{key}\"=");
            if let Some(value) = line
                .split_once(&prefix)
                .and_then(|(_, tail)| tail.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|v| *v <= 100)
            {
                values.push(format!("{key}: {value}%"));
            }
        }
        if !values.is_empty() {
            result.push(Gpu {
                name: format!(
                    "IORegistry source: {}",
                    if name.is_empty() {
                        "accelerator"
                    } else {
                        &name
                    }
                ),
                detail: format!(
                    "{} · raw driver-reported keys; adapter mapping unverified",
                    values.join(" · ")
                ),
            });
        }
    }
    result
}
#[cfg(target_os = "macos")]
fn mac_gpu_sources() -> Vec<Gpu> {
    let args = ["-r", "-c", "IOAccelerator", "-d", "1"];
    let output = std::process::Command::new("ioreg")
        .args(args)
        .output()
        .ok()
        .or_else(|| {
            std::process::Command::new("/usr/sbin/ioreg")
                .args(args)
                .output()
                .ok()
        })
        .filter(|o| o.status.success());
    output
        .map(|o| parse_ioreg_gpu(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}
#[cfg(not(target_os = "macos"))]
fn mac_gpu_sources() -> Vec<Gpu> {
    Vec::new()
}

pub fn spawn(
    shared: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    interval_ms: Arc<AtomicU64>,
    process_wanted: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    spawn_with_notification(shared, stop, reset, interval_ms, process_wanted, || {})
}

pub fn spawn_with_notification(
    shared: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    interval_ms: Arc<AtomicU64>,
    process_wanted: Arc<AtomicBool>,
    notify: impl Fn() + Send + 'static,
) -> thread::JoinHandle<()> {
    spawn_inner(
        shared,
        stop,
        reset,
        interval_ms,
        process_wanted,
        None,
        notify,
    )
}

#[derive(Default)]
pub struct SamplingControl {
    pub paused: AtomicBool,
    /// Zero disables the local HTTP JSON sensor feed.
    pub lhm_port: AtomicU16,
    /// Enables local shared-memory / registry hardware sensor bus.
    pub hwinfo_gadget_enabled: AtomicBool,
    sampler: OnceLock<thread::Thread>,
}

impl SamplingControl {
    pub fn wake(&self) {
        if let Some(sampler) = self.sampler.get() {
            sampler.unpark();
        }
    }
}

pub fn spawn_with_control(
    shared: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    interval_ms: Arc<AtomicU64>,
    process_wanted: Arc<AtomicBool>,
    control: Arc<SamplingControl>,
    notify: impl Fn() + Send + 'static,
) -> thread::JoinHandle<()> {
    spawn_inner(
        shared,
        stop,
        reset,
        interval_ms,
        process_wanted,
        Some(control),
        notify,
    )
}

fn short_gpu_sensor_prefix(name: &str) -> &str {
    let trimmed = name.trim();
    for prefix in [
        "NVIDIA GeForce ",
        "NVIDIA ",
        "AMD Radeon(TM) ",
        "AMD Radeon ",
        "AMD ",
        "Intel(R) ",
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if !rest.is_empty() {
                return rest;
            }
        }
    }
    trimmed
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn format_pstate(state: u32) -> String {
    if state <= 15 {
        format!("P{state}")
    } else {
        String::new()
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn decode_throttle_reasons(mask: u64) -> Vec<String> {
    let mut out = Vec::new();
    if mask & 0x01 != 0 {
        out.push("Idle".into());
    }
    if mask & 0x04 != 0 {
        out.push("Power Cap".into());
    }
    if mask & 0x08 != 0 {
        out.push("HW Slowdown".into());
    }
    if mask & 0x40 != 0 {
        out.push("HW Thermal".into());
    }
    if mask & 0x20 != 0 {
        out.push("SW Thermal".into());
    }
    if mask & 0x80 != 0 {
        out.push("Power Brake".into());
    }
    if mask & 0x02 != 0 {
        out.push("App Clocks".into());
    }
    if mask & 0x10 != 0 {
        out.push("Sync Boost".into());
    }
    out
}

/// Group per-logical-thread clocks (MHz) and utilizations (%) into per-physical-core
/// readings when the system uses 2-way SMT/Hyper-Threading (`logical == 2 * physical`).
/// Otherwise returns the logical arrays unchanged.
pub(crate) fn group_physical_core_metrics(
    core_mhz: &[u64],
    cores: &[f32],
    physical_cores: Option<usize>,
) -> (Vec<u64>, Vec<f32>) {
    let n = cores.len().max(core_mhz.len());
    let smt2 = physical_cores.is_some_and(|p| p > 0 && p * 2 == n);
    if !smt2 {
        return (core_mhz.to_vec(), cores.to_vec());
    }
    let phys = physical_cores.unwrap();
    let mut phys_mhz = Vec::with_capacity(phys);
    let mut phys_load = Vec::with_capacity(phys);
    for i in 0..phys {
        let a = i * 2;
        let b = a + 1;
        let mhz = core_mhz
            .get(a)
            .copied()
            .unwrap_or(0)
            .max(core_mhz.get(b).copied().unwrap_or(0));
        phys_mhz.push(mhz);
        let la = cores.get(a).copied().filter(|v| v.is_finite());
        let lb = cores.get(b).copied().filter(|v| v.is_finite());
        let load = match (la, lb) {
            (Some(x), Some(y)) => (x + y) * 0.5,
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => 0.0,
        };
        phys_load.push(load);
    }
    (phys_mhz, phys_load)
}

/// Compute effective GDDR/HBM memory bandwidth in GB/s from NVML memory clock (MHz)
/// and memory bus width (bits).
#[cfg(any(test, target_os = "windows", target_os = "linux"))]
fn estimate_vram_bandwidth_gbps(
    mem_clock_mhz: u32,
    bus_width_bits: u32,
    vram_type: &str,
) -> Option<f32> {
    if mem_clock_mhz == 0 || bus_width_bits == 0 {
        return None;
    }
    // NVML reports GDDR6/GDDR6X data-rate/2 (e.g., 7000 MHz on RTX 2080 Ti -> 14 Gbps effective,
    // so effective transfer rate = 2 * NVML MHz).
    let mult = match vram_type {
        "SDRAM" => 1.0_f64,
        _ => 2.0_f64,
    };
    let gbps = (f64::from(mem_clock_mhz) * mult * f64::from(bus_width_bits)) / 8000.0;
    (gbps > 1.0 && gbps < 10_000.0).then_some(gbps as f32)
}

fn spawn_inner(
    shared: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    interval_ms: Arc<AtomicU64>,
    process_wanted: Arc<AtomicBool>,
    control: Option<Arc<SamplingControl>>,
    notify: impl Fn() + Send + 'static,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Some(control) = &control {
            let _ = control.sampler.set(thread::current());
        }
        let mut system = System::new();
        system.refresh_cpu_all();
        let mut disks = Disks::new_with_refreshed_list();
        let mut networks = Networks::new_with_refreshed_list();
        let mut network_refreshed_at = Instant::now();
        let mut network_interval_seconds = 0.0;
        let mut medium_at = None;
        let mut storage_health_at = None;
        let mut drive_health_cache: Vec<crate::sensors::win_storage::DriveLiveHealth> = Vec::new();
        let mut mac_gpu_sample = Vec::new();
        let adapters = discover_adapters();
        let adapter_inventory = describe_adapters(&adapters);
        let mut sensors = crate::sensors::open();
        let mut temp_stats = HashMap::new();
        let mut metric_bounds: HashMap<String, (f32, f32)> = HashMap::new();
        #[cfg(target_os = "windows")]
        let mut external_feed = crate::sensors::lhm::Feed::new();
        #[cfg(target_os = "windows")]
        let mut pdh_clocks = crate::sensors::win_perf::CpuClockReader::open();
        #[cfg(target_os = "windows")]
        let mut pdh_gpu = crate::sensors::win_perf::GpuPerfReader::open();
        #[cfg(target_os = "windows")]
        let amd_adl = crate::sensors::amd_gpu::Client::open();
        #[cfg(target_os = "windows")]
        let (pawnio_init_status, mut pawnio_engine) = {
            let brand = system
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_owned())
                .unwrap_or_default();
            let logical = system.cpus().len().max(1);
            let physical = system.physical_core_count().unwrap_or(logical);
            crate::sensors::pawnio::Engine::init(&brand, physical, logical)
        };
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let nvapi = crate::sensors::nvapi::Client::open();
        let mut fan_bounds: HashMap<String, (f32, f32)> = HashMap::new();
        let mut cpu_bounds: Option<(f32, f32)> = None;
        let mut memory_bounds: Option<(f32, f32)> = None;
        thread::sleep(Duration::from_millis(250));
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let nvml = init_nvml();
        let mut process_cache: Vec<Process> = Vec::new();
        let mut last_processes = None;
        let mut was_process_wanted = false;
        let mut last_frequency = Instant::now();

        while !stop.load(Ordering::Relaxed) {
            if control
                .as_ref()
                .is_some_and(|c| c.paused.load(Ordering::Relaxed))
            {
                thread::park_timeout(Duration::from_secs(5));
                medium_at = None;
                continue;
            }
            let batch_started = Instant::now();
            if reset.swap(false, Ordering::Relaxed) {
                temp_stats.clear();
                fan_bounds.clear();
                metric_bounds.clear();
                cpu_bounds = None;
                memory_bounds = None;
            }
            if sample_due(Some(last_frequency), batch_started, Duration::from_secs(2)) {
                system.refresh_cpu_all();
                last_frequency = batch_started;
            } else {
                system.refresh_cpu_usage();
            }
            let wants_processes = process_wanted.load(Ordering::Relaxed);
            if last_processes.is_none()
                || (wants_processes
                    && (!was_process_wanted
                        || sample_due(last_processes, batch_started, Duration::from_secs(1))))
            {
                system.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing().with_cpu().with_memory(),
                );
                process_cache = system
                    .processes()
                    .iter()
                    .filter(|(_, p)| should_include_process(p.thread_kind()))
                    .map(|(pid, p)| Process {
                        pid: pid.as_u32(),
                        name: p.name().to_string_lossy().into_owned(),
                        cpu_usage: p.cpu_usage(),
                        memory: p.memory(),
                    })
                    .collect();
                last_processes = Some(batch_started);
            }
            was_process_wanted = wants_processes;
            system.refresh_memory();
            if sample_due(medium_at, batch_started, Duration::from_secs(2)) {
                disks.refresh(true);
                networks.refresh(true);
                let network_now = Instant::now();
                network_interval_seconds = network_now
                    .duration_since(network_refreshed_at)
                    .as_secs_f64();
                network_refreshed_at = network_now;
                mac_gpu_sample = mac_gpu_sources();
                medium_at = Some(batch_started);
            }
            // Poll Windows storage temperature and available NVMe SMART data every 5 s.
            if sample_due(storage_health_at, batch_started, Duration::from_secs(5)) {
                drive_health_cache = crate::sensors::win_storage::probe_all();
                storage_health_at = Some(batch_started);
            }

            let mut components: Option<Components> = None;
            #[allow(unused_mut)]
            let mut nvidia = Vec::new();
            let mut gpu_telemetry: Vec<GpuTelemetry> = Vec::new();
            let mut extra_temps: Vec<Sensor> = Vec::new();
            #[allow(unused_mut)]
            let mut extra_fans: Vec<Sensor> = Vec::new();
            #[allow(unused_mut)]
            let mut extra_metrics: Vec<Sensor> = Vec::new();

            // Sample NVAPI once per tick (sub-degree GPU Core + GPU Hot Spot + Fan RPM + Voltage + VRAM specs)
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            let nvapi_gpus = nvapi.as_ref().map(|c| c.sample()).unwrap_or_default();

            #[cfg(any(target_os = "windows", target_os = "linux"))]
            let mut matched_adapter_indices = Vec::new();

            #[cfg(any(target_os = "windows", target_os = "linux"))]
            if let Some(nvml) = &nvml {
                use crate::sensors::nvml as nvl;
                let driver_ver = nvml.sys_driver_version().unwrap_or_default();
                if let Some(count) = nvml.device_count() {
                    let devices: Vec<_> = (0..count)
                        .map(|i| {
                            let device = nvml.device_by_index(i)?;
                            let pci = device.pci_info();
                            Some((device, pci))
                        })
                        .collect();
                    let nvml_slots: Vec<_> = devices
                        .iter()
                        .flatten()
                        .filter_map(|(_, pci)| pci.as_ref().map(|p| (p.bus, p.device)))
                        .collect();
                    for (i, entry) in devices.iter().enumerate() {
                        if let Some((device, pci)) = entry {
                            let name = device.name().unwrap_or_else(|| format!("NVIDIA GPU {i}"));
                            let pci_bus_id =
                                pci.as_ref().map(|p| p.bus_id.clone()).unwrap_or_default();
                            let nvapi_match = pci.as_ref().and_then(|p| {
                                match_nvapi_gpu(&nvapi_gpus, &nvml_slots, (p.bus, p.device))
                            });

                            let util = device.utilization_rates();
                            let enc_util = device.encoder_utilization();
                            let dec_util = device.decoder_utilization();
                            let nvml_temp = device
                                .temperature(nvl::TEMP_GPU)
                                .map(|c| c as f32)
                                .filter(|c| (-20.0..=150.0).contains(c));
                            let temp_core_c = nvapi_match.and_then(|n| n.temp_core_c).or(nvml_temp);
                            let temp_hotspot_c = nvapi_match.and_then(|n| n.temp_hotspot_c);
                            let temp_slowdown_c =
                                device.temperature_threshold(nvl::TEMP_THRESHOLD_SLOWDOWN);
                            let temp_shutdown_c =
                                device.temperature_threshold(nvl::TEMP_THRESHOLD_SHUTDOWN);

                            let short_name = short_gpu_sensor_prefix(&name);
                            if let Some(cf) = temp_core_c {
                                extra_temps.push(Sensor {
                                    key: format!("nvml:gpu{i}:core"),
                                    label: format!("{short_name} · Core"),
                                    source: if nvapi_match.and_then(|n| n.temp_core_c).is_some() {
                                        "NVAPI"
                                    } else {
                                        "NVML"
                                    },
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(cf),
                                    unit: Unit::Celsius,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(hs) = temp_hotspot_c {
                                extra_temps.push(Sensor {
                                    key: format!("nvapi:gpu{i}:hotspot"),
                                    label: format!("{short_name} · Hot Spot"),
                                    source: "NVAPI",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(hs),
                                    unit: Unit::Celsius,
                                    cpu_core: false,
                                    hot_spot: true,
                                });
                            }

                            let mem_info = device.memory_info();
                            let clk_gr = device.clock_info(nvl::CLOCK_GRAPHICS);
                            let clk_sm = device.clock_info(nvl::CLOCK_SM);
                            let clk_mem = device.clock_info(nvl::CLOCK_MEM);
                            let clk_vid = device.clock_info(nvl::CLOCK_VIDEO);
                            let clk_max_gr = device.max_clock_info(nvl::CLOCK_GRAPHICS);
                            let clk_max_mem = device.max_clock_info(nvl::CLOCK_MEM);
                            let power_draw_w = device.power_usage().map(|mw| mw as f32 / 1000.0);
                            let power_limit_w = device
                                .enforced_power_limit()
                                .or_else(|| device.power_management_limit())
                                .map(|mw| mw as f32 / 1000.0);
                            let power_default_limit_w = device
                                .power_management_limit_default()
                                .map(|mw| mw as f32 / 1000.0);
                            let voltage_mv = nvapi_match.and_then(|n| n.voltage_mv);

                            if let Some(w) = power_draw_w {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:power"),
                                    label: format!("{short_name} · Power"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(w),
                                    unit: Unit::Watts,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(mv) = voltage_mv {
                                extra_metrics.push(Sensor {
                                    key: format!("nvapi:gpu{i}:voltage"),
                                    label: format!("{short_name} · Core Voltage"),
                                    source: "NVAPI",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(mv / 1000.0),
                                    unit: Unit::Volts,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(mhz) = clk_gr {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:clk_0_core"),
                                    label: format!("{short_name} · Graphics Clock"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(mhz as f32),
                                    unit: Unit::Mhz,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(mhz) = clk_sm {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:clk_1_sm"),
                                    label: format!("{short_name} · SM Clock"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(mhz as f32),
                                    unit: Unit::Mhz,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(mhz) = clk_mem {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:clk_2_mem"),
                                    label: format!("{short_name} · Memory Clock"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(mhz as f32),
                                    unit: Unit::Mhz,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(mhz) = clk_vid {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:clk_3_video"),
                                    label: format!("{short_name} · Video Clock"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(mhz as f32),
                                    unit: Unit::Mhz,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(u) = &util {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:util_0_gpu"),
                                    label: format!("{short_name} · GPU Load"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some((u.gpu as f32).clamp(0.0, 100.0)),
                                    unit: Unit::Percent,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:util_2_fb"),
                                    label: format!("{short_name} · Frame Buffer"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some((u.memory as f32).clamp(0.0, 100.0)),
                                    unit: Unit::Percent,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(m) = mem_info.as_ref().filter(|m| m.total > 0) {
                                let vram_pct =
                                    ((m.used as f64 / m.total as f64) * 100.0).clamp(0.0, 100.0);
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:util_1_vram"),
                                    label: format!("{short_name} · Memory Used"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some(vram_pct as f32),
                                    unit: Unit::Percent,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }
                            if let Some(vid) = match (enc_util, dec_util) {
                                (Some(e), Some(d)) => Some(e.max(d)),
                                (Some(e), None) => Some(e),
                                (None, Some(d)) => Some(d),
                                (None, None) => None,
                            } {
                                extra_metrics.push(Sensor {
                                    key: format!("nvml:gpu{i}:util_3_video"),
                                    label: format!("{short_name} · Video Engine"),
                                    source: "NVML",
                                    domain: HardwareDomain::Gpu,
                                    device: name.clone(),
                                    value: Some((vid as f32).clamp(0.0, 100.0)),
                                    unit: Unit::Percent,
                                    cpu_core: false,
                                    hot_spot: false,
                                });
                            }

                            // Collect per-fan RPM (NVAPI) and Duty % (NVAPI / NVML)
                            let mut gpu_fans = Vec::new();
                            if let Some(nv) = nvapi_match {
                                for (fi, f) in nv.fans.iter().enumerate() {
                                    let duty = f.duty_pct.or_else(|| device.fan_speed(fi as u32));
                                    gpu_fans.push(GpuFanTelemetry {
                                        index: fi as u32,
                                        rpm: f.rpm,
                                        duty_pct: duty,
                                    });
                                    if let Some(rpm) = f.rpm {
                                        extra_fans.push(Sensor {
                                            key: format!("nvapi:gpu{i}:fan{fi}"),
                                            label: format!("{short_name} · Fan {}", fi + 1),
                                            source: "NVAPI",
                                            domain: HardwareDomain::Gpu,
                                            device: name.clone(),
                                            value: Some(rpm as f32),
                                            unit: Unit::Rpm,
                                            cpu_core: false,
                                            hot_spot: false,
                                        });
                                    }
                                }
                            }
                            if gpu_fans.is_empty() {
                                let num_fans = device.num_fans().unwrap_or(1).min(4);
                                for fi in 0..num_fans {
                                    if let Some(duty) = device.fan_speed(fi) {
                                        gpu_fans.push(GpuFanTelemetry {
                                            index: fi,
                                            rpm: None,
                                            duty_pct: Some(duty),
                                        });
                                    }
                                }
                            }

                            for f in &gpu_fans {
                                if let Some(duty) = f.duty_pct {
                                    extra_metrics.push(Sensor {
                                        key: format!("nvml:gpu{i}:fan_pwm_{}", f.index),
                                        label: format!("{short_name} · Fan {} PWM", f.index + 1),
                                        source: "NVML",
                                        domain: HardwareDomain::Gpu,
                                        device: name.clone(),
                                        value: Some((duty as f32).clamp(0.0, 100.0)),
                                        unit: Unit::Percent,
                                        cpu_core: false,
                                        hot_spot: false,
                                    });
                                }
                            }

                            let vram_type = nvapi_match
                                .map(|n| n.vram_type.to_owned())
                                .unwrap_or_default();
                            let vram_bus_width = nvapi_match.and_then(|n| n.vram_bus_width);
                            let vram_vendor = nvapi_match
                                .map(|n| n.vram_vendor.to_owned())
                                .unwrap_or_default();
                            let vram_bandwidth_gbps = clk_max_mem
                                .or(clk_mem)
                                .zip(vram_bus_width)
                                .and_then(|(mhz, bits)| {
                                    estimate_vram_bandwidth_gbps(mhz, bits, &vram_type)
                                });

                            let pcie_gen_current = device.current_pcie_link_gen();
                            let pcie_gen_max = device.max_pcie_link_gen();
                            let pcie_width_current = device.current_pcie_link_width();
                            let pcie_width_max = device.max_pcie_link_width();
                            let pcie_tx_kbps = device.pcie_throughput(nvl::PCIE_UTIL_TX_BYTES);
                            let pcie_rx_kbps = device.pcie_throughput(nvl::PCIE_UTIL_RX_BYTES);
                            let pstate = device
                                .performance_state()
                                .map(format_pstate)
                                .unwrap_or_default();
                            let throttle_mask_opt = device.current_throttle_reasons();
                            let throttle_reasons_mask = throttle_mask_opt.unwrap_or(0);
                            let throttle_reasons = throttle_mask_opt
                                .map(decode_throttle_reasons)
                                .unwrap_or_default();
                            if let Some(mask) = throttle_mask_opt {
                                for (idx, label, active) in [
                                    (0, "Power Limit", (mask & 0x04 != 0) || (mask & 0x80 != 0)),
                                    (1, "Temperature Limit", (mask & 0x60) != 0),
                                    (2, "HW Slowdown / Voltage Limit", (mask & 0x08) != 0),
                                    (3, "Utilization Limit", (mask & 0x01) != 0),
                                    (4, "Sync Boost Limit", (mask & 0x10) != 0),
                                ] {
                                    extra_metrics.push(Sensor {
                                        key: format!("nvml:gpu{i}:limit_{idx}"),
                                        label: format!("{short_name} · {label}"),
                                        source: "NVML",
                                        domain: HardwareDomain::Gpu,
                                        device: name.clone(),
                                        value: Some(if active { 1.0 } else { 0.0 }),
                                        unit: Unit::Flag,
                                        cpu_core: false,
                                        hot_spot: false,
                                    });
                                }
                            }
                            let vbios_version = device.vbios_version().unwrap_or_default();
                            let architecture =
                                device.architecture().map(str::to_owned).unwrap_or_default();
                            let cuda_compute = device
                                .cuda_compute_capability()
                                .map(|(maj, min)| format!("{maj}.{min}"))
                                .unwrap_or_default();

                            let matched_index = pci.as_ref().and_then(|pci| {
                                match_nvml_adapter(
                                    pci.pci_device_id,
                                    devices.iter().map(|entry| {
                                        entry.as_ref()?.1.as_ref().map(|p| p.pci_device_id)
                                    }),
                                    adapters.iter().enumerate().filter_map(|(index, adapter)| {
                                        (!adapter.software).then_some((
                                            index,
                                            adapter.vendor_id,
                                            adapter.device_id,
                                        ))
                                    }),
                                )
                            });
                            let matched_adapter = matched_index.map(|index| {
                                matched_adapter_indices.push(index);
                                &adapters[index]
                            });
                            #[cfg(target_os = "windows")]
                            let shared_memory_bytes = matched_adapter
                                .and_then(|a| dxgi_adapter_details(&a.handle))
                                .map(|(_, _, shared)| shared);
                            #[cfg(not(target_os = "windows"))]
                            let shared_memory_bytes = None;

                            let load = util
                                .as_ref()
                                .map(|v| format!("{}% load", v.gpu))
                                .unwrap_or_else(|| "load unavailable".into());
                            let temp_s = temp_core_c
                                .map(|v| match temp_hotspot_c {
                                    Some(hs) => format!("{v:.1} °C (Hot Spot {hs:.1} °C)"),
                                    None => format!("{v:.1} °C"),
                                })
                                .unwrap_or_else(|| "temperature unavailable".into());
                            let mem_s = mem_info
                                .as_ref()
                                .map(|v| {
                                    format!(
                                        "{:.1} / {:.1} GiB VRAM",
                                        v.used as f64 / 1_073_741_824.0,
                                        v.total as f64 / 1_073_741_824.0
                                    )
                                })
                                .unwrap_or_else(|| "VRAM unavailable".into());
                            let clk_s = clk_gr
                                .map(|v| format!("{v} MHz graphics clock"))
                                .unwrap_or_else(|| "graphics clock unavailable".into());
                            let pwr_s = power_draw_w
                                .map(|v| format!("{v:.1} W"))
                                .unwrap_or_else(|| "power unavailable".into());
                            let fan_s = gpu_fans
                                .first()
                                .and_then(|f| match (f.rpm, f.duty_pct) {
                                    (Some(rpm), Some(pct)) if rpm > 0 => {
                                        Some(format!("{rpm} RPM ({pct}%)"))
                                    }
                                    (_, Some(pct)) => Some(format!("{pct}% fan")),
                                    (Some(rpm), None) => Some(format!("{rpm} RPM")),
                                    (None, None) => None,
                                })
                                .unwrap_or_else(|| "fan speed unavailable".into());
                            let drv_s = if driver_ver.is_empty() {
                                "driver version unavailable".into()
                            } else {
                                format!("driver {driver_ver}")
                            };
                            nvidia.push(Gpu {
                                name: name.clone(),
                                detail: format!(
                                    "NVML device {i} · {load} · {temp_s} · {mem_s} · {clk_s} · {pwr_s} · {fan_s} · {drv_s}"
                                ),
                            });
                            gpu_telemetry.push(GpuTelemetry {
                                name,
                                backend: matched_adapter
                                    .map_or_else(String::new, |a| a.backend.clone()),
                                software: false,
                                vendor_id: matched_adapter.map_or(0x10DE, |a| a.vendor_id),
                                device_id: matched_adapter.map_or(0, |a| a.device_id),
                                pci_bus_id,
                                architecture,
                                driver_version: driver_ver.clone(),
                                vbios_version,
                                cuda_compute,
                                cuda_cores: nvapi_match.and_then(|n| n.cuda_cores),
                                vram_total_bytes: mem_info.as_ref().map(|m| m.total),
                                vram_used_bytes: mem_info.as_ref().map(|m| m.used),
                                vram_free_bytes: mem_info.as_ref().map(|m| m.free),
                                shared_memory_bytes,
                                vram_type,
                                vram_bus_width,
                                vram_vendor,
                                vram_bandwidth_gbps,
                                temp_core_c,
                                temp_hotspot_c,
                                temp_memory_c: None,
                                temp_slowdown_c,
                                temp_shutdown_c,
                                clock_graphics_mhz: clk_gr,
                                clock_sm_mhz: clk_sm,
                                clock_memory_mhz: clk_mem,
                                clock_video_mhz: clk_vid,
                                clock_max_graphics_mhz: clk_max_gr,
                                clock_max_memory_mhz: clk_max_mem,
                                util_gpu_pct: util.as_ref().map(|u| u.gpu),
                                util_memory_pct: util.as_ref().map(|u| u.memory),
                                util_encoder_pct: enc_util,
                                util_decoder_pct: dec_util,
                                power_draw_w,
                                power_limit_w,
                                power_default_limit_w,
                                voltage_mv,
                                pcie_gen_current,
                                pcie_gen_max,
                                pcie_width_current,
                                pcie_width_max,
                                pcie_tx_kbps,
                                pcie_rx_kbps,
                                pstate,
                                throttle_reasons,
                                throttle_reasons_mask,
                                fans: gpu_fans,
                            });
                        }
                    }
                }
            }

            let physical_cores = system.physical_core_count();
            let cpu_brand_str = system
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "CPU".into());

            // Include non-NVML adapters (AMD, Intel, Apple Silicon, software) in gpu_telemetry too!
            #[cfg(target_os = "windows")]
            let pdh_gpu_samples = pdh_gpu.as_mut().map(|r| r.sample()).unwrap_or_default();
            #[cfg(target_os = "windows")]
            let amd_adl_samples = amd_adl.as_ref().map(|c| c.sample()).unwrap_or_default();
            #[cfg(target_os = "windows")]
            let mut amd_adl_cursor = 0usize;

            for (_index, adapter) in adapters.iter().enumerate() {
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                if matched_adapter_indices.contains(&_index) {
                    continue;
                }
                #[cfg(target_os = "windows")]
                let (
                    vram_total_bytes,
                    vram_used_bytes,
                    vram_free_bytes,
                    shared_memory_bytes,
                    mut util_gpu_pct,
                    util_encoder_pct,
                    util_decoder_pct,
                ) = match dxgi_adapter_details(&adapter.handle) {
                    Some((luid, dedicated, shared)) => {
                        let perf = pdh_gpu_samples.get(&luid).copied().unwrap_or_default();
                        let total = (dedicated > 0).then_some(dedicated);
                        let used = perf.vram_used_bytes.filter(|&b| b > 0 || total.is_some());
                        let free = total.zip(used).map(|(t, u)| t.saturating_sub(u));
                        (
                            total,
                            used,
                            free,
                            (shared > 0).then_some(shared),
                            perf.util_gpu_pct,
                            perf.util_encoder_pct,
                            perf.util_decoder_pct,
                        )
                    }
                    None => (None, None, None, None, None, None, None),
                };
                #[cfg(not(target_os = "windows"))]
                let (
                    vram_total_bytes,
                    vram_used_bytes,
                    vram_free_bytes,
                    shared_memory_bytes,
                    util_gpu_pct,
                    util_encoder_pct,
                    util_decoder_pct,
                ) = (None, None, None, None, None, None::<u32>, None::<u32>);

                #[cfg(target_os = "windows")]
                let amd_match = if adapter.vendor_id == 0x1002 && !adapter.software {
                    let matched = amd_adl_samples
                        .iter()
                        .find(|a| a.name.eq_ignore_ascii_case(&adapter.name))
                        .or_else(|| amd_adl_samples.get(amd_adl_cursor));
                    if matched.is_some() {
                        amd_adl_cursor += 1;
                    }
                    matched
                } else {
                    None
                };

                #[allow(unused_mut)]
                let mut temp_core_c = None;
                #[allow(unused_mut)]
                let mut temp_hotspot_c = None;
                #[allow(unused_mut)]
                let mut temp_memory_c = None;
                #[allow(unused_mut)]
                let mut clock_graphics_mhz = None;
                #[allow(unused_mut)]
                let mut clock_memory_mhz = None;
                #[allow(unused_mut)]
                let mut clock_video_mhz = None;
                #[allow(unused_mut)]
                let mut power_draw_w = None;
                #[allow(unused_mut)]
                let mut voltage_mv = None;
                #[allow(unused_mut)]
                let mut util_memory_pct = None;
                #[allow(unused_mut)]
                let mut amd_fans = Vec::new();

                #[cfg(target_os = "windows")]
                if let Some(amd) = amd_match {
                    let short_name = short_gpu_sensor_prefix(&adapter.name);
                    temp_core_c = amd.temp_edge_c;
                    temp_hotspot_c = amd.temp_hotspot_c;
                    temp_memory_c = amd.temp_memory_c;
                    clock_graphics_mhz = amd.clock_gfx_mhz;
                    clock_memory_mhz = amd.clock_mem_mhz;
                    clock_video_mhz = amd.clock_video_mhz;
                    power_draw_w = amd.power_w;
                    voltage_mv = amd.voltage_mv;
                    util_memory_pct = amd.util_mem_pct;
                    if util_gpu_pct.is_none() {
                        util_gpu_pct = amd.util_gpu_pct;
                    }
                    if let Some(c) = amd.temp_edge_c {
                        extra_temps.push(Sensor {
                            key: format!("adl:gpu{_index}:core"),
                            label: format!("{short_name} · Core"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(c),
                            unit: Unit::Celsius,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(hs) = amd.temp_hotspot_c {
                        extra_temps.push(Sensor {
                            key: format!("adl:gpu{_index}:hotspot"),
                            label: format!("{short_name} · Hot Spot"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(hs),
                            unit: Unit::Celsius,
                            cpu_core: false,
                            hot_spot: true,
                        });
                    }
                    if let Some(mc) = amd.temp_memory_c {
                        extra_temps.push(Sensor {
                            key: format!("adl:gpu{_index}:mem_temp"),
                            label: format!("{short_name} · Memory Temp"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(mc),
                            unit: Unit::Celsius,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if amd.fan_rpm.is_some() || amd.fan_duty_pct.is_some() {
                        amd_fans.push(GpuFanTelemetry {
                            index: 0,
                            rpm: amd.fan_rpm,
                            duty_pct: amd.fan_duty_pct,
                        });
                    }
                    if let Some(rpm) = amd.fan_rpm {
                        extra_fans.push(Sensor {
                            key: format!("adl:gpu{_index}:fan0"),
                            label: format!("{short_name} · Fan 1"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(rpm as f32),
                            unit: Unit::Rpm,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(duty) = amd.fan_duty_pct {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:fan_pwm_0"),
                            label: format!("{short_name} · Fan 1 PWM"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(duty as f32),
                            unit: Unit::Percent,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(w) = amd.power_w {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:power"),
                            label: format!("{short_name} · Power"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(w),
                            unit: Unit::Watts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(mv) = amd.voltage_mv {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:voltage"),
                            label: format!("{short_name} · Core Voltage"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(mv / 1000.0),
                            unit: Unit::Volts,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(mhz) = amd.clock_gfx_mhz {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:clk_0_core"),
                            label: format!("{short_name} · Graphics Clock"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(mhz as f32),
                            unit: Unit::Mhz,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(mhz) = amd.clock_mem_mhz {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:clk_2_mem"),
                            label: format!("{short_name} · Memory Clock"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(mhz as f32),
                            unit: Unit::Mhz,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(mhz) = amd.clock_video_mhz {
                        extra_metrics.push(Sensor {
                            key: format!("adl:gpu{_index}:clk_3_video"),
                            label: format!("{short_name} · Video Clock"),
                            source: "ADL",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(mhz as f32),
                            unit: Unit::Mhz,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }

                if !adapter.software {
                    let short_name = short_gpu_sensor_prefix(&adapter.name);
                    if let Some(u) = util_gpu_pct {
                        extra_metrics.push(Sensor {
                            key: format!("pdh:gpu{_index}:util_0_gpu"),
                            label: format!("{short_name} · GPU Load"),
                            source: "PDH",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some((u as f32).clamp(0.0, 100.0)),
                            unit: Unit::Percent,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let (Some(used), Some(total)) =
                        (vram_used_bytes, vram_total_bytes.filter(|&t| t > 0))
                    {
                        let pct = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
                        extra_metrics.push(Sensor {
                            key: format!("pdh:gpu{_index}:util_1_vram"),
                            label: format!("{short_name} · Memory Used"),
                            source: "PDH",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some(pct as f32),
                            unit: Unit::Percent,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                    if let Some(vid) = match (util_encoder_pct, util_decoder_pct) {
                        (Some(e), Some(d)) => Some(e.max(d)),
                        (Some(e), None) => Some(e),
                        (None, Some(d)) => Some(d),
                        (None, None) => None,
                    } {
                        extra_metrics.push(Sensor {
                            key: format!("pdh:gpu{_index}:util_3_video"),
                            label: format!("{short_name} · Video Engine"),
                            source: "PDH",
                            domain: HardwareDomain::Gpu,
                            device: adapter.name.clone(),
                            value: Some((vid as f32).clamp(0.0, 100.0)),
                            unit: Unit::Percent,
                            cpu_core: false,
                            hot_spot: false,
                        });
                    }
                }

                gpu_telemetry.push(GpuTelemetry {
                    name: adapter.name.clone(),
                    backend: adapter.backend.clone(),
                    software: adapter.software,
                    vendor_id: adapter.vendor_id,
                    device_id: adapter.device_id,
                    driver_version: adapter.driver_info.clone(),
                    vram_total_bytes,
                    vram_used_bytes,
                    vram_free_bytes,
                    shared_memory_bytes,
                    temp_core_c,
                    temp_hotspot_c,
                    temp_memory_c,
                    clock_graphics_mhz,
                    clock_memory_mhz,
                    clock_video_mhz,
                    power_draw_w,
                    voltage_mv,
                    util_gpu_pct,
                    util_memory_pct,
                    util_encoder_pct,
                    util_decoder_pct,
                    fans: amd_fans,
                    ..Default::default()
                });
            }

            // Publish mounted storage volume utilization (%) under Storage.
            for (di, d) in disks
                .list()
                .iter()
                .filter(|d| !is_synthetic_volume(&d.mount_point().to_string_lossy()))
                .enumerate()
            {
                let total = d.total_space();
                if total > 0 {
                    let mount = d
                        .mount_point()
                        .to_string_lossy()
                        .trim_end_matches('\\')
                        .to_owned();
                    let label_mount = if mount.is_empty() {
                        d.mount_point().to_string_lossy().into_owned()
                    } else {
                        mount
                    };
                    let used = total.saturating_sub(d.available_space());
                    let pct = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                    extra_metrics.push(Sensor {
                        key: format!("storage:space:{di:02}:{label_mount}"),
                        label: format!("Space ({label_mount})"),
                        source: "OS",
                        domain: HardwareDomain::Storage,
                        device: d.name().to_string_lossy().into_owned(),
                        value: Some(pct),
                        unit: Unit::Percent,
                        cpu_core: false,
                        hot_spot: false,
                    });
                }
            }

            // Publish disk temperatures from the Windows storage provider.
            for drive in &drive_health_cache {
                let dname = if drive.model.is_empty() {
                    format!("PhysicalDrive{}", drive.device_index)
                } else {
                    drive.model.clone()
                };
                if let Some(c) = drive.temperature_c {
                    extra_temps.push(Sensor {
                        key: format!("storage:disk{}:temp", drive.device_index),
                        label: format!("{dname} · Temperature"),
                        source: "Windows Storage",
                        domain: HardwareDomain::Storage,
                        device: dname.clone(),
                        value: Some(c),
                        unit: Unit::Celsius,
                        cpu_core: false,
                        hot_spot: false,
                    });
                }
                for (si, (sname, c)) in drive.extra_temps_c.iter().enumerate() {
                    extra_temps.push(Sensor {
                        key: format!("storage:disk{}:sensor{si}", drive.device_index),
                        label: format!("{dname} · {sname}"),
                        source: "Windows Storage",
                        domain: HardwareDomain::Storage,
                        device: dname.clone(),
                        value: Some(*c),
                        unit: Unit::Celsius,
                        cpu_core: false,
                        hot_spot: false,
                    });
                }
            }

            let cpu_usage = system.global_cpu_usage();
            let memory_total = system.total_memory();
            let memory_used = system.used_memory();
            let swap_total = system.total_swap();
            let swap_used = system.used_swap();
            let cores: Vec<f32> = system.cpus().iter().map(|c| c.cpu_usage()).collect();
            #[allow(unused_mut)]
            let mut core_mhz: Vec<u64> = system.cpus().iter().map(|c| c.frequency()).collect();
            #[allow(unused_mut)]
            let mut clock_source: &'static str = "OS";
            #[cfg(target_os = "windows")]
            if let Some(reader) = pdh_clocks.as_mut() {
                let live = reader.sample(cores.len());
                if live.len() == core_mhz.len() {
                    let mut any_pdh = false;
                    for (slot, mhz) in core_mhz.iter_mut().zip(live) {
                        if mhz > 0 {
                            *slot = mhz;
                            any_pdh = true;
                        }
                    }
                    if any_pdh {
                        clock_source = "PDH";
                    }
                }
            }

            // Emit per-physical-core live clocks (MHz) and utilizations (%) into the CPU sensor tree.
            let (phys_mhz, phys_load) =
                group_physical_core_metrics(&core_mhz, &cores, physical_cores);
            for (ci, &mhz) in phys_mhz.iter().enumerate() {
                if mhz > 0 {
                    extra_metrics.push(Sensor {
                        key: format!("cpu:clk:core{ci:03}"),
                        label: format!("Core #{ci}"),
                        source: clock_source,
                        domain: HardwareDomain::Cpu,
                        device: cpu_brand_str.clone(),
                        value: Some(mhz as f32),
                        unit: Unit::Mhz,
                        cpu_core: false,
                        hot_spot: false,
                    });
                }
            }
            for (ci, &load) in phys_load.iter().enumerate() {
                if load.is_finite() {
                    extra_metrics.push(Sensor {
                        key: format!("cpu:util:core{ci:03}"),
                        label: format!("Core #{ci} Load"),
                        source: "OS",
                        domain: HardwareDomain::Cpu,
                        device: cpu_brand_str.clone(),
                        value: Some(load.clamp(0.0, 100.0)),
                        unit: Unit::Percent,
                        cpu_core: false,
                        hot_spot: false,
                    });
                }
            }

            let cpu_range = if cores.is_empty() {
                Range::default()
            } else {
                observe(&mut cpu_bounds, cpu_usage)
            };
            let memory_range = if memory_total == 0 {
                Range::default()
            } else {
                observe(
                    &mut memory_bounds,
                    memory_used as f32 * 100.0 / memory_total as f32,
                )
            };
            let readings = sensors.as_mut().map(|reader| reader.readings());
            // Logical CPU tiles use only the platform reader's topology mapping.
            // Provider-labelled thermal channels are published independently below.
            #[allow(unused_mut)]
            let mut core_celsius = sensors
                .as_ref()
                .zip(readings.as_ref())
                .map_or_else(Vec::new, |(reader, readings)| {
                    reader.core_temperatures(readings, system.cpus())
                });

            #[cfg(target_os = "windows")]
            let pawnio_status = if let Some(engine) = pawnio_engine.as_mut() {
                let sample = engine.sample();
                if core_celsius.is_empty() && !sample.physical_core_temps.is_empty() {
                    let phys = sample.physical_core_temps.len();
                    let smt2 = phys * 2 == cores.len();
                    core_celsius = (0..cores.len())
                        .map(|li| {
                            let pi = if smt2 { li / 2 } else { li };
                            sample.physical_core_temps.get(pi).copied().flatten()
                        })
                        .collect();
                }
                extra_temps.extend(sample.temps);
                extra_fans.extend(sample.fans);
                extra_metrics.extend(sample.metrics);
                engine.status()
            } else {
                pawnio_init_status.clone()
            };
            #[cfg(not(target_os = "windows"))]
            let pawnio_status = crate::sensors::PawnIoStatus::NotApplicable;
            let mut temperatures: Vec<Temperature> = Vec::new();
            let mut fans: Vec<Fan> = Vec::new();
            let mut metrics: Vec<MetricReading> = Vec::new();

            match readings {
                Some(readings)
                    if !readings.temps.is_empty()
                        || !readings.fans.is_empty()
                        || !readings.metrics.is_empty() =>
                {
                    for sensor in readings.temps {
                        temperatures.push(track_temperature(&mut temp_stats, sensor));
                    }
                    for sensor in readings.fans {
                        fans.push(track_fan(&mut fan_bounds, sensor));
                    }
                    for sensor in readings.metrics {
                        metrics.push(track_metric(&mut metric_bounds, sensor));
                    }
                }
                _ => {
                    let fallback =
                        components.get_or_insert_with(Components::new_with_refreshed_list);
                    let mut counts = HashMap::<String, usize>::new();
                    for component in fallback.list() {
                        *counts.entry(component.label().to_owned()).or_default() += 1;
                    }
                    for (index, component) in fallback.list().iter().enumerate() {
                        let celsius = component
                            .temperature()
                            .filter(|value| value.is_finite() && *value > 0.0);
                        let label = component.label().to_owned();
                        let duplicate = counts.get(&label).copied().unwrap_or(0) > 1;
                        let stats = if duplicate {
                            temp_stats.remove(&label);
                            None
                        } else {
                            temperature_stats(&mut temp_stats, &label, celsius)
                        };
                        let key = if duplicate {
                            format!("{label} · ambiguous #{index}")
                        } else {
                            label.clone()
                        };
                        let domain = crate::sensors::classify_domain("", &label, &key);
                        temperatures.push(Temperature {
                            key,
                            label: label.clone(),
                            source: "sysinfo",
                            domain,
                            device: domain.label().to_owned(),
                            celsius,
                            min: stats.map(|value| value.min),
                            max: stats.map(|value| value.max),
                            average: stats.map(|value| value.mean as f32),
                            cpu_core: false,
                            hot_spot: crate::sensors::is_hotspot_label(&label),
                        });
                    }
                }
            }

            #[cfg(target_os = "windows")]
            let external_thermals = {
                let port = control
                    .as_ref()
                    .map_or(0, |c| c.lhm_port.load(Ordering::Relaxed));
                let (status, readings) = external_feed.sample(port);
                for sensor in readings {
                    match sensor.unit {
                        Unit::Celsius => {
                            temperatures.push(track_temperature(&mut temp_stats, sensor))
                        }
                        Unit::Rpm => fans.push(track_fan(&mut fan_bounds, sensor)),
                        _ => metrics.push(track_metric(&mut metric_bounds, sensor)),
                    }
                }
                status
            };
            #[cfg(not(target_os = "windows"))]
            let external_thermals = ExternalThermals::Disabled;

            #[cfg(target_os = "windows")]
            let hwinfo_thermals = {
                let enabled = control
                    .as_ref()
                    .is_some_and(|c| c.hwinfo_gadget_enabled.load(Ordering::Relaxed));
                let (status, readings) = crate::sensors::hwinfo::sample(enabled);
                for sensor in readings {
                    match sensor.unit {
                        Unit::Celsius => {
                            temperatures.push(track_temperature(&mut temp_stats, sensor))
                        }
                        Unit::Rpm => fans.push(track_fan(&mut fan_bounds, sensor)),
                        _ => metrics.push(track_metric(&mut metric_bounds, sensor)),
                    }
                }
                status
            };
            #[cfg(not(target_os = "windows"))]
            let hwinfo_thermals = ExternalThermals::Disabled;

            for sensor in extra_temps {
                temperatures.push(track_temperature(&mut temp_stats, sensor));
            }
            for sensor in extra_fans {
                fans.push(track_fan(&mut fan_bounds, sensor));
            }
            for sensor in extra_metrics {
                metrics.push(track_metric(&mut metric_bounds, sensor));
            }

            // Sort temperatures cleanly by HardwareDomain, then hot_spot/cpu_core, then key
            temperatures.sort_by(|a, b| {
                a.domain
                    .cmp(&b.domain)
                    .then_with(|| a.device.cmp(&b.device))
                    .then_with(|| a.key.cmp(&b.key))
            });
            fans.sort_by(|a, b| a.domain.cmp(&b.domain).then_with(|| a.key.cmp(&b.key)));
            metrics.sort_by(|a, b| a.domain.cmp(&b.domain).then_with(|| a.key.cmp(&b.key)));

            let mut network_list: Vec<Network> = networks
                .iter()
                .map(|(name, data)| Network {
                    name: name.clone(),
                    received: data.received(),
                    transmitted: data.transmitted(),
                })
                .collect();
            network_list.sort_by(|a, b| a.name.cmp(&b.name));
            let mut gpus = merge_gpu_lists(adapter_inventory.clone(), nvidia);
            gpus.extend(mac_gpu_sample.iter().cloned());
            let snapshot = Snapshot {
                cpu_name: system
                    .cpus()
                    .first()
                    .map(|c| c.brand().trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Unavailable".into()),
                gpu_backend: backend_label().to_owned(),
                cpu_usage,
                cores,
                core_mhz,
                core_celsius,
                memory_total,
                memory_used,
                memory_available: system.available_memory(),
                swap_total,
                swap_used,
                disks: disks
                    .list()
                    .iter()
                    .filter(|d| !is_synthetic_volume(&d.mount_point().to_string_lossy()))
                    .map(|d| {
                        let usage = d.usage();
                        Disk {
                            name: d.name().to_string_lossy().into_owned(),
                            mount: d.mount_point().to_string_lossy().into_owned(),
                            kind: format!("{:?}", d.kind()),
                            total: d.total_space(),
                            available: d.available_space(),
                            read: usage.read_bytes,
                            written: usage.written_bytes,
                        }
                    })
                    .collect(),
                drive_health: drive_health_cache.clone(),
                networks: network_list,
                network_interval_seconds: (network_interval_seconds > 0.0)
                    .then_some(network_interval_seconds),
                processes: process_cache.clone(),
                gpus,
                gpu_telemetry,
                adapters: adapters.clone(),
                temperatures,
                external_thermals,
                hwinfo_thermals,
                pawnio_status,
                fans,
                metrics,
                cpu_range,
                memory_range,
                updated_at: Some(Instant::now()),
                ready: true,
            };
            publish(&shared, snapshot, &notify);
            let period =
                Duration::from_millis(interval_ms.load(Ordering::Relaxed).clamp(250, 5000));
            if control.is_some() {
                thread::park_timeout(period.saturating_sub(batch_started.elapsed()));
            } else {
                while !stop.load(Ordering::Relaxed) {
                    let remaining = period.saturating_sub(batch_started.elapsed());
                    if remaining.is_zero() {
                        break;
                    }
                    thread::sleep(remaining.min(Duration::from_millis(25)));
                }
            }
        }
    })
}

fn sample_due(last: Option<Instant>, now: Instant, period: Duration) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= period)
}

fn publish(shared: &Mutex<Arc<Snapshot>>, snapshot: Snapshot, notify: impl FnOnce()) {
    if let Ok(mut out) = shared.lock() {
        *out = Arc::new(snapshot);
        drop(out);
        notify();
    }
}

#[derive(Clone, Copy)]
struct TemperatureStats {
    min: f32,
    max: f32,
    mean: f64,
    count: u64,
}

fn temperature_stats(
    session: &mut HashMap<String, TemperatureStats>,
    key: &str,
    current: Option<f32>,
) -> Option<TemperatureStats> {
    if let Some(value) = current.filter(|v| v.is_finite()) {
        let stats = session.entry(key.to_owned()).or_insert(TemperatureStats {
            min: value,
            max: value,
            mean: 0.0,
            count: 0,
        });
        stats.min = stats.min.min(value);
        stats.max = stats.max.max(value);
        stats.count = stats.count.saturating_add(1);
        stats.mean += (f64::from(value) - stats.mean) / stats.count as f64;
        Some(*stats)
    } else {
        session.get(key).copied()
    }
}

fn track_temperature(
    session: &mut HashMap<String, TemperatureStats>,
    sensor: Sensor,
) -> Temperature {
    let celsius = sensor.value.filter(|value| value.is_finite());
    let stats = temperature_stats(session, &sensor.key, celsius);
    Temperature {
        key: sensor.key,
        label: sensor.label,
        source: sensor.source,
        domain: sensor.domain,
        device: sensor.device,
        celsius,
        min: stats.map(|value| value.min),
        max: stats.map(|value| value.max),
        average: stats.map(|value| value.mean as f32),
        cpu_core: sensor.cpu_core,
        hot_spot: sensor.hot_spot,
    }
}

fn track_fan(bounds: &mut HashMap<String, (f32, f32)>, sensor: Sensor) -> Fan {
    let (min, max) = note(bounds, &sensor.key, sensor.value);
    Fan {
        key: sensor.key,
        label: sensor.label,
        source: sensor.source,
        domain: sensor.domain,
        device: sensor.device,
        rpm: sensor.value,
        min,
        max,
    }
}

fn track_metric(bounds: &mut HashMap<String, (f32, f32)>, sensor: Sensor) -> MetricReading {
    let (min, max) = note(bounds, &sensor.key, sensor.value);
    MetricReading {
        key: sensor.key,
        label: sensor.label,
        source: sensor.source,
        domain: sensor.domain,
        device: sensor.device,
        value: sensor.value,
        min,
        max,
        unit: sensor.unit.suffix(),
    }
}

fn note(
    bounds: &mut HashMap<String, (f32, f32)>,
    key: &str,
    value: Option<f32>,
) -> (Option<f32>, Option<f32>) {
    match value {
        Some(value) => {
            let entry = bounds.entry(key.to_owned()).or_insert((value, value));
            entry.0 = entry.0.min(value);
            entry.1 = entry.1.max(value);
            (Some(entry.0), Some(entry.1))
        }
        None => (None, None),
    }
}

fn observe(bounds: &mut Option<(f32, f32)>, value: f32) -> Range {
    let entry = bounds.get_or_insert((value, value));
    entry.0 = entry.0.min(value);
    entry.1 = entry.1.max(value);
    Range {
        min: Some(entry.0),
        max: Some(entry.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    fn nvapi_telemetry_requires_independent_unique_pci_identity() {
        use crate::sensors::nvapi::NvApiGpuInfo;

        let gpu = |pci_bus, pci_slot, voltage_mv| NvApiGpuInfo {
            pci_bus,
            pci_slot,
            voltage_mv: Some(voltage_mv),
            ..Default::default()
        };
        let first = gpu(Some(1), Some(0), 800.0);
        let second = gpu(Some(2), Some(0), 950.0);
        let reversed = [second.clone(), first.clone()];
        let slots = [(1, 0), (2, 0)];
        assert_eq!(
            match_nvapi_gpu(&reversed, &slots, slots[0]).and_then(|gpu| gpu.voltage_mv),
            Some(800.0)
        );

        let missing = [gpu(Some(1), None, 800.0), second];
        assert!(match_nvapi_gpu(&missing, &slots, slots[0]).is_none());
        assert!(match_nvapi_gpu(&[first.clone(), first], &slots, slots[0]).is_none());
        assert!(match_nvapi_gpu(&reversed, &[(1, 0), (1, 0)], slots[0]).is_none());
    }

    #[test]
    #[ignore = "requires a hardware adapter and a working graphics driver"]
    fn discovered_hardware_adapter_opens_a_device() {
        let adapter = super::discover_adapters()
            .into_iter()
            .find(|adapter| !adapter.software)
            .expect("a hardware graphics adapter");
        println!("{} ({})", adapter.name, adapter.backend);
        adapter
            .handle
            .probe_device()
            .expect("adapter remains usable after enumeration");
    }

    #[test]
    fn core_channels_keep_separate_session_stats_through_gaps_and_reset() {
        let mut session = HashMap::new();
        let sample = |session: &mut _, suffix, value| {
            track_temperature(
                session,
                Sensor {
                    key: format!("feed:/intelcpu/{suffix}/temperature/2"),
                    label: "Core #1".into(),
                    source: "Local Feed",
                    domain: HardwareDomain::Cpu,
                    device: "Intel CPU".into(),
                    value,
                    unit: Unit::Celsius,
                    cpu_core: true,
                    hot_spot: false,
                },
            )
        };
        let _ = sample(&mut session, 0, Some(40.0));
        let _ = sample(&mut session, 0, Some(60.0));
        let _ = sample(&mut session, 1, Some(70.0));
        let first = sample(&mut session, 0, None);
        assert_eq!(first.celsius, None);
        assert_eq!(
            (first.min, first.max, first.average),
            (Some(40.0), Some(60.0), Some(50.0))
        );
        assert!(first.cpu_core);
        assert_eq!(first.domain, HardwareDomain::Cpu);
        let second = sample(&mut session, 1, Some(f32::NAN));
        assert_eq!((second.celsius, second.average), (None, Some(70.0)));
        session.clear();
        let reset = sample(&mut session, 0, Some(42.0));
        assert_eq!(
            (reset.min, reset.max, reset.average),
            (Some(42.0), Some(42.0), Some(42.0))
        );
    }

    #[test]
    fn bandwidth_estimator_matches_rtx_2080_ti_gddr6() {
        // 7000 MHz NVML memory clock × 2 × 352-bit / 8000 = 616.0 GB/s
        let bw = estimate_vram_bandwidth_gbps(7000, 352, "GDDR6").unwrap();
        assert!((bw - 616.0).abs() < 0.1);
    }

    #[test]
    fn groups_smt_threads_into_physical_core_clocks_and_loads() {
        let mhz = vec![4100, 3950, 4200, 4150, 3600, 3800, 3500, 3550];
        let loads = vec![40.0, 20.0, 80.0, 60.0, 10.0, 30.0, 5.0, 15.0];
        let (pmhz, pload) = group_physical_core_metrics(&mhz, &loads, Some(4));
        assert_eq!(pmhz, vec![4100, 4200, 3800, 3550]);
        assert_eq!(pload, vec![30.0, 70.0, 20.0, 10.0]);
        // Non-SMT / odd topology passes through unchanged
        let (raw_mhz, raw_load) = group_physical_core_metrics(&mhz, &loads, Some(8));
        assert_eq!(raw_mhz, mhz);
        assert_eq!(raw_load, loads);
    }

    #[test]
    fn publish_notifies_after_readers_can_access_the_new_snapshot() {
        let shared = Mutex::new(Arc::new(Snapshot::default()));
        let updated_at = Instant::now();
        let mut notified = false;
        publish(
            &shared,
            Snapshot {
                updated_at: Some(updated_at),
                ready: true,
                ..Snapshot::default()
            },
            || {
                let snapshot = shared.try_lock().expect("snapshot lock must be released");
                assert!(snapshot.ready);
                assert_eq!(snapshot.updated_at, Some(updated_at));
                notified = true;
            },
        );
        assert!(notified);
    }

    #[test]
    fn min_and_max_follow_samples_and_ignore_gaps() {
        let mut bounds = HashMap::new();
        assert_eq!(
            note(&mut bounds, "TC0P", Some(70.0)),
            (Some(70.0), Some(70.0))
        );
        assert_eq!(
            note(&mut bounds, "TC0P", Some(55.0)),
            (Some(55.0), Some(70.0))
        );
        assert_eq!(
            note(&mut bounds, "TC0P", Some(92.5)),
            (Some(55.0), Some(92.5))
        );
        assert_eq!(note(&mut bounds, "TC0P", None), (None, None));
        assert_eq!(
            note(&mut bounds, "TC0P", Some(60.0)),
            (Some(55.0), Some(92.5))
        );
        bounds.clear();
        assert_eq!(
            note(&mut bounds, "TC0P", Some(61.0)),
            (Some(61.0), Some(61.0))
        );
    }

    #[test]
    fn usage_range_accumulates_for_the_session() {
        let mut bounds = None;
        assert_eq!(observe(&mut bounds, 12.0).min, Some(12.0));
        let range = observe(&mut bounds, 4.0);
        assert_eq!((range.min, range.max), (Some(4.0), Some(12.0)));
        let range = observe(&mut bounds, 99.0);
        assert_eq!((range.min, range.max), (Some(4.0), Some(99.0)));
    }

    fn g(name: &str, detail: &str) -> Gpu {
        Gpu {
            name: name.into(),
            detail: detail.into(),
        }
    }
    #[test]
    fn ioreg_counters_are_unmapped_and_invalid_values_are_omitted() {
        let output = r#"+-o IntelAccelerator <class X>
  \"PerformanceStatistics\" = {\"Device Utilization %\"=11,\"Device Utilization % at cur p-state\"=43}
+-o Other <class X>
  \"PerformanceStatistics\" = {\"Device Utilization %\"=101}
"#
        .replace("\\\"", "\"");
        let sources = parse_ioreg_gpu(&output);
        assert_eq!(sources.len(), 1);
        assert!(sources[0].detail.contains("Device Utilization %: 11%"));
        assert!(sources[0].detail.contains("cur p-state: 43%"));
        assert!(sources[0].detail.contains("mapping unverified"));
    }
    #[test]
    fn unique_names_are_merged() {
        let r = merge_gpu_lists(vec![g("GPU A", "adapter")], vec![g("gpu a", "nvml")]);
        assert_eq!(r.len(), 1);
        assert!(r[0].detail.contains("nvml"));
    }
    #[test]
    fn unmatched_names_disclose_possible_overlap() {
        let result = merge_gpu_lists(
            vec![g("GPU A", "adapter")],
            vec![g("GPU A variant", "nvml")],
        );
        assert_eq!(result.len(), 2);
        assert!(result[1].detail.contains("may overlap"));
        assert!(result[1].name.starts_with("NVML sensor source:"));
    }
    #[test]
    fn identical_devices_are_not_collapsed_or_misattributed() {
        let r = merge_gpu_lists(
            vec![g("GPU A", "adapter 1"), g("GPU A", "adapter 2")],
            vec![g("GPU A", "nvml 1"), g("GPU A", "nvml 2")],
        );
        assert_eq!(r.len(), 4);
        assert!(r.iter().all(|v| v.detail.contains("ambiguous")));
    }

    #[test]
    fn nvml_details_require_a_unique_pci_model_on_both_sides() {
        let pci_id = 0x1e04_10de;
        let nvml = [Some(pci_id), Some(0x2684_10de)];
        let adapters = [(0, 0x10de, 0x2684), (1, 0x10de, 0x1e04)];
        assert_eq!(
            match_nvml_adapter(pci_id, nvml.into_iter(), adapters.into_iter()),
            Some(1)
        );
        assert!(match_nvml_adapter(
            pci_id,
            [Some(pci_id), Some(pci_id)].into_iter(),
            adapters.into_iter()
        )
        .is_none());
        assert!(match_nvml_adapter(
            pci_id,
            [Some(pci_id), None].into_iter(),
            adapters.into_iter()
        )
        .is_none());
        assert!(match_nvml_adapter(
            pci_id,
            nvml.into_iter(),
            [(0, 0x10de, 0x1e04), (1, 0x10de, 0x1e04)].into_iter()
        )
        .is_none());
        assert!(
            match_nvml_adapter(pci_id, nvml.into_iter(), [(1, 0x1002, 0x1e04)].into_iter())
                .is_none()
        );
    }

    #[test]
    fn excludes_userland_threads_while_keeping_processes_and_kernel_threads() {
        assert!(should_include_process(None));
        assert!(should_include_process(Some(ThreadKind::Kernel)));
        assert!(!should_include_process(Some(ThreadKind::Userland)));
    }

    #[test]
    fn process_sampling_keeps_single_leader_for_multithreaded_self() {
        let ready = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let ready_worker = Arc::clone(&ready);
        let stop_worker = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("mh-thread-check".into())
            .spawn(move || {
                ready_worker.store(true, Ordering::Relaxed);
                while !stop_worker.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
            })
            .unwrap();
        while !ready.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(1));
        }

        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let filtered: Vec<_> = system
            .processes()
            .iter()
            .filter(|(_, p)| should_include_process(p.thread_kind()))
            .collect();
        let own_pid = std::process::id();
        assert_eq!(
            filtered
                .iter()
                .filter(|(pid, _)| pid.as_u32() == own_pid)
                .count(),
            1
        );
        assert!(filtered
            .iter()
            .all(|(_, p)| p.thread_kind() != Some(ThreadKind::Userland)));
        assert!(filtered
            .iter()
            .all(|(_, p)| p.name().to_string_lossy() != "mh-thread-check"));

        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}
