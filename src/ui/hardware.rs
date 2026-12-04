//! Hardware Dive workspace: Processor, Graphics, Memory DIMMs, Storage & NAND/SMART,
//! Motherboard/EDID Displays/Audio, Network Adapters, Bluetooth, Drivers, and System Summary.

use crate::ui::{kind_label, theme::*, widgets::*, Page};
use crate::App;
use egui::{Color32, CornerRadius, RichText, Stroke};
use monitor_hub::{
    diskbench, netcheck, smart,
    specs::{self, SystemSpecs},
    stress::Kind,
    telemetry::{GpuTelemetry, HardwareDomain, Snapshot},
};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

pub(crate) enum SmartUpdate {
    Scan(Result<Vec<smart::Device>, String>),
    Read(String, Result<smart::SmartReport, String>),
}

fn kpi_pod(ui: &mut egui::Ui, label: &str, value: &str, sub: &str, color: Color32) {
    let f = egui::Frame::NONE
        .fill(INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(9, 7));
    f.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(label).size(9.0).strong().color(MUTED));
        ui.add_space(1.0);
        ui.label(
            RichText::new(value)
                .monospace()
                .size(14.5)
                .strong()
                .color(color),
        );
        if !sub.is_empty() {
            ui.label(RichText::new(sub).size(9.5).color(TEXT_DIM));
        }
    });
}

fn format_hours_with_days(hours: u64) -> String {
    let days = hours / 24;
    if days > 0 {
        format!("{hours} h ({days} d)")
    } else {
        format!("{hours} h")
    }
}

fn match_graphics_spec<'a>(
    gpu: &GpuTelemetry,
    inventory: &[GpuTelemetry],
    specs: Option<&'a SystemSpecs>,
) -> Option<&'a specs::GraphicsSpec> {
    let graphics = &specs?.graphics;
    let pci = parse_graphics_address(&gpu.pci_bus_id);
    if let Some(address) = pci {
        let mut matches = graphics
            .iter()
            .filter(|spec| parse_graphics_address(&spec.pci) == Some(address));
        if let Some(spec) = matches.next() {
            return matches.next().is_none().then_some(spec);
        }
    }

    let name = gpu.name.trim();
    if name.is_empty()
        || inventory
            .iter()
            .filter(|device| device.name.trim().eq_ignore_ascii_case(name))
            .count()
            != 1
    {
        return None;
    }
    let mut matches = graphics.iter().filter(|spec| {
        spec.name.trim().eq_ignore_ascii_case(name)
            && (pci.is_none() || parse_graphics_address(&spec.pci).is_none())
    });
    let spec = matches.next()?;
    matches.next().is_none().then_some(spec)
}

fn parse_graphics_address(value: &str) -> Option<(u16, u8, u8, u8)> {
    let (domain, rest) = value.trim().split_once(':')?;
    let (bus, rest) = rest.split_once(':')?;
    let (device, function) = rest.split_once('.')?;
    Some((
        u16::from_str_radix(domain, 16).ok()?,
        u8::from_str_radix(bus, 16).ok()?,
        u8::from_str_radix(device, 16).ok()?,
        u8::from_str_radix(function, 16).ok()?,
    ))
}

#[cfg(test)]
#[test]
fn graphics_spec_uses_exact_pci_or_an_unambiguous_model_name() {
    fn matching<'a>(gpu: &GpuTelemetry, sp: &'a SystemSpecs) -> Option<&'a specs::GraphicsSpec> {
        match_graphics_spec(gpu, std::slice::from_ref(gpu), Some(sp))
    }

    let mut gpu = GpuTelemetry {
        name: "NVIDIA GeForce RTX 4060".into(),
        ..Default::default()
    };
    let variant = specs::GraphicsSpec {
        name: "NVIDIA GeForce RTX 4060 Ti".into(),
        pci: "0000:02:00.0".into(),
        ..Default::default()
    };
    let correct = specs::GraphicsSpec {
        name: gpu.name.clone(),
        pci: "0000:01:00.0".into(),
        ..Default::default()
    };
    let mut sp = SystemSpecs {
        graphics: vec![variant, correct.clone()],
        ..Default::default()
    };
    assert_eq!(matching(&gpu, &sp).unwrap().name, correct.name);
    sp.graphics.pop();
    assert!(matching(&gpu, &sp).is_none());

    // NVML pads the domain with eight digits; sysfs commonly uses four.
    gpu.pci_bus_id = "00000000:02:00.0".into();
    assert_eq!(matching(&gpu, &sp).unwrap().pci, "0000:02:00.0");
    sp.graphics = vec![correct.clone()];
    assert!(matching(&gpu, &sp).is_none());

    gpu.pci_bus_id.clear();
    assert!(match_graphics_spec(&gpu, &[gpu.clone(), gpu.clone()], Some(&sp)).is_none());
    sp.graphics.push(correct);
    assert!(matching(&gpu, &sp).is_none());
}

