//! Supervised Stress Lab: 2-column live supervision cockpit with Timed
//! (5m–24h / Custom), Continuous (Until Stopped), and Pass-Count modes, full
//! logical-core scaling, safe percentage-based RAM sizing, and an in-place
//! Stop Check (Esc) control.

use crate::ui::{localized_kind_label, theme::*, widgets::*, Page, STRESS_KINDS};
use crate::App;
use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use monitor_hub::{
    settings::Locale,
    stress::{
        self, Config, CpuWorkload, DiskPattern, GpuIntensity, Kind, MemPattern, ReportContext,
        RunMode, Status, MAX_DISK_FILE_MIB, MAX_DISK_WRITE_CAP_MIB, MAX_TIMED_SECONDS,
    },
    telemetry::Snapshot,
};
use std::{path::PathBuf, sync::atomic::Ordering, time::Instant};

fn cpu_picker_label(locale: Locale, value: CpuWorkload) -> &'static str {
    match value {
        CpuWorkload::IntegerVerify => locale.text("Whole-number math", "整數運算", "整数运算"),
        CpuWorkload::FloatFma => locale.text("Math with fractions", "小數運算", "小数运算"),
        CpuWorkload::Blend => locale.text(
            "CPU + cache (Default)",
            "CPU ＋ 快取（預設）",
            "CPU ＋ 缓存（默认）",
        ),
    }
}

fn gpu_picker_label(locale: Locale, value: GpuIntensity) -> &'static str {
    match value {
        GpuIntensity::Light => locale.text("Light", "低", "低"),
        GpuIntensity::Standard => locale.text("Standard (Default)", "標準（預設）", "标准（默认）"),
        GpuIntensity::Heavy => locale.text("Heavy", "高", "高"),
        GpuIntensity::Extreme => locale.text("Extreme", "極高", "极高"),
    }
}

fn memory_picker_label(locale: Locale, value: MemPattern) -> &'static str {
    match value {
        MemPattern::Alternating => locale.text(
            "Alternating values (Default)",
            "交替數值（預設）",
            "交替数值（默认）",
        ),
        MemPattern::Checkerboard => locale.text("Checkerboard values", "棋盤格數值", "棋盘格数值"),
        MemPattern::WalkingZero => locale.text("One bit at a time", "逐位元測試", "逐位测试"),
        MemPattern::PseudoRandom => locale.text("Random-looking data", "類隨機資料", "类随机数据"),
    }
}

fn disk_picker_label(locale: Locale, value: DiskPattern) -> &'static str {
    match value {
        DiskPattern::Constant => locale.text(
            "Repeated value (Default)",
            "重複數值（預設）",
            "重复数值（默认）",
        ),
        DiskPattern::Alternating => locale.text("Alternating values", "交替數值", "交替数值"),
        DiskPattern::PseudoRandom => locale.text("Random-looking data", "類隨機資料", "类随机数据"),
    }
}

