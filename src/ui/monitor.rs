//! Live Monitor workspace: hardware-grouped sensor tree, liquid CPU core
//! tiles, slide-in live sensor graph inspector, and Thermals / Alerts view.

use crate::ui::{localized_domain_label, theme::*, widgets::*, Page};
use crate::App;
use egui::{Color32, RichText, Vec2};
use monitor_hub::{
    alerts::{Severity, Threshold},
    history,
    logging::Recorder,
    specs::SystemSpecs,
    telemetry::{Disk, HardwareDomain, Snapshot},
};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

fn volume_fraction(disk: &Disk) -> f32 {
    disk.total.saturating_sub(disk.available) as f32 / disk.total.max(1) as f32
}

fn transfer_rate(delta: u64, interval: f64) -> String {
    format!("{}/s", bytes((delta as f64 / interval).round() as u64))
}

fn domain_color(domain: HardwareDomain) -> Color32 {
    match domain {
        HardwareDomain::Cpu => ACCENT,
        HardwareDomain::Gpu => CYAN,
        HardwareDomain::Memory => VIOLET,
        HardwareDomain::Storage => GREEN,
        HardwareDomain::Motherboard => AMBER,
        HardwareDomain::Battery => GREEN,
        HardwareDomain::Network => CYAN,
        HardwareDomain::Other => TEXT_DIM,
    }
}

fn domain_page(domain: HardwareDomain) -> Option<Page> {
    match domain {
        HardwareDomain::Cpu => Some(Page::Cpu),
        HardwareDomain::Gpu => Some(Page::Gpu),
        HardwareDomain::Memory => Some(Page::Memory),
        HardwareDomain::Storage => Some(Page::Storage),
        HardwareDomain::Motherboard => Some(Page::Motherboard),
        HardwareDomain::Network => Some(Page::Network),
        HardwareDomain::Battery | HardwareDomain::Other => None,
    }
}

fn domain_device_subtitle(
    domain: HardwareDomain,
    s: &Snapshot,
    specs: Option<&SystemSpecs>,
) -> Option<String> {
    match domain {
        HardwareDomain::Cpu => {
            let name = specs
                .map(|sp| sp.cpu.name.trim())
                .filter(|n| !n.is_empty())
                .unwrap_or(s.cpu_name.trim());
            (!name.is_empty()).then(|| truncate(name, 34))
        }
        HardwareDomain::Gpu => s
            .gpu_telemetry
            .iter()
            .find(|g| !g.software)
            .map(|g| truncate(&g.name, 34))
            .or_else(|| {
                s.adapters
                    .iter()
                    .find(|a| !a.software)
                    .map(|a| truncate(&a.name, 34))
            }),
        HardwareDomain::Memory => specs.and_then(|sp| {
            let mut parts = Vec::new();
            if let Some(total) = sp.memory.total_bytes {
                parts.push(ram_size_text(total));
            }
            if !sp.memory.channel_mode.is_empty() {
                parts.push(sp.memory.channel_mode.clone());
            }
            if let Some(spd) = sp
                .memory
                .modules
                .first()
                .and_then(|m| m.configured_mhz.or(m.speed_mhz))
            {
                parts.push(format!("{spd} MT/s"));
            }
            (!parts.is_empty()).then(|| parts.join(" · "))
        }),
        HardwareDomain::Storage => {
            let count = specs
                .map(|sp| sp.drives.len())
                .filter(|&c| c > 0)
                .unwrap_or(s.drive_health.len());
            (count > 0).then(|| format!("{count} physical drive(s)"))
        }
        HardwareDomain::Motherboard => specs.and_then(|sp| {
            let mut parts = Vec::new();
            if !sp.board_model.is_empty() {
                parts.push(sp.board_model.clone());
            }
            if !sp.board_chipset.is_empty() {
                parts.push(sp.board_chipset.clone());
            }
            (!parts.is_empty()).then(|| truncate(&parts.join(" · "), 36))
        }),
        HardwareDomain::Battery => specs.and_then(|sp| sp.battery.clone()),
        HardwareDomain::Network | HardwareDomain::Other => None,
    }
}

/// Extract a crisp, human-friendly GPU model headline (e.g. `"RTX 2080 Ti"`, `"Radeon 780M"`).
fn short_gpu_headline(raw: &str) -> String {
    let mut s = raw.trim().to_owned();
    for noise in [
        "NVIDIA GeForce ",
        "NVIDIA ",
        "AMD Radeon(TM) ",
        "AMD ",
        "Intel(R) Iris(R) ",
        "Intel(R) ",
        "Apple ",
    ] {
        if let Some(rest) = s.strip_prefix(noise) {
            s = rest.to_owned();
            break;
        }
    }
    if let Some(stripped) = s.strip_suffix(" Graphics") {
        if !stripped.trim().is_empty() && stripped.trim() != "Radeon" && stripped.trim() != "UHD" {
            s = stripped.trim().to_owned();
        }
    }
    truncate(&s, 15)
}

fn overview_reading(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    color: egui::Color32,
    fraction: Option<f32>,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{label} {value}"))
    });
    let painter = ui.painter_at(rect);
    if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let dot_pos = egui::pos2(rect.left() + 8.0, rect.center().y);
    painter.circle_filled(dot_pos, 4.2, tint_alpha(color, 36));
    painter.circle_filled(dot_pos, 2.3, color);
    let offset = 74.0;
    let bar_w = if fraction.is_some() && rect.width() >= 275.0 {
        54.0
    } else {
        0.0
    };
    let name = elided(ui, label, 11.0, MUTED, offset - 16.0);
    let reading = elided(
        ui,
        value,
        11.5,
        TEXT,
        (rect.width() - offset - bar_w - 10.0).max(40.0),
    );
    painter.galley(
        egui::pos2(rect.left() + 16.0, rect.center().y - name.size().y / 2.0),
        name,
        MUTED,
    );
    painter.galley(
        egui::pos2(
            rect.left() + offset,
            rect.center().y - reading.size().y / 2.0,
        ),
        reading,
        TEXT,
    );
    if let Some(frac) = fraction {
        if bar_w > 0.0 {
            let br = egui::Rect::from_min_size(
                egui::pos2(rect.right() - bar_w - 4.0, rect.center().y - 2.5),
                Vec2::new(bar_w, 5.0),
            );
            painter.rect_filled(br, 2.5, INPUT);
            let fill_w = (br.width() * frac.clamp(0.0, 1.0)).max(3.0);
            painter.rect_filled(
                egui::Rect::from_min_size(br.min, Vec2::new(fill_w, br.height())),
                2.5,
                color,
            );
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(value)
}

struct Vital<'a> {
    page: Page,
    label: &'static str,
    value: &'a str,
    detail: &'a str,
    badge: Option<&'a str>,
    color: egui::Color32,
}

