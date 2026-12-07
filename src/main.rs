#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod host;
mod ui;

use crate::ui::{
    shell::{
        expanded_window_size, floating_hud, COMPACT_SIZE, MIN_WINDOW_SIZE, SECONDARY_NAV_MIN_WIDTH,
    },
    theme::*,
    widgets::*,
    Page,
};
use egui::RichText;
use monitor_hub::{
    alerts::{self, Severity, Threshold},
    frames::FrameSummary,
    history::History,
    logging::Recorder,
    netcheck::State as NetworkCheckState,
    report::Format,
    settings::{Locale, OverviewOpen, Settings},
    smart::SmartReport,
    specs::{self, SystemSpecs},
    stress::{
        CpuWorkload, DiskPattern, GpuIntensity, Kind, MemPattern, RunMode, State,
        MAX_DISK_WRITE_CAP_MIB, MAX_TIMED_SECONDS, MAX_WORKERS,
    },
    telemetry::{self, SamplingControl, Snapshot},
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Gui,
    GpuWorker,
    Version,
    Help,
    ExportSystem {
        path: std::path::PathBuf,
        format: Format,
        redact: bool,
    },
}

fn parse_cli_args(args: &[std::ffi::OsString]) -> Result<CliAction, String> {
    if args.is_empty() {
        return Ok(CliAction::Gui);
    }
    if args[0] == monitor_hub::stress::GPU_WORKER_FLAG {
        return Ok(CliAction::GpuWorker);
    }
    let mut export_path: Option<std::path::PathBuf> = None;
    let mut format = Format::Text;
    let mut format_explicit = false;
    let mut redact = true;
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        match arg.as_ref() {
            "--version" | "-V" => return Ok(CliAction::Version),
            "--help" | "-h" => return Ok(CliAction::Help),
            "--export-system" => {
                i += 1;
                let Some(path) = args.get(i) else {
                    return Err("Missing output path after --export-system".into());
                };
                export_path = Some(std::path::PathBuf::from(path));
            }
            "--json" => {
                format = Format::Json;
                format_explicit = true;
            }
            "--text" => {
                format = Format::Text;
                format_explicit = true;
            }
            "--no-redact" => redact = false,
            other => {
                return Err(format!(
                    "Unknown option '{other}'. Run with --help to see supported CLI flags."
                ));
            }
        }
        i += 1;
    }
    if let Some(path) = export_path {
        if !format_explicit
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            format = Format::Json;
        }
        return Ok(CliAction::ExportSystem {
            path,
            format,
            redact,
        });
    }
    Ok(CliAction::Gui)
}

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_parent_console() {}

fn run_headless_export(path: &std::path::Path, format: Format, redact: bool) -> Result<(), String> {
    let snapshot_slot = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
    let stop = Arc::new(AtomicBool::new(false));
    let reset = Arc::new(AtomicBool::new(false));
    let interval = Arc::new(AtomicU64::new(500));
    let worker = telemetry::spawn(
        Arc::clone(&snapshot_slot),
        Arc::clone(&stop),
        reset,
        interval,
        Arc::new(AtomicBool::new(false)),
    );
    let specs_data = specs::collect();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        if snapshot_slot.lock().map(|s| s.ready).unwrap_or(false) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
    let snapshot = snapshot_slot
        .lock()
        .map(|s| Arc::clone(&s))
        .unwrap_or_default();
    monitor_hub::system_report::export(path, &specs_data, &snapshot, format, redact)?;
    println!("Saved system hardware audit report to {}", path.display());
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(CliAction::GpuWorker) => return monitor_hub::stress::run_gpu_worker(),
        Ok(CliAction::Version) => {
            attach_parent_console();
            println!(
                "Monitor Hub {} ({}-{})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            return Ok(());
        }
        Ok(CliAction::Help) => {
            attach_parent_console();
            println!(
                "Monitor Hub {} — local hardware monitor & diagnostic suite\n\n\
                 Usage:\n  \
                 monitor-hub                                  Launch desktop GUI\n  \
                 monitor-hub --export-system <path> [flags]   Headless hardware & live sensor audit\n  \
                 monitor-hub --version                        Print version and platform\n  \
                 monitor-hub --help                           Show this help message\n\n\
                 Export flags:\n  \
                 --json         Export structured JSON (also inferred from .json extension)\n  \
                 --text         Export human-readable text report (default)\n  \
                 --no-redact    Include serial numbers, MAC addresses, and local file paths\n\n\
                 Safety: reports never overwrite existing files.",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Ok(CliAction::ExportSystem {
            path,
            format,
            redact,
        }) => {
            attach_parent_console();
            return run_headless_export(&path, format, redact);
        }
        Err(err) => {
            attach_parent_console();
            return Err(err);
        }
        Ok(CliAction::Gui) => {}
    }
    let mut settings = Settings::load();
    if let Ok(raw) = std::env::var("HH_LOCALE") {
        if let Some(locale) = Locale::from_code(&raw) {
            settings.locale = locale;
        }
    }
    let compact = env_bool("HH_COMPACT").unwrap_or(settings.compact_mode);
    let initial_size = if compact {
        COMPACT_SIZE
    } else {
        expanded_window_size([settings.window_width, settings.window_height], None)
    };
    let icon = app_icon();
    let cfg = host::WindowConfig {
        title: "Monitor Hub".into(),
        inner_size: initial_size,
        min_inner_size: MIN_WINDOW_SIZE,
        icon_rgba: icon.rgba,
        icon_width: icon.width,
        icon_height: icon.height,
        clear_color: [
            f32::from(BG.r()) / 255.0,
            f32::from(BG.g()) / 255.0,
            f32::from(BG.b()) / 255.0,
        ],
    };
    host::run(cfg, move |ctx| App::new(ctx, settings, compact))
}

fn env_bool(name: &str) -> Option<bool> {
    std::env::var(name)
        .ok()
        .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        })
}

/// Generate a 64x64 RGBA window/taskbar icon at startup: a mint
/// rounded tile with three telemetry bars, requiring zero external asset files.
fn app_icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    let radius = 14.0_f32;
    let edge = N as f32 - radius;
    for y in 0..N {
        for x in 0..N {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(radius, edge);
            let cy = fy.clamp(radius, edge);
            let dx = fx - cx;
            let dy = fy - cy;
            if dx * dx + dy * dy <= radius * radius {
                let idx = ((y * N + x) * 4) as usize;
                rgba[idx] = ACCENT.r();
                rgba[idx + 1] = ACCENT.g();
                rgba[idx + 2] = ACCENT.b();
                rgba[idx + 3] = 255;
            }
        }
    }
    let mut put = |x0: u32, y0: u32, w: u32, h: u32, color: (u8, u8, u8)| {
        for y in y0..(y0 + h).min(N) {
            for x in x0..(x0 + w).min(N) {
                let idx = ((y * N + x) * 4) as usize;
                rgba[idx] = color.0;
                rgba[idx + 1] = color.1;
                rgba[idx + 2] = color.2;
                rgba[idx + 3] = 255;
            }
        }
    };
    let bottom = 50;
    let bar_w = 9;
    for (i, height) in [18, 35, 25].into_iter().enumerate() {
        let x = 14 + i as u32 * 13;
        put(
            x,
            bottom - height,
            bar_w,
            height,
            (ACTION_INK.r(), ACTION_INK.g(), ACTION_INK.b()),
        );
    }
    egui::IconData {
        rgba,
        width: N,
        height: N,
    }
}

#[derive(Default)]
pub(crate) struct BluetoothRefresh {
    pub running: bool,
    pub attempted: bool,
    pub value: Option<specs::BluetoothSpec>,
}

fn initial_page(settings: &Settings) -> Page {
    if let Ok(value) = std::env::var("HH_START_PAGE") {
        if let Some(page) = Page::from_label(&value) {
            return page;
        }
    }
    Page::from_label(&settings.page).unwrap_or(Page::Overview)
}

fn non_empty(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_owned()
    } else {
        value.to_owned()
    }
}

fn parse_run_mode(raw: &str) -> RunMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "continuous" => RunMode::Continuous,
        "passes" => RunMode::Passes,
        _ => RunMode::Timed,
    }
}

fn run_mode_key(mode: RunMode) -> &'static str {
    match mode {
        RunMode::Timed => "timed",
        RunMode::Continuous => "continuous",
        RunMode::Passes => "passes",
    }
}

pub(crate) struct App {
    pub page: Page,
    pub locale: Locale,
    pub compact_mode: bool,
    pub expanded_size: [f32; 2],
    pub sidebar_open: bool,
    pub pro_density: bool,
    pub temp_unit: monitor_hub::settings::TempUnit,
    pub show_palette: bool,
    pub palette_focus: bool,
    pub palette_composing: bool,
    pub palette_query: String,
    pub palette_index: usize,
    pub sensor_filter: String,
    pub core_sensor_filter: String,
    pub focus_temperature_chart: bool,
    pub pinned_sensors: Vec<String>,
    pub text_focus_last_frame: bool,
    pub dark_titlebar_ticks: u8,

    pub snapshot: Arc<Mutex<Arc<Snapshot>>>,
    pub specs: Arc<Mutex<Option<Arc<SystemSpecs>>>>,
    pub process_wanted: Arc<AtomicBool>,
    pub overview: OverviewOpen,
    pub specs_refreshed: Arc<AtomicBool>,
    pub poll_ms: Arc<AtomicU64>,
    pub sampling_control: Arc<SamplingControl>,
    pub libre_monitor_enabled: bool,
    pub libre_monitor_port: u16,
    pub hwinfo_gadget_enabled: bool,
    pub stop: Arc<AtomicBool>,
    pub stats_reset: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub state: Arc<Mutex<State>>,

    pub run_peak_c: Option<f32>,
    pub last_live_units: u64,
    pub last_live_at: Instant,
    pub rate_ema: f64,
    pub shown_progress: f32,
    pub last_page: Page,

    pub kind: Kind,
    pub stress_mode: RunMode,
    pub seconds: u64,
    pub stress_passes: u64,
    pub workers: usize,
    pub cpu_workload: CpuWorkload,
    pub mib: usize,
    pub disk_write_limit_mib: u64,
    pub disk_benchmark: Option<monitor_hub::diskbench::Run>,
    pub disk_bench_mount: String,
    pub disk_bench_mib: usize,
    pub disk_bench_direct: bool,
    pub disk_bench_message: String,
    pub directory: String,
    pub mem_pattern: MemPattern,
    pub disk_pattern: DiskPattern,
    pub gpu_intensity: GpuIntensity,
    pub auto_stop_on_heat: bool,
    pub thermal_stop: alerts::ThermalStop,
    pub run_thermal_rule: Option<Threshold>,

    pub report: String,
    pub report_format: Format,
    pub certificate_path: String,
    pub compare_a: usize,
    pub compare_b: usize,
    pub gpu_index: usize,
    pub gpu_initialized: bool,
    pub message: String,

    pub history: History,
    pub history_path: String,
    pub log_path: String,
    pub all_sensor_log_path: String,
    pub recorder: Option<Recorder>,
    pub recorder_closed_noticed: bool,

    pub process_query: String,
    pub process_sort_memory: bool,
    pub driver_query: String,
    pub driver_class: String,
    pub bluetooth_refresh: Arc<Mutex<BluetoothRefresh>>,
    pub network_target: String,
    pub network_message: String,
    pub network_check: Arc<Mutex<NetworkCheckState>>,
    pub network_cancel: Arc<AtomicBool>,
    pub smart_path: String,
    pub smart_report: Option<SmartReport>,
    pub smart_message: String,
    pub smart_source: String,
    pub smart_devices: Vec<monitor_hub::smart::Device>,
    pub smart_device: usize,
    pub smart_update: Option<std::sync::mpsc::Receiver<ui::hardware::SmartUpdate>>,
    pub frame_path: String,
    pub frame_summary: Option<FrameSummary>,
    pub frame_message: String,
    frame_update: Option<std::sync::mpsc::Receiver<Result<FrameSummary, String>>>,

    pub alert: alerts::Monitor,
    pub alert_celsius: f32,
    pub alert_sensor_key: String,
    pub alert_hold_secs: u64,
    pub alert_severity: Severity,
    pub selected_temp_key: String,
    pub compare_temp_keys: Vec<String>,
    pub sensor_log_path: String,

    pub system_report_path: String,
    pub system_report_format: Format,
    pub system_report_redact: bool,

    pub reduce_motion: bool,
    pub show_widget: bool,
    pub show_help: bool,
    pub started: Instant,
}

impl App {
    fn new(egui_ctx: &egui::Context, settings: Settings, compact_mode: bool) -> Self {
        install_theme(egui_ctx);
        set_reduce_motion(egui_ctx, settings.reduce_motion);
        let app = Self::from_settings(settings, compact_mode);
        let telemetry_ctx = egui_ctx.clone();
        telemetry::spawn_with_control(
            Arc::clone(&app.snapshot),
            Arc::clone(&app.stop),
            Arc::clone(&app.stats_reset),
            Arc::clone(&app.poll_ms),
            Arc::clone(&app.process_wanted),
            Arc::clone(&app.sampling_control),
            // A short delay keeps the wake within a frame and avoids egui's
            // extra settling repaint for immediate requests.
            move || {
                telemetry_ctx
                    .request_repaint_after_for(Duration::from_millis(8), egui::ViewportId::ROOT);
            },
        );

        let cache_path = Settings::inventory_path();
        let cached = cache_path
            .as_deref()
            .and_then(specs::load_cache)
            .filter(|(specs, _)| !specs.cpu.name.is_empty() || !specs.model_name.is_empty());
        if let Ok(mut slot) = app.specs.lock() {
            *slot = cached.map(|(specs, _)| Arc::new(specs));
        }
        let specs_slot = Arc::clone(&app.specs);
        let refreshed_flag = Arc::clone(&app.specs_refreshed);
        let inventory_ctx = egui_ctx.clone();
        std::thread::spawn(move || {
            let collected = specs::collect();
            if !collected.cpu.name.is_empty() || !collected.model_name.is_empty() {
                if let Some(path) = cache_path.as_deref() {
                    let _ = specs::save_cache(path, &collected);
                }
            }
            if let Ok(mut slot) = specs_slot.lock() {
                *slot = Some(Arc::new(collected));
            }
            refreshed_flag.store(true, Ordering::Relaxed);
            inventory_ctx.request_repaint_of(egui::ViewportId::ROOT);
        });

        app
    }