impl App {
    pub fn view_hardware_page(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        let specs: Option<Arc<SystemSpecs>> = self.specs.lock().ok().and_then(|held| held.clone());
        let page = self.page;
        let narrow = self.compact_mode || ui.available_width() < 740.0;

        match page {
            Page::Cpu => {
                self.view_cpu_dive(ui, snapshot, specs.as_deref(), narrow);
                ui.add_space(10.0);
                self.view_core_temperatures(ui, snapshot);
            }
            Page::Gpu => self.view_gpu_dive(ui, snapshot, specs.as_deref(), narrow),
            Page::Memory => self.view_memory_dive(ui, snapshot, specs.as_deref(), narrow),
            Page::Storage => {
                self.view_storage_dive(ui, snapshot, specs.as_deref(), narrow);
                ui.add_space(8.0);
                self.storage_benchmark(ui, snapshot);
            }
            Page::Motherboard => self.view_motherboard_dive(ui, snapshot, specs.as_deref()),
            Page::Drivers => self.view_drivers_dive(ui, specs.as_deref()),
            Page::Network => self.view_network_dive(ui, snapshot, specs.as_deref()),
            Page::Bluetooth => self.view_bluetooth_dive(ui, specs.as_deref()),
            _ => {}
        }

        if page == Page::Storage {
            ui.add_space(10.0);
            self.smart_report_ui(ui);
        }

        let check = match page {
            Page::Cpu => Some(Kind::Cpu),
            Page::Gpu => Some(Kind::Gpu),
            Page::Memory => Some(Kind::Memory),
            Page::Storage => Some(Kind::Disk),
            _ => None,
        };
        if let Some(kind) = check {
            ui.add_space(10.0);
            let running = self.state.lock().map(|s| s.running).unwrap_or(false);
            if running && self.kind != kind {
                glass_card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "A {} check is already running. Only one check can run at a time.",
                            kind_label(self.kind)
                        ));
                        if ghost_button(
                            ui,
                            self.locale
                                .text("Open Stress Lab", "開啟壓力測試", "打开压力测试"),
                        )
                        .clicked()
                        {
                            self.page = Page::Tests;
                        }
                    });
                });
            } else {
                if !running && self.kind != kind {
                    if kind == Kind::Disk {
                        self.mib = self.mib.min(64);
                        self.disk_write_limit_mib = self.disk_write_limit_mib.max(self.mib as u64);
                    }
                    self.kind = kind;
                }
                self.view_stress_lab(ui, snapshot, Some(kind));
            }
            self.recent_device_checks(ui, kind);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_hardware_domain_sensors_card(
        &mut self,
        ui: &mut egui::Ui,
        id_prefix: &str,
        title: &str,
        subtitle: &str,
        domain: HardwareDomain,
        snapshot: &Snapshot,
        include_cpu_cores: bool,
    ) {
        let temps: Vec<RowView<'_>> = snapshot
            .temperatures
            .iter()
            .filter(|t| t.domain == domain && (include_cpu_cores || !t.cpu_core))
            .map(RowView::from)
            .collect();
        let fans: Vec<RowView<'_>> = snapshot
            .fans
            .iter()
            .filter(|f| f.domain == domain)
            .map(RowView::from)
            .collect();
        let metrics: Vec<RowView<'_>> = snapshot
            .metrics
            .iter()
            .filter(|m| m.domain == domain)
            .map(RowView::from)
            .collect();

        if temps.is_empty() && fans.is_empty() && metrics.is_empty() {
            return;
        }

        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, title, Some(subtitle));
            ui.add_space(6.0);
            if !temps.is_empty() {
                let out = sensor_table(
                    ui,
                    &format!("{id_prefix}-temps"),
                    self.locale.text("Temperatures", "溫度", "温度"),
                    &temps,
                    (!self.selected_temp_key.is_empty()).then_some(self.selected_temp_key.as_str()),
                    &self.pinned_sensors,
                    true,
                );
                if let Some(key) = out.clicked_key {
                    self.selected_temp_key = key;
                    self.focus_temperature_chart = true;
                    self.page = Page::Thermal;
                }
                if let Some(key) = out.toggled_pin {
                    self.toggle_pin_sensor(&key);
                }
            }
            if !fans.is_empty() {
                if !temps.is_empty() {
                    ui.add_space(6.0);
                }
                let out = sensor_table(
                    ui,
                    &format!("{id_prefix}-fans"),
                    self.locale
                        .text("Cooling / Fans", "散熱 / 風扇", "散热 / 风扇"),
                    &fans,
                    None,
                    &self.pinned_sensors,
                    true,
                );
                if let Some(key) = out.toggled_pin {
                    self.toggle_pin_sensor(&key);
                }
            }
            if !metrics.is_empty() {
                if !temps.is_empty() || !fans.is_empty() {
                    ui.add_space(6.0);
                }
                sensor_table(
                    ui,
                    &format!("{id_prefix}-metrics"),
                    self.locale.text(
                        "Power, Voltage & Clocks",
                        "功耗、電壓與時脈",
                        "功耗、电压与频率",
                    ),
                    &metrics,
                    None,
                    &self.pinned_sensors,
                    true,
                );
            }
        });
    }

    // ---------------------------------------------------------------- CPU
    fn view_cpu_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        // Header identity pills
        compact_glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let name = specs
                    .map(|sp| sp.cpu.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&snapshot.cpu_name);
                ui.label(RichText::new(name).size(14.5).strong().color(TEXT));
                if let Some(sp) = specs {
                    if !sp.cpu.architecture.is_empty() {
                        mono_badge(ui, &sp.cpu.architecture, CYAN);
                    }
                    if !sp.cpu.codename.is_empty() {
                        mono_badge(ui, &sp.cpu.codename, ACCENT);
                    }
                    if !sp.cpu.lithography.is_empty() {
                        mono_badge(ui, &sp.cpu.lithography, VIOLET);
                    }
                    if sp.cpu.logical_cores.is_some()
                        && sp
                            .cpu
                            .physical_cores
                            .is_some_and(|p| sp.cpu.logical_cores.unwrap_or(0) > p)
                    {
                        chip(ui, "SMT", GREEN);
                    }
                    if let Some(true) = sp.cpu.virtualization {
                        chip(ui, "VT / VIRT", ACCENT);
                    }
                    if let Some(true) = sp.cpu.hypervisor {
                        chip(ui, "HYPERVISOR", MUTED);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_button(
                        ui,
                        self.locale
                            .text("Export System Report", "匯出系統報告", "导出系统报告"),
                    )
                    .clicked()
                    {
                        self.page = Page::Reports;
                    }
                });
            });
        });
        ui.add_space(8.0);

        // Live CPU KPI Strip
        let valid_clocks: Vec<u64> = snapshot
            .core_mhz
            .iter()
            .copied()
            .filter(|&m| m > 0)
            .collect();
        let avg_mhz = (!valid_clocks.is_empty())
            .then(|| valid_clocks.iter().sum::<u64>() / valid_clocks.len() as u64);
        let peak_mhz = valid_clocks.iter().copied().max();
        let cpu_temp = snapshot
            .temperatures
            .iter()
            .filter(|t| t.domain == HardwareDomain::Cpu)
            .filter_map(|t| t.celsius.map(|c| (t.label.as_str(), c)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let cpu_power = snapshot
            .metrics
            .iter()
            .find(|m| m.domain == HardwareDomain::Cpu && m.unit == "W")
            .and_then(|m| m.value);

        let load_val = if snapshot.cores.is_empty() || !snapshot.cpu_usage.is_finite() {
            "—".to_owned()
        } else {
            format!("{:.1}%", snapshot.cpu_usage)
        };
        let load_sub = match specs.and_then(|sp| sp.cpu.physical_cores) {
            Some(p) => format!("{p} Cores · {} Threads", snapshot.cores.len()),
            None => format!("{} Logical Threads", snapshot.cores.len()),
        };
        let clock_val = avg_mhz
            .or_else(|| specs.and_then(|sp| sp.cpu.current_mhz.or(sp.cpu.base_mhz)))
            .map(clock_text)
            .unwrap_or_else(|| "—".into());
        let clock_sub = match (peak_mhz, specs.and_then(|sp| sp.cpu.base_mhz)) {
            (Some(pk), Some(base)) => {
                format!("Peak {} · Base {}", clock_text(pk), clock_text(base))
            }
            (Some(pk), None) => format!("Peak {}", clock_text(pk)),
            (None, Some(base)) => format!("Base {}", clock_text(base)),
            (None, None) => String::new(),
        };
        let temp_val = cpu_temp
            .map(|(_, c)| format!("{c:.1} °C"))
            .unwrap_or_else(|| "—".into());
        let temp_sub = cpu_temp
            .map(|(lbl, _)| truncate(lbl, 24))
            .unwrap_or_else(|| "Enable sensor bridge below".into());
        let (fourth_lbl, fourth_val, fourth_sub, fourth_col) = if let Some(w) = cpu_power {
            (
                "CPU POWER",
                format!("{w:.1} W"),
                "Live package draw".to_owned(),
                AMBER,
            )
        } else if let Some(l3) = specs.and_then(|sp| sp.cpu.l3_bytes) {
            let line = specs
                .and_then(|sp| sp.cpu.cache_line_bytes)
                .map(|b| format!("{b} B cache line"))
                .unwrap_or_default();
            ("L3 CACHE", bytes(l3), line, VIOLET)
        } else {
            (
                "SOCKET",
                specs
                    .map(|sp| sp.cpu.socket.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("—")
                    .to_owned(),
                specs
                    .and_then(|sp| sp.cpu.ext_clock_mhz)
                    .map(|b| format!("BCLK {b} MHz"))
                    .unwrap_or_default(),
                CYAN,
            )
        };

        let kpis = [
            (
                "CPU LOAD",
                load_val,
                load_sub,
                load_color((snapshot.cpu_usage / 100.0).clamp(0.0, 1.0)),
            ),
            ("LIVE CLOCK (AVG)", clock_val, clock_sub, CYAN),
            (
                "CPU TEMPERATURE",
                temp_val,
                temp_sub,
                cpu_temp.map(|(_, c)| temperature_color(c)).unwrap_or(MUTED),
            ),
            (fourth_lbl, fourth_val, fourth_sub, fourth_col),
        ];
        let kpi_cols = if narrow { 2 } else { 4 };
        for row in kpis.chunks(kpi_cols) {
            ui.columns(kpi_cols, |cols| {
                for ((label, val, sub, col), col_ui) in row.iter().zip(cols) {
                    kpi_pod(col_ui, label, val, sub, *col);
                }
            });
            if narrow {
                ui.add_space(4.0);
            }
        }
        ui.add_space(10.0);

        // Top Bento: Identity, Caches & Instructions (left) + Thread Activity (right)
        let draw_identity = |ui: &mut egui::Ui| {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(
                    ui,
                    "Processor Architecture & Clocks",
                    Some("CPUID & OS telemetry"),
                );
                ui.add_space(6.0);
                match specs {
                    Some(sp) => {
                        let cpu = &sp.cpu;
                        let mut rows = Vec::new();
                        spec_row(&mut rows, "Vendor", vendor_text(&cpu.vendor));
                        spec_row(&mut rows, "Codename", cpu.codename.as_str());
                        spec_row(&mut rows, "Lithography", cpu.lithography.as_str());
                        spec_row(&mut rows, "Socket", cpu.socket.as_str());
                        spec_row(&mut rows, "Family / Model", cpu.description.as_str());
                        spec_row(&mut rows, "Stepping", cpu.stepping.as_str());
                        match (cpu.physical_cores, cpu.logical_cores) {
                            (Some(p), Some(l)) => {
                                spec_row(&mut rows, "Cores / Threads", format!("{p}P · {l}T"))
                            }
                            (None, Some(l)) => spec_row(&mut rows, "Threads", l.to_string()),
                            (Some(p), None) => spec_row(&mut rows, "Cores", p.to_string()),
                            (None, None) => {}
                        }
                        if let Some(p) = cpu.performance_cores {
                            spec_row(&mut rows, "Performance cores", p.to_string());
                        }
                        if let Some(e) = cpu.efficiency_cores {
                            spec_row(&mut rows, "Efficiency cores", e.to_string());
                        }
                        if let Some(mhz) = cpu.base_mhz {
                            spec_row(&mut rows, "Base clock", clock_text(mhz));
                        }
                        if let Some(mhz) = cpu.max_mhz {
                            spec_row(&mut rows, "Max rated clock", clock_text(mhz));
                        }
                        if let Some(mhz) = avg_mhz {
                            spec_row(&mut rows, "Live avg clock", clock_text(mhz));
                        }
                        if let Some(mhz) = peak_mhz {
                            spec_row(&mut rows, "Live peak clock", clock_text(mhz));
                        }
                        if let Some(bclk) = cpu.ext_clock_mhz {
                            spec_row(&mut rows, "External / BCLK", format!("{bclk} MHz"));
                        }
                        if let Some(mv) = cpu.rated_voltage_mv {
                            spec_row(
                                &mut rows,
                                "Rated voltage",
                                format!("{:.3} V", mv as f64 / 1000.0),
                            );
                        }
                        if let Some(v) = cpu.virtualization {
                            spec_row(
                                &mut rows,
                                "Virtualization",
                                if v { "Supported / Enabled" } else { "Disabled" },
                            );
                        }
                        if let Some(true) = cpu.hypervisor {
                            spec_row(&mut rows, "Hypervisor", "Present (VBS / Hyper-V / VM)");
                        }
                        spec_row(&mut rows, "Processor ID", cpu.processor_id.as_str());
                        spec_grid(ui, "cpu-dive-id", &rows);

                        // Cache hierarchy cards (L1I / L1D / L2 / L3 + associativity)
                        let caches: Vec<(&str, u64, Option<u32>)> = [
                            ("L1I", cpu.l1_instruction_bytes, None),
                            ("L1D", cpu.l1_data_bytes, cpu.l1d_ways),
                            ("L2", cpu.l2_bytes, cpu.l2_ways),
                            ("L3", cpu.l3_bytes, cpu.l3_ways),
                        ]
                        .into_iter()
                        .filter_map(|(k, v, w)| v.map(|sz| (k, sz, w)))
                        .collect();
                        if !caches.is_empty() {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("CACHE HIERARCHY")
                                        .size(9.5)
                                        .strong()
                                        .color(MUTED),
                                );
                                if let Some(line) = cpu.cache_line_bytes {
                                    mono_badge(ui, &format!("{line} B line"), MUTED);
                                }
                            });
                            ui.add_space(4.0);
                            ui.columns(caches.len(), |cols| {
                                for (i, (label, sz, ways)) in caches.iter().enumerate() {
                                    let f = egui::Frame::NONE
                                        .fill(INPUT)
                                        .stroke(Stroke::new(1.0_f32, BORDER))
                                        .corner_radius(CornerRadius::same(7))
                                        .inner_margin(egui::Margin::same(8));
                                    f.show(&mut cols[i], |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(*label).size(9.5).strong().color(MUTED),
                                        );
                                        ui.label(
                                            RichText::new(bytes(*sz))
                                                .monospace()
                                                .size(13.0)
                                                .strong()
                                                .color(TEXT),
                                        );
                                        if let Some(w) = ways {
                                            ui.label(
                                                RichText::new(format!("{w}-way"))
                                                    .monospace()
                                                    .size(9.0)
                                                    .color(MUTED),
                                            );
                                        }
                                    });
                                }
                            });
                        }
                        if !cpu.instructions.is_empty() {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("INSTRUCTION SETS")
                                    .size(9.5)
                                    .strong()
                                    .color(MUTED),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for flag in
                                    cpu.instructions.split([',', ' ']).filter(|s| !s.is_empty())
                                {
                                    mono_badge(ui, flag.trim(), TEXT_DIM);
                                }
                            });
                        }
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Reading processor inventory…")
                                    .size(11.0)
                                    .color(MUTED),
                            );
                        });
                    }
                }
            });
        };

        let draw_topology = |ui: &mut egui::Ui| {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                let hint = format!(
                    "{} {}",
                    snapshot.cores.len(),
                    self.locale
                        .text("logical processors", "個邏輯處理器", "个逻辑处理器")
                );
                section_title(
                    ui,
                    self.locale
                        .text("CPU Thread Activity", "CPU 執行緒動態", "CPU 线程活动"),
                    Some(&hint),
                );
                ui.add_space(6.0);
                liquid_core_grid(ui, "cpu-dive-cores", snapshot, narrow);
                ui.add_space(10.0);
                egui::CollapsingHeader::new(self.locale.text(
                    "Recent CPU history",
                    "近期 CPU 使用率曲線",
                    "近期 CPU 使用率曲线",
                ))
                .default_open(!narrow)
                .show(ui, |ui| {
                    telemetry_canvas(
                        ui,
                        "cpu-dive-hist-canvas",
                        110.0,
                        &self.history,
                        self.history_gap(),
                        (0.0, 100.0),
                        "%",
                        None,
                        &[TelemetrySeries {
                            name: "CPU",
                            color: ACCENT,
                            fill_alpha: 60,
                            read: &|s| s.cpu,
                        }],
                    );
                });
            });
        };

        if narrow {
            draw_topology(ui);
            ui.add_space(10.0);
            draw_identity(ui);
        } else {
            ui.columns(2, |cols| {
                draw_identity(&mut cols[0]);
                draw_topology(&mut cols[1]);
            });
        }

        // Additional CPU domain non-core sensors (Package temp, CPU fans, Vcore, Package Power)
        self.render_hardware_domain_sensors_card(
            ui,
            "cpu-domain-extra",
            self.locale.text(
                "CPU Package, Cooling & Electrical Sensors",
                "CPU 封裝、散熱與供電感測器",
                "CPU 封装、散热与供电传感器",
            ),
            self.locale.text(
                "CPU-owned telemetry channels",
                "CPU 專屬遙測通道",
                "CPU 专属遥测通道",
            ),
            HardwareDomain::Cpu,
            snapshot,
            false,
        );
    }

    // ---------------------------------------------------------------- GPU
    fn view_gpu_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        if !snapshot.gpu_telemetry.is_empty() {
            for (idx, gpu) in snapshot.gpu_telemetry.iter().enumerate() {
                let os_spec = match_graphics_spec(gpu, &snapshot.gpu_telemetry, specs);
                glass_card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Header row
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&gpu.name).size(14.5).strong().color(TEXT));
                        if gpu.software {
                            chip(ui, "SOFTWARE", AMBER);
                        } else {
                            chip(ui, "HARDWARE", GREEN);
                        }
                        if !gpu.architecture.is_empty() {
                            mono_badge(ui, &gpu.architecture, ACCENT);
                        }
                        if !gpu.backend.is_empty() {
                            mono_badge(ui, &gpu.backend, CYAN);
                        }
                        if !gpu.pstate.is_empty() {
                            mono_badge(ui, &gpu.pstate, VIOLET);
                        }
                        for reason in &gpu.throttle_reasons {
                            let col = if reason.contains("Thermal") || reason.contains("Slowdown") {
                                RED
                            } else if reason.contains("Power") {
                                AMBER
                            } else {
                                MUTED
                            };
                            mono_badge(ui, reason, col);
                        }
                    });
                    ui.add_space(8.0);

                    // 5 Live KPI Pods: Core Temp, Hot Spot Temp, GPU Load, Power & Voltage, Fan RPM
                    let core_str = gpu
                        .temp_core_c
                        .map(|c| format!("{c:.1} °C"))
                        .unwrap_or_else(|| "—".into());
                    let core_sub = gpu
                        .temp_slowdown_c
                        .map(|s| format!("Slowdown {s} °C"))
                        .unwrap_or_default();

                    let hs_str = gpu
                        .temp_hotspot_c
                        .map(|c| format!("{c:.1} °C"))
                        .unwrap_or_else(|| "—".into());
                    let hs_sub = match (gpu.temp_core_c, gpu.temp_hotspot_c) {
                        (Some(core), Some(hs)) => format!("Δ {:+.1} °C vs core", hs - core),
                        (_, Some(_)) => "Junction sensor".into(),
                        _ => "Not exposed".into(),
                    };

                    let load_str = gpu
                        .util_gpu_pct
                        .map(|u| format!("{u}%"))
                        .unwrap_or_else(|| "—".into());
                    let mut load_parts = Vec::new();
                    if let Some(m) = gpu.util_memory_pct {
                        load_parts.push(format!("Mem {m}%"));
                    }
                    if let Some(e) = gpu.util_encoder_pct {
                        load_parts.push(format!("Enc {e}%"));
                    }
                    if let Some(d) = gpu.util_decoder_pct {
                        load_parts.push(format!("Dec {d}%"));
                    }
                    let load_sub = load_parts.join(" · ");

                    let pwr_str = gpu
                        .power_draw_w
                        .map(|w| format!("{w:.1} W"))
                        .unwrap_or_else(|| "—".into());
                    let mut pwr_parts = Vec::new();
                    if let Some(lim) = gpu.power_limit_w {
                        pwr_parts.push(format!("Lim {lim:.0} W"));
                    }
                    if let Some(mv) = gpu.voltage_mv {
                        pwr_parts.push(format!("{mv:.0} mV"));
                    }
                    let pwr_sub = pwr_parts.join(" · ");

                    let primary_fan = gpu.fans.first();
                    let fan_str = match primary_fan {
                        Some(f) if f.rpm.is_some() => format!("{} RPM", f.rpm.unwrap()),
                        Some(f) if f.duty_pct.is_some() => format!("{}%", f.duty_pct.unwrap()),
                        _ => "—".into(),
                    };
                    let fan_sub = match primary_fan {
                        Some(f) => {
                            let mut fp = Vec::new();
                            if let Some(pct) = f.duty_pct {
                                fp.push(format!("{pct}% duty"));
                            }
                            if gpu.fans.len() > 1 {
                                fp.push(format!("{} fans", gpu.fans.len()));
                            }
                            fp.join(" · ")
                        }
                        None => String::new(),
                    };

                    let gpu_kpis = [
                        (
                            "GPU DIE TEMP",
                            core_str,
                            core_sub,
                            gpu.temp_core_c.map(temperature_color).unwrap_or(MUTED),
                        ),
                        (
                            "HOT SPOT TEMP",
                            hs_str,
                            hs_sub,
                            gpu.temp_hotspot_c.map(temperature_color).unwrap_or(MUTED),
                        ),
                        (
                            "GPU LOAD",
                            load_str,
                            load_sub,
                            gpu.util_gpu_pct
                                .map(|u| load_color(u as f32 / 100.0))
                                .unwrap_or(MUTED),
                        ),
                        ("POWER & VOLT", pwr_str, pwr_sub, AMBER),
                        ("FAN SPEED", fan_str, fan_sub, CYAN),
                    ];
                    let cols = if narrow { 2 } else { 5 };
                    for row in gpu_kpis.chunks(cols) {
                        ui.columns(row.len(), |col_uis| {
                            for ((lbl, val, sub, col), col_ui) in row.iter().zip(col_uis) {
                                kpi_pod(col_ui, lbl, val, sub, *col);
                            }
                        });
                        if narrow {
                            ui.add_space(4.0);
                        }
                    }

                    // Live VRAM usage bar + memory architecture badges
                    if let Some(total) = gpu.vram_total_bytes.filter(|&v| v > 0) {
                        ui.add_space(10.0);
                        let used = gpu.vram_used_bytes.unwrap_or(0);
                        let frac = (used as f32 / total as f32).clamp(0.0, 1.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("VRAM").size(9.5).strong().color(MUTED));
                            if let Some(u) = gpu.vram_used_bytes {
                                ui.label(
                                    RichText::new(format!(
                                        "{:.2} / {:.2} GiB ({:.0}%)",
                                        gib(u),
                                        gib(total),
                                        frac * 100.0
                                    ))
                                    .monospace()
                                    .size(12.0)
                                    .strong()
                                    .color(TEXT),
                                );
                            } else {
                                ui.label(
                                    RichText::new(format!("{:.2} GiB Dedicated", gib(total)))
                                        .monospace()
                                        .size(12.0)
                                        .strong()
                                        .color(TEXT),
                                );
                            }
                            if !gpu.vram_type.is_empty() {
                                mono_badge(ui, &gpu.vram_type, CYAN);
                            }
                            if let Some(bw) = gpu.vram_bus_width {
                                mono_badge(ui, &format!("{bw}-bit"), VIOLET);
                            }
                            if !gpu.vram_vendor.is_empty() {
                                mono_badge(ui, &gpu.vram_vendor, ACCENT);
                            }
                            if let Some(gbps) = gpu.vram_bandwidth_gbps {
                                mono_badge(ui, &format!("{gbps:.0} GB/s"), TEXT_DIM);
                            }
                            if let Some(cores) = gpu.cuda_cores {
                                mono_badge(ui, &format!("{cores} CUDA Cores"), GREEN);
                            }
                        });
                        if gpu.vram_used_bytes.is_some() {
                            ui.add_space(4.0);
                            bar(
                                ui,
                                &format!("gpu-vram-{idx}"),
                                frac,
                                if frac > 0.9 { AMBER } else { CYAN },
                                6.0,
                            );
                        }
                    }

                    // Detailed 2-column Specs + Live Clocks/Link/Power grid
                    ui.add_space(10.0);
                    let mut left_rows = Vec::new();
                    if let Some(sp) = os_spec {
                        spec_row(&mut left_rows, "Vendor", sp.vendor.as_str());
                    }
                    spec_row(&mut left_rows, "Architecture", gpu.architecture.as_str());
                    if let Some(cores) = gpu.cuda_cores {
                        let compute = if gpu.cuda_compute.is_empty() {
                            cores.to_string()
                        } else {
                            format!("{cores} (Compute {})", gpu.cuda_compute)
                        };
                        spec_row(&mut left_rows, "CUDA / Shaders", compute);
                    } else if !gpu.cuda_compute.is_empty() {
                        spec_row(
                            &mut left_rows,
                            "Compute capability",
                            gpu.cuda_compute.as_str(),
                        );
                    }
                    if gpu.vendor_id != 0 || gpu.device_id != 0 {
                        spec_row(
                            &mut left_rows,
                            "PCI Vendor:Device",
                            format!("{:#06x}:{:#06x}", gpu.vendor_id, gpu.device_id),
                        );
                    }
                    spec_row(&mut left_rows, "PCI Bus ID", gpu.pci_bus_id.as_str());
                    if let (Some(gen), Some(w)) = (gpu.pcie_gen_current, gpu.pcie_width_current) {
                        let pcie = match (gpu.pcie_gen_max, gpu.pcie_width_max) {
                            (Some(mg), Some(mw)) => format!("Gen {gen} x{w} (Max Gen {mg} x{mw})"),
                            _ => format!("Gen {gen} x{w}"),
                        };
                        spec_row(&mut left_rows, "PCIe Link", pcie);
                    }
                    if !gpu.vram_type.is_empty()
                        || gpu.vram_bus_width.is_some()
                        || !gpu.vram_vendor.is_empty()
                    {
                        let mut vspec = Vec::new();
                        if !gpu.vram_type.is_empty() {
                            vspec.push(gpu.vram_type.clone());
                        }
                        if let Some(bw) = gpu.vram_bus_width {
                            vspec.push(format!("{bw}-bit"));
                        }
                        if !gpu.vram_vendor.is_empty() {
                            vspec.push(gpu.vram_vendor.clone());
                        }
                        if let Some(gbps) = gpu.vram_bandwidth_gbps {
                            vspec.push(format!("{gbps:.1} GB/s"));
                        }
                        spec_row(&mut left_rows, "VRAM Specs", vspec.join(" · "));
                    }
                    if let Some(free) = gpu.vram_free_bytes {
                        spec_row(&mut left_rows, "VRAM Free", format!("{:.2} GiB", gib(free)));
                    }
                    if let Some(shared) = gpu.shared_memory_bytes {
                        spec_row(
                            &mut left_rows,
                            "Shared Memory",
                            format!("{:.2} GiB", gib(shared)),
                        );
                    }
                    let drv = if !gpu.driver_version.is_empty() {
                        gpu.driver_version.as_str()
                    } else {
                        os_spec.map_or("", |s| s.driver.as_str())
                    };
                    if let Some(sp) = os_spec.filter(|s| !s.driver_date.is_empty()) {
                        spec_row(
                            &mut left_rows,
                            "Driver",
                            format!("{drv} ({})", sp.driver_date),
                        );
                    } else {
                        spec_row(&mut left_rows, "Driver", drv);
                    }
                    let vbios = if !gpu.vbios_version.is_empty() {
                        gpu.vbios_version.as_str()
                    } else {
                        os_spec.map_or("", |s| s.bios.as_str())
                    };
                    if let Some(sp) = os_spec.filter(|s| !s.bios_date.is_empty()) {
                        spec_row(
                            &mut left_rows,
                            "Video BIOS",
                            format!("{vbios} ({})", sp.bios_date),
                        );
                    } else {
                        spec_row(&mut left_rows, "Video BIOS", vbios);
                    }
                    if let Some(sp) = os_spec {
                        spec_row(&mut left_rows, "Display mode", sp.current_mode.as_str());
                        spec_row(&mut left_rows, "Refresh rate", sp.refresh.as_str());
                        spec_row(&mut left_rows, "Status", sp.status.as_str());
                    }

                    let mut right_rows = Vec::new();
                    if let Some(clk) = gpu.clock_graphics_mhz {
                        let s = match gpu.clock_max_graphics_mhz {
                            Some(max) => format!("{clk} MHz (Max {max} MHz)"),
                            None => format!("{clk} MHz"),
                        };
                        spec_row(&mut right_rows, "Graphics clock", s);
                    }
                    if let Some(clk) = gpu.clock_sm_mhz {
                        spec_row(&mut right_rows, "SM clock", format!("{clk} MHz"));
                    }
                    if let Some(clk) = gpu.clock_memory_mhz {
                        let s = match gpu.clock_max_memory_mhz {
                            Some(max) => format!("{clk} MHz (Max {max} MHz)"),
                            None => format!("{clk} MHz"),
                        };
                        spec_row(&mut right_rows, "Memory clock", s);
                    }
                    if let Some(clk) = gpu.clock_video_mhz {
                        spec_row(&mut right_rows, "Video clock", format!("{clk} MHz"));
                    }
                    if let Some(mv) = gpu.voltage_mv {
                        spec_row(
                            &mut right_rows,
                            "Core voltage",
                            format!("{mv:.1} mV ({:.3} V)", mv / 1000.0),
                        );
                    }
                    if let Some(w) = gpu.power_draw_w {
                        let mut p = format!("{w:.1} W");
                        if let Some(lim) = gpu.power_limit_w {
                            p.push_str(&format!(" / {lim:.0} W limit"));
                        }
                        if let Some(def) = gpu.power_default_limit_w {
                            p.push_str(&format!(" (default {def:.0} W)"));
                        }
                        spec_row(&mut right_rows, "Power draw", p);
                    }
                    if let Some(mc) = gpu.temp_memory_c {
                        spec_row(&mut right_rows, "Memory temp", format!("{mc:.1} °C"));
                    }
                    if let (Some(slow), Some(shut)) = (gpu.temp_slowdown_c, gpu.temp_shutdown_c) {
                        spec_row(
                            &mut right_rows,
                            "Thermal limits",
                            format!("Slowdown {slow} °C · Shutdown {shut} °C"),
                        );
                    }
                    if let (Some(tx), Some(rx)) = (gpu.pcie_tx_kbps, gpu.pcie_rx_kbps) {
                        spec_row(
                            &mut right_rows,
                            "PCIe traffic",
                            format!("TX {tx} KB/s · RX {rx} KB/s"),
                        );
                    }
                    for fan in &gpu.fans {
                        let desc = match (fan.rpm, fan.duty_pct) {
                            (Some(r), Some(p)) => format!("{r} RPM ({p}%)"),
                            (Some(r), None) => format!("{r} RPM"),
                            (None, Some(p)) => format!("{p}%"),
                            (None, None) => continue,
                        };
                        spec_row(&mut right_rows, format!("Fan {}", fan.index + 1), desc);
                    }

                    if narrow || right_rows.is_empty() {
                        left_rows.extend(right_rows);
                        spec_grid(ui, &format!("gpu-tel-all-{idx}"), &left_rows);
                    } else {
                        ui.columns(2, |cols| {
                            spec_grid(&mut cols[0], &format!("gpu-tel-l-{idx}"), &left_rows);
                            spec_grid(&mut cols[1], &format!("gpu-tel-r-{idx}"), &right_rows);
                        });
                    }
                });
                ui.add_space(8.0);
            }
        } else {
            // Fallback for platforms/GPUs without structured NVML/NVAPI telemetry
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    section_title(
                        ui,
                        self.locale
                            .text("Graphics Adapters", "顯示卡裝置", "显卡设备"),
                        Some(self.locale.text(
                            "Graphics devices & OS graphics profile",
                            "圖形介面卡與作業系統顯示設定檔",
                            "图形适配器与操作系统显示配置",
                        )),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        mono_badge(ui, &snapshot.gpu_backend, CYAN);
                    });
                });
                ui.add_space(8.0);
                if snapshot.gpus.is_empty() {
                    empty_note(ui, "No graphics adapter reported.");
                } else {
                    for gpu in &snapshot.gpus {
                        let f = egui::Frame::NONE
                            .fill(INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(egui::Margin::same(10));
                        f.show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&gpu.name).size(12.5).strong().color(TEXT));
                                if gpu.detail.contains("software") {
                                    chip(ui, "SOFTWARE", AMBER);
                                } else {
                                    chip(ui, "HARDWARE", GREEN);
                                }
                            });
                            ui.label(
                                RichText::new(&gpu.detail)
                                    .monospace()
                                    .size(10.5)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(6.0);
                    }
                }
                if let Some(sp) = specs {
                    for (index, gpu) in sp.graphics.iter().enumerate() {
                        ui.add_space(8.0);
                        section_title(
                            ui,
                            &format!("Adapter {} · {}", index + 1, gpu.name),
                            Some("OS driver & BIOS"),
                        );
                        let mut rows = Vec::new();
                        spec_row(&mut rows, "Vendor", gpu.vendor.as_str());
                        spec_row(&mut rows, "Chipset", gpu.chipset.as_str());
                        spec_row(&mut rows, "PCI vendor:device", gpu.device_id.as_str());
                        spec_row(&mut rows, "Bus location", gpu.bus.as_str());
                        if let Some(vram) = gpu.vram_bytes {
                            spec_row(&mut rows, "Dedicated memory", decimal_bytes(vram));
                        }
                        spec_row(&mut rows, "Driver", gpu.driver.as_str());
                        spec_row(&mut rows, "Driver date", gpu.driver_date.as_str());
                        spec_row(&mut rows, "Video BIOS", gpu.bios.as_str());
                        spec_row(&mut rows, "BIOS date", gpu.bios_date.as_str());
                        spec_row(&mut rows, "Display mode", gpu.current_mode.as_str());
                        spec_row(&mut rows, "Refresh rate", gpu.refresh.as_str());
                        spec_row(&mut rows, "Status", gpu.status.as_str());
                        spec_grid(ui, &format!("gpu-spec-{index}"), &rows);
                    }
                }
            });
        }

        // Dedicated GPU Sensors card (Core temp, Hot Spot temp, Fans, Power, Voltage, Clocks)
        self.render_hardware_domain_sensors_card(
            ui,
            "gpu-domain",
            self.locale.text("GPU Sensors", "GPU 感測器", "GPU 传感器"),
            self.locale.text(
                "Core, Hot Spot, cooling, power & clocks · click a temperature to plot",
                "核心、熱點、散熱、功耗與時脈 · 點擊溫度繪製曲線",
                "核心、热点、散热、功耗与频率 · 点击温度绘制曲线",
            ),
            HardwareDomain::Gpu,
            snapshot,
            true,
        );

        // API Capabilities & Frame Analysis shortcut
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            if !snapshot.adapters.is_empty() {
                egui::CollapsingHeader::new(self.locale.text(
                    "Graphics API Capabilities & Limits",
                    "圖形 API 能力與規格上限",
                    "图形 API 能力与规格上限",
                ))
                .default_open(snapshot.gpu_telemetry.is_empty())
                .show(ui, |ui| {
                    let mut rows = Vec::new();
                    for (index, adapter) in snapshot.adapters.iter().enumerate() {
                        let limits = adapter.handle.limits();
                        spec_row(&mut rows, format!("Device {index}"), &adapter.name);
                        spec_row(&mut rows, "Backend", &adapter.backend);
                        spec_row(
                            &mut rows,
                            "PCI Vendor / Device",
                            format!("{:#06x} / {:#06x}", adapter.vendor_id, adapter.device_id),
                        );
                        spec_row(
                            &mut rows,
                            "Max 2D texture",
                            format!("{} px", limits.max_texture_dimension_2d),
                        );
                        spec_row(
                            &mut rows,
                            "Max compute workgroup",
                            format!(
                                "{} × {} × {}",
                                limits.max_compute_workgroup_size_x,
                                limits.max_compute_workgroup_size_y,
                                limits.max_compute_workgroup_size_z
                            ),
                        );
                        spec_row(
                            &mut rows,
                            "Max storage buffer",
                            format!(
                                "{} MiB",
                                limits.max_storage_buffer_binding_size / (1024 * 1024)
                            ),
                        );
                        spec_row(
                            &mut rows,
                            "Optional features",
                            limits.optional_features_count.to_string(),
                        );
                    }
                    spec_grid(ui, "gpu-caps", &rows);
                });
                ui.add_space(6.0);
            }
            if ghost_button(
                ui,
                self.locale
                    .text("Open Frame Analysis", "開啟幀時間分析", "打开帧时间分析"),
            )
            .clicked()
            {
                self.page = Page::Frames;
            }
        });
    }

    // ---------------------------------------------------------------- Memory
    fn view_memory_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        // KPI Summary strip
        let total_val = specs
            .and_then(|sp| sp.memory.total_bytes)
            .map(ram_size_text)
            .or_else(|| {
                (snapshot.memory_total > 0)
                    .then(|| format!("{:.1} GiB", gib(snapshot.memory_total)))
            })
            .unwrap_or_else(|| "—".into());
        let channel_val = specs
            .map(|sp| sp.memory.channel_mode.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("—")
            .to_owned();
        let speed_mt = specs
            .and_then(|sp| sp.memory.modules.first())
            .and_then(|m| m.configured_mhz.or(m.speed_mhz));
        let speed_val = speed_mt
            .map(|s| format!("{s} MT/s"))
            .unwrap_or_else(|| "—".into());
        let speed_sub = speed_mt
            .map(|s| format!("{} MHz real bus clock", s / 2))
            .unwrap_or_default();
        let slots_val = match specs.map(|sp| (sp.memory.slots_used, sp.memory.slots_total)) {
            Some((Some(u), Some(t))) => format!("{u} / {t} DIMMs"),
            _ => specs
                .filter(|sp| !sp.memory.modules.is_empty())
                .map(|sp| format!("{} Modules", sp.memory.modules.len()))
                .unwrap_or_else(|| "Unified".into()),
        };
        let ecc_sub = match specs.and_then(|sp| sp.memory.ecc) {
            Some(true) => "ECC Enabled".to_owned(),
            Some(false) => "Non-ECC".to_owned(),
            None => String::new(),
        };
        let used_sub = if snapshot.memory_total > 0 {
            format!("{:.1} GiB available", gib(snapshot.memory_available))
        } else {
            String::new()
        };
        let mem_kpis = [
            ("INSTALLED RAM", total_val, used_sub, VIOLET),
            (
                "CHANNEL MODE",
                channel_val,
                specs
                    .and_then(|sp| sp.memory.modules.first())
                    .map(|m| m.kind.clone())
                    .unwrap_or_default(),
                CYAN,
            ),
            ("MEMORY SPEED", speed_val, speed_sub, ACCENT),
            ("SLOTS & ECC", slots_val, ecc_sub, GREEN),
        ];
        let cols = if narrow { 2 } else { 4 };
        for row in mem_kpis.chunks(cols) {
            ui.columns(cols, |col_uis| {
                for ((lbl, val, sub, col), col_ui) in row.iter().zip(col_uis) {
                    kpi_pod(col_ui, lbl, val, sub, *col);
                }
            });
            if narrow {
                ui.add_space(4.0);
            }
        }
        ui.add_space(10.0);

        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                "Memory Usage & DIMM Topology",
                Some("Physical RAM, pagefile & per-DIMM SMBIOS specifications"),
            );
            ui.add_space(6.0);
            if snapshot.memory_total == 0 {
                empty_note(ui, "Memory usage unavailable.");
            } else {
                let frac = snapshot.memory_used as f32 / snapshot.memory_total as f32;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{:.1} / {:.1} GiB used ({:.0}%)",
                            gib(snapshot.memory_used),
                            gib(snapshot.memory_total),
                            frac * 100.0
                        ))
                        .monospace()
                        .size(14.0)
                        .strong()
                        .color(TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{:.1} GiB available",
                                gib(snapshot.memory_available)
                            ))
                            .monospace()
                            .size(11.5)
                            .color(MUTED),
                        );
                    });
                });
                ui.add_space(4.0);
                bar(ui, "mem-dive", frac, VIOLET, 7.0);

                if snapshot.swap_total > 0 {
                    let sfrac =
                        (snapshot.swap_used as f32 / snapshot.swap_total as f32).clamp(0.0, 1.0);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Swap / Pagefile: {:.1} / {:.1} GiB ({:.0}%)",
                                gib(snapshot.swap_used),
                                gib(snapshot.swap_total),
                                sfrac * 100.0
                            ))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_DIM),
                        );
                    });
                    bar(ui, "mem-swap", sfrac, CYAN, 4.5);
                }
            }

            ui.add_space(8.0);
            egui::CollapsingHeader::new("Recent memory history")
                .default_open(false)
                .show(ui, |ui| {
                    telemetry_canvas(
                        ui,
                        "mem-dive-hist-canvas",
                        96.0,
                        &self.history,
                        self.history_gap(),
                        (0.0, 100.0),
                        "%",
                        None,
                        &[TelemetrySeries {
                            name: "RAM",
                            color: VIOLET,
                            fill_alpha: 54,
                            read: &|s| s.memory,
                        }],
                    );
                });

            ui.add_space(10.0);
            match specs {
                Some(sp) => {
                    memory_slots_view(ui, &sp.memory, narrow);
                    if !sp.memory.modules.is_empty() {
                        ui.add_space(10.0);
                        egui::CollapsingHeader::new(self.locale.text(
                            "Detailed Per-Slot Specifications",
                            "各插槽記憶體詳細規格",
                            "各插槽内存详细规格",
                        ))
                        .default_open(sp.memory.modules.len() <= 4)
                        .show(ui, |ui| {
                            for (index, module) in sp.memory.modules.iter().enumerate() {
                                let heading = module.display_slot(index);
                                let size = module.size_bytes.map(ram_size_text).unwrap_or_default();
                                section_title(
                                    ui,
                                    &heading,
                                    (!size.is_empty()).then_some(size.as_str()),
                                );
                                let mut rows = Vec::new();
                                spec_row(
                                    &mut rows,
                                    "Brand / Manufacturer",
                                    module.manufacturer.as_str(),
                                );
                                spec_row(
                                    &mut rows,
                                    "Model / Part number",
                                    module.part_number.as_str(),
                                );
                                spec_row(&mut rows, "Memory type", module.kind.as_str());
                                spec_row(&mut rows, "Form factor", module.form_factor.as_str());
                                spec_row(&mut rows, "Channel / Bank", module.bank.as_str());
                                spec_row(&mut rows, "Slot locator", module.slot.as_str());
                                if let Some(rank) = module.rank {
                                    let label = match rank {
                                        1 => "1R (Single Rank)".to_owned(),
                                        2 => "2R (Dual Rank)".to_owned(),
                                        4 => "4R (Quad Rank)".to_owned(),
                                        r => format!("{r}R"),
                                    };
                                    spec_row(&mut rows, "Rank", label);
                                }
                                if let Some(speed) = module.speed_mhz {
                                    spec_row(&mut rows, "Rated speed", format!("{speed} MT/s"));
                                }
                                if let Some(speed) = module.configured_mhz {
                                    spec_row(
                                        &mut rows,
                                        "Configured speed",
                                        format!("{speed} MT/s ({} MHz bus)", speed / 2),
                                    );
                                }
                                if let Some(mv) = module.configured_voltage_mv {
                                    let v_str = match (module.min_voltage_mv, module.max_voltage_mv)
                                    {
                                        (Some(lo), Some(hi)) if lo != hi => format!(
                                            "{:.3} V (range {:.2}–{:.2} V)",
                                            mv as f64 / 1000.0,
                                            lo as f64 / 1000.0,
                                            hi as f64 / 1000.0
                                        ),
                                        _ => format!("{:.3} V", mv as f64 / 1000.0),
                                    };
                                    spec_row(&mut rows, "Voltage", v_str);
                                }
                                if let (Some(data), Some(total)) =
                                    (module.data_width, module.total_width)
                                {
                                    spec_row(
                                        &mut rows,
                                        "Bus width",
                                        if total > data {
                                            format!("{data}-bit data · {total}-bit total (ECC)")
                                        } else {
                                            format!("{data}-bit")
                                        },
                                    );
                                }
                                spec_row(&mut rows, "Serial number", module.serial.as_str());
                                spec_grid(ui, &format!("mem-mod-{index}"), &rows);
                                ui.add_space(6.0);
                            }
                        });
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Reading memory modules…")
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                }
            }
        });

        // Memory-domain thermal/voltage sensors (e.g., DDR5 PMIC / SPD5118 temps when exposed)
        self.render_hardware_domain_sensors_card(
            ui,
            "mem-domain",
            self.locale.text(
                "Memory Thermal & Power Sensors",
                "記憶體溫度與功耗感測器",
                "内存温度与功耗传感器",
            ),
            self.locale.text(
                "DIMM & memory controller readings",
                "DIMM 模組與記憶體控制器讀數",
                "DIMM 模组与内存控制器读数",
            ),
            HardwareDomain::Memory,
            snapshot,
            true,
        );
    }

    // ---------------------------------------------------------------- Storage
    fn storage_benchmark(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        compact_glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale
                    .text("Drive benchmark", "磁碟效能測試", "磁盘性能测试"),
                Some(
                    self.locale
                        .text("Queue depth 1", "佇列深度 1", "队列深度 1"),
                ),
            );
            let progress = self.disk_benchmark.as_ref().map(diskbench::Run::progress);
            let running = progress.as_ref().is_some_and(|p| p.running);
            let stress_running = self.state.lock().is_ok_and(|s| s.running);
            let mounts: Vec<_> = snapshot.disks.iter().filter(|d| d.total > 0).collect();
            let temp = std::env::temp_dir();
            let temp_volume = mounts
                .iter()
                .filter(|d| temp.starts_with(&d.mount))
                .max_by_key(|d| d.mount.len());
            if !self.disk_bench_mount.is_empty()
                && !mounts.iter().any(|d| d.mount == self.disk_bench_mount)
            {
                self.disk_bench_mount.clear();
            }
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("bench-volume")
                        .selected_text(if self.disk_bench_mount.is_empty() {
                            "System temp folder"
                        } else {
                            &self.disk_bench_mount
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.disk_bench_mount,
                                String::new(),
                                "System temp folder",
                            );
                            for volume in &mounts {
                                ui.selectable_value(
                                    &mut self.disk_bench_mount,
                                    volume.mount.clone(),
                                    &volume.mount,
                                );
                            }
                        });
                    egui::ComboBox::from_id_salt("bench-size")
                        .selected_text(format!("{} MiB", self.disk_bench_mib))
                        .show_ui(ui, |ui| {
                            for size in diskbench::SIZES_MIB {
                                ui.selectable_value(
                                    &mut self.disk_bench_mib,
                                    size,
                                    format!("{size} MiB"),
                                );
                            }
                        });
                    #[cfg(windows)]
                    ui.checkbox(&mut self.disk_bench_direct, "Bypass OS file cache");
                });
            });
            if !self.disk_bench_direct {
                ui.label(
                    RichText::new("Buffered I/O. Cached reads can exceed device speed.")
                        .size(10.5)
                        .color(MUTED),
                );
            }
            let target = if self.disk_bench_mount.is_empty() {
                temp_volume
            } else {
                mounts.iter().find(|d| d.mount == self.disk_bench_mount)
            };
            let has_space = target
                .is_some_and(|d| d.available >= (self.disk_bench_mib as u64 + 64) * 1024 * 1024);
            ui.horizontal_wrapped(|ui| {
                if running {
                    if danger_button(ui, "Stop benchmark", false, 28.0).clicked() {
                        if let Some(bench) = &self.disk_benchmark {
                            bench.stop();
                        }
                    }
                } else if ui
                    .add_enabled(
                        !stress_running && has_space,
                        egui::Button::new("Run benchmark"),
                    )
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    let folder = if self.disk_bench_mount.is_empty() {
                        temp
                    } else {
                        self.disk_bench_mount.clone().into()
                    };
                    match diskbench::Run::start(
                        folder,
                        self.disk_bench_mib,
                        self.disk_bench_direct,
                        move || ctx.request_repaint(),
                    ) {
                        Ok(bench) => {
                            self.disk_benchmark = Some(bench);
                            self.disk_bench_message.clear();
                        }
                        Err(error) => self.disk_bench_message = error,
                    }
                }
                if stress_running {
                    ui.colored_label(AMBER, "A stability check is running.");
                } else if !has_space && !running {
                    ui.label("Choose a mounted volume with enough free space.");
                }
            });
            if !self.disk_bench_message.is_empty() {
                ui.colored_label(AMBER, &self.disk_bench_message);
            }
            if let (Some(bench), Some(progress)) = (&self.disk_benchmark, progress) {
                let mode = if bench.direct { "Direct" } else { "Buffered" };
                ui.label(format!(
                    "{} · {} MiB · {} · {}",
                    bench.folder.display(),
                    bench.mib,
                    mode,
                    progress.status
                ));
                let mut clipboard = format!(
                    "{}\t{} MiB\t{mode} QD1\t{}\nTest\tMB/s\tIOPS\tMean µs\n",
                    bench.folder.display(),
                    bench.mib,
                    progress.status
                );
                for row in &progress.rows {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(row.access.label());
                        ui.monospace(format!(
                            "{:.1} MB/s  ·  {:.0} IOPS  ·  {:.1} µs",
                            row.mbps, row.iops, row.mean_us
                        ));
                    });
                    use std::fmt::Write;
                    let _ = writeln!(
                        clipboard,
                        "{}\t{:.1}\t{:.0}\t{:.1}",
                        row.access.label(),
                        row.mbps,
                        row.iops,
                        row.mean_us
                    );
                }
                if !progress.rows.is_empty() && ghost_button(ui, "Copy benchmark results").clicked()
                {
                    ui.ctx().copy_text(clipboard);
                }
            }
        });
    }

    fn view_storage_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                "Physical Drives, NAND Flash & Live S.M.A.R.T.",
                (!narrow).then_some("Brand, flash type, controller, live temperature & health"),
            );
            ui.add_space(8.0);
            if let Some(sp) = specs {
                if sp.drives.is_empty() {
                    empty_note(ui, "No physical drive records reported by the OS.");
                }
                for (idx, drive) in sp.drives.iter().enumerate() {
                    let live = drive.matching_live_health(&snapshot.drive_health);
                    let f = egui::Frame::NONE
                        .fill(INPUT)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(egui::Margin::same(11));
                    f.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // Header row: Brand + Model + Protocol + Media + Capacity + Mapped Volumes + Temp + Health
                        ui.horizontal_wrapped(|ui| {
                            if !drive.brand.is_empty() {
                                chip(ui, &drive.brand.to_uppercase(), CYAN);
                            }
                            ui.label(RichText::new(&drive.model).size(13.0).strong().color(TEXT));
                            if !drive.protocol.is_empty() {
                                mono_badge(ui, &drive.protocol, ACCENT);
                            }
                            if !drive.media_type.is_empty() {
                                mono_badge(ui, &drive.media_type, VIOLET);
                            }
                            if let Some(cap) = drive.capacity_bytes {
                                mono_badge(
                                    ui,
                                    &format!("{} ({:.0} GiB)", decimal_bytes(cap), gib(cap)),
                                    TEXT_DIM,
                                );
                            }
                            for vol in &drive.volumes {
                                mono_badge(ui, vol, GREEN);
                            }
                            if let Some(temp) = live.and_then(|h| h.temperature_c) {
                                chip(ui, &format!("{temp:.1} °C"), temperature_color(temp));
                            }
                            if let Some(pct) = live.and_then(|h| h.health_percent()) {
                                let col = if pct >= 80 {
                                    GREEN
                                } else if pct >= 40 {
                                    AMBER
                                } else {
                                    RED
                                };
                                chip(ui, &format!("{pct}% HEALTH"), col);
                            } else if let Some(status) = drive
                                .smart
                                .split(" · ")
                                .next()
                                .filter(|status| !status.is_empty())
                            {
                                chip(ui, &status.to_uppercase(), smart_color(status));
                            }
                        });

                        // Flash Architecture & Hardware Specs grid
                        ui.add_space(6.0);
                        let mut spec_rows = Vec::new();
                        if !drive.brand.is_empty() {
                            spec_row(&mut spec_rows, "Brand", drive.brand.as_str());
                        }
                        if !drive.nand_type.is_empty() {
                            spec_row(
                                &mut spec_rows,
                                "NAND Flash",
                                format!("{} (model spec)", drive.nand_type),
                            );
                        } else if drive.media_type.eq_ignore_ascii_case("SSD") {
                            spec_row(&mut spec_rows, "NAND Flash", "Not reported by firmware");
                        }
                        if !drive.controller.is_empty() {
                            spec_row(
                                &mut spec_rows,
                                "Controller",
                                format!("{} (model spec)", drive.controller),
                            );
                        }
                        if !drive.dram_cache.is_empty() {
                            spec_row(
                                &mut spec_rows,
                                "DRAM Cache",
                                format!("{} (model spec)", drive.dram_cache),
                            );
                        }
                        if !drive.form_factor.is_empty() {
                            spec_row(&mut spec_rows, "Form factor", drive.form_factor.as_str());
                        }
                        if !drive.link.is_empty() {
                            spec_row(&mut spec_rows, "Interface / Link", drive.link.as_str());
                        }
                        if let Some(trim) = drive.trim.or_else(|| live.and_then(|h| h.trim_enabled))
                        {
                            spec_row(
                                &mut spec_rows,
                                "TRIM",
                                if trim { "Enabled" } else { "Disabled" },
                            );
                        }
                        spec_row(&mut spec_rows, "Firmware", drive.firmware.as_str());
                        spec_row(&mut spec_rows, "Serial number", drive.serial.as_str());
                        spec_row(&mut spec_rows, "Location", drive.location.as_str());

                        // Live SMART / NVMe Health rows
                        let mut smart_rows = Vec::new();
                        if live.and_then(|h| h.temperature_c).is_none() {
                            let temperature = drive
                                .inventory_temperature_c
                                .or_else(|| drive.health.as_ref().and_then(|h| h.temperature_c));
                            if let Some(temperature) = temperature {
                                spec_row(
                                    &mut smart_rows,
                                    "Inventory temperature",
                                    format!("{temperature:.1} °C"),
                                );
                            }
                        }
                        if let Some((_, counters)) = drive.smart.split_once(" · ") {
                            spec_row(&mut smart_rows, "Inventory health counters", counters);
                        }
                        if let Some(h) = live {
                            if let Some(temp) = h.temperature_c {
                                let mut t = format!("{temp:.1} °C");
                                if let (Some(w), Some(c)) = (h.warning_temp_c, h.critical_temp_c) {
                                    t.push_str(&format!(" (Warn {w} °C · Crit {c} °C)"));
                                }
                                spec_row(&mut smart_rows, "Live temperature", t);
                            }
                            for (name, val) in &h.extra_temps_c {
                                spec_row(
                                    &mut smart_rows,
                                    format!("Thermal {name}"),
                                    format!("{val:.1} °C"),
                                );
                            }
                            if let Some(used) = h.percentage_used {
                                spec_row(
                                    &mut smart_rows,
                                    "Endurance / Wear",
                                    format!(
                                        "{}% remaining ({used}% rated wear used)",
                                        100u8.saturating_sub(used)
                                    ),
                                );
                            }
                            if let Some(spare) = h.available_spare {
                                let s = match h.available_spare_threshold {
                                    Some(th) => format!("{spare}% (Threshold {th}%)"),
                                    None => format!("{spare}%"),
                                };
                                spec_row(&mut smart_rows, "Available spare", s);
                            }
                            if let Some(written) = h.data_written_bytes {
                                spec_row(
                                    &mut smart_rows,
                                    "Total written (TBW)",
                                    decimal_bytes(written),
                                );
                            }
                            if let Some(read) = h.data_read_bytes {
                                spec_row(&mut smart_rows, "Total read", decimal_bytes(read));
                            }
                            if let Some(hours) = h.power_on_hours {
                                spec_row(
                                    &mut smart_rows,
                                    "Power-on hours",
                                    format_hours_with_days(hours),
                                );
                            }
                            if let Some(cycles) = h.power_cycles {
                                spec_row(&mut smart_rows, "Power cycles", cycles.to_string());
                            }
                            if let Some(unsafe_sd) = h.unsafe_shutdowns {
                                spec_row(
                                    &mut smart_rows,
                                    "Unsafe shutdowns",
                                    unsafe_sd.to_string(),
                                );
                            }
                            if let Some(errs) = h.media_errors {
                                spec_row(
                                    &mut smart_rows,
                                    "Media errors",
                                    if errs == 0 {
                                        "0 (Clean)".to_owned()
                                    } else {
                                        format!("{errs} ERRORS")
                                    },
                                );
                            }
                            if let Some(cw) = h.critical_warning {
                                spec_row(
                                    &mut smart_rows,
                                    "Critical warning",
                                    if cw == 0 {
                                        "None (0x00)".to_owned()
                                    } else {
                                        format!("ACTIVE (0x{cw:02X})")
                                    },
                                );
                            }
                        }

                        // Remaining health bar when available
                        if let Some(pct) = live.and_then(|h| h.health_percent()) {
                            let hcol = if pct >= 80 {
                                GREEN
                            } else if pct >= 40 {
                                AMBER
                            } else {
                                RED
                            };
                            bar(
                                ui,
                                &format!("drive-health-{idx}"),
                                pct as f32 / 100.0,
                                hcol,
                                4.5,
                            );
                            ui.add_space(5.0);
                        }

                        if narrow || smart_rows.is_empty() {
                            spec_rows.extend(smart_rows);
                            spec_grid(ui, &format!("drive-spec-{idx}"), &spec_rows);
                        } else {
                            ui.columns(2, |cols| {
                                spec_grid(&mut cols[0], &format!("drive-hw-{idx}"), &spec_rows);
                                spec_grid(&mut cols[1], &format!("drive-smart-{idx}"), &smart_rows);
                            });
                        }
                    });
                    if idx + 1 < sp.drives.len() {
                        ui.add_space(8.0);
                    }
                }
                ui.add_space(10.0);
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Reading physical storage inventory…")
                            .size(11.0)
                            .color(MUTED),
                    );
                });
                ui.add_space(8.0);
            }

            section_title(
                ui,
                self.locale
                    .text("Mounted Volumes", "已掛載磁碟區", "已挂载卷"),
                Some(self.locale.text(
                    "OS capacity & live I/O",
                    "容量與即時讀寫 I/O",
                    "容量与实时读写 I/O",
                )),
            );
            if snapshot.disks.is_empty() {
                empty_note(
                    ui,
                    self.locale.text(
                        "No mounted volumes reported.",
                        "未回報任何已掛載磁碟區。",
                        "未报告任何已挂载卷。",
                    ),
                );
            }
            for d in &snapshot.disks {
                let used = d.total.saturating_sub(d.available);
                let frac = if d.total > 0 {
                    used as f32 / d.total as f32
                } else {
                    0.0
                };
                let health = specs.and_then(|s| s.volume_health(&d.mount));
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&d.mount)
                            .monospace()
                            .strong()
                            .size(12.0)
                            .color(TEXT),
                    );
                    mono_badge(ui, &d.kind.to_uppercase(), MUTED);
                    if let Some(h) = health {
                        if !h.drive_brand.is_empty() {
                            mono_badge(ui, &h.drive_brand, CYAN);
                        }
                        if !h.drive_model.is_empty() {
                            ui.label(RichText::new(&h.drive_model).size(10.5).color(TEXT_DIM));
                        }
                        if !h.smart.is_empty() {
                            chip(ui, &h.smart.to_uppercase(), smart_color(&h.smart));
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "{:.1} / {:.1} GiB free · R {} · W {}",
                            gib(d.available),
                            gib(d.total),
                            bytes(d.read),
                            bytes(d.written)
                        ))
                        .monospace()
                        .size(10.5)
                        .color(TEXT_DIM),
                    );
                });
                bar(
                    ui,
                    &format!("sto-{}", d.mount),
                    frac,
                    if frac > 0.9 { AMBER } else { ACCENT },
                    5.0,
                );
                ui.add_space(6.0);
            }
        });

        // Storage-domain thermal sensors (live NVMe / SATA drive temperatures)
        self.render_hardware_domain_sensors_card(
            ui,
            "storage-domain",
            self.locale.text(
                "Storage Thermal Sensors",
                "儲存裝置溫度感測器",
                "存储设备温度传感器",
            ),
            self.locale.text(
                "Live drive temperatures · click to plot history",
                "即時磁碟溫度 · 點擊繪製歷史曲線",
                "实时磁盘温度 · 点击绘制历史曲线",
            ),
            HardwareDomain::Storage,
            snapshot,
            true,
        );
    }

    // ---------------------------------------------------------------- Motherboard
    fn view_motherboard_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Mainboard, Chipset & BIOS",
                    "主機板、晶片組與 BIOS",
                    "主板、芯片组与 BIOS",
                ),
                Some(self.locale.text(
                    "Read-only firmware, chipset, displays & audio",
                    "唯讀韌體、晶片組、顯示器與音效資訊",
                    "只读固件、芯片组、显示器与音频信息",
                )),
            );
            match specs {
                Some(specs) => {
                    let mut board_rows = Vec::new();
                    spec_row(&mut board_rows, "System", specs.model_name.as_str());
                    spec_row(&mut board_rows, "Model ID", specs.model_id.as_str());
                    spec_row(&mut board_rows, "Chassis", specs.chassis.as_str());
                    spec_row(&mut board_rows, "Board vendor", specs.board_vendor.as_str());
                    spec_row(&mut board_rows, "Board model", specs.board_model.as_str());
                    spec_row(&mut board_rows, "Chipset", specs.board_chipset.as_str());
                    spec_row(
                        &mut board_rows,
                        "Board revision",
                        specs.board_version.as_str(),
                    );
                    spec_row(
                        &mut board_rows,
                        "Board ID",
                        specs.board_id.as_deref().unwrap_or(""),
                    );
                    spec_row(&mut board_rows, "BIOS / UEFI", specs.firmware.as_str());
                    spec_row(&mut board_rows, "TPM", specs.tpm_version.as_str());
                    if let Some(bat) = &specs.battery {
                        spec_row(&mut board_rows, "Battery", bat.as_str());
                    }
                    spec_grid(ui, "mb-board", &board_rows);

                    ui.add_space(12.0);
                    section_title(ui, "Attached Displays (EDID)", None);
                    if specs.monitors.is_empty() {
                        empty_note(ui, "No EDID display identity reported by the OS.");
                    } else {
                        for (idx, m) in specs.monitors.iter().enumerate() {
                            let mut rows = Vec::new();
                            spec_row(&mut rows, "Brand / Manufacturer", m.manufacturer.as_str());
                            spec_row(&mut rows, "Model", m.model.as_str());
                            if let Some(diag) = m.diagonal_inches {
                                let dims = match (m.width_cm, m.height_cm) {
                                    (Some(w), Some(h)) => format!("{diag:.1}\" ({w} × {h} cm)"),
                                    _ => format!("{diag:.1}\""),
                                };
                                spec_row(&mut rows, "Physical size", dims);
                            }
                            spec_row(&mut rows, "Serial", m.serial.as_str());
                            if let Some(year) = m.year {
                                let built = match m.week {
                                    Some(w) => format!("{year} · week {w}"),
                                    None => year.to_string(),
                                };
                                spec_row(&mut rows, "Manufactured", built);
                            }
                            spec_grid(ui, &format!("mb-mon-{idx}"), &rows);
                            ui.add_space(6.0);
                        }
                    }

                    ui.add_space(10.0);
                    section_title(ui, "Audio Devices", None);
                    if specs.audio_devices.is_empty() {
                        empty_note(ui, "No audio devices reported.");
                    } else {
                        for audio in &specs.audio_devices {
                            ui.label(
                                RichText::new(format!("· {audio}"))
                                    .size(11.5)
                                    .color(TEXT_DIM),
                            );
                        }
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Reading mainboard inventory…")
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                }
            }
        });

        // Motherboard & Chassis Sensors (ACPI thermal zones, VRM/Chipset temps, Chassis fans, Board voltages)
        self.render_hardware_domain_sensors_card(
            ui,
            "mb-domain",
            self.locale.text(
                "Motherboard & Cooling Sensors",
                "主機板與機殼散熱感測器",
                "主板与机箱散热传感器",
            ),
            self.locale.text(
                "Board zones, VRM/chipset thermals, chassis fans & voltages",
                "主機板區域、VRM/晶片組溫度、機殼風扇與電壓",
                "主板区域、VRM/芯片组温度、机箱风扇与电压",
            ),
            HardwareDomain::Motherboard,
            snapshot,
            true,
        );
    }

    // ---------------------------------------------------------------- Drivers
    fn view_drivers_dive(&mut self, ui: &mut egui::Ui, specs: Option<&SystemSpecs>) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Installed Hardware Drivers",
                    "已安裝的硬件驅動程式",
                    "已安装的硬件驱动程序",
                ),
                Some(self.locale.text(
                    "virtualized · read-only OS driver store",
                    "虛擬捲動 · 唯讀系統驅動程式清單",
                    "虚拟滚动 · 只读系统驱动程序列表",
                )),
            );
            match specs {
                Some(sp) if !sp.drivers.is_empty() => {
                    let mut classes: Vec<&str> =
                        sp.drivers.iter().map(|d| d.class_name.as_str()).collect();
                    classes.sort_unstable();
                    classes.dedup();
                    if !classes.iter().any(|c| *c == self.driver_class) {
                        self.driver_class = "All".into();
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        text_field(
                            ui,
                            &mut self.driver_query,
                            "Filter driver or provider…",
                            220.0,
                        );
                        egui::ComboBox::from_id_salt("driver-class")
                            .selected_text(if self.driver_class == "All" {
                                "All classes".to_owned()
                            } else {
                                driver_class_label(&self.driver_class).to_owned()
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.driver_class,
                                    "All".into(),
                                    "All classes",
                                );
                                for class in &classes {
                                    let cnt = sp
                                        .drivers
                                        .iter()
                                        .filter(|d| d.class_name == *class)
                                        .count();
                                    ui.selectable_value(
                                        &mut self.driver_class,
                                        (*class).to_owned(),
                                        format!("{} ({cnt})", driver_class_label(class)),
                                    );
                                }
                            });
                    });
                    let query = self.driver_query.to_lowercase();
                    let filtered: Vec<_> = sp
                        .drivers
                        .iter()
                        .filter(|d| {
                            (self.driver_class == "All" || d.class_name == self.driver_class)
                                && (query.is_empty()
                                    || d.name.to_lowercase().contains(&query)
                                    || d.provider.to_lowercase().contains(&query))
                        })
                        .collect();
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{} of {} drivers · {} classes",
                            filtered.len(),
                            sp.drivers.len(),
                            classes.len()
                        ))
                        .monospace()
                        .size(10.5)
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    if filtered.is_empty() {
                        empty_note(ui, "No driver matches the current filter.");
                    } else {
                        driver_table(ui, &filtered);
                    }
                }
                Some(_) => empty_note(ui, "No driver records reported on this platform."),
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Reading OS driver store…")
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                }
            }
        });
    }

    // ---------------------------------------------------------------- Network
    fn view_network_dive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        specs: Option<&SystemSpecs>,
    ) {
        // Physical Network Adapters (belongs strictly in Network, NOT Motherboard)
        if let Some(sp) = specs {
            if !sp.network_adapters.is_empty() || sp.wifi_interface.is_some() {
                glass_card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(
                        ui,
                        "Physical Network Adapters",
                        Some("Hardware NICs, link speeds & MAC addresses"),
                    );
                    if let Some(wifi) = &sp.wifi_interface {
                        chip(ui, &format!("WI-FI: {wifi}"), CYAN);
                        ui.add_space(4.0);
                    }
                    for a in &sp.network_adapters {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&a.name).strong().size(11.5).color(TEXT));
                            if a.status.eq_ignore_ascii_case("up") {
                                chip(ui, "UP", GREEN);
                            } else if !a.status.is_empty() {
                                chip(ui, &a.status.to_uppercase(), MUTED);
                            }
                            if !a.speed.is_empty() {
                                mono_badge(ui, &a.speed, CYAN);
                            }
                            if !a.mac.is_empty() {
                                mono_badge(ui, &a.mac, MUTED);
                            }
                            if !a.description.is_empty() {
                                ui.label(RichText::new(&a.description).size(10.5).color(TEXT_DIM));
                            }
                        });
                    }
                });
                ui.add_space(10.0);
            }
        }

        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Live Network Throughput",
                    "即時網路傳輸速率",
                    "实时网络吞吐量",
                ),
                Some(self.locale.text(
                    "OS interface RX / TX counters",
                    "網路介面接收 / 傳送計數",
                    "网络接口接收 / 发送计数",
                )),
            );
            if snapshot.networks.is_empty() {
                empty_note(
                    ui,
                    self.locale.text(
                        "No network interfaces reported.",
                        "未回報任何網路介面。",
                        "未报告任何网络接口。",
                    ),
                );
            }
            for n in &snapshot.networks {
                let rate = |b: u64| match (b, snapshot.network_interval_seconds) {
                    (0, _) => "0 B/s".into(),
                    (_, Some(sec)) if sec > 0.0 => format!("{:.1} KiB/s", b as f64 / sec / 1024.0),
                    _ => "—".into(),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&n.name).strong().size(11.5).color(TEXT));
                    ui.label(
                        RichText::new(format!(
                            "↓ {}   ↑ {}",
                            rate(n.received),
                            rate(n.transmitted)
                        ))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_DIM),
                    );
                });
            }
        });

        self.render_hardware_domain_sensors_card(
            ui,
            "net-domain",
            self.locale.text(
                "Network Hardware Sensors",
                "網路硬件感測器",
                "网络硬件传感器",
            ),
            self.locale.text(
                "NIC & wireless adapter thermals",
                "網卡與無線網路卡溫度",
                "网卡与无线网卡温度",
            ),
            HardwareDomain::Network,
            snapshot,
            true,
        );

        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "TCP Reachability Check",
                    "TCP 連線可達性檢測",
                    "TCP 连通性检测",
                ),
                Some(self.locale.text(
                    "optional · up to 4 connects · no payload",
                    "選用 · 最多 4 次連線 · 無傳輸資料",
                    "可选 · 最多 4 次连接 · 无传输载荷",
                )),
            );
            let state = self
                .network_check
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                text_field_enabled(
                    ui,
                    !state.running,
                    &mut self.network_target,
                    "e.g. 127.0.0.1:80",
                    240.0,
                );
                let start = ui.add_enabled_ui(!state.running, |ui| {
                    primary_button(
                        ui,
                        self.locale.text("Start check", "開始檢測", "开始检测"),
                        false,
                        28.0,
                    )
                });
                if start.inner.clicked() {
                    self.network_message = match netcheck::start(
                        &self.network_target,
                        self.network_check.clone(),
                        self.network_cancel.clone(),
                    ) {
                        Ok(()) => {
                            ui.ctx().request_repaint();
                            String::new()
                        }
                        Err(e) => e,
                    };
                }
                if state.running && danger_button(ui, "Stop", false, 28.0).clicked() {
                    self.network_cancel.store(true, Ordering::Relaxed);
                }
            });
            if !self.network_message.is_empty() {
                ui.colored_label(AMBER, &self.network_message);
            }
            if state.running {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                ui.label(format!("Checking… {} attempts", state.attempted));
            } else if state.attempted > 0 {
                ui.label(
                    RichText::new(format!(
                        "{}/{} succeeded{}",
                        state.succeeded,
                        state.attempted,
                        if state.stopped { " · stopped" } else { "" }
                    ))
                    .monospace()
                    .color(TEXT),
                );
                if state.succeeded > 0 {
                    ui.label(
                        RichText::new(format!(
                            "Mean TCP connect: {:.1} ms",
                            state.total_ms / state.succeeded as f64
                        ))
                        .monospace()
                        .color(CYAN),
                    );
                }
                if let Some(err) = state.last_error {
                    ui.weak(format!("Last error: {err}"));
                }
            }
        });
    }

    // ---------------------------------------------------------------- Bluetooth
    fn view_bluetooth_dive(&mut self, ui: &mut egui::Ui, specs: Option<&SystemSpecs>) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale
                    .text("Bluetooth Controller", "藍牙控制器", "蓝牙控制器"),
                Some(self.locale.text(
                    "read-only OS snapshot",
                    "唯讀系統狀態快照",
                    "只读系统状态快照",
                )),
            );
            let (running, attempted, refreshed) = self
                .bluetooth_refresh
                .lock()
                .map(|s| (s.running, s.attempted, s.value.clone()))
                .unwrap_or_default();
            let info = if attempted {
                refreshed.as_ref()
            } else {
                specs.and_then(|s| s.bluetooth.as_ref())
            };
            ui.add_space(6.0);
            if let Some(info) = info {
                let mut rows = Vec::new();
                rows.push((
                    "Controller state".into(),
                    match info.state {
                        Some(true) => "On".into(),
                        Some(false) => "Off".into(),
                        None => "Unavailable".into(),
                    },
                ));
                spec_row(&mut rows, "Transport", info.transport.as_str());
                spec_row(&mut rows, "Chipset", info.chipset.as_str());
                spec_grid(ui, "bt-grid", &rows);
                if let Some(devices) = &info.connected_devices {
                    if !devices.is_empty() {
                        ui.add_space(6.0);
                        for dev in devices {
                            ui.label(RichText::new(format!("· {dev}")).size(11.5).color(TEXT_DIM));
                        }
                    }
                }
            } else {
                empty_note(ui, "Bluetooth controller not reported by the OS.");
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    !running,
                    egui::Button::new(if running {
                        self.locale.text("Checking…", "檢查中…", "检查中…")
                    } else {
                        self.locale
                            .text("Refresh Bluetooth", "重新整理藍牙", "刷新蓝牙")
                    }),
                )
                .clicked()
            {
                if let Ok(mut st) = self.bluetooth_refresh.lock() {
                    st.running = true;
                }
                let refresh = self.bluetooth_refresh.clone();
                let ctx = ui.ctx().clone();
                ctx.request_repaint();
                std::thread::spawn(move || {
                    let value = specs::bluetooth_status();
                    if let Ok(mut st) = refresh.lock() {
                        st.value = value;
                        st.attempted = true;
                        st.running = false;
                    }
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                });
            }
        });
    }

    // ---------------------------------------------------------------- System Summary (Details)
    pub fn view_details(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let specs: Option<Arc<SystemSpecs>> = self.specs.lock().ok().and_then(|held| held.clone());
        let Some(specs) = specs else {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Reading local system inventory…").color(TEXT_DIM));
                });
            });
            return;
        };

        let narrow = self.compact_mode || ui.available_width() < 740.0;
        let mut sys_rows = Vec::new();
        spec_row(&mut sys_rows, "System", specs.model_name.as_str());
        spec_row(&mut sys_rows, "Model ID", specs.model_id.as_str());
        let board = [specs.board_vendor.as_str(), specs.board_model.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        spec_row(&mut sys_rows, "Mainboard", board);
        spec_row(&mut sys_rows, "Chipset", specs.board_chipset.as_str());
        spec_row(
            &mut sys_rows,
            "OS",
            format!("{} {}", specs.os_name, specs.os_version),
        );
        spec_row(&mut sys_rows, "Kernel", specs.kernel.as_str());
        spec_row(&mut sys_rows, "BIOS / UEFI", specs.firmware.as_str());
        spec_row(
            &mut sys_rows,
            "Uptime",
            uptime_text(sysinfo::System::uptime()),
        );
        if let Some(total) = specs.memory.total_bytes {
            let mem = if specs.memory.channel_mode.is_empty() {
                ram_size_text(total)
            } else {
                format!("{} · {}", ram_size_text(total), specs.memory.channel_mode)
            };
            spec_row(&mut sys_rows, "Memory", mem);
        }
        if let Some(bat) = &specs.battery {
            spec_row(&mut sys_rows, "Battery", bat.as_str());
        }

        let mut cpu_rows = Vec::new();
        spec_row(&mut cpu_rows, "Processor", specs.cpu.name.as_str());
        spec_row(&mut cpu_rows, "Vendor", vendor_text(&specs.cpu.vendor));
        if !specs.cpu.codename.is_empty() {
            let arch = if specs.cpu.lithography.is_empty() {
                specs.cpu.codename.clone()
            } else {
                format!("{} · {}", specs.cpu.codename, specs.cpu.lithography)
            };
            spec_row(&mut cpu_rows, "Microarchitecture", arch);
        }
        spec_row(
            &mut cpu_rows,
            "Architecture",
            specs.cpu.architecture.as_str(),
        );
        spec_row(&mut cpu_rows, "Socket", specs.cpu.socket.as_str());
        match (specs.cpu.physical_cores, specs.cpu.logical_cores) {
            (Some(p), Some(l)) => spec_row(
                &mut cpu_rows,
                "Cores",
                format!("{p} physical · {l} logical"),
            ),
            (None, Some(l)) => spec_row(&mut cpu_rows, "Threads", l.to_string()),
            _ => {}
        }
        if let Some(mhz) = specs.cpu.base_mhz {
            spec_row(&mut cpu_rows, "Base clock", clock_text(mhz));
        }
        if let Some(v) = specs.cpu.l2_bytes {
            spec_row(&mut cpu_rows, "L2 cache", bytes(v));
        }
        if let Some(v) = specs.cpu.l3_bytes {
            spec_row(&mut cpu_rows, "L3 cache", bytes(v));
        }

        if narrow {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(
                    ui,
                    self.locale
                        .text("System & Mainboard", "系統與主機板", "系统与主板"),
                    Some(self.locale.text(
                        "OS, chipset & firmware",
                        "作業系統、晶片組與韌體",
                        "操作系统、芯片组与固件",
                    )),
                );
                spec_grid(ui, "det-sys", &sys_rows);
            });
            ui.add_space(10.0);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(
                    ui,
                    self.locale.text("Processor", "處理器", "处理器"),
                    Some(self.locale.text(
                        "Architecture & cache summary",
                        "架構與快取摘要",
                        "架构与缓存摘要",
                    )),
                );
                spec_grid(ui, "det-cpu", &cpu_rows);
            });
        } else {
            ui.columns(2, |cols| {
                glass_card(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    section_title(
                        ui,
                        self.locale
                            .text("System & Mainboard", "系統與主機板", "系统与主板"),
                        Some(self.locale.text(
                            "OS, chipset & firmware",
                            "作業系統、晶片組與韌體",
                            "操作系统、芯片组与固件",
                        )),
                    );
                    spec_grid(ui, "det-sys", &sys_rows);
                });
                glass_card(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    section_title(
                        ui,
                        self.locale.text("Processor", "處理器", "处理器"),
                        Some(self.locale.text(
                            "Architecture & cache summary",
                            "架構與快取摘要",
                            "架构与缓存摘要",
                        )),
                    );
                    spec_grid(ui, "det-cpu", &cpu_rows);
                });
            });
        }

        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text("Memory Modules", "記憶體模組", "内存模组"),
                Some(self.locale.text(
                    "Installed slots & channel topology",
                    "已安裝插槽與通道拓撲",
                    "已安装插槽与通道拓扑",
                )),
            );
            ui.add_space(6.0);
            memory_slots_view(ui, &specs.memory, narrow);
        });

        ui.add_space(10.0);
        // Separate Graphics and Storage summary cards (strictly separated!)
        let mut gpu_rows = Vec::new();
        if !s.gpu_telemetry.is_empty() {
            for (i, g) in s.gpu_telemetry.iter().enumerate() {
                let mut parts = vec![g.name.clone()];
                if let Some(vram) = g.vram_total_bytes {
                    if !g.vram_type.is_empty() {
                        parts.push(format!("{} {}", bytes(vram), g.vram_type));
                    } else {
                        parts.push(bytes(vram));
                    }
                }
                if let Some(c) = g.temp_core_c {
                    parts.push(format!("{c:.0} °C"));
                }
                if let Some(hs) = g.temp_hotspot_c {
                    parts.push(format!("Hot Spot {hs:.0} °C"));
                }
                spec_row(&mut gpu_rows, format!("GPU {}", i + 1), parts.join(" · "));
            }
        } else {
            for (i, a) in s.adapters.iter().enumerate() {
                spec_row(
                    &mut gpu_rows,
                    format!("GPU {}", i + 1),
                    format!("{} ({})", a.name, a.backend),
                );
            }
        }
        let mut drive_rows = Vec::new();
        for (i, d) in specs.drives.iter().enumerate() {
            let live = d.matching_live_health(&s.drive_health);
            let mut parts = Vec::new();
            if !d.brand.is_empty() {
                parts.push(d.brand.clone());
            }
            parts.push(d.model.clone());
            if !d.protocol.is_empty() {
                parts.push(d.protocol.clone());
            }
            if !d.nand_type.is_empty() {
                parts.push(d.nand_type.clone());
            }
            if let Some(temp) = live.and_then(|h| h.temperature_c) {
                parts.push(format!("{temp:.0} °C"));
            }
            if let Some(pct) = live.and_then(|h| h.health_percent()) {
                parts.push(format!("{pct}% health"));
            } else if !d.smart.is_empty() {
                parts.push(d.smart.clone());
            }
            spec_row(
                &mut drive_rows,
                format!("Drive {}", i + 1),
                parts.join(" · "),
            );
        }

        if narrow {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Graphics", None);
                if gpu_rows.is_empty() {
                    empty_note(ui, "No graphics adapter reported.");
                } else {
                    spec_grid(ui, "det-gpu", &gpu_rows);
                }
            });
            ui.add_space(10.0);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Storage", None);
                if drive_rows.is_empty() {
                    empty_note(ui, "No physical drive reported.");
                } else {
                    spec_grid(ui, "det-sto", &drive_rows);
                }
            });
        } else {
            ui.columns(2, |cols| {
                glass_card(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Graphics", Some("Adapters & live thermals"));
                    if gpu_rows.is_empty() {
                        empty_note(ui, "No graphics adapter reported.");
                    } else {
                        spec_grid(ui, "det-gpu", &gpu_rows);
                    }
                });
                glass_card(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Storage", Some("Drives, NAND & health"));
                    if drive_rows.is_empty() {
                        empty_note(ui, "No physical drive reported.");
                    } else {
                        spec_grid(ui, "det-sto", &drive_rows);
                    }
                });
            });
        }

        if !specs.unavailable.is_empty() {
            ui.add_space(10.0);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::CollapsingHeader::new(format!(
                    "Platform Limits ({} notes)",
                    specs.unavailable.len()
                ))
                .show(ui, |ui| {
                    for note in &specs.unavailable {
                        ui.label(RichText::new(format!("• {note}")).size(10.5).color(MUTED));
                    }
                });
            });
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("Sources: {}", specs.sources))
                .size(10.0)
                .color(MUTED),
        );
    }

    pub fn smart_report_ui(&mut self, ui: &mut egui::Ui) {
        use std::sync::mpsc::TryRecvError;
        if let Some(update) = self.smart_update.as_ref().map(|job| job.try_recv()) {
            match update {
                Ok(update) => {
                    self.smart_update = None;
                    match update {
                        SmartUpdate::Scan(Ok(devices)) => {
                            self.smart_devices = devices;
                            self.smart_device = 0;
                            self.smart_message = if self.smart_devices.is_empty() {
                                "SMART discovery found no accessible drives.".into()
                            } else {
                                String::new()
                            };
                        }
                        SmartUpdate::Read(source, Ok(report)) => {
                            self.smart_source = source;
                            self.smart_report = Some(report);
                            self.smart_message.clear();
                        }
                        SmartUpdate::Scan(Err(error)) | SmartUpdate::Read(_, Err(error)) => {
                            self.smart_message = error
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.smart_update = None;
                    self.smart_message = "The SMART request ended without a result.".into();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Deep S.M.A.R.T. Attribute Reader",
                    "深度 S.M.A.R.T. 屬性讀取器",
                    "深度 S.M.A.R.T. 属性读取器",
                ),
                Some(self.locale.text(
                    "On-demand ATA/NVMe dump via smartmontools or imported JSON",
                    "透過 smartmontools 或匯入 JSON 按需讀取 ATA/NVMe 屬性",
                    "通过 smartmontools 或导入 JSON 按需读取 ATA/NVMe 属性",
                )),
            );
            ui.add_enabled_ui(self.smart_update.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ghost_button(ui, self.locale.text("Find drives", "搜尋磁碟", "查找磁盘"))
                        .clicked()
                    {
                        self.begin_smart_request(ui.ctx(), || SmartUpdate::Scan(smart::scan()));
                    }
                    if !self.smart_devices.is_empty() {
                        egui::ComboBox::from_id_salt("smart-device")
                            .selected_text(self.smart_devices[self.smart_device].label())
                            .show_ui(ui, |ui| {
                                for (index, device) in self.smart_devices.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.smart_device,
                                        index,
                                        device.label(),
                                    );
                                }
                            });
                        if ghost_button(
                            ui,
                            self.locale
                                .text("Read drive health", "讀取磁碟健康", "读取磁盘健康"),
                        )
                        .clicked()
                        {
                            let device = self.smart_devices[self.smart_device].clone();
                            self.begin_smart_request(ui.ctx(), move || {
                                SmartUpdate::Read(device.label(), smart::read_device(&device))
                            });
                        }
                    }
                });
                egui::CollapsingHeader::new(self.locale.text(
                    "Import report from file",
                    "從檔案匯入報告",
                    "从文件导入报告",
                ))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        text_field(ui, &mut self.smart_path, "Path to smartctl JSON", 300.0);
                        if ghost_button(ui, self.locale.text("Open report", "開啟報告", "打开报告"))
                            .clicked()
                        {
                            match smart::read(std::path::Path::new(&self.smart_path)) {
                                Ok(report) => {
                                    self.smart_source = "Imported file".into();
                                    self.smart_report = Some(report);
                                    self.smart_message.clear();
                                }
                                Err(error) => self.smart_message = error,
                            }
                        }
                    });
                });
            });
            if self.smart_update.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading SMART data…");
                });
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            if !self.smart_message.is_empty() {
                ui.colored_label(AMBER, &self.smart_message);
            }
            if let Some(report) = &self.smart_report {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&report.model);
                    mono_badge(ui, &self.smart_source, MUTED);
                    match report.health {
                        Some(true) => chip(ui, "SMART PASS", GREEN),
                        Some(false) => chip(ui, "SMART FAIL", RED),
                        None => chip(ui, "HEALTH UNAVAILABLE", MUTED),
                    };
                });
                if report.exit_status.is_some_and(|s| s != 0) {
                    ui.colored_label(
                        AMBER,
                        format!(
                            "smartctl reported status 0x{:02X}",
                            report.exit_status.unwrap_or(0)
                        ),
                    );
                }
                for message in &report.messages {
                    ui.label(message);
                }
                if !report.details.is_empty() {
                    egui::Grid::new("smart_device_details")
                        .striped(true)
                        .show(ui, |ui| {
                            for (name, reading) in &report.details {
                                ui.label(name);
                                ui.label(RichText::new(reading).monospace());
                                ui.end_row();
                            }
                        });
                }
                if !report.nvme.is_empty() {
                    egui::Grid::new("smart_nvme").striped(true).show(ui, |ui| {
                        for (k, v) in &report.nvme {
                            ui.label(k);
                            ui.label(RichText::new(v).monospace());
                            ui.end_row();
                        }
                    });
                }
                if !report.attributes.is_empty() {
                    egui::ScrollArea::horizontal()
                        .id_salt("smart_ata_h")
                        .show(ui, |ui| {
                            egui::Grid::new("smart_ata").striped(true).show(ui, |ui| {
                                for h in ["ID", "Name", "Current", "Worst", "Thresh", "Raw"] {
                                    ui.strong(h);
                                }
                                ui.end_row();
                                for a in &report.attributes {
                                    for v in
                                        [&a.id, &a.name, &a.value, &a.worst, &a.threshold, &a.raw]
                                    {
                                        ui.label(RichText::new(v).monospace().size(10.5));
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                }
                if report.truncated {
                    ui.label("Showing the first 512 SMART attributes.");
                }
                if ghost_button(ui, "Clear SMART report").clicked() {
                    self.smart_report = None;
                    self.smart_source.clear();
                    self.smart_message.clear();
                }
            }
        });
    }

    fn begin_smart_request(
        &mut self,
        ctx: &egui::Context,
        run: impl FnOnce() -> SmartUpdate + Send + 'static,
    ) {
        let (send, receive) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        self.smart_message.clear();
        match std::thread::Builder::new()
            .name("smart-diagnostics".into())
            .spawn(move || {
                let _ = send.send(run());
                ctx.request_repaint();
            }) {
            Ok(_) => self.smart_update = Some(receive),
            Err(error) => self.smart_message = format!("Cannot start SMART request: {error}"),
        }
    }

    fn recent_device_checks(&mut self, ui: &mut egui::Ui, kind: Kind) {
        ui.add_space(10.0);
        let records = self
            .state
            .lock()
            .map(|s| {
                s.results
                    .iter()
                    .filter(|r| r.kind == kind)
                    .rev()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                section_title(
                    ui,
                    self.locale
                        .text("Recent Checks", "近期測試紀錄", "近期测试记录"),
                    Some(self.locale.text("this session", "本次工作階段", "本次会话")),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_button(ui, self.locale.text("All Reports", "全部報告", "全部报告"))
                        .clicked()
                    {
                        self.page = Page::Reports;
                    }
                });
            });
            if records.is_empty() {
                empty_note(
                    ui,
                    self.locale.text(
                        "No checks run for this component in this session.",
                        "本次工作階段尚未對此元件執行測試。",
                        "本次会话尚未对此组件执行测试。",
                    ),
                );
            }
            for r in records {
                ui.horizontal_wrapped(|ui| {
                    chip(
                        ui,
                        &r.status.to_string().to_uppercase(),
                        status_color(&r.status),
                    );
                    ui.label(
                        RichText::new(format!("{:.1}s · {}", r.elapsed, r.detail))
                            .size(11.0)
                            .color(TEXT_DIM),
                    );
                });
            }
        });
    }
}