impl Vital<'_> {
    fn show(
        &self,
        ui: &mut egui::Ui,
        history: &history::History,
        gap: Duration,
        dense: bool,
    ) -> egui::Response {
        let chart = self.page != Page::Gpu;
        let height = if dense { 74.0 } else { 126.0 };
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            egui::Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{} {}. {}", self.label, self.value, self.detail),
            )
        });
        if ui.is_rect_visible(rect) {
            let p = ui.painter_at(rect);
            let active = response.hovered() || response.has_focus();
            let inset = if dense { 10.0 } else { 14.0 };
            let hover = animated_bool(ui.ctx(), response.id.with("hover"), active, MOTION_FAST);
            let radius = if dense { 11.0 } else { 13.0 };

            let top_fill = lerp_color(
                lerp_color(CARD_TOP, self.color, 0.05),
                lerp_color(CARD_HI, self.color, 0.12),
                hover,
            );
            let bot_fill = lerp_color(CARD, CARD_HI, hover * 0.65);
            p.rect_filled(rect, radius, bot_fill);
            let mut sheen = egui::Mesh::default();
            let sheen_h = rect.height() * 0.55;
            sheen.colored_vertex(rect.left_top(), top_fill);
            sheen.colored_vertex(rect.right_top(), top_fill);
            sheen.colored_vertex(
                egui::pos2(rect.left(), rect.top() + sheen_h),
                Color32::TRANSPARENT,
            );
            sheen.colored_vertex(
                egui::pos2(rect.right(), rect.top() + sheen_h),
                Color32::TRANSPARENT,
            );
            sheen.add_triangle(0, 1, 2);
            sheen.add_triangle(1, 3, 2);
            p.with_clip_rect(rect.shrink(1.0))
                .add(egui::Shape::mesh(sheen));

            p.rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.0_f32, lerp_color(BORDER, self.color, hover * 0.85)),
                egui::StrokeKind::Inside,
            );
            paint_specular_rim(
                &p,
                rect,
                radius,
                lerp_color(SPECULAR, tint_alpha(self.color, 130), hover),
            );

            let left = rect.left() + inset;
            let top = rect.top() + if dense { 13.5 } else { 18.0 };
            draw_nav_icon(&p, egui::pos2(left + 6.5, top), self.page, self.color);
            p.text(
                egui::pos2(left + 20.0, top),
                egui::Align2::LEFT_CENTER,
                self.label,
                egui::FontId::new(if dense { 10.5 } else { 11.0 }, display_font()),
                self.color,
            );

            let arrow = egui::pos2(rect.right() - inset - 2.0, top);
            let stroke = egui::Stroke::new(1.35_f32, if active { self.color } else { MUTED });
            p.line_segment([arrow + egui::vec2(-3.0, -3.0), arrow], stroke);
            p.line_segment([arrow, arrow + egui::vec2(-3.0, 3.0)], stroke);
            if let Some(badge) = self.badge.filter(|b| !b.is_empty() && *b != "—") {
                let bg_galley =
                    p.layout_no_wrap(badge.to_owned(), egui::FontId::monospace(8.5), self.color);
                let br = egui::Rect::from_min_size(
                    egui::pos2(arrow.x - bg_galley.size().x - 16.0, top - 7.5),
                    egui::vec2(bg_galley.size().x + 8.0, 15.0),
                );
                if br.left() > left + 70.0 {
                    p.rect_filled(br, 4.0, INPUT);
                    p.rect_stroke(
                        br,
                        4.0,
                        egui::Stroke::new(1.0_f32, tint_alpha(self.color, 80)),
                        egui::StrokeKind::Inside,
                    );
                    p.galley(
                        egui::pos2(br.left() + 4.0, br.center().y - bg_galley.size().y * 0.5),
                        bg_galley,
                        self.color,
                    );
                }
            }

            let value_y = rect.center().y + if dense { 0.5 } else { 1.0 };
            let narrow_card = rect.width() < 230.0;
            let size = match (chart, dense, narrow_card) {
                (true, false, false) => 34.0,
                (true, false, true) => 28.0,
                (true, true, _) => 23.0,
                (false, false, false) => 28.0,
                (false, false, true) => 24.0,
                (false, true, _) => 17.5,
            };
            let value_galley = split_metric_galley(ui, self.value, size, TEXT, TEXT_DIM);
            let value_pos = egui::pos2(left, value_y - value_galley.size().y * 0.5);
            let value_right = value_pos.x + value_galley.size().x;
            p.galley(value_pos, value_galley, TEXT);

            if chart {
                let plot = egui::Rect::from_min_max(
                    egui::pos2(
                        (value_right + 8.0).max(rect.left() + rect.width() * 0.45),
                        top + 10.0,
                    ),
                    egui::pos2(
                        rect.right() - inset,
                        rect.bottom() - if dense { 21.0 } else { 27.0 },
                    ),
                );
                if plot.width() > 22.0 {
                    self.draw_history(&p, plot, history, gap);
                }
            }
            let detail = elided(
                ui,
                self.detail,
                if dense { 10.0 } else { 10.5 },
                TEXT_DIM,
                rect.width() - inset * 2.0,
            );
            p.galley(
                egui::pos2(
                    left,
                    rect.bottom() - detail.size().y - if dense { 5.0 } else { 8.0 },
                ),
                detail,
                TEXT_DIM,
            );
        }
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.label(self.detail);
                if chart {
                    let mut samples = history.samples();
                    if let Some(first) = samples.next() {
                        let elapsed = samples
                            .last()
                            .unwrap_or(first)
                            .at
                            .duration_since(first.at)
                            .as_secs_f32();
                        let scale = if self.page == Page::Thermal {
                            "0–125 °C"
                        } else {
                            "0–100%"
                        };
                        ui.label(format!("Last {elapsed:.1} s · Scale {scale}"));
                    }
                }
                ui.colored_label(ACCENT, format!("Open {}", self.page.nav_label()));
            })
    }

    fn draw_history(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        history: &history::History,
        gap: Duration,
    ) {
        for fraction in [0.0, 0.5, 1.0] {
            painter.hline(
                rect.x_range(),
                rect.top() + fraction * rect.height(),
                egui::Stroke::new(0.75_f32, HAIRLINE),
            );
        }
        let high = if self.page == Page::Thermal {
            125.0
        } else {
            100.0
        };
        let read: &dyn Fn(&history::Sample) -> Option<f64> = match self.page {
            Page::Cpu => &|sample| sample.cpu,
            Page::Memory => &|sample| sample.memory,
            Page::Thermal => &hottest_sample,
            _ => return,
        };
        smooth_history_trace(
            painter,
            rect,
            history,
            gap,
            (0.0, high),
            self.color,
            72,
            read,
        );
    }
}

impl App {
    fn advisory_limit_for(&self, sensor_key: &str) -> Option<f64> {
        (self.alert_sensor_key.is_empty() || self.alert_sensor_key == sensor_key)
            .then_some(f64::from(self.alert_celsius))
    }