    fn from_settings(settings: Settings, compact_mode: bool) -> Self {
        let start_page = initial_page(&settings);
        Self {
            page: start_page,
            locale: settings.locale,
            compact_mode,
            expanded_size: expanded_window_size(
                [settings.window_width, settings.window_height],
                None,
            ),
            sidebar_open: true,
            pro_density: settings.pro_density,
            temp_unit: settings.temp_unit,
            show_palette: false,
            palette_focus: false,
            palette_composing: false,
            palette_query: String::new(),
            palette_index: 0,
            sensor_filter: String::new(),
            core_sensor_filter: String::new(),
            focus_temperature_chart: false,
            pinned_sensors: settings.pinned_sensors.clone(),
            text_focus_last_frame: false,
            dark_titlebar_ticks: 0,

            snapshot: Arc::new(Mutex::new(Arc::new(Snapshot::default()))),
            overview: settings.overview.clone(),
            process_wanted: Arc::new(AtomicBool::new(false)),
            specs: Arc::new(Mutex::new(None)),
            specs_refreshed: Arc::new(AtomicBool::new(false)),
            poll_ms: Arc::new(AtomicU64::new(settings.poll_ms.clamp(250, 5000))),
            sampling_control: Arc::new(SamplingControl::default()),
            libre_monitor_enabled: settings.libre_monitor_enabled,
            hwinfo_gadget_enabled: settings.hwinfo_gadget_enabled,
            libre_monitor_port: if settings.libre_monitor_port == 0 {
                8085
            } else {
                settings.libre_monitor_port
            },
            stop: Arc::new(AtomicBool::new(false)),
            stats_reset: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            state: Arc::new(Mutex::new(State::default())),
            run_peak_c: None,
            last_live_units: 0,
            last_live_at: Instant::now(),
            rate_ema: 0.0,
            shown_progress: 0.0,
            last_page: start_page,

            kind: Kind::Cpu,
            stress_mode: parse_run_mode(&settings.stress_mode),
            seconds: settings.seconds.clamp(1, MAX_TIMED_SECONDS),
            stress_passes: settings.stress_passes.clamp(1, 10_000),
            workers: settings.workers.clamp(1, MAX_WORKERS),
            cpu_workload: CpuWorkload::Blend,
            mib: settings.mib.clamp(1, 16_384),
            disk_write_limit_mib: settings
                .disk_write_limit_mib
                .clamp(settings.mib.clamp(1, 16_384) as u64, MAX_DISK_WRITE_CAP_MIB),
            directory: if settings.directory.trim().is_empty() {
                std::env::temp_dir().to_string_lossy().into_owned()
            } else {
                settings.directory.clone()
            },
            disk_benchmark: None,
            disk_bench_mount: String::new(),
            disk_bench_mib: 16,
            disk_bench_direct: cfg!(windows),
            disk_bench_message: String::new(),
            mem_pattern: MemPattern::Alternating,
            disk_pattern: DiskPattern::Constant,
            gpu_intensity: GpuIntensity::Standard,
            auto_stop_on_heat: settings.auto_stop_on_heat,
            thermal_stop: alerts::ThermalStop::default(),
            run_thermal_rule: None,

            report: non_empty(&settings.report, "monitor-hub-report.txt"),
            report_format: Format::Text,
            certificate_path: "monitor-hub-run-summary.txt".into(),
            compare_a: 0,
            compare_b: 0,
            gpu_index: 0,
            gpu_initialized: false,
            message: String::new(),
            history: History::default(),
            history_path: non_empty(&settings.history_path, "monitor-hub-history.csv"),
            log_path: non_empty(&settings.log_path, "monitor-hub-session.csv"),
            all_sensor_log_path: "monitor-hub-all-sensors.csv".into(),
            recorder: None,
            recorder_closed_noticed: false,
            process_query: String::new(),
            process_sort_memory: false,
            driver_query: String::new(),
            driver_class: "All".into(),
            bluetooth_refresh: Arc::new(Mutex::new(BluetoothRefresh::default())),
            network_target: String::new(),
            network_message: String::new(),
            network_check: Arc::new(Mutex::new(NetworkCheckState::default())),
            network_cancel: Arc::new(AtomicBool::new(false)),
            smart_path: String::new(),
            smart_report: None,
            smart_message: String::new(),
            smart_source: String::new(),
            smart_devices: Vec::new(),
            smart_device: 0,
            smart_update: None,
            frame_path: String::new(),
            frame_summary: None,
            frame_message: String::new(),
            frame_update: None,
            alert: alerts::Monitor::default(),
            alert_celsius: if settings.alert_celsius.is_finite() {
                settings.alert_celsius.clamp(30.0, 125.0)
            } else {
                85.0
            },
            alert_sensor_key: settings.alert_sensor_key,
            alert_hold_secs: settings.alert_hold_secs.clamp(1, 120),
            alert_severity: Severity::Warning,
            selected_temp_key: String::new(),
            compare_temp_keys: Vec::new(),
            sensor_log_path: non_empty(&settings.sensor_log_path, "monitor-hub-sensor.csv"),
            system_report_path: String::new(),
            system_report_format: Format::Text,
            system_report_redact: true,
            reduce_motion: settings.reduce_motion,
            show_widget: env_bool("HH_SHOW_HUD").unwrap_or(false),
            show_help: false,
            started: Instant::now(),
        }
    }

    pub(crate) fn history_gap(&self) -> Duration {
        Duration::from_millis(
            self.poll_ms
                .load(Ordering::Relaxed)
                .saturating_mul(2)
                .max(500),
        )
    }

    pub(crate) fn stale_secs(&self) -> f32 {
        self.poll_ms
            .load(Ordering::Relaxed)
            .saturating_mul(2)
            .max(1000) as f32
            / 1000.0
    }

    fn persist_settings(&mut self) {
        let settings = Settings {
            page: self.page.label().to_owned(),
            locale: self.locale,
            compact_mode: self.compact_mode,
            window_width: self.expanded_size[0],
            window_height: self.expanded_size[1],
            pro_density: self.pro_density,
            temp_unit: self.temp_unit,
            reduce_motion: self.reduce_motion,
            poll_ms: self.poll_ms.load(Ordering::Relaxed),
            libre_monitor_enabled: self.libre_monitor_enabled,
            libre_monitor_port: self.libre_monitor_port,
            hwinfo_gadget_enabled: self.hwinfo_gadget_enabled,
            workers: self.workers,
            seconds: self.seconds,
            stress_mode: run_mode_key(self.stress_mode).to_owned(),
            stress_passes: self.stress_passes,
            mib: self.mib,
            disk_write_limit_mib: self.disk_write_limit_mib,
            directory: self.directory.clone(),
            alert_celsius: self.alert_celsius,
            alert_sensor_key: self.alert_sensor_key.clone(),
            alert_hold_secs: self.alert_hold_secs,
            auto_stop_on_heat: self.auto_stop_on_heat,
            pinned_sensors: self.pinned_sensors.clone(),
            history_path: self.history_path.clone(),
            log_path: self.log_path.clone(),
            sensor_log_path: self.sensor_log_path.clone(),
            report: self.report.clone(),
            overview: self.overview.clone(),
        };
        if let Err(error) = settings.save() {
            self.message = format!("Could not save settings: {error}");
        }
    }
    /// Synchronize the footer status message when an active CSV recorder closes or errors.
    pub fn sync_recorder_status(&mut self, running: bool) {
        let Some(recorder) = &self.recorder else {
            return;
        };
        let status = recorder.status();
        if !status.closed || self.recorder_closed_noticed {
            return;
        }
        self.recorder_closed_noticed = true;
        if let Some(error) = status.error {
            self.message = format!("Recording failed: {error}");
            return;
        }
        if self.message.starts_with("Recording to ")
            || self.message.starts_with("Stopping CSV recording")
            || (!running && self.message.starts_with("Finishing the recording"))
        {
            self.message = format!(
                "Stopped CSV recording · {} batches written · {} dropped",
                status.batches, status.dropped
            );
        }
    }