impl App {
    pub fn view_stress_lab(&mut self, ui: &mut egui::Ui, s: &Snapshot, fixed: Option<Kind>) {
        let running = self.state.lock().map(|st| st.running).unwrap_or(false);
        let logical_cores = s.cores.len().max(1);
        let safe_mem_max = stress::safe_max_memory_mib(s.memory_available);
        let narrow = self.compact_mode || ui.available_width() < 780.0;

        // Horizontal 5-mode segmented selector bar (standalone Stress Lab only)
        if fixed.is_none() && !running {
            self.stress_mode_bar(ui);
            ui.add_space(10.0);
        }

        if narrow {
            let has_result = self.state.lock().is_ok_and(|st| {
                st.results
                    .iter()
                    .any(|r| fixed.is_none_or(|kind| r.kind == kind))
            });
            if running || has_result {
                self.stress_cockpit_panel(ui, s, fixed, running);
            }
            self.stress_config_panel(ui, s, fixed, running, logical_cores, safe_mem_max);
            if !running && !has_result {
                self.stress_cockpit_panel(ui, s, fixed, false);
            }
        } else {
            let avail = ui.available_width();
            let left_w = (avail * 0.39).clamp(300.0, 440.0);
            let gap = 12.0;
            let right_w = (avail - left_w - gap).max(320.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.stress_config_panel(
                            ui,
                            s,
                            fixed,
                            running,
                            logical_cores,
                            safe_mem_max,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.stress_cockpit_panel(ui, s, fixed, running);
                    },
                );
            });
        }
        ui.add_space(8.0);
    }

    fn stress_mode_bar(&mut self, ui: &mut egui::Ui) {
        let dock = egui::Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(4));
        dock.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 3.0;
            ui.columns(STRESS_KINDS.len(), |cols| {
                for (col, (kind, _, hint)) in cols.iter_mut().zip(STRESS_KINDS) {
                    let selected = self.kind == kind;
                    let label = match kind {
                        Kind::Cpu => "CPU",
                        Kind::Gpu => "GPU",
                        Kind::Memory => self.locale.text("Memory", "記憶體", "内存"),
                        Kind::Disk => self.locale.text("File I/O", "檔案讀寫", "文件读写"),
                        Kind::Combined => {
                            self.locale.text("CPU + RAM", "CPU + 記憶體", "CPU + 内存")
                        }
                    };
                    let button = egui::Button::new(
                        RichText::new(label)
                            .family(display_font())
                            .size(11.5)
                            .color(if selected { ACCENT } else { TEXT_DIM }),
                    )
                    .fill(if selected {
                        ACCENT_SOFT
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if selected {
                            tint_alpha(ACCENT, 140)
                        } else {
                            Color32::TRANSPARENT
                        },
                    ))
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(col.available_width(), 28.0));
                    if col
                        .vertical_centered(|ui| ui.add(button))
                        .inner
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(hint)
                        .clicked()
                        && !selected
                    {
                        self.kind = kind;
                        if kind == Kind::Disk {
                            self.mib = self.mib.min(256);
                            self.disk_write_limit_mib =
                                self.disk_write_limit_mib.max(self.mib as u64);
                        }
                    }
                }
            });
        });
    }

    pub fn stress_toolbar(&mut self, ui: &mut egui::Ui, s: &Snapshot, running: bool) {
        let duration = match self.stress_mode {
            RunMode::Timed => stress::format_duration(self.seconds),
            RunMode::Continuous => self
                .locale
                .text("Until stopped", "持續執行直到停止", "持续运行直至停止")
                .to_owned(),
            RunMode::Passes => format!(
                "{} {}",
                self.stress_passes,
                self.locale.text("passes", "回合", "轮次")
            ),
        };
        let limit = if running {
            self.run_thermal_rule.map(|rule| rule.celsius)
        } else {
            self.auto_stop_on_heat.then_some(self.alert_celsius)
        };
        let protection = limit.map_or_else(
            || {
                self.locale
                    .text("Auto-stop off", "過熱自動停止：關", "过热自动停止：关")
                    .to_owned()
            },
            |t| {
                format!(
                    "{} {t:.0} °C",
                    self.locale.text("Auto-stop at", "過熱停止於", "过热停止于")
                )
            },
        );
        let summary = format!(
            "{} · {duration} · {protection}",
            localized_kind_label(self.kind, self.locale)
        );
        ui.horizontal_wrapped(|ui| {
            self.stress_action(ui, s, running, false);
            ui.label(RichText::new(summary).size(12.0).color(TEXT_DIM));
        });
    }

    fn stress_config_panel(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        fixed: Option<Kind>,
        running: bool,
        logical_cores: usize,
        safe_mem_max: usize,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                section_title(
                    ui,
                    self.locale.text("Check settings", "測試設定", "测试设置"),
                    None,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running {
                        chip(ui, self.locale.text("LOCKED", "已鎖定", "已锁定"), AMBER);
                    }
                });
            });
            ui.add_space(6.0);

            ui.add_enabled_ui(!running, |ui| {
                // Kind-specific controls
                match self.kind {
                    Kind::Cpu => {
                        self.cpu_worker_controls(ui, logical_cores);
                        ui.add_space(6.0);
                        picker(
                            ui,
                            "cpu-workload",
                            self.locale.text("CPU test", "CPU 測試", "CPU 测试"),
                            &mut self.cpu_workload,
                            &CpuWorkload::ALL.map(|w| (w, cpu_picker_label(self.locale, w))),
                        );
                    }
                    Kind::Gpu => {
                        if s.adapters.is_empty() {
                            empty_note(ui, "No GPU adapter discovered.");
                        } else {
                            self.gpu_index = self.gpu_index.min(s.adapters.len() - 1);
                            let selected = &s.adapters[self.gpu_index];
                            let label = format!(
                                "{} · {}{}",
                                truncate(&selected.name, 26),
                                selected.backend,
                                if selected.software { " · software" } else { "" }
                            );
                            egui::ComboBox::from_id_salt("gpu-adapter-lab")
                                .width(ui.available_width() - 4.0)
                                .selected_text(RichText::new(label).size(11.0))
                                .show_ui(ui, |ui| {
                                    for (i, a) in s.adapters.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut self.gpu_index,
                                            i,
                                            format!("{i}: {} · {}", a.name, a.backend),
                                        );
                                    }
                                });
                        }
                        ui.add_space(6.0);
                        picker(
                            ui,
                            "gpu-intensity-lab",
                            self.locale.text("GPU load", "GPU 負載", "GPU 负载"),
                            &mut self.gpu_intensity,
                            &GpuIntensity::ALL.map(|v| (v, gpu_picker_label(self.locale, v))),
                        );
                    }
                    Kind::Memory => {
                        self.memory_size_controls(ui, s.memory_available, safe_mem_max);
                        ui.add_space(6.0);
                        picker(
                            ui,
                            "mem-pattern-lab",
                            self.locale.text("RAM test pattern", "RAM 測試方式", "RAM 测试方式"),
                            &mut self.mem_pattern,
                            &MemPattern::ALL.map(|v| (v, memory_picker_label(self.locale, v))),
                        );
                    }
                    Kind::Disk => {
                        ui.label(
                            RichText::new("Creates & verifies an owned scratch file (causes SSD wear).")
                                .size(10.5)
                                .color(AMBER),
                        );
                        ui.add_space(4.0);
                        text_field(ui, &mut self.directory, "Scratch directory", f32::INFINITY);
                        ui.add_space(4.0);
                        let max_file = MAX_DISK_FILE_MIB;
                        self.mib = self.mib.clamp(1, max_file);
                        ui.add(egui::Slider::new(&mut self.mib, 1..=max_file).text("file MiB"));
                        self.disk_write_limit_mib =
                            self.disk_write_limit_mib.clamp(self.mib as u64, MAX_DISK_WRITE_CAP_MIB);
                        ui.add(
                            egui::Slider::new(
                                &mut self.disk_write_limit_mib,
                                self.mib as u64..=MAX_DISK_WRITE_CAP_MIB,
                            )
                            .logarithmic(true)
                            .text("write cap MiB"),
                        );
                        ui.add_space(4.0);
                        picker(
                            ui,
                            "disk-pattern-lab",
                            self.locale.text("File test pattern", "檔案測試方式", "文件测试方式"),
                            &mut self.disk_pattern,
                            &DiskPattern::ALL.map(|v| (v, disk_picker_label(self.locale, v))),
                        );
                    }
                    Kind::Combined => {
                        self.cpu_worker_controls(ui, logical_cores);
                        ui.add_space(4.0);
                        picker(
                            ui,
                            "comb-cpu-wl",
                            self.locale.text("CPU test", "CPU 測試", "CPU 测试"),
                            &mut self.cpu_workload,
                            &CpuWorkload::ALL.map(|w| (w, cpu_picker_label(self.locale, w))),
                        );
                        ui.add_space(6.0);
                        self.memory_size_controls(ui, s.memory_available, safe_mem_max);
                        ui.add_space(4.0);
                        picker(
                            ui,
                            "comb-mem-pat",
                            self.locale.text("RAM test pattern", "RAM 測試方式", "RAM 测试方式"),
                            &mut self.mem_pattern,
                            &MemPattern::ALL.map(|v| (v, memory_picker_label(self.locale, v))),
                        );
                    }
                }

                ui.add_space(10.0);
                page_rule(ui);
                ui.add_space(8.0);

                // Run Mode selector: Timed | Continuous | Pass Count
                ui.label(
                    RichText::new(self.locale.text("RUN MODE", "執行模式", "运行模式"))
                        .size(9.5)
                        .strong()
                        .color(MUTED),
                );
                ui.add_space(4.0);
                segmented(
                    ui,
                    &mut self.stress_mode,
                    &[
                        (
                            RunMode::Timed,
                            self.locale.text("Timed (Default)", "計時（預設）", "定时（默认）"),
                        ),
                        (
                            RunMode::Continuous,
                            self.locale.text("Continuous", "持續", "持续"),
                        ),
                        (
                            RunMode::Passes,
                            self.locale.text("Pass count", "指定次數", "指定次数"),
                        ),
                    ],
                );
                ui.add_space(6.0);

                match self.stress_mode {
                    RunMode::Timed => {
                        ui.label(
                            RichText::new(self.locale.text("DURATION", "持續時間", "持续时间"))
                                .size(9.5)
                                .strong()
                                .color(MUTED),
                        );
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            for &(secs, lbl) in &[
                                (300u64, "5m"),
                                (900, "15m"),
                                (1800, "30m"),
                                (3600, "1h"),
                                (14_400, "4h"),
                                (28_800, "8h"),
                                (43_200, "12h"),
                                (86_400, "24h"),
                            ] {
                                let active = self.seconds == secs;
                                let btn = egui::Button::new(
                                    RichText::new(lbl)
                                        .monospace()
                                        .size(10.5)
                                        .color(if active { TEXT } else { TEXT_DIM }),
                                )
                                .fill(if active { ACCENT_SOFT } else { INPUT })
                                .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }))
                                .corner_radius(CornerRadius::same(6));
                                if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    self.seconds = secs;
                                }
                            }
                        });
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Custom:").size(10.5).color(MUTED));
                            ui.add(
                                egui::DragValue::new(&mut self.seconds)
                                    .range(1..=MAX_TIMED_SECONDS)
                                    .speed(30)
                                    .suffix(" s"),
                            );
                            ui.label(
                                RichText::new(format!("({})", stress::format_duration(self.seconds)))
                                    .monospace()
                                    .size(10.5)
                                    .color(CYAN),
                            );
                        });
                    }
                    RunMode::Continuous => {
                        ui.label(
                            RichText::new("Runs continuously with live error verification until you click Stop or press Esc.")
                                .size(11.0)
                                .color(TEXT_DIM),
                        );
                    }
                    RunMode::Passes => {
                        ui.horizontal_wrapped(|ui| {
                            for &p in &[1u64, 4, 10, 25, 100] {
                                let active = self.stress_passes == p;
                                let btn = egui::Button::new(
                                    RichText::new(format!("{p}x"))
                                        .monospace()
                                        .size(10.5)
                                        .color(if active { TEXT } else { TEXT_DIM }),
                                )
                                .fill(if active { ACCENT_SOFT } else { INPUT })
                                .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }))
                                .corner_radius(CornerRadius::same(6));
                                if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    self.stress_passes = p;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::Slider::new(&mut self.stress_passes, 1..=1000)
                                .logarithmic(true)
                                .text("target passes"),
                        );
                    }
                }
            });

            ui.add_space(8.0);
            ui.add_enabled_ui(!running, |ui| {
                toggle(
                    ui,
                    &mut self.auto_stop_on_heat,
                    self.locale
                        .text("Thermal auto-stop", "高溫自動保護停止", "高温自动保护停止"),
                )
                .on_hover_text(self.locale.text(
                    "Stops this check after consecutive fresh readings above the set limit.",
                    "當連續新取樣超過設定溫度上限時自動停止測試。",
                    "当连续新采样超过设定温度上限时自动停止测试。",
                ));
                if self.auto_stop_on_heat {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(self.locale.text("Limit", "上限", "上限"));
                        ui.add(
                            egui::DragValue::new(&mut self.alert_celsius)
                                .range(30.0..=125.0)
                                .suffix(" °C"),
                        );
                        ui.label(self.locale.text("Hold", "持續", "持续"));
                        ui.add(
                            egui::DragValue::new(&mut self.alert_hold_secs)
                                .range(1..=120)
                                .suffix(" s"),
                        );
                    });
                    if !s.temperatures.iter().any(|sensor| sensor.celsius.is_some()) {
                        ui.colored_label(AMBER, "Waiting for a temperature reading.");
                    }
                }
            });

            if fixed.is_some() {
                ui.add_space(10.0);
                self.stress_action(ui, s, running, true);
            }
        });
    }

    pub fn stress_action(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        running: bool,
        full_width: bool,
    ) {
        if running {
            let stopping = self.cancel.load(Ordering::Relaxed);
            let label = if stopping {
                self.locale
                    .text("Stopping check…", "正在停止測試…", "正在停止测试…")
            } else {
                self.locale
                    .text("Stop Check (Esc)", "停止測試 (Esc)", "停止测试 (Esc)")
            };
            if ui
                .add_enabled_ui(!stopping, |ui| danger_button(ui, label, full_width, 32.0))
                .inner
                .clicked()
            {
                if let Ok(mut state) = self.state.lock() {
                    state.request_user_stop(&self.cancel);
                }
                self.message = "Stopping after the current work or I/O operation…".into();
            }
        } else if self
            .disk_benchmark
            .as_ref()
            .is_some_and(|run| run.progress().running)
        {
            ui.label(self.locale.text(
                "The storage benchmark is running. Press Esc to stop it.",
                "儲存效能基準測試進行中，按 Esc 可停止。",
                "存储性能基准测试进行中，按 Esc 可停止。",
            ));
        } else if primary_button(
            ui,
            self.locale
                .text("Start stability check", "開始穩定性測試", "开始稳定性测试"),
            full_width,
            32.0,
        )
        .clicked()
        {
            self.launch_stress_check(s);
            ui.ctx().request_repaint();
        }
    }

    fn cpu_worker_controls(&mut self, ui: &mut egui::Ui, logical_cores: usize) {
        self.workers = self.workers.clamp(1, logical_cores.max(1));
        let half = (logical_cores / 2).max(1);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Threads:").size(11.0).color(MUTED));
            for &(n, lbl) in &[
                (1usize, "1T"),
                (half, "Half"),
                (logical_cores, "All Logical"),
            ] {
                let active = self.workers == n;
                let btn = egui::Button::new(RichText::new(lbl).size(10.5).color(if active {
                    TEXT
                } else {
                    TEXT_DIM
                }))
                .fill(if active { ACCENT_SOFT } else { INPUT })
                .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }))
                .corner_radius(CornerRadius::same(6));
                if ui
                    .add(btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.workers = n;
                }
            }
        });
        ui.add_space(3.0);
        ui.add(
            egui::Slider::new(&mut self.workers, 1..=logical_cores.max(1))
                .text(format!("/ {logical_cores} workers")),
        );
    }

    fn memory_size_controls(&mut self, ui: &mut egui::Ui, available_bytes: u64, safe_max: usize) {
        self.mib = self.mib.clamp(1, safe_max.max(1));
        let avail_mib = (available_bytes / (1024 * 1024)) as usize;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.locale.text("RAM to test", "測試用 RAM", "测试用 RAM"))
                    .size(11.0)
                    .color(MUTED),
            );
            let max_label = self
                .locale
                .text("100% of safe max", "100% 安全上限", "100% 安全上限");
            for (target, lbl) in [
                (
                    (avail_mib / 4).clamp(1, safe_max.max(1)),
                    self.locale
                        .text("25% available", "可用 RAM 的 25%", "可用 RAM 的 25%"),
                ),
                (
                    (avail_mib / 2).clamp(1, safe_max.max(1)),
                    self.locale
                        .text("50% available", "可用 RAM 的 50%", "可用 RAM 的 50%"),
                ),
                (safe_max, max_label),
            ] {
                let active = self.mib == target;
                let btn =
                    egui::Button::new(RichText::new(lbl).monospace().size(10.5).color(if active {
                        TEXT
                    } else {
                        TEXT_DIM
                    }))
                    .fill(if active { ACCENT_SOFT } else { INPUT })
                    .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }))
                    .corner_radius(CornerRadius::same(6));
                if ui
                    .add(btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.mib = target;
                }
            }
        });
        ui.add_space(3.0);
        ui.add(
            egui::Slider::new(&mut self.mib, 1..=safe_max.max(1))
                .logarithmic(safe_max > 512)
                .text(format!(
                    "MiB ({} {safe_max})",
                    self.locale.text("safe max", "安全上限", "安全上限")
                )),
        );
        ui.label(
            RichText::new(self.locale.text(
                "The cap uses at most 75% of available RAM and keeps room for the system.",
                "最多用可用 RAM 的 75%，留空間畀系統。",
                "最多使用可用 RAM 的 75%，为系统留出空间。",
            ))
            .size(10.5)
            .color(MUTED),
        );
    }

    fn launch_stress_check(&mut self, s: &Snapshot) {
        self.run_peak_c = None;
        self.last_live_units = 0;
        self.last_live_at = Instant::now();
        self.rate_ema = 0.0;
        self.shown_progress = 0.0;
        let adapter = if self.kind == Kind::Gpu {
            s.adapters.get(self.gpu_index)
        } else {
            None
        };
        let gpu_name = adapter.map(|a| format!("{} · {}", a.name, a.backend));
        let cfg = Config {
            kind: self.kind,
            run_mode: self.stress_mode,
            seconds: self.seconds,
            target_passes: self.stress_passes,
            workers: self.workers,
            cpu_workload: self.cpu_workload,
            mib: self.mib,
            directory: PathBuf::from(&self.directory),
            gpu_adapter: gpu_name,
            disk_write_limit_mib: self.disk_write_limit_mib,
            mem_pattern: self.mem_pattern,
            disk_pattern: self.disk_pattern,
            gpu_intensity: self.gpu_intensity,
        };
        let context = ReportContext {
            cpu: s.cpu_name.clone(),
            logical_cpus: s.cores.len(),
            memory_total: s.memory_total,
            adapters: s
                .adapters
                .iter()
                .map(|a| format!("{} · {}", a.name, a.backend))
                .collect(),
            os: sysinfo::System::long_os_version().unwrap_or_else(|| "unavailable".into()),
            snapshot_age_seconds: s.updated_at.map(|t| t.elapsed().as_secs_f64()),
        };
        let result = if cfg.kind == Kind::Gpu {
            std::env::current_exe()
                .map_err(|e| format!("GPU worker path is unavailable: {e}"))
                .and_then(|executable| {
                    stress::start_gpu_in_worker(
                        cfg,
                        self.state.clone(),
                        self.cancel.clone(),
                        adapter.map(|a| a.handle.clone()),
                        context,
                        executable,
                    )
                })
        } else {
            stress::start(cfg, self.state.clone(), self.cancel.clone(), None, context)
        };
        self.message = match result {
            Ok(()) => {
                self.thermal_stop = Default::default();
                self.run_thermal_rule =
                    self.auto_stop_on_heat
                        .then_some(monitor_hub::alerts::Threshold {
                            celsius: self.alert_celsius,
                            hold: std::time::Duration::from_secs(self.alert_hold_secs),
                            severity: self.alert_severity,
                        });
                "Test started".into()
            }
            Err(e) => e,
        };
    }

    fn stress_cockpit_panel(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        fixed: Option<Kind>,
        running: bool,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            if running {
                let heat_limit = self
                    .run_thermal_rule
                    .map_or(self.alert_celsius, |rule| rule.celsius);
                let (elapsed, active_cfg, live) = self
                    .state
                    .lock()
                    .ok()
                    .map(|st| {
                        (
                            st.started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0),
                            st.active_config.clone(),
                            st.live.clone(),
                        )
                    })
                    .unwrap_or_default();

                // Update EMA throughput with instant first-batch fallback so RATE never stalls at 0.00/s
                let now = Instant::now();
                if live.units != self.last_live_units {
                    if self.last_live_units > 0 {
                        let dt = now
                            .duration_since(self.last_live_at)
                            .as_secs_f64()
                            .max(1e-3);
                        let inst = (live.units.saturating_sub(self.last_live_units)) as f64 / dt;
                        self.rate_ema = if self.rate_ema <= 0.0 {
                            inst
                        } else {
                            self.rate_ema * 0.65 + inst * 0.35
                        };
                    } else if elapsed > 0.05 {
                        self.rate_ema = live.units as f64 / f64::from(elapsed);
                    }
                    self.last_live_units = live.units;
                    self.last_live_at = now;
                }
                let rate = if self.rate_ema > 0.0 {
                    self.rate_ema
                } else if live.units > 0 && elapsed > 0.05 {
                    live.units as f64 / f64::from(elapsed)
                } else {
                    0.0
                };

                // Header with unmistakable 0 ERRORS · VERIFIED badge
                ui.horizontal(|ui| {
                    section_title(
                        ui,
                        self.locale.text("Run progress", "執行進度", "运行进度"),
                        None,
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| match (live.errors, live.units) {
                            (0, 0) => {
                                pill(ui, self.locale.text("VERIFYING", "驗證中", "验证中"), MUTED)
                            }
                            (0, _) => {
                                pill(ui, self.locale.text("0 ERRORS", "0 錯誤", "0 错误"), GREEN)
                            }
                            (errors, _) => pill(ui, &format!("{errors} ERRORS DETECTED"), RED),
                        },
                    );
                });
                ui.add_space(6.0);

                // Upper cockpit row: Precision Reactor Arc Gauge + 3 Optical KPI Pods
                let run_mode = active_cfg
                    .as_ref()
                    .map(|c| c.run_mode)
                    .unwrap_or(self.stress_mode);
                let limit_secs = active_cfg
                    .as_ref()
                    .map(|c| c.seconds)
                    .unwrap_or(self.seconds)
                    .max(1);
                let (ring_frac, ring_main, ring_sub) = match run_mode {
                    RunMode::Timed => {
                        let f = (elapsed / limit_secs as f32).clamp(0.0, 1.0);
                        let rem = (limit_secs as f32 - elapsed).max(0.0) as u64;
                        (
                            Some(f),
                            format!("{:.0}%", f * 100.0),
                            format!("-{}", stress::format_duration(rem)),
                        )
                    }
                    RunMode::Continuous => {
                        (None, stress::format_duration(elapsed as u64), "CONT".into())
                    }
                    RunMode::Passes => {
                        let denom = active_cfg
                            .as_ref()
                            .and_then(Config::pass_target_units)
                            .unwrap_or(1)
                            .max(1);
                        let f = (live.units as f32 / denom as f32).clamp(0.0, 1.0);
                        (
                            Some(f),
                            format!("{:.0}%", f * 100.0),
                            format!("{}/{}", live.units, denom),
                        )
                    }
                };

                let rate_str = if rate >= 10.0 {
                    format!("{rate:.0}/s")
                } else {
                    format!("{rate:.2}/s")
                };
                let (peak_val, peak_sub, peak_col) = match self.run_peak_c {
                    Some(p) => {
                        let (lbl, col) = thermal_safety(p, heat_limit);
                        (format!("{p:.0} °C"), lbl.to_owned(), col)
                    }
                    None if s.temperatures.is_empty() => ("—".into(), "no sensor".into(), MUTED),
                    None => ("—".into(), "awaiting sample".into(), MUTED),
                };

                let render_badges = |ui: &mut egui::Ui| {
                    ui.horizontal_wrapped(|ui| {
                        mono_badge(
                            ui,
                            &format!("CPU {:.0}%", s.cpu_usage),
                            load_color(s.cpu_usage / 100.0),
                        );
                        if s.memory_total > 0 {
                            mono_badge(
                                ui,
                                &format!(
                                    "RAM {:.0}%",
                                    s.memory_used as f32 * 100.0 / s.memory_total as f32
                                ),
                                VIOLET,
                            );
                        }
                        if let Some(rule) = self.run_thermal_rule {
                            let (text, color) = if self.run_peak_c.is_some() {
                                (
                                    format!(
                                        "AUTO-STOP {:.0} °C · {} s",
                                        rule.celsius,
                                        rule.hold.as_secs()
                                    ),
                                    GREEN,
                                )
                            } else {
                                ("AUTO-STOP · AWAITING SENSOR".into(), AMBER)
                            };
                            pill(ui, &text, color);
                        }
                    });
                };

                if ui.available_width() < 480.0 {
                    // Balanced Compact Reactor Header: Ring on left + Live Phase & Telemetry Stack on right
                    ui.horizontal(|ui| {
                        circular_progress(
                            ui,
                            "stress-ring",
                            ring_frac,
                            &ring_main,
                            &ring_sub,
                            92.0,
                            if live.errors > 0 { RED } else { ACCENT },
                        );
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.add_space(10.0);
                            ui.label(RichText::new(&live.phase).size(12.5).strong().color(TEXT));
                            ui.add_space(6.0);
                            render_badges(ui);
                        });
                    });
                    ui.add_space(8.0);
                    ui.columns(3, |kpis| {
                        draw_kpi_box(
                            &mut kpis[0],
                            "WORK",
                            &live.units.to_string(),
                            live.unit_label,
                            ACCENT,
                        );
                        draw_kpi_box(
                            &mut kpis[1],
                            "RATE",
                            &rate_str,
                            &format!("{elapsed:.1}s elapsed"),
                            CYAN,
                        );
                        draw_kpi_box(&mut kpis[2], "PEAK TEMP", &peak_val, &peak_sub, peak_col);
                    });
                } else {
                    ui.label(RichText::new(&live.phase).size(12.0).color(TEXT_DIM));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        circular_progress(
                            ui,
                            "stress-ring",
                            ring_frac,
                            &ring_main,
                            &ring_sub,
                            96.0,
                            if live.errors > 0 { RED } else { ACCENT },
                        );
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.columns(3, |kpis| {
                                draw_kpi_box(
                                    &mut kpis[0],
                                    "WORK",
                                    &live.units.to_string(),
                                    live.unit_label,
                                    ACCENT,
                                );
                                draw_kpi_box(
                                    &mut kpis[1],
                                    "RATE",
                                    &rate_str,
                                    &format!("{elapsed:.1}s elapsed"),
                                    CYAN,
                                );
                                draw_kpi_box(
                                    &mut kpis[2],
                                    "PEAK TEMP",
                                    &peak_val,
                                    &peak_sub,
                                    peak_col,
                                );
                            });
                            ui.add_space(7.0);
                            render_badges(ui);
                        });
                    });
                }

                // Per-worker verification health matrix when >1 worker
                if live.worker_ok.len() > 1 {
                    ui.add_space(9.0);
                    draw_worker_dots(ui, &live.worker_ok);
                }

                // Show the active run threshold only when auto-stop is enabled.
                ui.add_space(10.0);
                mini_temperature_graph(
                    ui,
                    &self.history,
                    self.history_gap(),
                    self.run_thermal_rule.map(|rule| rule.celsius),
                    118.0,
                );
            } else {
                // Idle state: show last run verdict or clean ready card
                let last = self.state.lock().ok().and_then(|st| {
                    st.results
                        .iter()
                        .rev()
                        .find(|r| fixed.is_none_or(|kind| r.kind == kind))
                        .cloned()
                });
                section_title(
                    ui,
                    if last.is_some() {
                        self.locale
                            .text("Last check", "上次測試結果", "上次测试结果")
                    } else {
                        self.locale.text(
                            "Temperature before the check",
                            "測試前基準溫度",
                            "测试前基准温度",
                        )
                    },
                    None,
                );
                ui.add_space(8.0);
                match last {
                    Some(r) => {
                        let verdict = match r.status {
                            Status::Completed => self.locale.text("PASSED", "通過", "通过"),
                            Status::Stopped => self.locale.text("STOPPED", "已停止", "已停止"),
                            Status::Failed => self.locale.text("FAILED", "失敗", "失败"),
                            Status::Inconclusive => {
                                self.locale.text("INCONCLUSIVE", "結果未明", "结果未定")
                            }
                            Status::Unavailable => {
                                self.locale.text("— UNAVAILABLE", "— 無法使用", "— 不可用")
                            }
                        };
                        ui.horizontal_wrapped(|ui| {
                            chip(ui, verdict, status_color(&r.status));
                            ui.label(
                                RichText::new(localized_kind_label(r.kind, self.locale))
                                    .size(13.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.label(
                                RichText::new(format!("{:.1}s", r.elapsed))
                                    .monospace()
                                    .size(11.5)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new(&r.detail).size(11.5).color(TEXT_DIM));
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                timestamp_text(r.timestamp),
                                config_summary(&r.config)
                            ))
                            .monospace()
                            .size(10.0)
                            .color(MUTED),
                        );
                        error_details(ui, &r.errors, r.error_count);
                        ui.add_space(8.0);
                        if ghost_button(
                            ui,
                            self.locale.text("Open results", "查看報告", "查看报告"),
                        )
                        .clicked()
                        {
                            self.page = Page::Reports;
                        }
                    }
                    None => {
                        if let Some((sensor, temp)) = hottest_reading(s) {
                            let label = &sensor.label;
                            ui.horizontal(|ui| {
                                let galley = split_metric_galley(
                                    ui,
                                    &format!("{temp:.1} °C"),
                                    32.0,
                                    TEXT,
                                    TEXT_DIM,
                                );
                                let (rect, _) =
                                    ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                                ui.painter().galley(rect.min, galley, TEXT);
                                ui.add_space(8.0);
                                let headroom = self.alert_celsius - temp;
                                chip(
                                    ui,
                                    &format!("Headroom {headroom:+.0}°C"),
                                    if headroom <= 0.0 {
                                        RED
                                    } else if headroom <= 12.0 {
                                        AMBER
                                    } else {
                                        GREEN
                                    },
                                );
                            });
                            ui.label(
                                RichText::new(format!("Hottest sensor · {label}")).color(TEXT_DIM),
                            );
                        }
                    }
                }
                ui.add_space(10.0);
                mini_temperature_graph(
                    ui,
                    &self.history,
                    self.history_gap(),
                    self.auto_stop_on_heat.then_some(self.alert_celsius),
                    142.0,
                );
            }
        });
    }
}