    pub fn view_overview(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let specs: Option<Arc<SystemSpecs>> = self.specs.lock().ok().and_then(|held| held.clone());
        if !s.ready {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(self.locale.text(
                            "Collecting initial hardware readings…",
                            "正在收集初始硬件讀數…",
                            "正在收集初始硬件读数…",
                        ))
                        .color(TEXT_DIM),
                    );
                });
                ui.label(
                    RichText::new(self.locale.text(
                        "First sample enumerates platform sensors, storage drives, and graphics adapters.",
                        "首次採樣會列舉平台感測器、儲存磁碟與顯示卡裝置。",
                        "首次采样会枚举平台传感器、存储磁盘与显卡设备。",
                    ))
                    .size(11.0)
                    .color(MUTED),
                );
            });
            return;
        }

        let avail_w = ui.available_width();
        let narrow = self.compact_mode || avail_w < 680.0;
        self.overview_vitals(ui, s, specs.as_deref());
        ui.add_space(6.0);
        if narrow || self.pro_density {
            self.dense_overview(ui, s, specs.as_deref());
            return;
        }

        // Main desktop split: Hardware-Grouped Sensor Tree on left (59%) +
        // Live Trend Inspector, Recent Activity, and Storage Snapshot on right (41%).
        if avail_w >= 800.0 {
            let left_w = (avail_w * 0.59).floor();
            let gap = 12.0;
            let right_w = (avail_w - left_w - gap).max(260.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.sensor_tree_card(ui, s, specs.as_deref(), false);
                        ui.add_space(10.0);
                        self.liquid_cores_card(ui, s, specs.as_deref(), false);
                    },
                );
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.sensor_inspector_card(ui, s);
                        ui.add_space(10.0);
                        self.recent_activity_card(ui, true);
                        ui.add_space(10.0);
                        self.storage_snapshot_card(ui, s, specs.as_deref());
                    },
                );
            });
        } else {
            self.sensor_tree_card(ui, s, specs.as_deref(), false);
            if !self.selected_temp_key.is_empty() {
                ui.add_space(8.0);
                self.sensor_inspector_card(ui, s);
            }
            ui.add_space(8.0);
            self.liquid_cores_card(ui, s, specs.as_deref(), false);
            ui.add_space(8.0);
            self.recent_activity_card(ui, false);
            ui.add_space(8.0);
            self.storage_snapshot_card(ui, s, specs.as_deref());
        }

        ui.add_space(10.0);
        self.session_log_card(ui);
        ui.add_space(8.0);
    }

    fn overview_vitals(&mut self, ui: &mut egui::Ui, s: &Snapshot, specs: Option<&SystemSpecs>) {
        let unavailable = || "—".to_owned();
        let cpu_frac = (!s.cores.is_empty() && s.cpu_usage.is_finite())
            .then(|| (s.cpu_usage / 100.0).clamp(0.0, 1.0));
        let cpu_pct = cpu_frac
            .map(|f| format!("{:.0}%", f * 100.0))
            .unwrap_or_else(unavailable);
        let avg_mhz = if s.core_mhz.is_empty() {
            None
        } else {
            let sum: u64 = s.core_mhz.iter().copied().filter(|m| *m > 0).sum();
            let cnt = s.core_mhz.iter().filter(|m| **m > 0).count();
            (cnt > 0).then(|| sum / cnt as u64)
        };
        let cpu_name = short_cpu_name(&s.cpu_name);
        let cpu_name = cpu_name
            .split_once(" w/ Radeon ")
            .map_or(cpu_name.as_str(), |(model, _)| model);
        let cpu_sub = match avg_mhz {
            Some(mhz) => format!("{} · {}T · {}", cpu_name, s.cores.len(), clock_text(mhz)),
            None => format!("{} · {}T", cpu_name, s.cores.len()),
        };

        let mem_frac = (s.memory_total > 0)
            .then(|| (s.memory_used as f32 / s.memory_total as f32).clamp(0.0, 1.0));
        let mem_pct = mem_frac
            .map(|f| format!("{:.0}%", f * 100.0))
            .unwrap_or_else(unavailable);
        let mem_speed = specs
            .and_then(|sp| sp.memory.modules.first())
            .and_then(|m| m.configured_mhz.or(m.speed_mhz))
            .map(|spd| format!(" · {spd} MT/s"))
            .unwrap_or_default();
        let mem_sub = if s.memory_total > 0 {
            format!(
                "{:.1}/{:.1} GiB{mem_speed}",
                gib(s.memory_used),
                gib(s.memory_total)
            )
        } else {
            unavailable()
        };

        let primary_gpu = s.gpu_telemetry.iter().find(|g| !g.software);
        let gpu_name = primary_gpu
            .map(|g| g.name.clone())
            .or_else(|| {
                s.adapters
                    .iter()
                    .find(|a| !a.software)
                    .map(|gpu| gpu.name.clone())
            })
            .unwrap_or_else(|| "No hardware adapter".into());
        let gpu_vram_bytes = primary_gpu
            .and_then(|g| g.vram_total_bytes)
            .or_else(|| {
                specs
                    .and_then(|sp| sp.graphics.iter().find(|g| g.name == gpu_name))
                    .and_then(|g| g.vram_bytes)
            })
            .filter(|&v| v > 0);
        let gpu_temp = primary_gpu
            .and_then(|g| g.temp_core_c)
            .or_else(|| {
                s.temperatures
                    .iter()
                    .find(|t| t.domain == HardwareDomain::Gpu && !t.hot_spot)
                    .and_then(|t| t.celsius)
            })
            .filter(|v| v.is_finite());
        let gpu_hotspot = primary_gpu
            .and_then(|g| g.temp_hotspot_c)
            .or_else(|| {
                s.temperatures
                    .iter()
                    .find(|t| t.domain == HardwareDomain::Gpu && t.hot_spot)
                    .and_then(|t| t.celsius)
            })
            .filter(|v| v.is_finite());

        let hottest_sensor = hottest_reading(s);
        let hottest = hottest_sensor.map(|(_, t)| t);
        let temp_str = hottest
            .map(|value| self.temp_unit.format_headline(value))
            .unwrap_or_else(unavailable);
        let fan_max = s
            .fans
            .iter()
            .filter_map(|sensor| sensor.rpm)
            .filter(|value| value.is_finite())
            .max_by(f32::total_cmp);
        let sensor_name = hottest_sensor.map_or("No reading", |(sensor, _)| sensor.label.as_str());
        let thermal_sub = if let Some(rpm) = fan_max {
            format!("{sensor_name} · {rpm:.0} RPM")
        } else if s.temperatures.len() <= 1 {
            sensor_name.to_owned()
        } else {
            format!("{sensor_name} · {} sensors", s.temperatures.len())
        };

        let mut gpu_parts = vec![short_gpu_headline(&gpu_name)];
        if let Some(hs) = gpu_hotspot {
            gpu_parts.push(format!("Hot Spot {}", self.temp_unit.format_headline(hs)));
        }
        if let Some(vram) = gpu_vram_bytes {
            let vtype = primary_gpu
                .map(|g| g.vram_type.as_str())
                .filter(|t| !t.is_empty());
            match vtype {
                Some(t) => gpu_parts.push(format!("{} {t}", bytes(vram))),
                None => gpu_parts.push(decimal_bytes(vram)),
            }
        }
        let gpu_detail = if s.adapters.is_empty() && primary_gpu.is_none() {
            gpu_name.clone()
        } else {
            gpu_parts.join(" · ")
        };
        let gpu_backend = if s.adapters.is_empty() || s.gpu_backend.is_empty() {
            "—"
        } else {
            &s.gpu_backend
        };
        let gpu_headline = if let Some(t) = gpu_temp {
            self.temp_unit.format_headline(t)
        } else if let Some(vram) = gpu_vram_bytes {
            decimal_bytes(vram)
        } else if s.adapters.is_empty() && primary_gpu.is_none() {
            "—".to_owned()
        } else {
            short_gpu_headline(&gpu_name)
        };

        let vitals = [
            Vital {
                page: Page::Cpu,
                label: self.locale.text("CPU LOAD", "CPU 負載", "CPU 负载"),
                value: &cpu_pct,
                detail: &cpu_sub,
                badge: None,
                color: ACCENT,
            },
            Vital {
                page: Page::Gpu,
                label: "GPU",
                value: &gpu_headline,
                detail: &gpu_detail,
                badge: (!s.adapters.is_empty() && !s.gpu_backend.is_empty()).then_some(gpu_backend),
                color: gpu_temp
                    .map(|t| if t < 75.0 { CYAN } else { temperature_color(t) })
                    .unwrap_or(CYAN),
            },
            Vital {
                page: Page::Memory,
                label: self.locale.text("MEMORY", "記憶體", "内存"),
                value: &mem_pct,
                detail: &mem_sub,
                badge: None,
                color: VIOLET,
            },
            Vital {
                page: Page::Thermal,
                label: self.locale.text("HOTTEST", "最高溫度", "最高温度"),
                value: &temp_str,
                detail: &thermal_sub,
                badge: None,
                color: hottest
                    .map(|t| if t < 75.0 { CYAN } else { temperature_color(t) })
                    .unwrap_or(MUTED),
            },
        ];

        let avail_w = ui.available_width();
        let dense = self.compact_mode || self.pro_density || avail_w < 680.0;
        let four_up = !self.compact_mode && avail_w >= 780.0;
        let columns = if four_up { 4 } else { 2 };
        let gap = self.history_gap();
        for row in vitals.chunks(columns) {
            ui.columns(columns, |cols| {
                for (vital, col) in row.iter().zip(cols) {
                    if vital.show(col, &self.history, gap, dense).clicked() {
                        if vital.page == Page::Thermal {
                            if let Some((sensor, _)) = hottest_sensor {
                                self.selected_temp_key.clone_from(&sensor.key);
                                self.focus_temperature_chart = true;
                            }
                        }
                        self.page = vital.page;
                    }
                }
            });
            if !four_up {
                ui.add_space(4.0);
            }
        }

        let busiest_disk = s
            .disks
            .iter()
            .filter(|disk| disk.total > 0)
            .max_by(|a, b| volume_fraction(a).total_cmp(&volume_fraction(b)));
        let disk_frac = busiest_disk.map(volume_fraction);
        let hottest_drive_temp = s
            .drive_health
            .iter()
            .filter_map(|d| d.temperature_c)
            .max_by(f32::total_cmp)
            .map(|c| format!(" · {c:.0} °C"))
            .unwrap_or_default();
        let disk_str = busiest_disk
            .map(|d| {
                format!(
                    "{} {:.0}% · {} free{hottest_drive_temp} · R {} W {}",
                    d.mount,
                    volume_fraction(d) * 100.0,
                    bytes(d.available),
                    bytes(d.read),
                    bytes(d.written)
                )
            })
            .unwrap_or_else(unavailable);

        let net_str = s
            .network_interval_seconds
            .filter(|interval| interval.is_finite() && *interval > 0.0)
            .zip(
                s.networks
                    .iter()
                    .max_by_key(|n| n.received.saturating_add(n.transmitted)),
            )
            .map(|(interval, link)| {
                format!(
                    "{} · {} RX / {} TX",
                    truncate(&link.name, 12),
                    transfer_rate(link.received, interval),
                    transfer_rate(link.transmitted, interval)
                )
            })
            .unwrap_or_else(unavailable);

        let links = [
            (
                self.locale.text("Storage", "儲存裝置", "存储设备"),
                disk_str.as_str(),
                Page::Storage,
                GREEN,
                disk_frac,
            ),
            (
                self.locale.text("Network", "網路", "网络"),
                net_str.as_str(),
                Page::Network,
                CYAN,
                None,
            ),
        ];
        compact_glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            if avail_w >= 680.0 {
                ui.columns(2, |cols| {
                    for (col, (label, value, page, color, frac)) in cols.iter_mut().zip(links) {
                        if overview_reading(col, label, value, color, frac).clicked() {
                            self.page = page;
                        }
                    }
                });
            } else {
                for (label, value, page, color, fraction) in links {
                    if overview_reading(ui, label, value, color, fraction).clicked() {
                        self.page = page;
                    }
                }
            }
        });
    }

    fn dense_overview(&mut self, ui: &mut egui::Ui, s: &Snapshot, specs: Option<&SystemSpecs>) {
        let avail_w = ui.available_width();
        let wide_pro = !self.compact_mode && avail_w >= 860.0;

        if wide_pro {
            let left_w = (avail_w * 0.57).floor();
            let gap = 10.0;
            let right_w = (avail_w - left_w - gap).max(260.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.sensor_tree_card(ui, s, specs, false);
                    },
                );
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.liquid_cores_card(ui, s, specs, true);
                        ui.add_space(8.0);
                        self.recent_activity_card(ui, true);
                        if !self.selected_temp_key.is_empty() {
                            ui.add_space(8.0);
                            self.sensor_inspector_card(ui, s);
                        }
                    },
                );
            });
            ui.add_space(8.0);
            self.session_log_card(ui);
        } else {
            let mut temperatures: Vec<_> = s.temperatures.iter().collect();
            temperatures.sort_by(|a, b| {
                let priority = |sensor: &monitor_hub::telemetry::Temperature| {
                    (
                        self.pinned_sensors.iter().any(|key| key == &sensor.key),
                        sensor.cpu_core || sensor.hot_spot,
                    )
                };
                priority(b)
                    .cmp(&priority(a))
                    .then_with(|| {
                        b.celsius
                            .unwrap_or(f32::NEG_INFINITY)
                            .total_cmp(&a.celsius.unwrap_or(f32::NEG_INFINITY))
                    })
                    .then_with(|| a.key.cmp(&b.key))
            });
            compact_glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.locale.text(
                            "TEMPERATURE SENSORS",
                            "溫度感測器",
                            "温度传感器",
                        ))
                        .size(9.5)
                        .strong()
                        .color(MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, self.locale.text("View all", "查看全部", "查看全部"))
                            .clicked()
                        {
                            self.page = Page::Thermal;
                        }
                    });
                });
                if temperatures.is_empty() {
                    empty_note(
                        ui,
                        self.locale.text(
                            "No temperature channels are available.",
                            "目前沒有可用的溫度感測器通道。",
                            "当前没有可用的温度传感器通道。",
                        ),
                    );
                } else {
                    let rows: Vec<_> = temperatures
                        .into_iter()
                        .take(6)
                        .map(RowView::from)
                        .collect();
                    let selection = sensor_table(
                        ui,
                        "overview-glance-temps",
                        "",
                        &rows,
                        Some(&self.selected_temp_key),
                        &self.pinned_sensors,
                        true,
                    );
                    if let Some(key) = selection.clicked_key {
                        self.selected_temp_key = key;
                        self.focus_temperature_chart = true;
                        self.page = Page::Thermal;
                    }
                    if let Some(key) = selection.toggled_pin {
                        self.toggle_pin_sensor(&key);
                    }
                }
            });
            ui.add_space(6.0);
            self.liquid_cores_card(ui, s, specs, true);
            ui.add_space(6.0);
            egui::CollapsingHeader::new(self.locale.text(
                "All sensors, charts & drives",
                "全部感測器、圖表與磁碟",
                "全部传感器、图表与磁盘",
            ))
            .show(ui, |ui| {
                self.sensor_tree_card(ui, s, specs, true);
                ui.add_space(6.0);
                if !self.selected_temp_key.is_empty() {
                    self.sensor_inspector_card(ui, s);
                    ui.add_space(6.0);
                }
                self.recent_activity_card(ui, true);
                ui.add_space(6.0);
                self.storage_snapshot_card(ui, s, specs);
                ui.add_space(6.0);
                self.session_log_card(ui);
            });
        }
    }

    /// Render structured sub-category sensor tables inside one hardware domain:
    /// Voltages, Temperatures, Fans, Fans PWM, Powers, Clocks, Utilization, Performance Limits.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_categorized_sensor_tables(
        &mut self,
        ui: &mut egui::Ui,
        id_prefix: &str,
        temp_rows: &[RowView<'_>],
        fan_rows: &[RowView<'_>],
        metric_rows: &[RowView<'_>],
        dense: bool,
        jump_to_thermal_on_click: bool,
    ) {
        let is_fan_pwm = |r: &RowView<'_>| {
            if r.unit != "%" {
                return false;
            }
            let kl = r.key.to_ascii_lowercase();
            let ll = r.label.to_ascii_lowercase();
            kl.contains("pwm") || kl.contains("control") || ll.contains("pwm") || ll.contains("fan")
        };
        let volts: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| r.unit == "V")
            .copied()
            .collect();
        let fan_pwms: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| is_fan_pwm(r))
            .copied()
            .collect();
        let powers: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| r.unit == "W")
            .copied()
            .collect();
        let clocks: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| r.unit == "MHz")
            .copied()
            .collect();
        let utils: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| r.unit == "%" && !is_fan_pwm(r))
            .copied()
            .collect();
        let limits: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| r.unit == "flag")
            .copied()
            .collect();
        let other: Vec<RowView<'_>> = metric_rows
            .iter()
            .filter(|r| !matches!(r.unit, "V" | "W" | "MHz" | "%" | "flag"))
            .copied()
            .collect();

        let mut shown = false;
        let spacer = |ui: &mut egui::Ui, shown: &mut bool| {
            if *shown {
                ui.add_space(5.0);
            } else {
                ui.add_space(3.0);
                *shown = true;
            }
        };

        if !volts.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-volts"),
                self.locale.text("Voltages", "電壓", "电压"),
                &volts,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !temp_rows.is_empty() {
            spacer(ui, &mut shown);
            let out = sensor_table(
                ui,
                &format!("{id_prefix}-temps"),
                self.locale.text("Temperatures", "溫度", "温度"),
                temp_rows,
                (!self.selected_temp_key.is_empty()).then_some(self.selected_temp_key.as_str()),
                &self.pinned_sensors,
                dense,
            );
            if let Some(key) = out.clicked_key {
                self.selected_temp_key = key;
                self.focus_temperature_chart = true;
                if jump_to_thermal_on_click {
                    self.page = Page::Thermal;
                } else {
                    ui.ctx().request_repaint();
                }
            }
            if let Some(pin_key) = out.toggled_pin {
                self.toggle_pin_sensor(&pin_key);
            }
        }
        if !fan_rows.is_empty() {
            spacer(ui, &mut shown);
            let out = sensor_table(
                ui,
                &format!("{id_prefix}-fans"),
                self.locale.text("Fans", "風扇轉速", "风扇转速"),
                fan_rows,
                None,
                &self.pinned_sensors,
                dense,
            );
            if let Some(pin_key) = out.toggled_pin {
                self.toggle_pin_sensor(&pin_key);
            }
        }
        if !fan_pwms.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-fanpwm"),
                self.locale.text("Fans PWM", "風扇 PWM", "风扇 PWM"),
                &fan_pwms,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !powers.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-powers"),
                self.locale.text("Powers", "功耗", "功耗"),
                &powers,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !clocks.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-clocks"),
                self.locale.text("Clocks", "時脈", "频率"),
                &clocks,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !utils.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-util"),
                self.locale.text("Utilization", "使用率", "使用率"),
                &utils,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !limits.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-limits"),
                self.locale
                    .text("Performance Limits", "效能限制狀態", "性能限制状态"),
                &limits,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
        if !other.is_empty() {
            spacer(ui, &mut shown);
            sensor_table(
                ui,
                &format!("{id_prefix}-other"),
                self.locale.text("Metrics", "其他指標", "其他指标"),
                &other,
                None,
                &self.pinned_sensors,
                dense,
            );
        }
    }

    /// Windows WHQL Ring-0 telemetry status bar (PawnIO). Never bypasses UAC —
    /// offers a transparent standard Windows UAC elevation action when PawnIO is installed.
    pub(crate) fn render_ring0_telemetry_strip(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        use monitor_hub::sensors::PawnIoStatus;
        match &s.pawnio_status {
            PawnIoStatus::NotApplicable => {}
            PawnIoStatus::Active {
                cpu_backend,
                superio_chip,
            } => {
                ui.horizontal_wrapped(|ui| {
                    let badge = match superio_chip {
                        Some(chip) => format!("Ring-0 Live · {cpu_backend} · {chip}"),
                        None => format!("Ring-0 Live · {cpu_backend}"),
                    };
                    pill(ui, &badge, GREEN);
                });
                ui.add_space(4.0);
            }
            PawnIoStatus::NeedsElevation => {
                let frame = egui::Frame::NONE
                    .fill(tint_alpha(AMBER, 16))
                    .stroke(egui::Stroke::new(1.0_f32, tint_alpha(AMBER, 85)))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(9, 6));
                frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, "WHQL DRIVER READY", AMBER);
                        ui.label(
                            RichText::new(self.locale.text(
                                "Elevate via Windows UAC to read Motherboard Voltages/Fans/PWM & CPU Package Power/Temp/VID.",
                                "以系統管理員權限重啟即可讀取主機板電壓/風扇/PWM 與 CPU 封裝功耗/溫度/VID。",
                                "以管理员权限重启即可读取主板电压/风扇/PWM 与 CPU 封装功耗/温度/VID。",
                            ))
                            .size(10.5)
                            .color(TEXT_DIM),
                        );
                        if ghost_button(
                            ui,
                            self.locale.text(
                                "Unlock Ring-0 Sensors (Admin)",
                                "以管理員開啟完整感測器",
                                "以管理员开启完整传感器",
                            ),
                        )
                        .clicked()
                        {
                            match monitor_hub::sensors::pawnio::relaunch_elevated() {
                                Ok(()) => {
                                    self.message =
                                        "Launching elevated Monitor Hub session…".into();
                                    ui.ctx()
                                        .send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                Err(err) => {
                                    self.message = err;
                                }
                            }
                        }
                    });
                });
                ui.add_space(6.0);
            }
            PawnIoStatus::MissingModules => {
                ui.label(
                    RichText::new(self.locale.text(
                        "Kernel driver opened, but signed hardware modules (pawnio/*.bin) were not found next to the executable.",
                        "已開啟核心驅動，但在執行檔旁找不到已簽章硬件模組（pawnio/*.bin）。",
                        "已打开内核驱动，但在可执行文件旁未找到已签名硬件模块（pawnio/*.bin）。",
                    ))
                    .size(10.0)
                    .color(AMBER),
                );
                ui.add_space(4.0);
            }
            PawnIoStatus::NotInstalled => {
                ui.label(
                    RichText::new(self.locale.text(
                        "Tip: Install the open-source WHQL PawnIO driver (pawnio.eu) and run as Administrator for Motherboard Super-I/O voltages/fans & CPU Package Power/VID/Temp.",
                        "提示：安裝開源 WHQL PawnIO 驅動（pawnio.eu）並以管理員執行，即可解鎖主機板 Super-I/O 電壓/風扇與 CPU 封裝功耗/VID/溫度。",
                        "提示：安装开源 WHQL PawnIO 驱动（pawnio.eu）并以管理员运行，即可解锁主板 Super-I/O 电压/风扇与 CPU 封装功耗/VID/温度。",
                    ))
                    .size(10.0)
                    .color(MUTED),
                );
                ui.add_space(4.0);
            }
        }
    }

    /// Render a single hardware-domain sensor group (temps + fans + electrical/clock metrics).
    #[allow(clippy::too_many_arguments)]
    fn render_domain_sensors(
        &mut self,
        ui: &mut egui::Ui,
        id_prefix: &str,
        domain: HardwareDomain,
        s: &Snapshot,
        specs: Option<&SystemSpecs>,
        query: &str,
        include_cpu_cores: bool,
        include_utilization: bool,
        dense: bool,
        jump_to_thermal_on_click: bool,
    ) -> bool {
        let domain_label_lower = domain.label().to_ascii_lowercase();
        let matches = |label: &str, key: &str, source: &str, device: &str| {
            query.is_empty()
                || label.to_ascii_lowercase().contains(query)
                || key.to_ascii_lowercase().contains(query)
                || source.to_ascii_lowercase().contains(query)
                || device.to_ascii_lowercase().contains(query)
                || domain_label_lower.contains(query)
        };

        let temp_rows: Vec<RowView<'_>> = s
            .temperatures
            .iter()
            .filter(|t| t.domain == domain && (include_cpu_cores || !t.cpu_core))
            .filter(|t| matches(&t.label, &t.key, t.source, &t.device))
            .map(RowView::from)
            .collect();

        let fan_rows: Vec<RowView<'_>> = s
            .fans
            .iter()
            .filter(|f| f.domain == domain)
            .filter(|f| matches(&f.label, &f.key, f.source, &f.device))
            .map(RowView::from)
            .collect();

        let mut metric_rows: Vec<RowView<'_>> = s
            .metrics
            .iter()
            .filter(|m| m.domain == domain)
            .filter(|m| matches(&m.label, &m.key, m.source, &m.device))
            .map(RowView::from)
            .collect();

        if include_utilization && domain == HardwareDomain::Cpu {
            let cpu_load_row = RowView {
                label: "CPU Total Load",
                key: "cpu.total",
                source: "OS",
                current: (!s.cores.is_empty() && s.cpu_usage.is_finite()).then_some(s.cpu_usage),
                min: s.cpu_range.min,
                max: s.cpu_range.max,
                average: None,
                unit: "%",
            };
            if matches(
                cpu_load_row.label,
                cpu_load_row.key,
                cpu_load_row.source,
                "",
            ) {
                metric_rows.insert(0, cpu_load_row);
            }
        }
        if include_utilization && domain == HardwareDomain::Memory {
            let mem_pct =
                (s.memory_total > 0).then(|| s.memory_used as f32 * 100.0 / s.memory_total as f32);
            let mem_row = RowView {
                label: "System Memory",
                key: "mem.used",
                source: "OS",
                current: mem_pct,
                min: s.memory_range.min,
                max: s.memory_range.max,
                average: None,
                unit: "%",
            };
            if matches(mem_row.label, mem_row.key, mem_row.source, "") {
                metric_rows.insert(0, mem_row);
            }
        }

        if temp_rows.is_empty() && fan_rows.is_empty() && metric_rows.is_empty() {
            return false;
        }

        let color = domain_color(domain);
        let subtitle = domain_device_subtitle(domain, s, specs);
        let frame = egui::Frame::NONE
            .fill(INPUT)
            .stroke(egui::Stroke::new(1.0_f32, BORDER))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(9, 7));

        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.2, color);
                ui.label(
                    RichText::new(localized_domain_label(domain, self.locale).to_uppercase())
                        .size(10.5)
                        .strong()
                        .color(color),
                );
                if let Some(sub) = &subtitle {
                    ui.label(RichText::new(sub).size(10.5).color(MUTED));
                }
                if let Some(target_page) = domain_page(domain) {
                    if self.page != target_page {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .link(
                                    RichText::new(format!(
                                        "{} >",
                                        target_page.localized(self.locale).nav_label
                                    ))
                                    .size(10.0)
                                    .color(color),
                                )
                                .clicked()
                            {
                                self.page = target_page;
                            }
                        });
                    }
                }
            });

            self.render_categorized_sensor_tables(
                ui,
                &format!("{id_prefix}-{domain:?}"),
                &temp_rows,
                &fan_rows,
                &metric_rows,
                dense,
                jump_to_thermal_on_click,
            );
        });
        ui.add_space(6.0);
        true
    }

    /// Collapsible hardware-domain sensor tree with instant filter, visual
    /// Min–Current–Max range bars, click-to-plot, and Pin-to-HUD.
    fn sensor_tree_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let show_subtitle = !narrow && ui.available_width() >= 620.0;
            ui.horizontal(|ui| {
                section_title(
                    ui,
                    self.locale
                        .text("Sensor readings", "感測器讀數", "传感器读数"),
                    show_subtitle.then_some(self.locale.text(
                        "Grouped by hardware · select to plot",
                        "依硬件分組 · 點擊繪製曲線",
                        "按硬件分组 · 点击绘制曲线",
                    )),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_button(
                        ui,
                        self.locale.text("Reset statistics", "重設統計", "重置统计"),
                    )
                    .clicked()
                    {
                        self.stats_reset.store(true, Ordering::Relaxed);
                    }
                    if ghost_button(ui, self.locale.text("Copy Summary", "複製摘要", "复制摘要"))
                        .clicked()
                    {
                        self.copy_rig_summary(ui.ctx(), s);
                    }
                });
            });
            ui.add_space(6.0);
            self.render_ring0_telemetry_strip(ui, s);
            text_field(
                ui,
                &mut self.sensor_filter,
                self.locale.text(
                    "Filter sensors (e.g. CPU, GPU, Hot Spot, NVMe, Fan)…",
                    "篩選感測器（如 CPU、GPU、Hot Spot、NVMe、風扇）…",
                    "筛选传感器（如 CPU、GPU、Hot Spot、NVMe、风扇）…",
                ),
                f32::INFINITY,
            );
            ui.add_space(8.0);

            let query = self.sensor_filter.trim().to_ascii_lowercase();

            let mut open = self.overview.sensors;
            let hint = format!(
                "{} {} · {} {} · {} {}",
                self.locale.text("Temps", "溫度", "温度"),
                s.temperatures.len(),
                self.locale.text("Fans", "風扇", "风扇"),
                s.fans.len(),
                self.locale.text("Metrics", "指標", "指标"),
                s.metrics.len()
            );
            if collapsible_header(
                ui,
                self.locale
                    .text("Hardware Sensors", "硬件感測器", "硬件传感器"),
                Some(&hint),
                open,
                |_| {},
            ) {
                open = !open;
                self.overview.sensors = open;
            }
            if open {
                ui.add_space(4.0);
                let mut rendered_any = false;
                for domain in HardwareDomain::ALL {
                    rendered_any |= self.render_domain_sensors(
                        ui,
                        "overview-tree",
                        domain,
                        s,
                        specs,
                        &query,
                        true,
                        true,
                        self.pro_density,
                        false,
                    );
                }
                if !rendered_any {
                    empty_note(
                        ui,
                        if query.is_empty() {
                            sensor_unavailable_note()
                        } else {
                            "No hardware sensor matches the current filter."
                        },
                    );
                }
            }

            // Collapsible Graphics Adapters summary
            ui.add_space(4.0);
            let mut g_open = self.overview.graphics;
            let g_hint = s.gpus.len().to_string();
            if collapsible_header(
                ui,
                self.locale
                    .text("Graphics Adapters", "顯示卡裝置", "显卡设备"),
                Some(&g_hint),
                g_open,
                |_| {},
            ) {
                g_open = !g_open;
                self.overview.graphics = g_open;
            }
            if g_open {
                ui.add_space(4.0);
                if s.gpus.is_empty() {
                    empty_note(
                        ui,
                        self.locale.text(
                            "No graphics adapter reported.",
                            "未回報任何顯示卡裝置。",
                            "未报告任何显卡设备。",
                        ),
                    );
                }
                for g in &s.gpus {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&g.name).strong().size(11.5).color(TEXT));
                        if g.detail.contains("software") {
                            chip(ui, "SOFTWARE", AMBER);
                        }
                    });
                    ui.label(RichText::new(&g.detail).size(10.5).color(MUTED));
                    ui.add_space(4.0);
                }
            }
        });
    }

    /// Liquid water-fill CPU core grid card (scales 4T -> 128T+).
    fn liquid_cores_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        specs: Option<&SystemSpecs>,
        narrow: bool,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let p_cores = specs.and_then(|sp| sp.cpu.performance_cores);
            let e_cores = specs.and_then(|sp| sp.cpu.efficiency_cores);
            let hint = match (p_cores, e_cores) {
                (Some(p), Some(e)) => format!("{p}P + {e}E · {} threads", s.cores.len()),
                _ => format!("{} logical threads", s.cores.len()),
            };
            let mut open = self.overview.cores;
            if collapsible_header(
                ui,
                self.locale
                    .text("CPU Thread Activity", "CPU 執行緒動態", "CPU 线程活动"),
                Some(&hint),
                open,
                |ui| {
                    if !s.cores.is_empty() {
                        ui.label(
                            RichText::new(format!("{:.0}% avg", s.cpu_usage))
                                .monospace()
                                .size(10.5)
                                .color(load_color(s.cpu_usage / 100.0)),
                        );
                    }
                },
            ) {
                open = !open;
                self.overview.cores = open;
            }
            if open {
                ui.add_space(8.0);
                liquid_core_grid(ui, "overview-cores", s, narrow);
            }
        });
    }

    /// Right-hand (or inline) Live Sensor Inspector that plots whichever thermal
    /// sensor is selected in the sensor table.
    fn sensor_inspector_card(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let keys = history::temperature_keys(&self.history);
            if !keys.is_empty() && !keys.iter().any(|k| k == &self.selected_temp_key) {
                self.selected_temp_key = keys[0].clone();
            }
            let selected = self.selected_temp_key.clone();
            let live_temp = s.temperatures.iter().find(|t| t.key == selected);

            ui.horizontal(|ui| {
                let title = live_temp
                    .map(|t| t.label.as_str())
                    .unwrap_or("Sensor Inspector");
                section_title(ui, title, None);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(t) = live_temp {
                        if let Some(c) = t.celsius {
                            ui.label(
                                RichText::new(format!("{c:.1} °C"))
                                    .family(display_font())
                                    .size(17.5)
                                    .strong()
                                    .color(temperature_color(c)),
                            );
                        }
                    }
                });
            });
            let stats = history::range(&self.history, |sample| {
                history::temperature_value(sample, &selected)
            });
            if let Some(t) = live_temp {
                ui.horizontal_wrapped(|ui| {
                    mono_badge(ui, t.domain.label(), domain_color(t.domain));
                    if t.hot_spot {
                        chip(ui, "HOT SPOT", AMBER);
                    }
                    mono_badge(ui, t.source, CYAN);
                    mono_badge(ui, &t.key, MUTED);
                    if let Some((lo, hi, mean)) = stats {
                        ui.label(
                            RichText::new(format!("Min {lo:.0}° · Avg {mean:.0}° · Max {hi:.0}°"))
                                .monospace()
                                .size(10.0)
                                .color(TEXT_DIM),
                        );
                    }
                });
                ui.add_space(6.0);
            }
            if keys.is_empty() {
                empty_note(
                    ui,
                    "Click any temperature row or wait for thermal samples to plot.",
                );
            } else {
                let limit = self.advisory_limit_for(&selected);
                let (lo, hi) = stats
                    .map(|(min, max, _)| {
                        let lo = (min - 6.0).clamp(0.0, 25.0);
                        let hi = (max + 8.0).max(limit.unwrap_or(80.0) + 6.0).max(lo + 20.0);
                        (lo.floor(), hi.ceil())
                    })
                    .unwrap_or((20.0, 95.0));
                let read = |sample: &history::Sample| history::temperature_value(sample, &selected);
                telemetry_canvas(
                    ui,
                    "inspector-temp-canvas",
                    128.0,
                    &self.history,
                    self.history_gap(),
                    (lo, hi),
                    "°",
                    limit.map(|lim| (lim, AMBER)),
                    &[TelemetrySeries {
                        name: &selected,
                        color: CYAN,
                        fill_alpha: 70,
                        read: &read,
                    }],
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some(limit) = limit {
                        ui.label(
                            RichText::new(format!("Dashed line marks the {limit:.0} °C limit"))
                                .size(10.0)
                                .color(MUTED),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .link(RichText::new("Alerts & CSV >").size(10.5).color(ACCENT))
                            .clicked()
                        {
                            self.page = Page::Thermal;
                        }
                    });
                });
            }
        });
    }

    fn recent_activity_card(&mut self, ui: &mut egui::Ui, compact: bool) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut open = self.overview.activity;
            let count = self.history.len();
            let hint = if count == 1 {
                "1 sample".into()
            } else {
                format!("{count} samples")
            };
            let show_hint = !compact && ui.available_width() >= 420.0;
            if collapsible_header(
                ui,
                self.locale.text("Recent activity", "即時趨勢", "实时趋势"),
                show_hint.then_some(hint.as_str()),
                open,
                |ui| {
                    if ghost_button(ui, self.locale.text("Reset", "重設", "重置")).clicked() {
                        self.history.clear();
                    }
                    legend_dot(ui, "RAM", VIOLET);
                    legend_dot(ui, "CPU", ACCENT);
                },
            ) {
                open = !open;
                self.overview.activity = open;
            }
            if open {
                ui.add_space(6.0);
                if self.history.is_empty() {
                    empty_note(ui, "Waiting for the first telemetry samples…");
                } else {
                    telemetry_canvas(
                        ui,
                        "overview-history-canvas",
                        if compact { 114.0 } else { 132.0 },
                        &self.history,
                        self.history_gap(),
                        (0.0, 100.0),
                        "%",
                        None,
                        &[
                            TelemetrySeries {
                                name: "CPU",
                                color: ACCENT,
                                fill_alpha: 54,
                                read: &|v| v.cpu,
                            },
                            TelemetrySeries {
                                name: "RAM",
                                color: VIOLET,
                                fill_alpha: 26,
                                read: &|v| v.memory,
                            },
                        ],
                    );
                }
            }
        });
    }

    fn storage_snapshot_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        specs: Option<&SystemSpecs>,
    ) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut open = self.overview.storage;
            let hint = format!(
                "{} {}",
                s.disks.len(),
                self.locale.text("volume(s)", "個磁碟區", "个卷")
            );
            if collapsible_header(
                ui,
                self.locale
                    .text("Storage Snapshot", "儲存空間概覽", "存储空间概览"),
                Some(&hint),
                open,
                |_| {},
            ) {
                open = !open;
                self.overview.storage = open;
            }
            if open {
                ui.add_space(6.0);
                if s.disks.is_empty() {
                    empty_note(ui, "No volumes reported.");
                }
                for d in &s.disks {
                    let used = d.total.saturating_sub(d.available);
                    let fraction = if d.total > 0 {
                        used as f32 / d.total as f32
                    } else {
                        0.0
                    };
                    let health = specs.and_then(|known| known.volume_health(&d.mount));
                    let drive_temp = health.and_then(|h| {
                        s.drive_health
                            .iter()
                            .find(|dh| {
                                !h.drive_model.is_empty()
                                    && (dh.model.eq_ignore_ascii_case(&h.drive_model)
                                        || h.drive_model.contains(&dh.model))
                            })
                            .and_then(|dh| dh.temperature_c)
                    });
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
                                mono_badge(ui, &truncate(&h.drive_brand, 14), CYAN);
                            }
                            if !h.smart.is_empty() {
                                chip(ui, &h.smart.to_uppercase(), smart_color(&h.smart));
                            }
                        }
                        if let Some(temp) = drive_temp {
                            mono_badge(ui, &format!("{temp:.0} °C"), temperature_color(temp));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.0}%", fraction * 100.0))
                                    .monospace()
                                    .size(11.0)
                                    .color(if fraction > 0.9 { AMBER } else { TEXT_DIM }),
                            );
                        });
                    });
                    bar(
                        ui,
                        &format!("disk-{}", d.mount),
                        fraction,
                        if fraction > 0.9 { AMBER } else { ACCENT },
                        5.0,
                    );
                    ui.label(
                        RichText::new(format!(
                            "{:.1} GiB free of {:.1} GiB · R {} / W {}",
                            gib(d.available),
                            gib(d.total),
                            bytes(d.read),
                            bytes(d.written)
                        ))
                        .monospace()
                        .size(10.0)
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                }
            }
        });
    }

    fn session_log_card(&mut self, ui: &mut egui::Ui) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut open = self.overview.log;
            if collapsible_header(
                ui,
                self.locale.text(
                    "Session CSV Logging & Export",
                    "工作階段 CSV 記錄與匯出",
                    "会话 CSV 记录与导出",
                ),
                Some(self.locale.text(
                    "local files · never overwrites",
                    "本機檔案 · 絕不覆寫既有檔案",
                    "本地文件 · 绝不覆盖已有文件",
                )),
                open,
                |_| {},
            ) {
                open = !open;
                self.overview.log = open;
            }
            if open {
                ui.add_space(8.0);
                let active = self.recorder.as_ref().is_some_and(|r| r.active());
                let finishing = self
                    .recorder
                    .as_ref()
                    .is_some_and(|r| !r.active() && !r.status().closed);
                ui.horizontal_wrapped(|ui| {
                    text_field_enabled(
                        ui,
                        !active && !finishing,
                        &mut self.log_path,
                        "New session CSV path",
                        280.0,
                    );
                    if ui
                        .add_enabled(
                            !active && !finishing,
                            egui::Button::new(self.locale.text(
                                "Record CSV",
                                "開始記錄 CSV",
                                "开始记录 CSV",
                            )),
                        )
                        .clicked()
                    {
                        match Recorder::start(std::path::Path::new(&self.log_path)) {
                            Ok(recorder) => {
                                self.recorder = Some(recorder);
                                self.recorder_closed_noticed = false;
                                self.message = format!("Recording to {}", self.log_path);
                            }
                            Err(error) => self.message = format!("Recording failed: {error}"),
                        }
                    }
                    if active
                        && danger_button(
                            ui,
                            self.locale.text("Stop recording", "停止記錄", "停止记录"),
                            false,
                            26.0,
                        )
                        .clicked()
                    {
                        if let Some(r) = &mut self.recorder {
                            r.stop();
                            self.message = "Stopping CSV recording…".into();
                            let running = self.state.lock().map(|s| s.running).unwrap_or(false);
                            self.sync_recorder_status(running);
                            ui.ctx().request_repaint();
                        }
                    }
                });
                if let Some(recorder) = &self.recorder {
                    let status = recorder.status();
                    let state = if recorder.active() {
                        "Recording"
                    } else if status.closed {
                        "Stopped"
                    } else {
                        "Finishing"
                    };
                    ui.label(
                        RichText::new(format!(
                            "{state} · {} batches written · {} dropped",
                            status.batches, status.dropped
                        ))
                        .monospace()
                        .size(10.5)
                        .color(TEXT_DIM),
                    );
                    if let Some(error) = status.error {
                        ui.colored_label(AMBER, format!("Recording error: {error}"));
                    }
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    text_field(ui, &mut self.history_path, "60-sample history CSV", 280.0);
                    if ghost_button(
                        ui,
                        self.locale.text(
                            "Export 60-sample CSV",
                            "匯出 60 筆歷史 CSV",
                            "导出 60 条历史 CSV",
                        ),
                    )
                    .clicked()
                    {
                        self.message = match history::export_csv(
                            std::path::Path::new(&self.history_path),
                            &self.history,
                            self.started,
                        ) {
                            Ok(()) => format!("Saved {}", self.history_path),
                            Err(e) => format!("Export failed: {e}"),
                        };
                    }
                });
            }
        });
    }

    pub fn view_core_temperatures(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                section_title(
                    ui,
                    self.locale.text(
                        "CPU core & die temperatures",
                        "CPU 核心與晶片溫度",
                        "CPU 核心与芯片温度",
                    ),
                    None,
                );
                if ghost_button(
                    ui,
                    self.locale.text("Reset statistics", "重設統計", "重置统计"),
                )
                .clicked()
                {
                    self.stats_reset.store(true, Ordering::Relaxed);
                }
            });
            ui.add_space(6.0);
            #[cfg(target_os = "windows")]
            {
                use monitor_hub::sensors::ExternalThermals;
                self.render_ring0_telemetry_strip(ui, snapshot);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(
                        &mut self.hwinfo_gadget_enabled,
                        "Read local sensor bus (shared memory / registry)",
                    );
                    if self.hwinfo_gadget_enabled {
                        let (status, color) = match snapshot.hwinfo_thermals {
                            ExternalThermals::Connected => ("Sensor bus live", GREEN),
                            ExternalThermals::Unavailable | ExternalThermals::Disabled => {
                                ("Waiting for sensor bus", AMBER)
                            }
                        };
                        pill(ui, status, color);
                    }
                });
                if self.hwinfo_gadget_enabled
                    && snapshot.hwinfo_thermals != ExternalThermals::Connected
                {
                    ui.label(
                        RichText::new(
                            "Reads CPU core, die, fan, and motherboard channels published to local shared memory or sensor registry.",
                        )
                        .size(10.5)
                        .color(MUTED),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(
                        &mut self.libre_monitor_enabled,
                        "Read local JSON telemetry feed",
                    );
                    if self.libre_monitor_enabled {
                        ui.add(
                            egui::DragValue::new(&mut self.libre_monitor_port)
                                .range(1..=u16::MAX)
                                .prefix("Port "),
                        );
                        let (status, color) = match snapshot.external_thermals {
                            ExternalThermals::Connected => ("Local feed connected", GREEN),
                            ExternalThermals::Unavailable => ("Waiting for local feed", AMBER),
                            ExternalThermals::Disabled => ("Connecting to local feed", MUTED),
                        };
                        pill(ui, status, color);
                    }
                });
                if self.libre_monitor_enabled
                    && snapshot.external_thermals != ExternalThermals::Connected
                {
                    ui.label(
                        RichText::new(format!(
                            "Polls a local hardware sensor HTTP JSON endpoint on 127.0.0.1:{}.",
                            self.libre_monitor_port,
                        ))
                        .size(10.5)
                        .color(MUTED),
                    );
                }
            }
            let count = snapshot
                .temperatures
                .iter()
                .filter(|sensor| sensor.cpu_core)
                .count();
            if count == 0 {
                empty_note(
                    ui,
                    if snapshot.ready {
                        "No per-core CPU temperature channels reported by standard OS APIs. Enable a local sensor bridge above for per-core MSR/SMU readings; motherboard, GPU, and storage sensors are listed under their own hardware domains."
                    } else {
                        "Waiting for the first temperature sample."
                    },
                );
                return;
            }
            let sampled = snapshot
                .temperatures
                .iter()
                .filter(|sensor| sensor.cpu_core && sensor.celsius.is_some())
                .count();
            ui.label(
                RichText::new(format!(
                    "{sampled} of {count} CPU thermal channels reporting · session statistics"
                ))
                .size(10.5)
                .color(TEXT_DIM),
            );
            text_field(
                ui,
                &mut self.core_sensor_filter,
                "Filter by core name or sensor key…",
                f32::INFINITY,
            );
            let query = self.core_sensor_filter.trim().to_ascii_lowercase();
            let rows: Vec<_> = snapshot
                .temperatures
                .iter()
                .filter(|sensor| sensor.cpu_core)
                .filter(|sensor| {
                    query.is_empty()
                        || sensor.label.to_ascii_lowercase().contains(&query)
                        || sensor.key.to_ascii_lowercase().contains(&query)
                        || sensor.source.to_ascii_lowercase().contains(&query)
                })
                .map(RowView::from)
                .collect();
            if rows.is_empty() {
                empty_note(ui, "No core temperatures match this filter.");
                return;
            }
            let action = sensor_table(
                ui,
                "physical-core-sensors",
                "",
                &rows,
                Some(&self.selected_temp_key),
                &self.pinned_sensors,
                true,
            );
            if let Some(key) = action.clicked_key {
                self.selected_temp_key = key;
                self.focus_temperature_chart = true;
                self.page = Page::Thermal;
            }
            if let Some(key) = action.toggled_pin {
                self.toggle_pin_sensor(&key);
            }
        });
    }

    // ---------------------------------------------------------------- Thermals & Alerts page
    pub fn view_thermal(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        let specs: Option<Arc<SystemSpecs>> = self.specs.lock().ok().and_then(|held| held.clone());
        let peak_c = snapshot
            .temperatures
            .iter()
            .filter_map(|t| t.celsius)
            .fold(None::<f32>, |acc, v| Some(acc.map_or(v, |p| p.max(v))));

        // Top telemetry control strip
        compact_glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let peak_str = peak_c
                    .map(|v| format!("Peak {v:.0}°C"))
                    .unwrap_or_else(|| "Peak —".into());
                chip(
                    ui,
                    &peak_str,
                    peak_c.map(temperature_color).unwrap_or(MUTED),
                );
                if let Some(reading) = snapshot.advisory_temperature(&self.alert_sensor_key, peak_c)
                {
                    let headroom = self.alert_celsius - reading;
                    chip(
                        ui,
                        &format!("Headroom {headroom:+.0}°C"),
                        if headroom <= 0.0 {
                            RED
                        } else if headroom <= 12.0 {
                            AMBER
                        } else {
                            CYAN
                        },
                    );
                }
                chip(ui, &format!("Alert {:.0}°C", self.alert_celsius), AMBER);
                ui.add_space(8.0);
                let mut poll = self.poll_ms.load(Ordering::Relaxed);
                if segmented(
                    ui,
                    &mut poll,
                    &[(250, "250ms"), (500, "500ms"), (1000, "1s"), (2000, "2s")],
                ) {
                    self.poll_ms.store(poll, Ordering::Relaxed);
                }
                ui.add_space(6.0);
                use monitor_hub::settings::TempUnit;
                if segmented(
                    ui,
                    &mut self.temp_unit,
                    &[
                        (TempUnit::Celsius, "°C"),
                        (TempUnit::Fahrenheit, "°F"),
                        (TempUnit::Both, "°C (°F)"),
                    ],
                ) {
                    set_temp_unit(ui.ctx(), self.temp_unit);
                }
            });
        });

        ui.add_space(10.0);

        self.view_core_temperatures(ui, snapshot);
        ui.add_space(10.0);

        let chart = glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale
                    .text("Temperature History", "溫度歷史曲線", "温度历史曲线"),
                Some(self.locale.text(
                    "gap-aware · up to 60 batches",
                    "自動斷點偵測 · 最多 60 筆取樣",
                    "自动断点检测 · 最多 60 条采样",
                )),
            );
            let keys = history::temperature_keys(&self.history);
            if keys.is_empty() {
                empty_note(ui, "Waiting for temperature samples…");
            } else {
                const COMPARE_COLORS: [Color32; 3] = [ACCENT, VIOLET, GREEN];
                if !keys.iter().any(|k| k == &self.selected_temp_key) {
                    self.selected_temp_key = keys[0].clone();
                }
                let display_name = |key: &str| {
                    snapshot
                        .temperatures
                        .iter()
                        .find(|sensor| sensor.key == key)
                        .map_or_else(
                            || key.to_owned(),
                            |sensor| format!("{} · {}", sensor.label, sensor.source),
                        )
                };
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("thermal-series")
                        .selected_text(display_name(&self.selected_temp_key))
                        .show_ui(ui, |ui| {
                            for key in &keys {
                                ui.selectable_value(
                                    &mut self.selected_temp_key,
                                    key.clone(),
                                    display_name(key),
                                )
                                .on_hover_text(key);
                            }
                        });
                    self.compare_temp_keys
                        .retain(|key| key != &self.selected_temp_key && keys.contains(key));
                    if keys.len() > 1 {
                        let label = if self.compare_temp_keys.is_empty() {
                            self.locale
                                .text("+ Compare sensors", "+ 比較感測器", "+ 对比传感器")
                                .to_owned()
                        } else {
                            format!(
                                "{} +{}",
                                self.locale.text("Comparing", "比較中", "对比中"),
                                self.compare_temp_keys.len()
                            )
                        };
                        egui::ComboBox::from_id_salt("thermal-compare-add")
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for key in keys.iter().filter(|key| *key != &self.selected_temp_key)
                                {
                                    let index =
                                        self.compare_temp_keys.iter().position(|item| item == key);
                                    let enabled = index.is_some()
                                        || self.compare_temp_keys.len() < COMPARE_COLORS.len();
                                    let response = ui
                                        .add_enabled_ui(enabled, |ui| {
                                            ui.selectable_label(index.is_some(), display_name(key))
                                        })
                                        .inner;
                                    if response.clicked() {
                                        if let Some(index) = index {
                                            self.compare_temp_keys.remove(index);
                                        } else {
                                            self.compare_temp_keys.push(key.clone());
                                        }
                                    }
                                }
                            });
                        if !self.compare_temp_keys.is_empty()
                            && ghost_button(
                                ui,
                                self.locale.text("Clear comparison", "清除比較", "清除对比"),
                            )
                            .clicked()
                        {
                            self.compare_temp_keys.clear();
                        }
                    }
                    if let Some((low, high, mean)) = history::range(&self.history, |sample| {
                        history::temperature_value(sample, &self.selected_temp_key)
                    }) {
                        ui.label(
                            RichText::new(format!("{low:.1}–{high:.1} °C · avg {mean:.1} °C"))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_DIM),
                        );
                    }
                });
                let selected = self.selected_temp_key.clone();
                let series_keys: Vec<&str> = std::iter::once(selected.as_str())
                    .chain(self.compare_temp_keys.iter().map(String::as_str))
                    .collect();
                let names: Vec<_> = series_keys.iter().map(|key| display_name(key)).collect();
                let colors = std::iter::once(CYAN).chain(COMPARE_COLORS);
                let readers: Vec<_> = series_keys
                    .iter()
                    .map(|&key| {
                        move |sample: &history::Sample| history::temperature_value(sample, key)
                    })
                    .collect();
                let series: Vec<_> = names
                    .iter()
                    .zip(colors)
                    .zip(&readers)
                    .map(|((name, color), read)| TelemetrySeries {
                        name,
                        color,
                        fill_alpha: if readers.len() == 1 { 72 } else { 0 },
                        read,
                    })
                    .collect();
                if series.len() > 1 {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for item in &series {
                            legend_dot(ui, item.name, item.color);
                        }
                    });
                }
                ui.add_space(6.0);
                let limit = self.advisory_limit_for(&selected);
                let range = series
                    .iter()
                    .filter_map(|item| history::range(&self.history, item.read))
                    .map(|(min, max, _)| (min, max))
                    .reduce(|(min, max), (low, high)| (min.min(low), max.max(high)));
                let (lo, hi) = range
                    .map(|(min, max)| {
                        let lo = (min - 6.0).min(20.0).floor();
                        let hi = (max + 8.0).max(limit.unwrap_or(85.0) + 6.0);
                        (lo, hi.ceil())
                    })
                    .unwrap_or((20.0, 95.0));
                telemetry_canvas(
                    ui,
                    "thermal-history-canvas",
                    164.0,
                    &self.history,
                    self.history_gap(),
                    (lo, hi),
                    "°",
                    limit.map(|lim| (lim, AMBER)),
                    &series,
                );
                ui.add_space(6.0);
                egui::CollapsingHeader::new(self.locale.text(
                    "Export sensors to CSV",
                    "匯出感測器至 CSV",
                    "导出传感器至 CSV",
                ))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        text_field(
                            ui,
                            &mut self.sensor_log_path,
                            self.locale.text(
                                "One-sensor CSV path",
                                "單一感測器 CSV 路徑",
                                "单个传感器 CSV 路径",
                            ),
                            300.0,
                        );
                        if ghost_button(
                            ui,
                            self.locale.text("Export selected", "匯出已選", "导出所选"),
                        )
                        .clicked()
                        {
                            self.message = match history::export_sensor_csv(
                                std::path::Path::new(&self.sensor_log_path),
                                &self.history,
                                &selected,
                                self.started,
                            ) {
                                Ok(()) => format!("Saved {}", self.sensor_log_path),
                                Err(error) => format!("Export failed: {error}"),
                            };
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        text_field(
                            ui,
                            &mut self.all_sensor_log_path,
                            self.locale.text(
                                "All-sensors wide CSV",
                                "全部感測器寬表 CSV",
                                "全部传感器宽表 CSV",
                            ),
                            300.0,
                        );
                        if ghost_button(
                            ui,
                            self.locale.text(
                                "Export all sensors",
                                "匯出全部感測器",
                                "导出全部传感器",
                            ),
                        )
                        .clicked()
                        {
                            self.message = match history::export_all_sensors_csv(
                                std::path::Path::new(&self.all_sensor_log_path),
                                &self.history,
                                self.started,
                            ) {
                                Ok(()) => format!("Saved {}", self.all_sensor_log_path),
                                Err(error) => format!("Export failed: {error}"),
                            };
                        }
                    });
                });
            }
        });
        if std::mem::take(&mut self.focus_temperature_chart) {
            chart.response.scroll_to_me(Some(egui::Align::Min));
        }

        ui.add_space(10.0);

        // Domain-grouped hardware sensors (Temperatures, Fans, Power, Voltage, Clocks)
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Sensors by Hardware",
                    "依硬件分類感測器",
                    "按硬件分类传感器",
                ),
                Some(self.locale.text(
                    "Grouped by subsystem · temperatures, fans, power & voltages",
                    "依子系統分組 · 溫度、風扇、功耗與電壓",
                    "按子系统分组 · 温度、风扇、功耗与电压",
                )),
            );
            ui.add_space(6.0);
            if snapshot.temperatures.is_empty()
                && snapshot.fans.is_empty()
                && snapshot.metrics.is_empty()
            {
                empty_note(ui, sensor_unavailable_note());
            } else {
                let mut rendered_any = false;
                for domain in HardwareDomain::ALL {
                    rendered_any |= self.render_domain_sensors(
                        ui,
                        "thermal-domain",
                        domain,
                        snapshot,
                        specs.as_deref(),
                        "",
                        false,
                        false,
                        true,
                        false,
                    );
                }
                if !rendered_any {
                    empty_note(
                        ui,
                        "All active readings are shown in CPU core & die temperatures above.",
                    );
                }
            }
        });

        ui.add_space(10.0);

        // Advisory alert configuration + fine sampling slider
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "Temperature Alert & Polling",
                    "溫度警示與採樣頻率",
                    "温度告警与采样频率",
                ),
                Some(self.locale.text("advisory alert", "警示規則", "告警规则")),
            );
            ui.add_space(6.0);
            let target = snapshot
                .temperatures
                .iter()
                .find(|sensor| sensor.key == self.alert_sensor_key);
            let target_label = if self.alert_sensor_key.is_empty() {
                self.locale.text(
                    "Hottest available sensor",
                    "最高溫度感測器",
                    "最高温度传感器",
                )
            } else {
                target.map_or(
                    self.locale.text(
                        "Selected sensor unavailable",
                        "所選感測器暫時無法讀取",
                        "所选传感器暂不可用",
                    ),
                    |sensor| sensor.label.as_str(),
                )
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(self.locale.text("Watch", "監控目標", "监控目标"));
                let previous = self.alert_sensor_key.clone();
                egui::ComboBox::from_id_salt("advisory-sensor")
                    .selected_text(target_label)
                    .truncate()
                    .height(250.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.alert_sensor_key,
                            String::new(),
                            self.locale.text(
                                "Hottest available sensor",
                                "最高溫度感測器",
                                "最高温度传感器",
                            ),
                        );
                        for sensor in &snapshot.temperatures {
                            ui.selectable_value(
                                &mut self.alert_sensor_key,
                                sensor.key.clone(),
                                format!(
                                    "[{}] {} · {}",
                                    sensor.domain.label(),
                                    sensor.label,
                                    sensor.source
                                ),
                            )
                            .on_hover_text(&sensor.key);
                        }
                    });
                if self.alert_sensor_key != previous {
                    self.alert.clear();
                    ui.ctx().request_repaint();
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(self.locale.text("Alert at", "警示門檻", "告警阈值"))
                        .size(11.5)
                        .color(TEXT_DIM),
                );
                ui.add(
                    egui::DragValue::new(&mut self.alert_celsius)
                        .range(30.0..=125.0)
                        .speed(0.5)
                        .suffix(" °C"),
                );
                ui.label(
                    RichText::new(self.locale.text("held for", "持續時間", "持续时间"))
                        .size(11.5)
                        .color(TEXT_DIM),
                );
                ui.add(
                    egui::DragValue::new(&mut self.alert_hold_secs)
                        .range(1..=120)
                        .speed(1)
                        .suffix(" s"),
                );
                segmented(
                    ui,
                    &mut self.alert_severity,
                    &[
                        (
                            Severity::Warning,
                            self.locale.text("Warning", "警告", "警告"),
                        ),
                        (
                            Severity::Critical,
                            self.locale.text("Critical", "嚴重", "严重"),
                        ),
                    ],
                );
            });
            ui.add_space(6.0);
            let rule = Threshold {
                celsius: self.alert_celsius,
                hold: Duration::from_secs(self.alert_hold_secs),
                severity: self.alert_severity,
            };
            if !rule.is_valid() {
                ui.colored_label(AMBER, "Choose 30–125 °C held for 1–120 seconds.");
            } else if let Some(since) = self.alert.active_since() {
                let color = if rule.severity == Severity::Critical {
                    RED
                } else {
                    AMBER
                };
                ui.horizontal_wrapped(|ui| {
                    pill(ui, rule.severity.label(), color);
                    ui.colored_label(
                        color,
                        format!(
                            "At or above {:.0} °C for {:.0}s",
                            rule.celsius,
                            since.elapsed().as_secs_f32()
                        ),
                    );
                    if ghost_button(ui, "Acknowledge").clicked() {
                        self.alert.clear();
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "No active alert · Session peak: {}",
                            self.alert
                                .peak_celsius()
                                .map(|v| format!("{v:.1} °C"))
                                .unwrap_or_else(|| "unavailable".into())
                        ))
                        .monospace()
                        .size(11.0)
                        .color(MUTED),
                    );
                    if ghost_button(ui, self.locale.text("Reset alert", "重設警示", "重置告警"))
                        .clicked()
                    {
                        self.alert.clear();
                    }
                });
            }
            ui.add_space(8.0);
            let mut period_ms = self.poll_ms.load(Ordering::Relaxed) as f64;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(self.locale.text(
                        "Custom polling",
                        "自訂採樣間隔",
                        "自定义采样间隔",
                    ))
                    .size(11.0)
                    .color(TEXT_DIM),
                );
                if ui
                    .add(
                        egui::Slider::new(&mut period_ms, 250.0..=5000.0)
                            .step_by(250.0)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    self.poll_ms
                        .store(period_ms.round() as u64, Ordering::Relaxed);
                }
            });
        });
    }

    pub fn toggle_pin_sensor(&mut self, key: &str) {
        if let Some(pos) = self.pinned_sensors.iter().position(|k| k == key) {
            self.pinned_sensors.remove(pos);
            self.message = format!("Unpinned {key} from Floating HUD");
        } else {
            if self.pinned_sensors.len() >= 6 {
                self.pinned_sensors.remove(0);
            }
            self.pinned_sensors.push(key.to_owned());
            self.message = format!("Pinned {key} to Floating HUD");
        }
    }
}