    fn render(&mut self, ctx: &egui::Context) {
        set_temp_unit(ctx, self.temp_unit);
        if self.dark_titlebar_ticks == 0 {
            let (window, monitor) =
                ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
            if let (Some(window), Some(monitor)) = (window, monitor) {
                let current: [f32; 2] = window.size().into();
                let size = expanded_window_size(current, Some(monitor));
                if size != current {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
                }
            }
        }
        // Apply native dark titlebar on Windows once the HWND is mapped.
        if self.dark_titlebar_ticks < 3 {
            apply_dark_titlebar();
            self.dark_titlebar_ticks += 1;
            if self.dark_titlebar_ticks < 3 {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        // Remember non-compact window geometry while resized.
        if !self.compact_mode {
            if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
                if rect.width() >= SECONDARY_NAV_MIN_WIDTH
                    && rect.height() >= MIN_WINDOW_SIZE[1]
                    && !ctx.input(|i| {
                        i.viewport().maximized.unwrap_or(false)
                            || i.viewport().fullscreen.unwrap_or(false)
                    })
                {
                    self.expanded_size = [rect.width(), rect.height()];
                }
            }
        }

        if self.last_page != self.page {
            self.last_page = self.page;
            ctx.request_repaint();
        }

        let (running, run_started) = self
            .state
            .lock()
            .map(|s| (s.running, s.started))
            .unwrap_or_default();
        if !running
            && (self.message.starts_with("Stopping after") || self.message == "Test started")
        {
            if let Ok(state) = self.state.lock() {
                if let Some(result) = state.results.last() {
                    self.message = format!(
                        "Test {}. See Reports for details.",
                        result.status.to_string().to_lowercase()
                    );
                }
            }
        }

        // Graceful close guard when recording or running a stress check.
        if ctx.input(|i| i.viewport().close_requested()) {
            let mut notices: Vec<&str> = Vec::new();
            if let Some(recorder) = &mut self.recorder {
                if !recorder.status().closed {
                    recorder.stop();
                    notices.push("Finishing the recording");
                }
            }
            if running {
                if let Ok(mut state) = self.state.lock() {
                    state.request_window_close_stop(&self.cancel);
                }
                self.page = Page::Tests;
                notices.push("Stopping the test");
            }
            if !notices.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.message = format!(
                    "{}. Close again when it has stopped.",
                    notices.join(" and ")
                );
            }
        }

        let snapshot = self
            .snapshot
            .lock()
            .map(|guard| Arc::clone(&guard))
            .unwrap_or_default();
        let now = Instant::now();
        let fresh_for = Duration::from_secs_f32(self.stale_secs());
        let fresh_until = snapshot
            .updated_at
            .map(|at| at + fresh_for)
            .filter(|deadline| *deadline > now);
        let hottest = fresh_until
            .is_some()
            .then(|| {
                snapshot
                    .temperatures
                    .iter()
                    .filter_map(|t| t.celsius.filter(|v| v.is_finite()))
                    .fold(None::<f32>, |peak, value| {
                        Some(peak.map_or(value, |previous: f32| previous.max(value)))
                    })
            })
            .flatten();

        if running
            && fresh_until.is_some()
            && snapshot
                .updated_at
                .zip(run_started)
                .is_some_and(|(sample_at, started)| sample_at >= started)
        {
            if let Some(value) = hottest {
                self.run_peak_c = Some(self.run_peak_c.map_or(value, |peak| peak.max(value)));
            }
            if let Some((sample_at, rule)) = snapshot.updated_at.zip(self.run_thermal_rule) {
                if !self.cancel.load(Ordering::Relaxed)
                    && self
                        .thermal_stop
                        .observe(sample_at, hottest, rule, fresh_for)
                {
                    let reason = format!(
                        "Thermal stop: readings stayed at or above {:.0} °C for {} s.",
                        rule.celsius,
                        rule.hold.as_secs()
                    );
                    if let Ok(mut state) = self.state.lock() {
                        state.request_thermal_stop(&self.cancel, reason.clone());
                    }
                    self.message = reason;
                }
            }
        }

        let rule = Threshold {
            celsius: self.alert_celsius,
            hold: Duration::from_secs(self.alert_hold_secs),
            severity: self.alert_severity,
        };
        let advisory_temperature = snapshot.advisory_temperature(&self.alert_sensor_key, hottest);
        if self.alert.observe(
            snapshot.updated_at.filter(|_| fresh_until.is_some()),
            advisory_temperature,
            rule,
            fresh_for,
        ) {
            let source = snapshot
                .temperatures
                .iter()
                .find(|sensor| sensor.key == self.alert_sensor_key)
                .map_or("Hottest sensor", |sensor| sensor.label.as_str());
            self.message = format!(
                "{} · {source} stayed at or above {:.0} °C for {} s.",
                rule.severity.label(),
                rule.celsius,
                self.alert_hold_secs
            );
        }
        if let Some(stale_at) = fresh_until {
            // Wake once to show STALE if sampling stalls.
            ctx.request_repaint_after(stale_at.saturating_duration_since(Instant::now()));
        }

        // Global shortcuts: Ctrl/Cmd+K quick jump, Ctrl/Cmd+1..9 & Shift+1..6, ?/F1, Esc.
        // A focused text field owns its own keys: typing "?" must not open Help,
        // Ctrl+1 must not navigate away, and Esc must not cancel a running check.
        // egui surrenders focus during Escape handling before this code runs, so
        // use the focus state recorded at the end of the previous frame.
        let typing = self.text_focus_last_frame;
        // A modifier can be released before this frame processes the keypress.
        let shortcut_modifiers = |input: &egui::InputState, shortcut| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if *key == shortcut && (modifiers.command || modifiers.ctrl) => Some(*modifiers),
                _ => None,
            })
        };
        if ctx.input(|input| shortcut_modifiers(input, egui::Key::K).is_some()) {
            if self.show_palette {
                self.show_palette = false;
            } else {
                self.open_palette();
            }
        }
        let jump = if self.show_palette || self.show_help || typing {
            None
        } else {
            ctx.input(|input| {
                let keys = [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                    egui::Key::Num6,
                    egui::Key::Num7,
                    egui::Key::Num8,
                    egui::Key::Num9,
                ];
                keys.into_iter().enumerate().find_map(|(index, key)| {
                    let modifiers = shortcut_modifiers(input, key)?;
                    Some(if modifiers.shift { 9 + index } else { index })
                })
            })
        };
        if let Some(index) = jump {
            self.page = match index {
                0 => Page::Overview,
                1 => Page::Cpu,
                2 => Page::Gpu,
                3 => Page::Memory,
                4 => Page::Storage,
                5 => Page::Thermal,
                6 => Page::Details,
                7 => Page::Processes,
                8 => Page::Reports,
                9 => Page::Motherboard,
                10 => Page::Drivers,
                11 => Page::Network,
                12 => Page::Bluetooth,
                13 => Page::Frames,
                14 => Page::Tests,
                _ => self.page,
            };
        }
        if !self.show_palette {
            let help_key = ctx.input(|i| {
                i.key_pressed(egui::Key::F1) || (!typing && i.key_pressed(egui::Key::Questionmark))
            });
            if help_key {
                self.show_help = !self.show_help;
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.show_palette {
                self.show_palette = false;
            } else if self.show_help {
                self.show_help = false;
            } else if typing {
                // Let the focused field handle Escape (usually it surrenders focus).
            } else if running && !self.cancel.load(Ordering::Relaxed) {
                if let Ok(mut state) = self.state.lock() {
                    state.request_user_stop(&self.cancel);
                }
                self.message = "Stopping after the current work or I/O operation…".into();
            } else if let Some(bench) = &self.disk_benchmark {
                bench.stop();
            }
        }

        if snapshot.ready && !self.gpu_initialized {
            self.gpu_index = snapshot
                .adapters
                .iter()
                .position(|a| !a.software)
                .unwrap_or(0);
            self.gpu_initialized = true;
        }
        self.history.record(&snapshot, Instant::now());
        if let Some(recorder) = &mut self.recorder {
            recorder.record(&snapshot, Instant::now());
        }
        self.sync_recorder_status(running);

        // Reserve space for the toolbar, status and navigation before the page.
        self.top_toolbar(ctx, &snapshot);
        self.status_bar(ctx, &snapshot, running);
        self.navigation(ctx, &snapshot);

        let narrow = self.compact_mode || ctx.screen_rect().width() < SECONDARY_NAV_MIN_WIDTH;
        let pad_x = if narrow { 10 } else { 20 };
        let pad_top = if narrow { 8 } else { 15 };
        let frame = egui::Frame {
            fill: BG,
            inner_margin: egui::Margin {
                left: pad_x,
                right: pad_x,
                top: pad_top,
                bottom: 0,
            },
            ..Default::default()
        };

        let inline_nav = narrow || !self.sidebar_open;
        let locale = self.locale;
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if inline_nav {
                self.workspace_tabs(ui);
                if self.page.workspace().pages().len() > 2 {
                    ui.add_space(5.0);
                    self.subpage_ribbon(ui);
                }
                ui.add_space(5.0);
            }
            ui.horizontal(|ui| {
                ui.heading(
                    RichText::new(self.page.localized(locale).title)
                        .size(if narrow { 19.5 } else { TYPE_TITLE })
                        .strong()
                        .color(TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let pages = self.page.workspace().pages();
                    if inline_nav && pages.len() == 2 {
                        let other = if self.page == pages[0] {
                            pages[1]
                        } else {
                            pages[0]
                        };
                        if ghost_button(ui, other.localized(locale).nav_label).clicked() {
                            self.page = other;
                        }
                    }
                    if self.page == Page::Overview
                        && !inline_nav
                        && ghost_button(
                            ui,
                            locale.text("Open Stress Lab", "開啟壓力測試", "打开压力测试"),
                        )
                        .clicked()
                    {
                        self.page = Page::Tests;
                    }
                    if matches!(
                        self.page,
                        Page::Details | Page::Motherboard | Page::Bluetooth
                    ) {
                        let ready = self.specs.lock().is_ok_and(|s| s.is_some());
                        let refreshed = self.specs_refreshed.load(Ordering::Relaxed);
                        let (label, color) = if !ready {
                            (locale.text("WAITING", "等候中", "等待中"), MUTED)
                        } else if !refreshed {
                            (locale.text("CACHED", "快取資料", "缓存数据"), AMBER)
                        } else if self.page == Page::Bluetooth {
                            (locale.text("SNAPSHOT", "狀態快照", "状态快照"), MUTED)
                        } else {
                            (locale.text("AT START", "啟動時", "启动时"), MUTED)
                        };
                        pill(ui, label, color);
                    }
                });
            });
            if !narrow {
                ui.label(
                    RichText::new(self.page.localized(locale).subtitle)
                        .size(TYPE_SUBTITLE)
                        .color(MUTED),
                );
            }
            ui.add_space(if narrow { 4.0 } else { 11.0 });

            if self.page == Page::Tests {
                self.stress_toolbar(ui, &snapshot, running);
                ui.add_space(8.0);
            }

            let page_scroll = egui::ScrollArea::vertical()
                .id_salt(self.page.label())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(2.0);
                    match self.page {
                        Page::Overview => self.view_overview(ui, &snapshot),
                        Page::Thermal => self.view_thermal(ui, &snapshot),
                        Page::Cpu
                        | Page::Gpu
                        | Page::Memory
                        | Page::Storage
                        | Page::Motherboard
                        | Page::Drivers
                        | Page::Network
                        | Page::Bluetooth => self.view_hardware_page(ui, &snapshot),
                        Page::Details => self.view_details(ui, &snapshot),
                        Page::Processes => self.view_processes(ui, &snapshot),
                        Page::Frames => self.view_frames(ui),
                        Page::Tests => self.view_stress_lab(ui, &snapshot, None),
                        Page::Reports => self.view_reports(ui, &snapshot),
                    }
                    ui.add_space(22.0);
                });
            if page_scroll.state.offset.y + page_scroll.inner_rect.height() + 1.0
                < page_scroll.content_size.y
            {
                scroll_fade(ui, page_scroll.inner_rect, BG);
            }
        });

        // Translucent Floating Monitor HUD (separate always-on-top viewport)
        if self.show_widget {
            let monitor_stale = Duration::from_secs_f32(self.stale_secs());
            let hud_gap = self.history_gap();
            let hud_height = 156.0 + self.pinned_sensors.len().min(6) as f32 * 24.0;
            let mut keep_open = true;
            let pinned = self.pinned_sensors.clone();
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("floating-monitor"),
                egui::ViewportBuilder::default()
                    .with_title("Monitor Hub · HUD")
                    .with_inner_size([292.0, hud_height])
                    .with_min_inner_size([252.0, 128.0])
                    .with_always_on_top(),
                |ctx, class| {
                    let hud_frame = egui::Frame::NONE
                        .fill(PANEL)
                        .inner_margin(egui::Margin::same(11));
                    if class == egui::ViewportClass::Embedded {
                        egui::Window::new("Monitor Hub · HUD")
                            .open(&mut keep_open)
                            .frame(hud_frame)
                            .show(ctx, |ui| {
                                floating_hud(
                                    ui,
                                    &snapshot,
                                    &self.history,
                                    hud_gap,
                                    &pinned,
                                    monitor_stale,
                                )
                            });
                    } else {
                        apply_dark_titlebar();
                        egui::CentralPanel::default()
                            .frame(hud_frame)
                            .show(ctx, |ui| {
                                egui::ScrollArea::vertical()
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        floating_hud(
                                            ui,
                                            &snapshot,
                                            &self.history,
                                            hud_gap,
                                            &pinned,
                                            monitor_stale,
                                        )
                                    });
                            });
                        if ctx.input(|input| input.viewport().close_requested()) {
                            keep_open = false;
                        }
                    }
                },
            );
            self.show_widget = keep_open;
        }

        self.quick_jump_palette(ctx, &snapshot);
        self.help_overlay(ctx);
        self.text_focus_last_frame = ctx.wants_keyboard_input();

        // Switch collection on the frame that handles navigation.
        self.process_wanted.store(
            self.page == Page::Processes
                || (self.show_palette && !self.palette_query.trim().is_empty()),
            Ordering::Relaxed,
        );
        if self.last_page != self.page {
            ctx.request_repaint();
        }

        // Stress progress and the CSV writer can change between telemetry
        // batches. The idle dashboard wakes on input, animation or new data.
        let recording = self
            .recorder
            .as_ref()
            .is_some_and(|recorder| !recorder.status().closed);
        let minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        let paused = minimized && !running && !recording && !self.show_widget;
        let port = if self.libre_monitor_enabled {
            self.libre_monitor_port
        } else {
            0
        };
        let previous_pause = self.sampling_control.paused.swap(paused, Ordering::Relaxed);
        let previous_port = self.sampling_control.lhm_port.swap(port, Ordering::Relaxed);
        let previous_hwinfo = self
            .sampling_control
            .hwinfo_gadget_enabled
            .swap(self.hwinfo_gadget_enabled, Ordering::Relaxed);
        if paused != previous_pause
            || port != previous_port
            || self.hwinfo_gadget_enabled != previous_hwinfo
        {
            self.sampling_control.wake();
        }
        let pending_recorder_notice = self
            .recorder
            .as_ref()
            .is_some_and(|recorder| recorder.status().closed)
            && !self.recorder_closed_noticed;
        if pending_recorder_notice {
            ctx.request_repaint();
        } else if running || recording {
            let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
            ctx.request_repaint_after(if focused {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(1)
            });
        }
    }
}

impl host::DesktopApp for App {
    fn update(&mut self, ctx: &egui::Context) {
        self.render(ctx);
    }