fn draw_kpi_box(ui: &mut egui::Ui, label: &str, value: &str, sub: &str, color: Color32) {
    let f = egui::Frame::NONE
        .fill(INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(9));
    let inner = f.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(label).size(8.5).strong().color(MUTED));
        ui.add(
            egui::Label::new(
                RichText::new(value)
                    .family(display_font())
                    .size(16.5)
                    .strong()
                    .color(color),
            )
            .truncate(),
        );
        ui.add(egui::Label::new(RichText::new(sub).size(9.5).color(TEXT_DIM)).truncate());
    });
    if ui.is_rect_visible(inner.response.rect) {
        paint_specular_rim(
            ui.painter(),
            inner.response.rect,
            9.0,
            tint_alpha(color, 55),
        );
    }
}

fn draw_worker_dots(ui: &mut egui::Ui, health: &[bool]) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("WORKERS ({})", health.len()))
                .size(9.5)
                .strong()
                .color(MUTED),
        );
        let shown = health.len().min(32);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(shown as f32 * 11.5, 14.0), egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            for (i, &ok) in health.iter().take(shown).enumerate() {
                let c = Pos2::new(rect.left() + i as f32 * 11.5 + 4.5, rect.center().y);
                let col = if ok { GREEN } else { RED };
                p.circle_filled(c, 5.2, tint_alpha(col, 32));
                let r = Rect::from_center_size(c, Vec2::splat(7.2));
                p.rect_filled(r, CornerRadius::same(2), col);
            }
        }
        if health.len() > shown {
            ui.label(
                RichText::new(format!("+{}", health.len() - shown))
                    .monospace()
                    .size(9.5)
                    .color(MUTED),
            );
        }
        resp.on_hover_text("Green = worker healthy · Red = computation mismatch detected");
    });
}