    fn on_exit(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.sampling_control.wake();
        self.persist_settings();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Workspace;

    #[test]
    fn every_page_renders_at_compact_and_expanded_widths() {
        use monitor_hub::telemetry::{Process, Temperature};

        let snapshot = Arc::new(Snapshot {
            updated_at: Some(Instant::now()),
            ready: true,
            cpu_name: "128-thread fixture CPU".into(),
            cpu_usage: 42.0,
            cores: (0..128).map(|n| (n % 101) as f32).collect(),
            core_mhz: vec![3_200; 128],
            core_celsius: vec![Some(54.0); 128],
            memory_total: 32 << 30,
            memory_used: 8 << 30,
            memory_available: 24 << 30,
            processes: (0..500)
                .map(|pid| Process {
                    name: format!("process-{pid}"),
                    pid,
                    cpu_usage: 0.5,
                    memory: 32 << 20,
                })
                .collect(),
            temperatures: (0..100)
                .map(|n| Temperature {
                    key: format!("TEMP{n}"),
                    label: format!("Test temperature {n}"),
                    celsius: Some(37.0),
                    min: Some(32.0),
                    max: Some(48.0),
                    average: Some(42.0),
                    cpu_core: n < 64,
                    domain: if n < 64 {
                        telemetry::HardwareDomain::Cpu
                    } else {
                        telemetry::HardwareDomain::Motherboard
                    },
                    source: "fixture",
                    ..Default::default()
                })
                .collect(),
            ..Snapshot::default()
        });
        let inventory = Arc::new(SystemSpecs {
            drivers: (0..350)
                .map(|n| specs::DriverSpec {
                    name: format!("Driver {n}"),
                    class_name: "Display".into(),
                    ..Default::default()
                })
                .collect(),
            memory: specs::MemoryProfile {
                modules: (0..16)
                    .map(|n| specs::MemoryModule {
                        slot: format!("DIMM{n}"),
                        kind: "DDR5".into(),
                        size_bytes: Some(2 << 30),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            ..SystemSpecs::default()
        });
        for (width, height, compact) in [
            (360.0, 440.0, true),
            (416.0, 650.0, true),
            (853.0, 416.0, false),
            (1120.0, 720.0, false),
        ] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            set_reduce_motion(&ctx, true);
            let mut app = App::from_settings(Settings::default(), compact);
            app.show_widget = false;
            app.dark_titlebar_ticks = 3;
            *app.snapshot.lock().unwrap() = Arc::clone(&snapshot);
            *app.specs.lock().unwrap() = Some(Arc::clone(&inventory));
            for page in Page::ALL {
                app.page = page;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| app.render(ctx));
                assert!(
                    !output.shapes.is_empty(),
                    "{page:?} did not render at {width}×{height}"
                );
                assert!(
                    output
                        .shapes
                        .iter()
                        .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                    "{page:?} reused a widget ID at {width}×{height}"
                );
            }
        }
    }

    fn has_duplicate_widget(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(has_duplicate_widget),
            egui::Shape::Text(text) => text.galley.job.text.contains("use of widget ID"),
            _ => false,
        }
    }

    #[test]
    fn compact_overview_shows_system_readings_in_the_first_scroll_view() {
        fn walk(shape: &egui::Shape, rendered: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, rendered)),
                egui::Shape::Text(text) => rendered.push(text.galley.job.text.clone()),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = App::from_settings(Settings::default(), true);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        *app.snapshot.lock().unwrap() = Arc::new(Snapshot {
            ready: true,
            updated_at: Some(Instant::now()),
            cpu_usage: 27.0,
            cores: vec![10.0, 44.0],
            memory_used: 6 << 30,
            memory_total: 16 << 30,
            disks: vec![telemetry::Disk {
                total: 100 << 30,
                available: 40 << 30,
                ..Default::default()
            }],
            networks: vec![telemetry::Network {
                received: 4096,
                transmitted: 2048,
                ..Default::default()
            }],
            network_interval_seconds: Some(2.0),
            temperatures: vec![telemetry::Temperature {
                key: "test-core-0".into(),
                label: "Core 0".into(),
                source: "fixture",
                celsius: Some(63.0),
                cpu_core: true,
                ..Default::default()
            }],
            fans: vec![telemetry::Fan {
                key: "fan".into(),
                label: "Fan".into(),
                source: "fixture",
                domain: telemetry::HardwareDomain::Motherboard,
                rpm: Some(1420.0),
                ..Default::default()
            }],
            ..Default::default()
        });
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 520.0),
                )),
                ..Default::default()
            },
            |ctx| app.render(ctx),
        );
        let mut rendered = Vec::new();
        for shape in &output.shapes {
            walk(&shape.shape, &mut rendered);
        }
        for needle in [
            "27%",
            "6.0/16.0 GiB",
            "GPU",
            "60%",
            "2 KiB/s RX",
            "63 °C",
            "1420 RPM",
            "Core 0",
        ] {
            assert!(
                rendered.iter().any(|text| text.contains(needle)),
                "Missing {needle:?} from compact Overview (rendered: {rendered:?})"
            );
        }
    }

    #[test]
    fn advisory_alert_tracks_the_selected_sensor_and_never_substitutes_a_hotter_one() {
        let snapshot = Snapshot {
            temperatures: vec![telemetry::Temperature {
                key: "core-0".into(),
                celsius: Some(52.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let hottest = Some(93.0);
        assert_eq!(snapshot.advisory_temperature("", hottest), hottest);
        assert_eq!(snapshot.advisory_temperature("core-0", hottest), Some(52.0));
        assert_eq!(snapshot.advisory_temperature("missing", hottest), None);
    }

    #[test]
    fn quick_jump_opens_a_temperature_sensor_with_the_keyboard() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = App::from_settings(Settings::default(), true);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        *app.snapshot.lock().unwrap() = Arc::new(Snapshot {
            ready: true,
            updated_at: Some(Instant::now()),
            temperatures: vec![telemetry::Temperature {
                key: "TZ01".into(),
                label: "ACPI zone TZ01".into(),
                source: "ACPI",
                celsius: Some(42.0),
                min: None,
                max: None,
                ..telemetry::Temperature::default()
            }],
            ..Snapshot::default()
        });
        app.open_palette();
        for events in [
            vec![],
            vec![egui::Event::Text("tz01".into())],
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 520.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.render(ctx),
            );
        }
        assert_eq!(app.page, Page::Thermal);
        assert_eq!(app.selected_temp_key, "TZ01");
        assert!(!app.show_palette);
    }

    #[test]
    fn dashboard_navigation_opens_settings_without_starting_a_check() {
        fn text_center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text_center(s, label)),
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            }
        }
        for (width, compact, destination) in
            [(400.0, true, "Stress"), (1120.0, false, "Open Stress Lab")]
        {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            let mut app = App::from_settings(Settings::default(), compact);
            app.dark_titlebar_ticks = 3;
            app.show_widget = false;
            app.page = Page::Overview;
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 520.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| app.render(ctx),
                )
            };
            let _ = frame(vec![]);
            let output = frame(vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| text_center(&s.shape, destination))
                .unwrap();
            for pressed in [true, false] {
                let _ = frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            let output = frame(vec![]);
            assert!(output
                .shapes
                .iter()
                .any(|s| text_center(&s.shape, "Start stability check").is_some()));
            assert_eq!(app.page, Page::Tests);
            assert!(!app.state.lock().unwrap().running);
        }
    }

    #[test]
    fn minimized_window_keeps_sampling_for_an_active_check() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = App::from_settings(Settings::default(), true);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        for (minimized, running, expected_pause) in [
            (false, false, false),
            (true, false, true),
            (true, true, false),
            (false, false, false),
        ] {
            app.state.lock().unwrap().running = running;
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .minimized = Some(minimized);
            let _ = ctx.run(input, |ctx| app.render(ctx));
            assert_eq!(
                app.sampling_control.paused.load(Ordering::Relaxed),
                expected_pause
            );
        }
    }

    #[test]
    fn every_page_label_roundtrips_through_from_label() {
        for page in Page::ALL {
            assert_eq!(
                Page::from_label(page.label()),
                Some(page),
                "label {:?} did not round-trip",
                page.label()
            );
            assert_eq!(
                Page::from_label(page.nav_label()),
                Some(page),
                "nav_label {:?} did not round-trip",
                page.nav_label()
            );
        }
        assert_eq!(Page::from_label("nonsense"), None);
    }

    #[test]
    fn workspaces_cover_every_page_without_duplication() {
        let mut seen = Vec::new();
        for ws in Workspace::ALL {
            for &p in ws.pages() {
                assert_eq!(p.workspace(), ws);
                assert!(!seen.contains(&p), "duplicate page {p:?} across workspaces");
                seen.push(p);
            }
        }
        assert_eq!(seen.len(), Page::ALL.len());
    }

    #[test]
    fn run_mode_settings_roundtrip() {
        for mode in [RunMode::Timed, RunMode::Continuous, RunMode::Passes] {
            assert_eq!(parse_run_mode(run_mode_key(mode)), mode);
        }
        assert_eq!(parse_run_mode("unknown"), RunMode::Timed);
    }

    #[test]
    fn timestamps_render_as_utc_dates() {
        assert_eq!(timestamp_text(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(timestamp_text(1_700_000_000), "2023-11-14 22:13:20 UTC");
        assert_eq!(timestamp_text(1_709_164_800), "2024-02-29 00:00:00 UTC");
    }

    #[test]
    fn byte_sizes_stay_human_readable() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(2048), "2 KiB");
        assert_eq!(bytes(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }

    #[test]
    fn cpu_captions_drop_vendor_noise() {
        assert_eq!(
            short_cpu_name("Intel(R) Core(TM) i7-8565U CPU @ 1.80GHz"),
            "i7-8565U"
        );
        assert_eq!(short_cpu_name("Apple M2 Pro"), "M2 Pro");
        assert_eq!(short_cpu_name("Unknown CPU"), "Unknown CPU");
    }

    #[test]
    fn long_names_are_truncated_to_the_limit() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("a very long adapter name", 10).chars().count(), 10);
    }

    #[test]
    fn split_metric_typography_preserves_full_text_and_splits_units() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let pct = split_metric_galley(ui, "39%", 36.0, TEXT, TEXT_DIM);
                assert_eq!(pct.job.text, "39%");
                assert_eq!(pct.job.sections.len(), 2);

                let temp = split_metric_galley(ui, "45.1 °C", 32.0, TEXT, TEXT_DIM);
                assert_eq!(temp.job.text, "45.1 °C");
                assert_eq!(temp.job.sections.len(), 2);

                let model = split_metric_galley(ui, "Radeon 780M", 21.0, TEXT, TEXT_DIM);
                assert_eq!(model.job.text, "Radeon 780M");
                assert_eq!(model.job.sections.len(), 1);
            });
        });
    }

    #[test]
    fn compact_subpage_ribbon_switches_hardware_pages_with_one_click() {
        fn text_center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text_center(s, label)),
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = App::from_settings(Settings::default(), true);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        app.page = Page::Cpu;
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(416.0, 650.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.render(ctx),
            )
        };
        let _ = frame(vec![]);
        let output = frame(vec![]);
        let storage_pill = output
            .shapes
            .iter()
            .find_map(|s| text_center(&s.shape, "Storage"))
            .expect("Storage pill must be visible on compact Hardware ribbon");
        for pressed in [true, false] {
            let _ = frame(vec![
                egui::Event::PointerMoved(storage_pill),
                egui::Event::PointerButton {
                    pos: storage_pill,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(app.page, Page::Storage);
    }

    fn qa_snapshot() -> Arc<Snapshot> {
        use monitor_hub::telemetry::{Disk, Fan, Network, Process, Temperature};
        Arc::new(Snapshot {
            updated_at: Some(Instant::now()),
            ready: true,
            cpu_name: "QA fixture CPU".into(),
            cpu_usage: 42.0,
            cores: (0..16).map(|n| (n * 6 % 100) as f32).collect(),
            core_mhz: vec![3_200; 16],
            core_celsius: vec![Some(52.0); 16],
            memory_total: 32 << 30,
            memory_used: 10 << 30,
            memory_available: 22 << 30,
            processes: (0..200)
                .map(|pid| Process {
                    name: format!("qa-process-{pid}"),
                    pid,
                    cpu_usage: (pid % 17) as f32,
                    memory: ((pid + 1) as u64) << 20,
                })
                .collect(),
            temperatures: (0..24)
                .map(|n| Temperature {
                    key: format!("QA{n}"),
                    label: format!("QA sensor {n}"),
                    celsius: Some(38.0 + (n % 9) as f32),
                    min: Some(31.0),
                    max: Some(61.0),
                    average: Some(44.0),
                    cpu_core: n < 16,
                    domain: if n < 16 {
                        telemetry::HardwareDomain::Cpu
                    } else {
                        telemetry::HardwareDomain::Motherboard
                    },
                    source: "fixture",
                    ..Default::default()
                })
                .collect(),
            fans: vec![Fan {
                key: "fan0".into(),
                label: "QA fan".into(),
                source: "fixture",
                domain: telemetry::HardwareDomain::Motherboard,
                rpm: Some(1_420.0),
                ..Default::default()
            }],
            disks: vec![Disk {
                total: 512 << 30,
                available: 231 << 30,
                ..Default::default()
            }],
            networks: vec![Network {
                received: 4096,
                transmitted: 2048,
                ..Default::default()
            }],
            network_interval_seconds: Some(2.0),
            ..Default::default()
        })
    }

    fn qa_specs() -> Arc<SystemSpecs> {
        Arc::new(SystemSpecs {
            drivers: (0..80)
                .map(|n| specs::DriverSpec {
                    name: format!("QA Driver {n}"),
                    class_name: "Display".into(),
                    ..Default::default()
                })
                .collect(),
            memory: specs::MemoryProfile {
                modules: (0..4)
                    .map(|n| specs::MemoryModule {
                        slot: format!("DIMM{n}"),
                        kind: "DDR5".into(),
                        size_bytes: Some(8 << 30),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            ..SystemSpecs::default()
        })
    }

    fn qa_result(kind: Kind) -> monitor_hub::stress::ResultRecord {
        use monitor_hub::stress::{Config, ReportContext, ResultRecord, Status};
        ResultRecord {
            kind,
            status: Status::Completed,
            stop_cause: None,
            detail: "QA fixture completed a verified pass.".into(),
            verified_units: Some(12),
            verified_unit: "passes",
            elapsed: 0.25,
            timestamp: 1_700_000_000,
            config: Config {
                kind,
                run_mode: RunMode::Timed,
                seconds: 1,
                target_passes: 1,
                workers: 1,
                cpu_workload: CpuWorkload::Blend,
                mib: 64,
                directory: std::env::temp_dir(),
                gpu_adapter: None,
                disk_write_limit_mib: 64,
                mem_pattern: MemPattern::Alternating,
                disk_pattern: DiskPattern::Constant,
                gpu_intensity: GpuIntensity::Standard,
            },
            context: ReportContext {
                cpu: "QA fixture CPU".into(),
                logical_cpus: 8,
                memory_total: 16 << 30,
                adapters: vec!["QA adapter".into()],
                os: "QA OS".into(),
                snapshot_age_seconds: Some(0.1),
            },
            error_count: 0,
            errors: vec![],
        }
    }

    fn qa_app(compact: bool, snapshot: &Arc<Snapshot>, specs: &Arc<SystemSpecs>) -> App {
        let mut app = App::from_settings(Settings::default(), compact);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        *app.snapshot.lock().unwrap() = Arc::clone(snapshot);
        *app.specs.lock().unwrap() = Some(Arc::clone(specs));
        app
    }

    fn qa_frame(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        height: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.render(ctx),
        )
    }

    fn qa_labels(output: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                egui::Shape::Text(text) => out.push((
                    text.galley.job.text.clone(),
                    text.visual_bounding_rect().center(),
                )),
                _ => {}
            }
        }
        let mut labels = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut labels);
        }
        labels
    }

    fn qa_click_pos(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        height: f32,
        pos: egui::Pos2,
    ) -> egui::FullOutput {
        let mut last = qa_frame(ctx, app, width, height, vec![]);
        for pressed in [true, false] {
            last = qa_frame(
                ctx,
                app,
                width,
                height,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        last
    }

    fn qa_click_label(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        height: f32,
        label: &str,
    ) -> Option<egui::FullOutput> {
        let output = qa_frame(ctx, app, width, height, vec![]);
        let pos = qa_labels(&output)
            .into_iter()
            .find(|(text, pos)| {
                text == label && pos.x >= 0.0 && pos.y >= 0.0 && pos.x <= width && pos.y <= height
            })
            .map(|(_, pos)| pos)?;
        Some(qa_click_pos(ctx, app, width, height, pos))
    }

    #[test]
    fn thermals_selects_and_clears_additional_comparison_sensors() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        app.page = Page::Thermal;
        app.selected_temp_key = "QA0".into();
        app.compare_temp_keys = vec!["missing".into()];
        let now = Instant::now();
        app.history.record(&snapshot, now);
        let (width, height) = (1120.0, 1100.0);
        assert!(qa_click_label(&ctx, &mut app, width, height, "+ Compare sensors").is_some());
        assert!(app.compare_temp_keys.is_empty());
        assert!(qa_click_label(&ctx, &mut app, width, height, "QA sensor 1 · fixture").is_some());
        assert_eq!(app.compare_temp_keys, ["QA1"]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Clear comparison").is_some());
        assert!(app.compare_temp_keys.is_empty());
    }

    #[test]
    fn overview_copies_the_rig_summary() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = qa_app(false, &snapshot, &specs);
        let output = qa_click_label(&ctx, &mut app, 1120.0, 1000.0, "Copy Summary")
            .expect("Overview summary control is visible");
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(value) if value.contains("QA fixture CPU"))
        }));
    }

    #[test]
    fn every_page_survives_extreme_resizes_with_empty_and_rich_data() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let sizes = [
            (360.0, 400.0, true),
            (416.0, 650.0, true),
            (640.0, 420.0, true),
            (819.0, 500.0, false),
            (820.0, 600.0, false),
            (1120.0, 720.0, false),
            (1440.0, 900.0, false),
            (2560.0, 1440.0, false),
        ];
        for rich in [true, false] {
            let snap = if rich {
                Arc::clone(&snapshot)
            } else {
                Arc::new(Snapshot::default())
            };
            let sp = if rich {
                Arc::clone(&specs)
            } else {
                Arc::new(SystemSpecs::default())
            };
            for (width, height, compact) in sizes {
                let ctx = egui::Context::default();
                install_theme(&ctx);
                set_reduce_motion(&ctx, true);
                let mut app = qa_app(compact, &snap, &sp);
                for page in Page::ALL {
                    app.page = page;
                    let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                    assert!(
                        !output.shapes.is_empty(),
                        "{page:?} rendered nothing at {width}x{height} (rich={rich})"
                    );
                    assert!(
                        output
                            .shapes
                            .iter()
                            .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                        "{page:?} reused a widget ID at {width}x{height} (rich={rich})"
                    );
                }
            }
        }
    }

    #[test]
    fn every_safe_control_on_every_page_responds() {
        const SAFE: &[&str] = &[
            "Reset statistics",
            "View all",
            "Reset",
            "Reset alert",
            "Acknowledge",
            "Open Stress Lab",
            "Open Frame Analysis",
            "All Reports",
            "Earlier checks",
            "Evidence & system context",
            "Recent CPU history",
            "Export sensors to CSV",
            "Import report from file",
            "Detailed Per-Slot Specifications",
            "Memory Modules",
            "Clear",
        ];
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        for (width, height, compact) in [(416.0, 650.0, true), (1120.0, 720.0, false)] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            set_reduce_motion(&ctx, true);
            let mut app = qa_app(compact, &snapshot, &specs);
            for page in Page::ALL {
                app.page = page;
                let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                let labels = qa_labels(&output);
                for label in SAFE {
                    if !labels.iter().any(|(text, _)| text == label) {
                        continue;
                    }
                    let clicked = qa_click_label(&ctx, &mut app, width, height, label);
                    assert!(clicked.is_some(), "could not click {label:?} on {page:?}");
                    let after = qa_frame(&ctx, &mut app, width, height, vec![]);
                    assert!(
                        !after.shapes.is_empty(),
                        "{page:?} went blank after clicking {label:?}"
                    );
                    assert!(
                        after
                            .shapes
                            .iter()
                            .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                        "{page:?} reused a widget ID after clicking {label:?}"
                    );
                    app.page = page;
                    let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
                }
            }
        }
    }

    #[test]
    fn expanded_sidebar_navigates_to_every_page() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 1000.0);
        for page in Page::ALL {
            let output = qa_frame(&ctx, &mut app, width, height, vec![]);
            let pos = qa_labels(&output)
                .into_iter()
                .find(|(text, pos)| text == page.nav_label() && pos.x < 200.0)
                .map(|(_, pos)| pos)
                .unwrap_or_else(|| panic!("sidebar entry {:?} is not visible", page.nav_label()));
            let _ = qa_click_pos(&ctx, &mut app, width, height, pos);
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            assert_eq!(app.page, page, "sidebar did not open {page:?}");
        }
    }

    #[test]
    fn stress_button_runs_to_completion_and_reports_export() {
        use monitor_hub::stress::Status;

        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 720.0);
        app.page = Page::Tests;
        app.kind = Kind::Cpu;
        app.stress_mode = RunMode::Timed;
        app.seconds = 1;
        app.workers = 1;
        app.auto_stop_on_heat = false;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Start stability check").is_some(),
            "Start control missing"
        );
        assert!(
            app.state.lock().unwrap().running,
            "clicking Start did not launch a check"
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
            let state = app.state.lock().unwrap();
            if !state.running && !state.results.is_empty() {
                break;
            }
        }
        let result = app
            .state
            .lock()
            .unwrap()
            .results
            .last()
            .cloned()
            .expect("stress check did not record a result");
        assert_eq!(result.kind, Kind::Cpu);
        assert_eq!(result.status, Status::Completed);
        assert_eq!(result.error_count, 0);
        assert!(result.verified_units.unwrap_or(0) > 0);

        app.page = Page::Reports;
        let output = qa_frame(&ctx, &mut app, width, height, vec![]);
        let labels = qa_labels(&output);
        assert!(labels.iter().any(|(text, _)| text == "COMPLETED"));

        let dir = std::env::temp_dir().join(format!(
            "monitor-hub-qa-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let report = dir.join("qa-report.txt");
        app.report = report.to_string_lossy().into_owned();
        app.report_format = Format::Text;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Export Results").is_some(),
            "Export Results control missing"
        );
        assert!(report.exists(), "Export Results did not write a file");
        assert!(std::fs::metadata(&report).unwrap().len() > 0);

        let cert = dir.join("qa-certificate.txt");
        app.certificate_path = cert.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Save Run Summary").is_some(),
            "Save Run Summary control missing"
        );
        assert!(cert.exists(), "Save Run Summary did not write a file");

        let system_txt = dir.join("qa-system.txt");
        app.system_report_path = system_txt.to_string_lossy().into_owned();
        app.system_report_format = Format::Text;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Export System Report").is_some(),
            "Export System Report control missing"
        );
        assert!(system_txt.exists(), "system report was not written");
        assert!(std::fs::metadata(&system_txt).unwrap().len() > 0);

        let system_json = dir.join("qa-system.json");
        app.system_report_path = system_json.to_string_lossy().into_owned();
        app.system_report_format = Format::Json;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Export System Report").is_some(),
            "Export System Report control missing for JSON"
        );
        assert!(system_json.exists(), "JSON system report was not written");

        let copy = qa_click_label(&ctx, &mut app, width, height, "Copy Summary")
            .expect("Copy Summary control missing");
        assert!(
            copy.platform_output.commands.iter().any(|command| matches!(
                command,
                egui::OutputCommand::CopyText(text)
                    if text.contains("Monitor Hub Verification")
            )),
            "Copy Summary did not queue a clipboard command"
        );

        let _ = std::fs::remove_file(report);
        let _ = std::fs::remove_file(cert);
        let _ = std::fs::remove_file(system_txt);
        let _ = std::fs::remove_file(system_json);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn stress_cockpit_controls_update_the_configuration() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 900.0);
        app.page = Page::Tests;
        app.workers = 1;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);

        for (label, kind) in [
            ("GPU", Kind::Gpu),
            ("Memory", Kind::Memory),
            ("File I/O", Kind::Disk),
            ("CPU + RAM", Kind::Combined),
            ("CPU", Kind::Cpu),
        ] {
            assert!(
                qa_click_label(&ctx, &mut app, width, height, label).is_some(),
                "stress kind {label:?} missing"
            );
            assert_eq!(app.kind, kind, "stress kind {label:?} did not select");
        }

        for (label, workers) in [("1T", 1), ("Half", 8), ("All Logical", 16)] {
            assert!(
                qa_click_label(&ctx, &mut app, width, height, label).is_some(),
                "thread preset {label:?} missing"
            );
            assert_eq!(app.workers, workers, "thread preset {label:?} failed");
        }

        for (label, mode) in [
            ("Continuous", RunMode::Continuous),
            ("Pass count", RunMode::Passes),
            ("Timed (Default)", RunMode::Timed),
        ] {
            assert!(
                qa_click_label(&ctx, &mut app, width, height, label).is_some(),
                "run mode {label:?} missing"
            );
            assert_eq!(app.stress_mode, mode, "run mode {label:?} failed");
        }

        for (label, seconds) in [("5m", 300), ("30m", 1_800), ("4h", 14_400)] {
            assert!(
                qa_click_label(&ctx, &mut app, width, height, label).is_some(),
                "duration preset {label:?} missing"
            );
            assert_eq!(app.seconds, seconds, "duration preset {label:?} failed");
        }

        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Thermal auto-stop").is_some(),
            "thermal auto-stop toggle missing"
        );
        assert!(app.auto_stop_on_heat, "thermal auto-stop did not flip");
    }

    #[test]
    fn stress_lab_safe_max_button_reserves_headroom_in_both_layouts() {
        let mut snapshot = qa_snapshot();
        Arc::make_mut(&mut snapshot).memory_available = 1024 * 1024 * 1024;
        let specs = qa_specs();
        for (compact, width) in [(false, 1120.0), (true, 416.0)] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            set_reduce_motion(&ctx, true);
            let mut app = qa_app(compact, &snapshot, &specs);
            app.page = Page::Tests;
            app.kind = Kind::Memory;
            app.mib = 1;
            let height = 1050.0;
            let output = qa_frame(&ctx, &mut app, width, height, vec![]);
            let labels = qa_labels(&output);
            assert!(labels
                .iter()
                .any(|(text, _)| text == "Alternating values (Default)"));
            assert!(qa_click_label(&ctx, &mut app, width, height, "100% of safe max").is_some());
            assert_eq!(app.mib, 512);
            assert!(!app.state.lock().unwrap().running);
        }
    }

    #[test]
    fn network_check_reaches_a_local_listener() {
        use std::io::Read;
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let accept = std::thread::spawn(move || {
            for _ in 0..4 {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut buffer = [0u8; 1];
                        let _ = stream.read(&mut buffer);
                    }
                    Err(_) => break,
                }
            }
        });

        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 900.0);
        app.page = Page::Network;
        app.network_target = format!("127.0.0.1:{port}");
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Start check").is_some(),
            "TCP start control missing"
        );

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut result = None;
        while Instant::now() < deadline {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
            let state = app.network_check.lock().unwrap().clone();
            if !state.running && state.attempted > 0 {
                result = Some(state);
                break;
            }
        }
        let state = result.expect("TCP check did not finish");
        assert!(
            state.succeeded > 0,
            "TCP check did not connect: {}/{} succeeded, error: {:?}",
            state.succeeded,
            state.attempted,
            state.last_error
        );
        assert!(state.last_error.is_none(), "TCP check reported an error");
        let _ = accept.join();

        for target in ["localhost:80", "127.0.0.1:0"] {
            app.network_target = target.into();
            app.network_message.clear();
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            assert!(
                qa_click_label(&ctx, &mut app, width, height, "Start check").is_some(),
                "TCP start control missing for {target}"
            );
            assert!(
                !app.network_message.is_empty(),
                "invalid target {target} produced no error message"
            );
            assert!(
                !app.network_check.lock().unwrap().running,
                "invalid target {target} started a background check"
            );
        }
    }

    #[test]
    fn storage_benchmark_runs_and_copies_its_results() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 2400.0);
        app.page = Page::Storage;
        app.disk_bench_direct = false;
        app.disk_bench_mib = 16;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Run benchmark").is_some(),
            "benchmark control missing"
        );

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut started = false;
        loop {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            let progress = app.disk_benchmark.as_ref().map(|run| run.progress());
            if let Some(progress) = &progress {
                started |= progress.running;
                if started && !progress.running {
                    break;
                }
            }
            assert!(Instant::now() < deadline, "benchmark did not finish");
            std::thread::sleep(Duration::from_millis(20));
        }
        let progress = app
            .disk_benchmark
            .as_ref()
            .expect("benchmark disappeared")
            .progress();
        assert!(!progress.running);
        assert!(
            !progress.rows.is_empty(),
            "benchmark finished without any measurements"
        );

        let copy = qa_click_label(&ctx, &mut app, width, height, "Copy benchmark results")
            .expect("Copy benchmark results control missing");
        assert!(
            copy.platform_output.commands.iter().any(|command| matches!(
                command,
                egui::OutputCommand::CopyText(text) if text.contains("MB/s") && text.contains("IOPS")
            )),
            "benchmark copy did not queue a clipboard command"
        );
    }

    #[test]
    fn toolbar_menu_help_palette_and_compact_toggle_work() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 720.0);

        let copy = qa_click_label(&ctx, &mut app, width, height, "Copy Specs")
            .expect("Copy Specs control missing");
        assert!(
            copy.platform_output.commands.iter().any(|command| matches!(
                command,
                egui::OutputCommand::CopyText(text)
                    if text.contains("Monitor Hub Summary")
            )),
            "Copy Specs did not queue a clipboard command"
        );

        assert!(qa_click_label(&ctx, &mut app, width, height, "View").is_some());
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Reduce motion").is_some(),
            "Reduce motion menu item missing"
        );
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.reduce_motion, "Reduce motion did not flip");

        let menu = qa_frame(&ctx, &mut app, width, height, vec![]);
        if !qa_labels(&menu)
            .iter()
            .any(|(text, _)| text == "Keyboard shortcuts")
        {
            assert!(qa_click_label(&ctx, &mut app, width, height, "View").is_some());
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        }
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Keyboard shortcuts").is_some(),
            "Keyboard shortcuts menu item missing"
        );
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.show_help, "Keyboard shortcuts did not open help");
        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.show_help, "Escape did not close help");

        assert!(qa_click_label(&ctx, &mut app, width, height, "Compact").is_some());
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.compact_mode, "Compact control did not switch mode");
        assert!(qa_click_label(&ctx, &mut app, width, height, "Search").is_some());
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.show_palette, "Search did not open the palette");
        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.show_palette, "Escape did not close the palette");
    }

    #[test]
    fn keyboard_shortcuts_use_modifiers_from_the_keypress() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let mut app = qa_app(false, &qa_snapshot(), &qa_specs());
        let mut press = |key, modifiers| {
            let _ = qa_frame(&ctx, &mut app, 1120.0, 720.0, vec![qa_key(key, modifiers)]);
            (app.show_palette, app.page)
        };

        assert_eq!(
            press(egui::Key::Num4, egui::Modifiers::CTRL).1,
            Page::Memory
        );
        assert_eq!(
            press(
                egui::Key::Num6,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT
            )
            .1,
            Page::Tests
        );
        assert_eq!(press(egui::Key::Num1, egui::Modifiers::NONE).1, Page::Tests);
        assert!(press(egui::Key::K, egui::Modifiers::COMMAND).0);
        assert!(!press(egui::Key::K, egui::Modifiers::CTRL).0);
    }

    #[test]
    fn view_language_changes_navigation_in_both_layouts() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 720.0);

        assert!(qa_click_label(&ctx, &mut app, width, height, "View").is_some());
        assert!(qa_click_label(&ctx, &mut app, width, height, "繁體中文").is_some());
        assert_eq!(app.locale, Locale::TraditionalChinese);

        let expanded = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_labels(&expanded)
            .iter()
            .any(|(text, _)| text == "系統總覽"));
        assert!(qa_labels(&expanded)
            .iter()
            .any(|(text, _)| text == "處理器（CPU）"));

        app.compact_mode = true;
        let compact = qa_frame(&ctx, &mut app, 360.0, 520.0, vec![]);
        let labels = qa_labels(&compact);
        for expected in ["系統總覽", "監控", "溫度與警報", "展開"] {
            assert!(
                labels
                    .iter()
                    .any(|(text, pos)| text == expected && (0.0..=360.0).contains(&pos.x)),
                "{expected} missing or outside the compact window"
            );
        }
        assert!(qa_click_label(&ctx, &mut app, 360.0, 520.0, "檢視").is_some());
        assert!(qa_click_label(&ctx, &mut app, 360.0, 520.0, "简体中文").is_some());
        assert_eq!(app.locale, Locale::SimplifiedChinese);
    }

    #[test]
    fn quick_jump_matches_localized_navigation_and_english_aliases() {
        for (locale, query, expected) in [
            (Locale::TraditionalChinese, "儲存", Page::Storage),
            (Locale::SimplifiedChinese, "内存", Page::Memory),
            (Locale::SimplifiedChinese, "thermal", Page::Thermal),
        ] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            let settings = Settings {
                locale,
                ..Settings::default()
            };
            let mut app = App::from_settings(settings, true);
            app.dark_titlebar_ticks = 3;
            app.show_widget = false;
            app.open_palette();
            let _ = qa_frame(&ctx, &mut app, 360.0, 520.0, vec![]);
            let _ = qa_frame(
                &ctx,
                &mut app,
                360.0,
                520.0,
                vec![egui::Event::Text(query.into())],
            );
            let _ = qa_frame(
                &ctx,
                &mut app,
                360.0,
                520.0,
                vec![qa_key(egui::Key::Enter, egui::Modifiers::NONE)],
            );
            assert_eq!(app.page, expected, "query {query:?} in {locale:?}");
            assert!(!app.show_palette);
        }
    }

    #[test]
    fn quick_jump_ime_commit_does_not_open_the_highlighted_page() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let settings = Settings {
            locale: Locale::TraditionalChinese,
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, true);
        app.dark_titlebar_ticks = 3;
        app.show_widget = false;
        app.open_palette();
        let _ = qa_frame(&ctx, &mut app, 360.0, 520.0, vec![]);
        let _ = qa_frame(
            &ctx,
            &mut app,
            360.0,
            520.0,
            vec![
                egui::Event::Ime(egui::ImeEvent::Enabled),
                egui::Event::Ime(egui::ImeEvent::Preedit("儲".into())),
            ],
        );
        let enter = qa_key(egui::Key::Enter, egui::Modifiers::NONE);
        let _ = qa_frame(
            &ctx,
            &mut app,
            360.0,
            520.0,
            vec![
                egui::Event::Ime(egui::ImeEvent::Commit("儲存".into())),
                enter.clone(),
            ],
        );
        assert!(app.show_palette);
        assert_eq!(app.palette_query, "儲存");
        let _ = qa_frame(&ctx, &mut app, 360.0, 520.0, vec![]);
        let _ = qa_frame(&ctx, &mut app, 360.0, 520.0, vec![enter]);
        assert_eq!(app.page, Page::Storage);
        assert!(!app.show_palette);
    }

    #[test]
    fn dense_overview_renders_without_id_collisions() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        for (width, height, compact) in [(416.0, 650.0, true), (1120.0, 720.0, false)] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            set_reduce_motion(&ctx, true);
            let mut app = qa_app(compact, &snapshot, &specs);
            app.page = Page::Overview;
            app.pro_density = true;
            let output = qa_frame(&ctx, &mut app, width, height, vec![]);
            assert!(!output.shapes.is_empty());
            assert!(output
                .shapes
                .iter()
                .all(|clipped| !has_duplicate_widget(&clipped.shape)));
        }
    }

    fn qa_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "monitor-hub-qa-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn qa_key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn hostile_settings_are_sanitized_and_still_render() {
        let settings = Settings {
            page: "definitely-not-a-page".into(),
            compact_mode: true,
            window_width: f32::NAN,
            window_height: f32::INFINITY,
            workers: 0,
            seconds: 0,
            stress_mode: "nonsense".into(),
            stress_passes: 0,
            mib: 0,
            disk_write_limit_mib: 0,
            poll_ms: 0,
            alert_celsius: f32::NAN,
            alert_hold_secs: 0,
            libre_monitor_port: 0,
            directory: "   ".into(),
            report: String::new(),
            ..Settings::default()
        };
        let app = App::from_settings(settings, true);
        assert_eq!(app.page, Page::Overview);
        assert_eq!(app.workers, 1);
        assert_eq!(app.seconds, 1);
        assert_eq!(app.stress_mode, RunMode::Timed);
        assert_eq!(app.stress_passes, 1);
        assert_eq!(app.mib, 1);
        assert_eq!(app.disk_write_limit_mib, 1);
        assert_eq!(app.poll_ms.load(Ordering::Relaxed), 250);
        assert_eq!(app.alert_celsius, 85.0);
        assert_eq!(app.alert_hold_secs, 1);
        assert_eq!(app.libre_monitor_port, 8085);
        assert!(!app.directory.trim().is_empty());
        assert!(!app.report.is_empty());
        assert!(
            app.expanded_size
                .iter()
                .all(|value| value.is_finite() && *value >= 360.0),
            "hostile window size survived sanitisation: {:?}",
            app.expanded_size
        );

        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = app;
        for page in Page::ALL {
            app.page = page;
            let output = qa_frame(&ctx, &mut app, 360.0, 400.0, vec![]);
            assert!(!output.shapes.is_empty(), "{page:?} went blank");
            assert!(
                output
                    .shapes
                    .iter()
                    .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                "{page:?} reused a widget ID"
            );
        }
    }

    #[test]
    fn typing_owns_the_keyboard_and_escape_never_cancels_a_run() {
        use monitor_hub::stress::Status;

        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 900.0);

        app.page = Page::Tests;
        app.kind = Kind::Cpu;
        app.stress_mode = RunMode::Continuous;
        app.workers = 1;
        app.auto_stop_on_heat = false;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Start stability check").is_some());
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !app.state.lock().unwrap().running {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            app.state.lock().unwrap().running,
            "continuous check did not start"
        );

        app.page = Page::Processes;
        let output = qa_frame(&ctx, &mut app, width, height, vec![]);
        let field = qa_labels(&output)
            .into_iter()
            .find(|(text, _)| text.starts_with("Filter by process name"))
            .map(|(_, pos)| pos)
            .expect("process filter hint is missing");
        let _ = qa_click_pos(&ctx, &mut app, width, height, field);
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            ctx.wants_keyboard_input(),
            "process filter did not take keyboard focus"
        );

        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![qa_key(egui::Key::Questionmark, egui::Modifiers::SHIFT)],
        );
        assert!(!app.show_help, "typing ? opened the help overlay");
        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![qa_key(egui::Key::Num1, egui::Modifiers::CTRL)],
        );
        assert_eq!(app.page, Page::Processes, "Ctrl+1 navigated while typing");
        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![qa_key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(
            app.state.lock().unwrap().running,
            "Escape while typing cancelled a running check"
        );

        // egui clears the text focus as part of handling that Escape.
        assert!(!ctx.wants_keyboard_input());
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        let _ = qa_frame(
            &ctx,
            &mut app,
            width,
            height,
            vec![qa_key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            let status = {
                let state = app.state.lock().unwrap();
                (!state.running).then(|| state.results.last().map(|r| r.status.clone()))
            };
            if let Some(status) = status {
                assert_eq!(status, Some(Status::Stopped), "run did not stop cleanly");
                break;
            }
            assert!(Instant::now() < deadline, "continuous check never stopped");
            std::thread::sleep(Duration::from_millis(20));
        }

        app.page = Page::Tests;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Start stability check").is_some(),
            "restart control missing after a stop"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !app.state.lock().unwrap().running {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            app.state.lock().unwrap().running,
            "a check could not restart after stopping"
        );
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, width, height, "Stop Check (Esc)").is_some(),
            "Stop control is missing while a check runs"
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline && app.state.lock().unwrap().running {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !app.state.lock().unwrap().running,
            "the restarted check did not stop"
        );
    }

    #[test]
    fn exports_fail_gracefully_and_never_overwrite() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 1000.0);
        app.state.lock().unwrap().results.push(qa_result(Kind::Cpu));
        app.page = Page::Reports;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        let dir = qa_temp_dir("exports");

        let existing = dir.join("existing-report.txt");
        std::fs::write(&existing, "KEEP").unwrap();
        app.report = existing.to_string_lossy().into_owned();
        app.report_format = Format::Text;
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Export Results").is_some());
        assert_eq!(
            std::fs::read_to_string(&existing).unwrap(),
            "KEEP",
            "session export overwrote an existing file"
        );
        assert!(
            app.message.to_ascii_lowercase().contains("export failed"),
            "expected a visible export error, got {:?}",
            app.message
        );

        app.report = dir.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Export Results").is_some());
        assert!(app.message.to_ascii_lowercase().contains("export failed"));

        let cert = dir.join("existing-cert.txt");
        std::fs::write(&cert, "KEEP").unwrap();
        app.certificate_path = cert.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Save Run Summary").is_some());
        assert_eq!(std::fs::read_to_string(&cert).unwrap(), "KEEP");
        assert!(app.message.to_ascii_lowercase().contains("export failed"));

        app.system_report_path = dir.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Export System Report").is_some());
        assert!(app.message.to_ascii_lowercase().contains("export failed"));

        let _ = std::fs::remove_file(existing);
        let _ = std::fs::remove_file(cert);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn smart_import_and_frame_analysis_work_end_to_end() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let dir = qa_temp_dir("imports");

        let smart = dir.join("smart.json");
        std::fs::write(
            &smart,
            r#"{"json_format_version":[1,0],"smartctl":{"exit_status":0},"model_name":"QA SSD","smart_status":{"passed":true},"temperature":{"current":41},"nvme_smart_health_information_log":{"percentage_used":8,"media_errors":0}}"#,
        )
        .unwrap();
        app.page = Page::Storage;
        let _ = qa_frame(&ctx, &mut app, 1120.0, 2400.0, vec![]);
        assert!(
            qa_click_label(&ctx, &mut app, 1120.0, 2400.0, "Import report from file").is_some(),
            "SMART import section missing"
        );
        app.smart_path = smart.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, 1120.0, 2400.0, vec![]);
        assert!(qa_click_label(&ctx, &mut app, 1120.0, 2400.0, "Open report").is_some());
        assert!(
            app.smart_report.is_some(),
            "valid SMART JSON was not imported"
        );
        assert_eq!(app.smart_source, "Imported file");
        assert_eq!(
            app.smart_report.as_ref().map(|report| report.health),
            Some(Some(true))
        );

        let bad = dir.join("bad.json");
        std::fs::write(&bad, "{ not json").unwrap();
        app.smart_path = bad.to_string_lossy().into_owned();
        app.smart_report = None;
        let _ = qa_frame(&ctx, &mut app, 1120.0, 2400.0, vec![]);
        assert!(qa_click_label(&ctx, &mut app, 1120.0, 2400.0, "Open report").is_some());
        assert!(app.smart_report.is_none());
        assert!(
            !app.smart_message.is_empty(),
            "invalid JSON was not reported"
        );

        // Discovery is optional. Without smartmontools the UI must report an
        // error instead of hanging, and it must never panic.
        let _ = qa_frame(&ctx, &mut app, 1120.0, 2400.0, vec![]);
        assert!(qa_click_label(&ctx, &mut app, 1120.0, 2400.0, "Find drives").is_some());
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline && app.smart_update.is_some() {
            let _ = qa_frame(&ctx, &mut app, 1120.0, 2400.0, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(app.smart_update.is_none(), "SMART discovery never finished");
        assert!(
            !app.smart_message.is_empty() || !app.smart_devices.is_empty(),
            "SMART discovery produced neither a result nor an error"
        );

        let capture = dir.join("presentmon.csv");
        std::fs::write(
            &capture,
            "Application,ProcessID,SwapChainAddress,DisplayedTime,MsCPUBusy,MsGPUBusy\nQA Game,42,0x1,10,2,1\nQA Game,42,0x1,20,3,2\nQA Game,42,0x1,NA,4,3\n",
        )
        .unwrap();
        app.page = Page::Frames;
        app.frame_path = capture.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, 1120.0, 900.0, vec![]);
        assert!(qa_click_label(&ctx, &mut app, 1120.0, 900.0, "Analyze capture").is_some());
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && app.frame_summary.is_none() {
            let _ = qa_frame(&ctx, &mut app, 1120.0, 900.0, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        let summary = app
            .frame_summary
            .as_ref()
            .expect("frame analysis did not return a summary");
        assert_eq!(summary.application, "QA Game");
        assert_eq!(summary.valid, 2);
        assert_eq!(summary.skipped, 1);
        let output = qa_frame(&ctx, &mut app, 1120.0, 900.0, vec![]);
        assert!(
            qa_labels(&output)
                .iter()
                .any(|(text, _)| text.contains("FPS")),
            "frame summary did not render its FPS figures"
        );
        assert!(qa_click_label(&ctx, &mut app, 1120.0, 900.0, "Clear").is_some());
        let _ = qa_frame(&ctx, &mut app, 1120.0, 900.0, vec![]);
        assert!(app.frame_summary.is_none(), "Clear kept the frame summary");

        let _ = std::fs::remove_file(smart);
        let _ = std::fs::remove_file(bad);
        let _ = std::fs::remove_file(capture);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn recording_starts_writes_and_never_overwrites() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let (width, height) = (1120.0, 4000.0);
        let dir = qa_temp_dir("recording");
        app.page = Page::Overview;
        app.overview.log = true;
        let record_path = dir.join("session.csv");
        app.log_path = record_path.to_string_lossy().into_owned();
        let mut fresh = (*snapshot).clone();
        fresh.updated_at = Some(Instant::now());
        *app.snapshot.lock().unwrap() = Arc::new(fresh.clone());
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Record CSV").is_some());
        assert!(app.recorder.is_some(), "recording did not start");
        assert!(app.message.starts_with("Recording to "));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline
            && app
                .recorder
                .as_ref()
                .is_none_or(|recorder| recorder.status().batches == 0)
        {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            app.recorder
                .as_ref()
                .is_some_and(|recorder| recorder.status().batches > 0),
            "recording wrote no batches"
        );
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Stop recording").is_some());
        assert!(
            !app.message.contains("Recording to "),
            "footer still showed active recording immediately after stop: {:?}",
            app.message
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline
            && !app
                .recorder
                .as_ref()
                .is_some_and(|recorder| recorder.status().closed)
        {
            let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(app
            .recorder
            .as_ref()
            .is_some_and(|recorder| recorder.status().closed));
        let stopped_out = qa_frame(&ctx, &mut app, width, height, vec![]);
        let stopped_labels = qa_labels(&stopped_out);
        assert!(
            stopped_labels
                .iter()
                .any(|(text, _)| text.starts_with("Stopped · ")),
            "card did not show Stopped state"
        );
        assert!(
            !app.message.contains("Recording to "),
            "footer still claimed Recording after stop: {:?}",
            app.message
        );
        assert!(
            app.message.contains("Stopped CSV recording"),
            "footer did not confirm stopped CSV recording: {:?}",
            app.message
        );
        assert!(
            stopped_labels
                .iter()
                .all(|(text, _)| !text.contains("Recording to ")),
            "rendered footer still contained 'Recording to'"
        );
        assert!(
            stopped_labels
                .iter()
                .any(|(text, _)| text.contains("Stopped CSV recording")),
            "rendered footer did not display stopped summary"
        );
        let contents = std::fs::read_to_string(&record_path).unwrap();
        assert!(contents.starts_with("recorded_unix_ms,category,sensor_key,label,value,unit"));
        assert!(
            contents.lines().count() > 1,
            "recording file has no data rows"
        );

        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Record CSV").is_some());
        assert!(
            app.message
                .to_ascii_lowercase()
                .contains("recording failed"),
            "re-recording did not refuse to overwrite: {:?}",
            app.message
        );
        assert_eq!(std::fs::read_to_string(&record_path).unwrap(), contents);

        app.history.record(&fresh, Instant::now());
        let history_path = dir.join("history.csv");
        std::fs::write(&history_path, "KEEP").unwrap();
        app.history_path = history_path.to_string_lossy().into_owned();
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(qa_click_label(&ctx, &mut app, width, height, "Export 60-sample CSV").is_some());
        assert_eq!(std::fs::read_to_string(&history_path).unwrap(), "KEEP");
        assert!(app.message.to_ascii_lowercase().contains("export failed"));

        let _ = std::fs::remove_file(record_path);
        let _ = std::fs::remove_file(history_path);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn recording_footer_reports_drops_and_preserves_writer_errors() {
        struct GatedWriter {
            release: std::sync::mpsc::Receiver<()>,
            first_write: bool,
        }
        impl std::io::Write for GatedWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if self.first_write {
                    self.first_write = false;
                    let _ = self.release.recv();
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        struct FailingWriter;
        impl std::io::Write for FailingWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("simulated disk full"))
            }
        }

        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        app.page = Page::Overview;
        app.overview.log = true;

        // 1. Verify dropped batch count surfaces cleanly in the footer when stopped.
        let (tx, rx) = std::sync::mpsc::channel();
        let mut recorder = Recorder::from_writer(GatedWriter {
            release: rx,
            first_write: true,
        });
        let base = Instant::now();
        for offset in 0..40u64 {
            let at = base + Duration::from_millis(offset);
            let mut sample = (*snapshot).clone();
            sample.updated_at = Some(at);
            recorder.record(&sample, at);
        }
        assert!(
            recorder.status().dropped > 0,
            "expected sync channel backpressure to record dropped batches"
        );
        app.recorder = Some(recorder);
        app.recorder_closed_noticed = false;
        app.message = "Recording to gated.csv".into();
        let _ = tx.send(());
        app.recorder.as_mut().unwrap().stop();
        app.message = "Stopping CSV recording…".into();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline
            && !app
                .recorder
                .as_ref()
                .is_some_and(|recorder| recorder.status().closed)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = qa_frame(&ctx, &mut app, 1120.0, 4000.0, vec![]);
        assert!(
            app.message.contains("Stopped CSV recording") && !app.message.contains("0 dropped"),
            "expected non-zero dropped count in footer: {:?}",
            app.message
        );

        // 2. Verify writer failure is preserved in both footer and card instead of generic stopped text.
        let mut failing_recorder = Recorder::from_writer(FailingWriter);
        let now = Instant::now();
        let mut fresh = (*snapshot).clone();
        fresh.updated_at = Some(now);
        failing_recorder.record(&fresh, now);
        app.recorder = Some(failing_recorder);
        app.recorder_closed_noticed = false;
        app.message = "Recording to failing.csv".into();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline
            && !app
                .recorder
                .as_ref()
                .is_some_and(|recorder| recorder.status().closed)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app
            .recorder
            .as_ref()
            .is_some_and(|recorder| recorder.status().closed));
        let err_out = qa_frame(&ctx, &mut app, 1120.0, 4000.0, vec![]);
        let err_labels = qa_labels(&err_out);
        assert!(
            app.message.contains("Recording failed:")
                && app.message.contains("simulated disk full"),
            "footer did not preserve writer error: {:?}",
            app.message
        );
        assert!(
            err_labels
                .iter()
                .any(|(text, _)| text.contains("Recording error:")),
            "card did not show writer error"
        );
    }

    #[test]
    fn advisory_alert_fires_on_sustained_heat_and_recovers() {
        let specs = qa_specs();
        let mut hot = (*qa_snapshot()).clone();
        for sensor in &mut hot.temperatures {
            sensor.celsius = Some(100.0);
        }
        hot.updated_at = Some(Instant::now());
        let hot = Arc::new(hot);
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &hot, &specs);
        let (width, height) = (1120.0, 900.0);
        app.page = Page::Overview;
        app.alert_celsius = 80.0;
        app.alert_hold_secs = 1;
        app.alert_sensor_key.clear();
        app.poll_ms.store(5_000, Ordering::Relaxed);
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.alert.active_since().is_none());

        std::thread::sleep(Duration::from_millis(1_100));
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            app.alert.active_since().is_none(),
            "repaint reused the hot sample"
        );
        let mut newer = (*hot).clone();
        newer.updated_at = Some(Instant::now());
        *app.snapshot.lock().unwrap() = Arc::new(newer);
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            app.alert.active_since().is_some(),
            "sustained heat did not raise the advisory alert"
        );
        assert!(
            app.message.contains("WARNING"),
            "alert message missing: {:?}",
            app.message
        );

        let mut cool = (*hot).clone();
        for sensor in &mut cool.temperatures {
            sensor.celsius = Some(40.0);
        }
        cool.updated_at = Some(Instant::now());
        *app.snapshot.lock().unwrap() = Arc::new(cool);
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(app.alert.active_since().is_some());
        std::thread::sleep(Duration::from_millis(2_100));
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            app.alert.active_since().is_some(),
            "repaint reused the cool sample"
        );
        let mut cooler = (*hot).clone();
        for sensor in &mut cooler.temperatures {
            sensor.celsius = Some(40.0);
        }
        cooler.updated_at = Some(Instant::now());
        *app.snapshot.lock().unwrap() = Arc::new(cooler);
        let _ = qa_frame(&ctx, &mut app, width, height, vec![]);
        assert!(
            app.alert.active_since().is_none(),
            "alert did not recover after the recovery hold"
        );
    }

    #[test]
    fn extreme_unicode_and_dpi_scaling_remain_stable() {
        let mut snapshot = (*qa_snapshot()).clone();
        snapshot.cpu_name = format!("測試處理器 🚀 {}", "超長名稱".repeat(40));
        for process in &mut snapshot.processes {
            process.name = format!("{} 進程 🚀", "長".repeat(120));
        }
        for sensor in &mut snapshot.temperatures {
            sensor.key = format!("KEY-{}", "K".repeat(120));
            sensor.label = format!("{} 溫度 🔥", "測".repeat(80));
        }
        let snapshot = Arc::new(snapshot);
        let mut specs_inner = (*qa_specs()).clone();
        specs_inner.cpu.name = snapshot.cpu_name.clone();
        for driver in &mut specs_inner.drivers {
            driver.name = format!("驅動程式 {}", "D".repeat(200));
        }
        let specs = Arc::new(specs_inner);

        for (index, scale) in [1.0_f32, 2.75].into_iter().enumerate() {
            for (width, height, compact) in [(360.0, 400.0, true), (1120.0, 720.0, false)] {
                let ctx = egui::Context::default();
                install_theme(&ctx);
                set_reduce_motion(&ctx, true);
                ctx.set_pixels_per_point(scale);
                let mut app = qa_app(compact, &snapshot, &specs);
                for page in Page::ALL {
                    app.page = page;
                    let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                    assert!(
                        !output.shapes.is_empty(),
                        "{page:?} blank at scale {scale}, {width}x{height}"
                    );
                    assert!(
                        output
                            .shapes
                            .iter()
                            .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                        "{page:?} reused a widget ID at scale {scale}"
                    );
                }
                if index == 0 {
                    app.page = Page::Processes;
                    app.process_query = "測試".repeat(500);
                    let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                    assert!(!output.shapes.is_empty());
                    app.show_palette = true;
                    app.palette_query = "q".repeat(5_000);
                    let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                    assert!(!output.shapes.is_empty());
                    assert!(
                        output
                            .shapes
                            .iter()
                            .all(|clipped| !has_duplicate_widget(&clipped.shape)),
                        "long filters reused a widget ID"
                    );
                }
            }
        }
    }

    fn rich_hardware_fixture() -> (Arc<Snapshot>, Arc<SystemSpecs>) {
        use monitor_hub::sensors::win_storage::DriveLiveHealth;
        use monitor_hub::telemetry::{
            Disk, Fan, GpuFanTelemetry, GpuTelemetry, HardwareDomain, MetricReading, Network,
            Temperature,
        };

        let drive_health = DriveLiveHealth {
            device_index: 2,
            model: "ADATA SX8200PNP".into(),
            vendor: "ADATA".into(),
            firmware: "32B3T8EA".into(),
            serial: "2K1120001234".into(),
            trim_enabled: Some(true),
            solid_state: Some(true),
            temperature_c: Some(48.9),
            warning_temp_c: Some(75),
            critical_temp_c: Some(80),
            percentage_used: Some(6),
            available_spare: Some(100),
            available_spare_threshold: Some(10),
            data_read_bytes: Some(81_800_000_000_000),
            data_written_bytes: Some(35_200_000_000_000),
            power_cycles: Some(3130),
            power_on_hours: Some(14322),
            unsafe_shutdowns: Some(392),
            media_errors: Some(0),
            critical_warning: Some(0),
            extra_temps_c: vec![("Sensor 1".into(), 51.0)],
        };

        let snapshot = Arc::new(Snapshot {
            updated_at: Some(Instant::now()),
            ready: true,
            cpu_name: "AMD Ryzen 7 3700X 8-Core Processor".into(),
            gpu_backend: "DX12".into(),
            cpu_usage: 24.5,
            cores: vec![20.0; 16],
            core_mhz: vec![4_180; 16],
            core_celsius: vec![Some(52.0); 16],
            memory_total: 16 << 30,
            memory_used: 7 << 30,
            memory_available: 9 << 30,
            swap_total: 4 << 30,
            swap_used: 1 << 30,
            disks: vec![Disk {
                name: "C:".into(),
                mount: "C:\\".into(),
                kind: "SSD".into(),
                total: 950 << 30,
                available: 400 << 30,
                read: 1024,
                written: 2048,
            }],
            drive_health: vec![drive_health.clone()],
            networks: vec![Network {
                name: "Ethernet".into(),
                received: 8192,
                transmitted: 4096,
            }],
            network_interval_seconds: Some(1.0),
            gpu_telemetry: vec![GpuTelemetry {
                name: "NVIDIA GeForce RTX 2080 Ti".into(),
                backend: "DX12".into(),
                software: false,
                vendor_id: 0x10DE,
                device_id: 0x1E07,
                pci_bus_id: "0000:08:00.0".into(),
                architecture: "Turing".into(),
                driver_version: "616.56".into(),
                vbios_version: "90.02.17.00.DB".into(),
                cuda_compute: "7.5".into(),
                cuda_cores: Some(4352),
                vram_total_bytes: Some(22 << 30),
                vram_used_bytes: Some(4 << 30),
                vram_free_bytes: Some(18 << 30),
                vram_type: "GDDR6".into(),
                vram_bus_width: Some(352),
                vram_vendor: "Samsung".into(),
                vram_bandwidth_gbps: Some(616.0),
                temp_core_c: Some(50.5),
                temp_hotspot_c: Some(64.2),
                temp_slowdown_c: Some(89),
                temp_shutdown_c: Some(94),
                clock_graphics_mhz: Some(1545),
                clock_memory_mhz: Some(7000),
                util_gpu_pct: Some(18),
                util_memory_pct: Some(8),
                power_draw_w: Some(48.5),
                power_limit_w: Some(250.0),
                voltage_mv: Some(706.2),
                pcie_gen_current: Some(3),
                pcie_gen_max: Some(3),
                pcie_width_current: Some(8),
                pcie_width_max: Some(16),
                pstate: "P5".into(),
                fans: vec![GpuFanTelemetry {
                    index: 0,
                    rpm: Some(1150),
                    duty_pct: Some(38),
                }],
                ..Default::default()
            }],
            temperatures: vec![
                Temperature {
                    key: "cpu:core0".into(),
                    label: "CPU Core 0".into(),
                    source: "Sensor Bus",
                    domain: HardwareDomain::Cpu,
                    device: "AMD Ryzen 7 3700X".into(),
                    celsius: Some(52.0),
                    cpu_core: true,
                    ..Default::default()
                },
                Temperature {
                    key: "nvapi:0:core".into(),
                    label: "RTX 2080 Ti Core".into(),
                    source: "NVAPI",
                    domain: HardwareDomain::Gpu,
                    device: "NVIDIA GeForce RTX 2080 Ti".into(),
                    celsius: Some(50.5),
                    ..Default::default()
                },
                Temperature {
                    key: "nvapi:0:hotspot".into(),
                    label: "RTX 2080 Ti Hot Spot".into(),
                    source: "NVAPI",
                    domain: HardwareDomain::Gpu,
                    device: "NVIDIA GeForce RTX 2080 Ti".into(),
                    celsius: Some(64.2),
                    hot_spot: true,
                    ..Default::default()
                },
                Temperature {
                    key: "nvme:2:temp".into(),
                    label: "ADATA SX8200PNP".into(),
                    source: "NVMe",
                    domain: HardwareDomain::Storage,
                    device: "ADATA SX8200PNP".into(),
                    celsius: Some(48.9),
                    ..Default::default()
                },
                Temperature {
                    key: "TZ00".into(),
                    label: "Board ACPI Thermal Zone".into(),
                    source: "ACPI",
                    domain: HardwareDomain::Motherboard,
                    device: "X570 I AORUS PRO WIFI".into(),
                    celsius: Some(32.0),
                    ..Default::default()
                },
            ],
            fans: vec![Fan {
                key: "nvapi:0:fan0".into(),
                label: "GPU Fan 1".into(),
                source: "NVAPI",
                domain: HardwareDomain::Gpu,
                device: "NVIDIA GeForce RTX 2080 Ti".into(),
                rpm: Some(1150.0),
                ..Default::default()
            }],
            metrics: vec![MetricReading {
                key: "nvapi:0:volt".into(),
                label: "GPU Core Voltage".into(),
                source: "NVAPI",
                domain: HardwareDomain::Gpu,
                device: "NVIDIA GeForce RTX 2080 Ti".into(),
                value: Some(0.706),
                min: Some(0.680),
                max: Some(1.050),
                unit: "V",
            }],
            ..Default::default()
        });

        let specs = Arc::new(SystemSpecs {
            os_name: "Windows".into(),
            os_version: "11 Pro".into(),
            board_vendor: "Gigabyte Technology Co., Ltd.".into(),
            board_model: "X570 I AORUS PRO WIFI".into(),
            board_chipset: "AMD X570".into(),
            firmware: "F36 · 2022-12-26".into(),
            cpu: specs::CpuSpec {
                name: "AMD Ryzen 7 3700X 8-Core Processor".into(),
                vendor: "AuthenticAMD".into(),
                architecture: "x86_64".into(),
                codename: "Zen 2 (Matisse)".into(),
                lithography: "7 nm".into(),
                physical_cores: Some(8),
                logical_cores: Some(16),
                base_mhz: Some(3600),
                max_mhz: Some(4400),
                ext_clock_mhz: Some(100),
                socket: "AM4".into(),
                l1_instruction_bytes: Some(256 * 1024),
                l1_data_bytes: Some(256 * 1024),
                l2_bytes: Some(4 * 1024 * 1024),
                l3_bytes: Some(32 * 1024 * 1024),
                cache_line_bytes: Some(64),
                instructions: "SSE4.2, AVX2, FMA3, AES-NI, AMD-V".into(),
                virtualization: Some(true),
                ..Default::default()
            },
            memory: specs::MemoryProfile {
                total_bytes: Some(16 << 30),
                ecc: Some(false),
                slots_total: Some(2),
                slots_used: Some(2),
                channel_mode: "Dual Channel".into(),
                modules: vec![
                    specs::MemoryModule {
                        slot: "DIMM 1".into(),
                        bank: "P0 CHANNEL A".into(),
                        size_bytes: Some(8 << 30),
                        kind: "DDR4".into(),
                        speed_mhz: Some(3600),
                        configured_mhz: Some(3600),
                        manufacturer: "ADATA".into(),
                        part_number: "DDR4 3600 2OZ".into(),
                        rank: Some(1),
                        configured_voltage_mv: Some(1200),
                        ..Default::default()
                    },
                    specs::MemoryModule {
                        slot: "DIMM 1".into(),
                        bank: "P0 CHANNEL B".into(),
                        size_bytes: Some(8 << 30),
                        kind: "DDR4".into(),
                        speed_mhz: Some(3600),
                        configured_mhz: Some(3600),
                        manufacturer: "ADATA".into(),
                        part_number: "DDR4 3600 2OZ".into(),
                        rank: Some(1),
                        configured_voltage_mv: Some(1200),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            drives: vec![specs::DriveSpec {
                model: "ADATA SX8200PNP".into(),
                brand: "ADATA / XPG".into(),
                firmware: "32B3T8EA".into(),
                protocol: "NVMe".into(),
                media_type: "SSD".into(),
                nand_type: "3D TLC NAND (Dynamic SLC Cache)".into(),
                controller: "Silicon Motion SM2262EN".into(),
                dram_cache: "DDR3L DRAM Cache".into(),
                form_factor: "M.2 2280".into(),
                volumes: vec!["C:\\".into()],
                device_index: Some(2),
                trim: Some(true),
                smart: "Healthy".into(),
                serial: "2K1120001234".into(),
                capacity_bytes: Some(1_024_209_543_168),
                health: Some(drive_health),
                ..Default::default()
            }],
            monitors: vec![specs::MonitorSpec {
                manufacturer: "Xiaomi".into(),
                model: "Mi Monitor".into(),
                width_cm: Some(80),
                height_cm: Some(33),
                diagonal_inches: Some(34.1),
                ..Default::default()
            }],
            audio_devices: vec!["Realtek High Definition Audio".into()],
            network_adapters: vec![specs::NetworkAdapterSpec {
                name: "Ethernet".into(),
                description: "Intel I211 Gigabit Network Connection".into(),
                status: "Up".into(),
                speed: "1 Gbps".into(),
                mac: "AA:BB:CC:DD:EE:FF".into(),
            }],
            ..Default::default()
        });

        (snapshot, specs)
    }

    #[test]
    fn ui_never_displays_competitor_brand_names() {
        const BANNED: &[&str] = &[
            "hwmonitor",
            "hwinfo",
            "cpu-z",
            "gpu-z",
            "crystaldisk",
            "librehardware",
            "openhardware",
            "presentmon",
            "prime95",
            "furmark",
            "memtest",
            "occt",
            "aida64",
            "afterburner",
            "cinebench",
            "speccy",
            "core temp",
        ];
        let (snapshot, specs) = rich_hardware_fixture();
        for (width, height, compact) in [(416.0, 1200.0, true), (1280.0, 2200.0, false)] {
            let ctx = egui::Context::default();
            install_theme(&ctx);
            set_reduce_motion(&ctx, true);
            let mut app = qa_app(compact, &snapshot, &specs);
            app.libre_monitor_enabled = true;
            app.hwinfo_gadget_enabled = true;
            for page in Page::ALL {
                app.page = page;
                let output = qa_frame(&ctx, &mut app, width, height, vec![]);
                for (text, _) in qa_labels(&output) {
                    let lower = text.to_ascii_lowercase();
                    for banned in BANNED {
                        assert!(
                            !lower.contains(banned),
                            "Banned brand {banned:?} leaked on {page:?} ({width}x{height}): {text:?}"
                        );
                    }
                }
            }
            // Also verify Help overlay and Quick-Jump Palette
            app.show_help = true;
            let help_out = qa_frame(&ctx, &mut app, width, height, vec![]);
            for (text, _) in qa_labels(&help_out) {
                let lower = text.to_ascii_lowercase();
                for banned in BANNED {
                    assert!(
                        !lower.contains(banned),
                        "Banned brand {banned:?} leaked in Help overlay: {text:?}"
                    );
                }
            }
            app.show_help = false;
            app.open_palette();
            let pal_out = qa_frame(&ctx, &mut app, width, height, vec![]);
            for (text, _) in qa_labels(&pal_out) {
                let lower = text.to_ascii_lowercase();
                for banned in BANNED {
                    assert!(
                        !lower.contains(banned),
                        "Banned brand {banned:?} leaked in Quick Jump palette: {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn sensor_tree_renders_subcategories_temp_units_and_ring0_states_cleanly() {
        let (mut snapshot, specs) = rich_hardware_fixture();
        {
            let snap = Arc::make_mut(&mut snapshot);
            snap.pawnio_status = monitor_hub::sensors::PawnIoStatus::NeedsElevation;
            snap.metrics.push(telemetry::MetricReading {
                key: "nvml:gpu0:limit_0".into(),
                label: "RTX 2080 Ti · Power Limit".into(),
                source: "NVML",
                domain: telemetry::HardwareDomain::Gpu,
                device: "NVIDIA GeForce RTX 2080 Ti".into(),
                value: Some(0.0),
                min: Some(0.0),
                max: Some(1.0),
                unit: "flag",
            });
            snap.metrics.push(telemetry::MetricReading {
                key: "nvml:gpu0:fan_pwm_0".into(),
                label: "RTX 2080 Ti · Fan 1 PWM".into(),
                source: "NVML",
                domain: telemetry::HardwareDomain::Gpu,
                device: "NVIDIA GeForce RTX 2080 Ti".into(),
                value: Some(47.0),
                min: Some(30.0),
                max: Some(60.0),
                unit: "%",
            });
        }
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        app.temp_unit = monitor_hub::settings::TempUnit::Both;
        app.page = Page::Overview;
        let out = qa_frame(&ctx, &mut app, 1280.0, 2400.0, vec![]);
        let texts: Vec<String> = qa_labels(&out).into_iter().map(|(t, _)| t).collect();
        assert!(
            texts.iter().any(|t| t == "Voltages"),
            "missing Voltages section"
        );
        assert!(
            texts.iter().any(|t| t == "Temperatures"),
            "missing Temperatures section"
        );
        assert!(
            texts.iter().any(|t| t == "Fans PWM"),
            "missing Fans PWM section"
        );
        assert!(
            texts.iter().any(|t| t == "Performance Limits"),
            "missing Performance Limits section"
        );
        assert!(
            texts.iter().any(|t| t.contains("°F")),
            "missing dual Fahrenheit rendering when TempUnit::Both"
        );
        assert!(
            texts.iter().any(|t| t.contains("Unlock Ring-0 Sensors")),
            "missing Ring-0 UAC elevation button when PawnIoStatus::NeedsElevation"
        );
    }

    #[test]
    fn hardware_components_stay_in_their_own_pages() {
        let (snapshot, specs) = rich_hardware_fixture();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        let render_page_text = |app: &mut App, page: Page| -> Vec<String> {
            app.page = page;
            let output = qa_frame(&ctx, app, 1280.0, 2600.0, vec![]);
            qa_labels(&output).into_iter().map(|(t, _)| t).collect()
        };

        // CPU page: has CPU architecture/caches, NEVER shows misplaced Memory Slots Preview
        let cpu_text = render_page_text(&mut app, Page::Cpu);
        assert!(cpu_text.iter().any(|t| t.contains("Zen 2 (Matisse)")));
        assert!(cpu_text.iter().any(|t| t.contains("7 nm")));
        assert!(!cpu_text.iter().any(|t| t.contains("Memory Slots Preview")));

        // GPU page: shows Hot Spot, Core Temp, GDDR6, 352-bit, Samsung, CUDA cores, PCIe link
        let gpu_text = render_page_text(&mut app, Page::Gpu);
        for needle in [
            "HOT SPOT TEMP",
            "64.2 °C",
            "GDDR6",
            "352-bit",
            "Samsung",
            "4352",
            "Gen 3 x8",
        ] {
            assert!(
                gpu_text.iter().any(|t| t.contains(needle)),
                "GPU page missing {needle:?}"
            );
        }

        // Memory page: shows Dual Channel, ADATA brand, DDR4 3600 2OZ model, 1R rank
        let mem_text = render_page_text(&mut app, Page::Memory);
        for needle in ["Dual Channel", "ADATA", "DDR4 3600 2OZ", "1R"] {
            assert!(
                mem_text.iter().any(|t| t.contains(needle)),
                "Memory page missing {needle:?}"
            );
        }

        // Storage page: shows Brand, 3D TLC NAND, Controller, Live temp, Health %, TBW, POH
        let sto_text = render_page_text(&mut app, Page::Storage);
        for needle in [
            "ADATA / XPG",
            "3D TLC NAND",
            "SM2262EN",
            "48.9 °C",
            "94% HEALTH",
            "35.2 TB",
            "14322 h",
        ] {
            assert!(
                sto_text.iter().any(|t| t.contains(needle)),
                "Storage page missing {needle:?}"
            );
        }

        // Motherboard page: shows Chipset, Display size, Audio, NEVER shows Physical Network Adapters
        let mb_text = render_page_text(&mut app, Page::Motherboard);
        for needle in [
            "AMD X570",
            "Xiaomi",
            "34.1\"",
            "Realtek High Definition Audio",
        ] {
            assert!(
                mb_text.iter().any(|t| t.contains(needle)),
                "Motherboard page missing {needle:?}"
            );
        }
        assert!(
            !mb_text
                .iter()
                .any(|t| t.contains("Physical Network Adapters")),
            "Network adapters must not live on Motherboard page"
        );

        // Network page: owns Physical Network Adapters
        let net_text = render_page_text(&mut app, Page::Network);
        assert!(net_text
            .iter()
            .any(|t| t.contains("Physical Network Adapters")));
        assert!(net_text.iter().any(|t| t.contains("Intel I211")));

        // Details page: does NOT duplicate SMART diagnostics scanner
        let det_text = render_page_text(&mut app, Page::Details);
        assert!(
            !det_text
                .iter()
                .any(|t| t.contains("Deep S.M.A.R.T. Attribute Reader")),
            "Details page must not duplicate the Storage S.M.A.R.T. reader"
        );
    }

    #[test]
    fn cli_parser_handles_version_help_and_export_flags() {
        let os = |items: &[&str]| -> Vec<std::ffi::OsString> {
            items.iter().map(std::ffi::OsString::from).collect()
        };
        assert_eq!(parse_cli_args(&os(&[])), Ok(CliAction::Gui));
        assert_eq!(parse_cli_args(&os(&["--version"])), Ok(CliAction::Version));
        assert_eq!(parse_cli_args(&os(&["-V"])), Ok(CliAction::Version));
        assert_eq!(parse_cli_args(&os(&["--help"])), Ok(CliAction::Help));
        assert_eq!(
            parse_cli_args(&os(&["--export-system", "audit.json"])),
            Ok(CliAction::ExportSystem {
                path: std::path::PathBuf::from("audit.json"),
                format: Format::Json,
                redact: true,
            })
        );
        assert_eq!(
            parse_cli_args(&os(&["--export-system", "audit.txt", "--no-redact"])),
            Ok(CliAction::ExportSystem {
                path: std::path::PathBuf::from("audit.txt"),
                format: Format::Text,
                redact: false,
            })
        );
        assert!(parse_cli_args(&os(&["--export-system"])).is_err());
        assert!(parse_cli_args(&os(&["--bogus-flag"])).is_err());
    }

    #[test]
    fn every_page_renders_in_all_three_locales_without_id_collisions() {
        let snapshot = qa_snapshot();
        let specs = qa_specs();
        let ctx = egui::Context::default();
        install_theme(&ctx);
        set_reduce_motion(&ctx, true);
        let mut app = qa_app(false, &snapshot, &specs);
        for locale in Locale::ALL {
            app.locale = locale;
            for page in Page::ALL {
                app.page = page;
                let output = qa_frame(&ctx, &mut app, 1180.0, 900.0, vec![]);
                let labels = qa_labels(&output);
                assert!(!labels.is_empty(), "{page:?} rendered empty in {locale:?}");
                for (text, _) in &labels {
                    assert!(
                        !text.contains("ID clash"),
                        "ID collision on {page:?} in {locale:?}: {text}"
                    );
                }
            }
        }
    }
}
