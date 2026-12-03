//! Responsive navigation, status, quick search, shortcuts and floating monitor.

use crate::ui::{kind_label, theme::*, widgets::*, Page, Workspace, STRESS_KINDS};
use crate::App;
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Stroke, Vec2};
use hardware_hub::{history::History, stress::Kind, telemetry::Snapshot};
use std::time::Duration;

pub const COMPACT_SIZE: [f32; 2] = [416.0, 650.0];
pub const MIN_WINDOW_SIZE: [f32; 2] = [360.0, 400.0];
pub const SECONDARY_NAV_MIN_WIDTH: f32 = 820.0;
const JUMP_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘K"
} else {
    "Ctrl+K"
};

pub fn expanded_window_size(saved: [f32; 2], monitor: Option<Vec2>) -> [f32; 2] {
    let [min_width, min_height] = MIN_WINDOW_SIZE;
    // A hand-edited or truncated settings file must never produce a NaN or
    // infinite viewport size, which the window manager would reject.
    let finite = |value: f32, fallback: f32| {
        if value.is_finite() {
            value
        } else {
            fallback
        }
    };
    let size = [
        finite(saved[0], 1120.0).clamp(min_width, 1800.0),
        finite(saved[1], 720.0).clamp(min_height, 1200.0),
    ];
    if let Some(monitor) = monitor {
        [
            size[0].min((monitor.x - 32.0).max(min_width)),
            size[1].min((monitor.y - 64.0).max(min_height)),
        ]
    } else {
        size
    }
}

fn resize_window(ctx: &egui::Context, size: [f32; 2]) {
    let (inner, outer) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect));
    if let (Some(inner), Some(outer)) = (inner, outer) {
        let decorations = (outer.size() - inner.size()).max(Vec2::ZERO);
        let new_outer_size = Vec2::from(size) + decorations;
        let mut position = outer.center() - new_outer_size * 0.5;
        if let Some(work_area) = monitor_work_area(ctx.pixels_per_point()) {
            let limit = (work_area.max - new_outer_size).max(work_area.min);
            position = position.clamp(work_area.min, limit);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
}

#[cfg(target_os = "windows")]
fn monitor_work_area(pixels_per_point: f32) -> Option<Rect> {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct NativeRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: NativeRect,
        work: NativeRect,
        flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetActiveWindow() -> *mut c_void;
        fn MonitorFromWindow(window: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
    }

    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        monitor: NativeRect::default(),
        work: NativeRect::default(),
        flags: 0,
    };
    // The mode button runs on the window thread. If there is no active
    // window, keep the ordinary viewport-centred placement.
    unsafe {
        let window = GetActiveWindow();
        if window.is_null() {
            return None;
        }
        let monitor = MonitorFromWindow(window, 2); // MONITOR_DEFAULTTONEAREST
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
    }
    let point = |x, y| egui::pos2(x as f32 / pixels_per_point, y as f32 / pixels_per_point);
    Some(Rect::from_min_max(
        point(info.work.left, info.work.top),
        point(info.work.right, info.work.bottom),
    ))
}

#[cfg(not(target_os = "windows"))]
fn monitor_work_area(_: f32) -> Option<Rect> {
    None
}

enum JumpTarget<'a> {
    Page(Page),
    Stress(Kind),
    Temperature(&'a str),
    Process(&'a str),
    CopySummary,
}

fn search_rank(text: &str, query: &str) -> Option<u8> {
    let text = text.to_ascii_lowercase();
    if text == query {
        Some(0)
    } else if text.starts_with(query) {
        Some(1)
    } else if text.contains(query) {
        Some(2)
    } else if query.len() >= 3 && !query.contains(char::is_whitespace) {
        let mut chars = text.chars();
        query
            .chars()
            .all(|needle| chars.any(|ch| ch == needle))
            .then_some(3)
    } else {
        None
    }
}

impl App {
    pub fn open_palette(&mut self) {
        self.show_palette = true;
        self.palette_focus = true;
        self.palette_query.clear();
        self.palette_index = 0;
    }

    /// Build and copy a clean, shareable rig & telemetry summary to the clipboard
    /// (omits serial numbers and file paths).
    pub fn copy_rig_summary(&mut self, ctx: &egui::Context, s: &Snapshot) {
        let specs = self.specs.lock().ok().and_then(|held| held.clone());
        let cpu = specs
            .as_ref()
            .map(|sp| sp.cpu.name.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(&s.cpu_name);
        let avg_mhz = {
            let valid: Vec<u64> = s.core_mhz.iter().copied().filter(|&m| m > 0).collect();
            (!valid.is_empty()).then(|| valid.iter().sum::<u64>() / valid.len() as u64)
        };
        let mut cpu_meta = Vec::new();
        if let Some(code) = specs
            .as_ref()
            .map(|sp| sp.cpu.codename.as_str())
            .filter(|c| !c.is_empty())
        {
            cpu_meta.push(code.to_owned());
        }
        if !s.cores.is_empty() {
            cpu_meta.push(format!("{}T", s.cores.len()));
            if let Some(mhz) = avg_mhz {
                cpu_meta.push(clock_text(mhz));
            }
            cpu_meta.push(format!("{:.0}% load", s.cpu_usage));
        }
        let cpu_line = if cpu_meta.is_empty() {
            cpu.to_owned()
        } else {
            format!("{cpu} ({})", cpu_meta.join(" · "))
        };

        let ram_line = if s.memory_total > 0 {
            let mut extra = Vec::new();
            if let Some(sp) = specs.as_ref() {
                if !sp.memory.channel_mode.is_empty() {
                    extra.push(sp.memory.channel_mode.clone());
                }
                if let Some(m) = sp.memory.modules.first() {
                    let mut dimm = Vec::new();
                    if !m.kind.is_empty() {
                        dimm.push(m.kind.clone());
                    }
                    if let Some(spd) = m.configured_mhz.or(m.speed_mhz) {
                        dimm.push(format!("{spd} MT/s"));
                    }
                    if !m.manufacturer.is_empty() {
                        dimm.push(m.manufacturer.clone());
                    }
                    if !m.part_number.is_empty() {
                        dimm.push(m.part_number.clone());
                    }
                    if !dimm.is_empty() {
                        extra.push(dimm.join(" "));
                    }
                }
            }
            let base = format!("{:.1} / {:.1} GiB", gib(s.memory_used), gib(s.memory_total));
            if extra.is_empty() {
                base
            } else {
                format!("{base} ({})", extra.join(" · "))
            }
        } else {
            "Unavailable".into()
        };

        let gpu_line = if let Some(g) = s.gpu_telemetry.iter().find(|g| !g.software) {
            let mut parts = Vec::new();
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
            if !g.backend.is_empty() {
                parts.push(g.backend.clone());
            }
            if parts.is_empty() {
                g.name.clone()
            } else {
                format!("{} ({})", g.name, parts.join(" · "))
            }
        } else {
            s.adapters
                .iter()
                .find(|a| !a.software)
                .or_else(|| s.adapters.first())
                .map(|a| format!("{} ({})", a.name, a.backend))
                .unwrap_or_else(|| "Unavailable".into())
        };

        let storage_line = specs
            .as_ref()
            .filter(|sp| !sp.drives.is_empty())
            .map(|sp| {
                sp.drives
                    .iter()
                    .map(|d| {
                        let mut meta = Vec::new();
                        if !d.protocol.is_empty() {
                            meta.push(d.protocol.clone());
                        }
                        if !d.nand_type.is_empty() {
                            meta.push(d.nand_type.clone());
                        }
                        if let Some(h) = s
                            .drive_health
                            .iter()
                            .find(|h| d.device_index == Some(h.device_index))
                            .or(d.health.as_ref())
                        {
                            if let Some(c) = h.temperature_c {
                                meta.push(format!("{c:.0} °C"));
                            }
                            if let Some(pct) = h.health_percent() {
                                meta.push(format!("{pct}% health"));
                            }
                        }
                        let title = if !d.brand.is_empty()
                            && !d
                                .model
                                .to_ascii_lowercase()
                                .starts_with(&d.brand.to_ascii_lowercase())
                        {
                            format!("{} {}", d.brand, d.model)
                        } else {
                            d.model.clone()
                        };
                        if meta.is_empty() {
                            title
                        } else {
                            format!("{title} ({})", meta.join(" · "))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_else(|| "Unavailable".into());

        let board_line = specs
            .as_ref()
            .filter(|sp| !sp.board_model.is_empty())
            .map(|sp| {
                let mut b = if !sp.board_vendor.is_empty() {
                    format!("{} {}", sp.board_vendor, sp.board_model)
                } else {
                    sp.board_model.clone()
                };
                if !sp.board_chipset.is_empty() {
                    b.push_str(&format!(" ({})", sp.board_chipset));
                }
                b
            });

        let peak_line = hottest_reading(s)
            .map(|(sensor, c)| format!("{c:.1} °C ({})", sensor.label))
            .unwrap_or_else(|| "Unavailable".into());
        let os_line = specs
            .as_ref()
            .filter(|sp| !sp.os_name.is_empty())
            .map(|sp| format!("{} {}", sp.os_name, sp.os_version))
            .or_else(sysinfo::System::long_os_version)
            .unwrap_or_else(|| std::env::consts::OS.to_owned());

        let mut summary = format!(
            "Hardware Hub Summary\nCPU: {cpu_line}\nMemory: {ram_line}\nGraphics: {gpu_line}\nStorage: {storage_line}\n"
        );
        if let Some(board) = board_line {
            summary.push_str(&format!("Mainboard: {board}\n"));
        }
        summary.push_str(&format!("Peak Temp: {peak_line}\nOS: {}", os_line.trim()));
        ctx.copy_text(summary);
        self.message = "Copied rig summary to clipboard.".into();
    }

    pub fn top_toolbar(&mut self, ctx: &egui::Context, s: &Snapshot) {
        let compact = self.compact_mode || ctx.screen_rect().width() < SECONDARY_NAV_MIN_WIDTH;
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .inner_margin(egui::Margin::symmetric(
                if compact { 10 } else { 14 },
                if compact { 5 } else { 7 },
            ));
        egui::TopBottomPanel::top("top-toolbar")
            .show_separator_line(false)
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = if compact { 6.0 } else { 9.0 };
                    let mark_sz = if compact { 23.0 } else { 26.0 };
                    let (mark, _) =
                        ui.allocate_exact_size(Vec2::splat(mark_sz), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(mark.expand(1.5), 8.0, tint_alpha(ACCENT, 34));
                    ui.painter().rect_filled(mark, 7.0, ACCENT);
                    let scale = mark_sz / 26.0;
                    for (i, height) in [8.0, 15.0, 11.0].into_iter().enumerate() {
                        let bottom = mark.left_bottom()
                            + Vec2::new((6.0 + 5.0 * i as f32) * scale, -4.8 * scale);
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                bottom - Vec2::new(0.0, height * scale),
                                Vec2::new(3.0 * scale, height * scale),
                            ),
                            1.0,
                            ACTION_INK,
                        );
                    }
                    ui.label(
                        RichText::new("Hardware Hub")
                            .family(display_font())
                            .size(if compact { 13.5 } else { 15.5 })
                            .strong()
                            .color(TEXT),
                    )
                    .on_hover_text(concat!("Hardware Hub v", env!("CARGO_PKG_VERSION")));
                    if !compact {
                        let age = s.updated_at.map(|at| at.elapsed().as_secs_f32());
                        let (label, tone) = match age {
                            Some(age) if s.ready && age >= self.stale_secs() => ("STALE", AMBER),
                            Some(_) if s.ready => ("LIVE", GREEN),
                            _ => ("WAITING", MUTED),
                        };
                        pill(ui, label, tone);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button("View", |ui| {
                            ui.checkbox(&mut self.show_widget, "Floating monitor (HUD)");
                            ui.checkbox(&mut self.pro_density, "Dense overview");
                            if !compact {
                                ui.checkbox(&mut self.sidebar_open, "Show sidebar");
                            }
                            if ui
                                .checkbox(&mut self.reduce_motion, "Reduce motion")
                                .changed()
                            {
                                set_reduce_motion(ui.ctx(), self.reduce_motion);
                            }
                            ui.separator();
                            if ui.button("Copy rig summary").clicked() {
                                self.copy_rig_summary(ctx, s);
                                ui.close_menu();
                            }
                            if ui.button("Keyboard shortcuts").clicked() {
                                self.show_help = true;
                                ui.close_menu();
                            }
                        });
                        let mode = if self.compact_mode {
                            "Expand"
                        } else {
                            "Compact"
                        };
                        if ghost_button(ui, mode).clicked() {
                            self.toggle_compact_mode(ctx);
                        }
                        if !compact {
                            if ghost_button(
                                ui,
                                if self.show_widget {
                                    "Hide HUD"
                                } else {
                                    "Show HUD"
                                },
                            )
                            .on_hover_text("Toggle the always-on-top floating monitor")
                            .clicked()
                            {
                                self.show_widget = !self.show_widget;
                            }
                            if ctx.screen_rect().width() >= 980.0
                                && ghost_button(ui, "Copy Specs")
                                    .on_hover_text(
                                        "Copy concise hardware & thermal summary to clipboard",
                                    )
                                    .clicked()
                            {
                                self.copy_rig_summary(ctx, s);
                            }
                            if self.page == Page::Overview && ctx.screen_rect().width() >= 930.0 {
                                segmented(
                                    ui,
                                    &mut self.pro_density,
                                    &[(false, "Standard"), (true, "Dense")],
                                );
                            }
                        }
                        let search = if compact {
                            if ctx.screen_rect().width() < 395.0 {
                                JUMP_SHORTCUT.to_owned()
                            } else {
                                "Search".to_owned()
                            }
                        } else {
                            format!("Search hardware…   {JUMP_SHORTCUT}")
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(search).size(11.5).color(TEXT_DIM))
                                    .fill(INPUT)
                                    .stroke(Stroke::new(1.0_f32, BORDER))
                                    .corner_radius(8.0),
                            )
                            .on_hover_text(format!(
                                "Search pages, sensors and checks ({JUMP_SHORTCUT})"
                            ))
                            .clicked()
                        {
                            self.open_palette();
                        }
                    });
                });
                let bar_rect = ui.max_rect();
                ui.painter().hline(
                    (bar_rect.left() - 16.0)..=(bar_rect.right() + 16.0),
                    bar_rect.bottom() + if compact { 5.0 } else { 7.0 },
                    Stroke::new(1.0_f32, HAIRLINE),
                );
            });
    }

    /// Switch cleanly between narrow Compact Mode (~416×650) and
    /// Expanded Workspace (remembered size) without ever forcing fullscreen.
    pub fn toggle_compact_mode(&mut self, ctx: &egui::Context) {
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        if !self.compact_mode {
            self.compact_mode = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            resize_window(ctx, expanded_window_size(COMPACT_SIZE, monitor));
        } else {
            self.compact_mode = false;
            resize_window(ctx, expanded_window_size(self.expanded_size, monitor));
        }
    }

    pub fn navigation(&mut self, ctx: &egui::Context, s: &Snapshot) {
        if self.compact_mode
            || !self.sidebar_open
            || ctx.screen_rect().width() < SECONDARY_NAV_MIN_WIDTH
        {
            return;
        }
        let frame = egui::Frame::NONE
            .fill(RAIL)
            .inner_margin(egui::Margin::symmetric(10, 8));
        egui::SidePanel::left("navigation")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(186.0)
            .frame(frame)
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                ui.painter().vline(
                    panel_rect.right() + 10.0,
                    (panel_rect.top() - 8.0)..=(panel_rect.bottom() + 8.0),
                    Stroke::new(1.0_f32, HAIRLINE),
                );
                let show_footer = ctx.screen_rect().height() >= 600.0;
                if show_footer {
                    egui::TopBottomPanel::bottom("nav-footer")
                        .show_separator_line(false)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                            left: 2,
                            right: 2,
                            top: 8,
                            bottom: 2,
                        }))
                        .show_inside(ui, |ui| {
                            page_rule(ui);
                            ui.add_space(6.0);
                            let backend = if s.gpu_backend.is_empty() {
                                "wgpu"
                            } else {
                                s.gpu_backend.as_str()
                            };
                            ui.horizontal(|ui| {
                                mono_badge(ui, backend, CYAN);
                                ui.label(
                                    RichText::new(format!("{} GPU(s)", s.adapters.len()))
                                        .monospace()
                                        .size(10.0)
                                        .color(MUTED),
                                );
                            });
                        });
                }
                egui::ScrollArea::vertical()
                    .id_salt("navigation-pages")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for ws in Workspace::ALL {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_space(5.0);
                                ui.label(
                                    RichText::new(ws.label().to_uppercase())
                                        .monospace()
                                        .size(TYPE_OVERLINE)
                                        .strong()
                                        .color(MUTED),
                                );
                            });
                            ui.add_space(3.0);
                            for &page in ws.pages() {
                                if channel_item(ui, self.page == page, page).clicked() {
                                    self.page = page;
                                }
                            }
                        }
                    });
            });
    }

    /// Recessed optical workspace dock for Compact / narrow windows.
    pub fn workspace_tabs(&mut self, ui: &mut egui::Ui) {
        let dock_frame = egui::Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::same(3));
        dock_frame.show(ui, |ui| {
            ui.columns(4, |columns| {
                for (ws, ui) in Workspace::ALL.into_iter().zip(columns) {
                    let active = self.page.workspace() == ws;
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 25.0),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            active,
                            ws.label(),
                        )
                    });
                    let painter = ui.painter();
                    let color = if active { ACCENT } else { TEXT_DIM };
                    if active {
                        painter.rect_filled(rect, 6.0, ACCENT_SOFT);
                        painter.rect_stroke(
                            rect,
                            6.0,
                            Stroke::new(1.0_f32, tint_alpha(ACCENT, 125)),
                            egui::StrokeKind::Inside,
                        );
                    } else if response.hovered() {
                        painter.rect_filled(rect, 6.0, CARD_HI);
                    }
                    if response.has_focus() {
                        painter.rect_stroke(
                            rect,
                            6.0,
                            Stroke::new(1.0_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let show_icon = rect.width() >= 76.0;
                    let font = egui::FontId::proportional(11.0);
                    let label = painter.layout_no_wrap(ws.short_label().into(), font, color);
                    if show_icon {
                        let start = rect.center().x - (label.size().x + 20.0) / 2.0;
                        draw_workspace_icon(
                            painter,
                            egui::pos2(start + 7.5, rect.center().y),
                            ws,
                            color,
                        );
                        painter.galley(
                            egui::pos2(start + 20.0, rect.center().y - label.size().y * 0.5),
                            label,
                            color,
                        );
                    } else {
                        painter.galley(rect.center() - label.size() * 0.5, label, color);
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(ws.label())
                        .clicked()
                        && !active
                    {
                        self.page = ws.default_page();
                    }
                }
            });
        });
    }

    /// 1-click horizontal sub-page pill strip for multi-page workspaces in Compact Mode.
    pub fn subpage_ribbon(&mut self, ui: &mut egui::Ui) {
        let pages = self.page.workspace().pages();
        if pages.len() <= 2 {
            return;
        }
        egui::ScrollArea::horizontal()
            .id_salt(("subpage-ribbon", self.page.workspace().short_label()))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &p in pages {
                        let active = self.page == p;
                        let btn = egui::Button::new(
                            RichText::new(p.pill_label()).size(11.0).color(if active {
                                ACCENT
                            } else {
                                TEXT_DIM
                            }),
                        )
                        .fill(if active { ACCENT_SOFT } else { INPUT })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if active {
                                tint_alpha(ACCENT, 130)
                            } else {
                                BORDER
                            },
                        ))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 23.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(p.nav_label())
                            .clicked()
                            && !active
                        {
                            self.page = p;
                        }
                    }
                });
            });
    }

    pub fn status_bar(&mut self, ctx: &egui::Context, s: &Snapshot, running: bool) {
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .inner_margin(egui::Margin::symmetric(12, 4));
        egui::TopBottomPanel::bottom("status")
            .frame(frame)
            .show(ctx, |ui| {
                let compact = ui.available_width() < 600.0;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running && self.page != Page::Tests {
                        self.stress_action(ui, s, true, false);
                    } else if !compact {
                        ui.label(
                            RichText::new(std::env::consts::OS.to_uppercase())
                                .monospace()
                                .size(10.5)
                                .color(MUTED),
                        );
                        if s.ready {
                            let cpu = if s.cpu_usage.is_finite() && !s.cores.is_empty() {
                                format!("{:.0}%", s.cpu_usage)
                            } else {
                                "—".into()
                            };
                            let ram = if s.memory_total > 0 {
                                format!(
                                    "{:.0}%",
                                    s.memory_used as f64 * 100.0 / s.memory_total as f64
                                )
                            } else {
                                "—".into()
                            };
                            ui.label(
                                RichText::new(format!("CPU {cpu}    RAM {ram}"))
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_DIM),
                            );
                        }
                    }
                    if self.alert.active_since().is_some() {
                        pill(ui, "TEMP ALERT", RED);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let (tone, status) = match s.updated_at.filter(|_| s.ready) {
                            Some(at) if at.elapsed().as_secs_f32() >= self.stale_secs() => (
                                AMBER,
                                format!("Stale · {:.0}s ago", at.elapsed().as_secs_f32()),
                            ),
                            Some(at) => (
                                GREEN,
                                format!("Live · {:.1}s ago", at.elapsed().as_secs_f32()),
                            ),
                            None => (MUTED, "Waiting for readings…".into()),
                        };
                        let (dot, _) =
                            ui.allocate_exact_size(Vec2::splat(7.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.0, tone);
                        let message = if self.message.is_empty() {
                            status.clone()
                        } else if tone == GREEN {
                            self.message.clone()
                        } else {
                            format!("{status} · {}", self.message)
                        };
                        ui.add(
                            egui::Label::new(RichText::new(message).size(11.5).color(TEXT_DIM))
                                .truncate(),
                        )
                        .on_hover_text(if self.message.is_empty() {
                            status.clone()
                        } else {
                            format!("{status}\n{}", self.message)
                        });
                    });
                });
            });
    }

    /// Global `Ctrl+K` / `Cmd+K` Quick-Jump Command Palette.
    pub fn quick_jump_palette(&mut self, ctx: &egui::Context, s: &Snapshot) {
        if !self.show_palette {
            return;
        }
        let (up, down, enter) = ctx.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        });
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(14))
            .shadow(egui::epaint::Shadow {
                offset: [0, 16],
                blur: 40,
                spread: 0,
                color: Color32::from_black_alpha(140),
            });
        let modal = egui::Modal::new(egui::Id::new("quick-jump-palette"))
            .backdrop_color(Color32::from_black_alpha(140))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 64.0).clamp(220.0, 440.0));
                let edit = text_field(
                    ui,
                    &mut self.palette_query,
                    "Search pages, sensors, checks or processes…",
                    ui.available_width(),
                );
                if self.palette_focus {
                    edit.request_focus();
                    self.palette_focus = false;
                }
                if edit.changed() {
                    self.palette_index = 0;
                }
                ui.add_space(8.0);

                let q = self.palette_query.trim().to_ascii_lowercase();
                let mut results = Vec::new();
                for page in Page::ALL {
                    let rank = [
                        page.nav_label(),
                        page.label(),
                        page.title(),
                        page.keywords(),
                    ]
                    .into_iter()
                    .filter_map(|name| search_rank(name, &q))
                    .min();
                    if let Some(rank) = rank {
                        results.push((
                            rank,
                            JumpTarget::Page(page),
                            format!("{} · {}", page.nav_label(), page.workspace().label()),
                        ));
                    }
                }
                if let Some(rank) = search_rank("copy rig summary specs clipboard", &q) {
                    results.push((
                        rank.saturating_add(1),
                        JumpTarget::CopySummary,
                        "Copy Rig Summary · Clipboard".into(),
                    ));
                }
                if !q.is_empty() {
                    for sensor in &s.temperatures {
                        let rank = [sensor.key.as_str(), sensor.label.as_str()]
                            .into_iter()
                            .filter_map(|name| search_rank(name, &q))
                            .min();
                        if let Some(rank) = rank {
                            results.push((
                                rank,
                                JumpTarget::Temperature(&sensor.key),
                                format!("{} · {}", sensor.label, sensor.key),
                            ));
                        }
                    }
                    for (kind, label, _) in STRESS_KINDS {
                        let match_text = format!("{label} check");
                        if let Some(rank) = search_rank(&match_text, &q) {
                            results.push((
                                rank,
                                JumpTarget::Stress(kind),
                                format!("{} check · Stress Lab", kind_label(kind)),
                            ));
                        }
                    }
                    for process in &s.processes {
                        if let Some(rank) = search_rank(&process.name, &q) {
                            results.push((
                                rank + 1,
                                JumpTarget::Process(&process.name),
                                format!("{} · PID {}", process.name, process.pid),
                            ));
                        }
                    }
                }
                results.sort_by(|a, b| (a.0, &a.2).cmp(&(b.0, &b.2)));
                results.truncate(50);
                if results.is_empty() {
                    empty_note(ui, "No matches.");
                }
                self.palette_index = self.palette_index.min(results.len().saturating_sub(1));
                if up {
                    self.palette_index = self.palette_index.saturating_sub(1);
                } else if down {
                    self.palette_index =
                        (self.palette_index + 1).min(results.len().saturating_sub(1));
                }
                egui::ScrollArea::vertical()
                    .id_salt("quick-jump-results")
                    .max_height((ctx.screen_rect().height() - 138.0).max(112.0))
                    .show(ui, |ui| {
                        for (i, (_, target, label)) in results.into_iter().enumerate() {
                            let selected = self.palette_index == i;
                            let button =
                                egui::Button::new(RichText::new(label).size(12.0).color(TEXT))
                                    .truncate()
                                    .fill(if selected {
                                        ACCENT_SOFT
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .min_size(Vec2::new(ui.available_width(), 28.0));
                            let response = ui
                                .add(button)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if selected && (up || down) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() || (selected && enter) {
                                match target {
                                    JumpTarget::Page(page) => self.page = page,
                                    JumpTarget::Stress(kind) => {
                                        if !self.state.lock().is_ok_and(|state| state.running) {
                                            self.kind = kind;
                                        }
                                        self.page = Page::Tests;
                                    }
                                    JumpTarget::Temperature(key) => {
                                        self.selected_temp_key = key.to_owned();
                                        self.focus_temperature_chart = true;
                                        self.page = Page::Thermal;
                                    }
                                    JumpTarget::Process(name) => {
                                        self.process_query = name.to_owned();
                                        self.page = Page::Processes;
                                    }
                                    JumpTarget::CopySummary => {
                                        self.copy_rig_summary(ctx, s);
                                    }
                                }
                                self.show_palette = false;
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Up/Down to select · Enter to open · Esc to close")
                        .size(10.0)
                        .color(MUTED),
                );
            });
        if modal.should_close() {
            self.show_palette = false;
        }
    }

    /// Keyboard shortcut cheat-sheet modal (`?` or `F1`).
    pub fn help_overlay(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::same(18));
        let modal = egui::Modal::new(egui::Id::new("help-modal"))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 72.0).clamp(220.0, 450.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Keyboard Shortcuts").size(14.5).strong().color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, "Close").clicked() {
                            self.show_help = false;
                        }
                    });
                });
                ui.add_space(8.0);
                page_rule(ui);
                ui.add_space(10.0);
                let rows = [
                    ("Ctrl/Cmd K", "Open Quick Jump command palette"),
                    ("Ctrl/Cmd 1-9", "Overview, CPU, GPU, Memory, Storage, Thermals, Details, Processes, Reports"),
                    ("Ctrl/Cmd Shift 1-6", "Board, Drivers, Network, Bluetooth, Frames, Stress Lab"),
                    ("Esc", "Stop running check, or close overlay"),
                    ("?  /  F1", "Toggle shortcuts help"),
                ];
                egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 160.0).max(135.0)).show(ui, |ui| {
                egui::Grid::new("help_grid")
                    .max_col_width((ui.available_width() - 145.0).max(100.0))
                    .num_columns(2)
                    .spacing([14.0, 9.0])
                    .show(ui, |ui| {
                        for (k, desc) in rows {
                            keycap(ui, k);
                            ui.label(RichText::new(desc).size(11.5).color(TEXT_DIM));
                            ui.end_row();
                        }
                    });
                ui.collapsing("Inter font license", |ui| { ui.small(include_str!("../../assets/inter/OFL.txt")); });
                });
            });
        if modal.should_close() {
            self.show_help = false;
        }
    }
}

fn channel_item(ui: &mut egui::Ui, active: bool, page: Page) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 29.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            active,
            page.nav_label(),
        )
    });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if active {
            p.rect_filled(rect, CornerRadius::same(8), ACCENT_SOFT);
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, tint_alpha(ACCENT, 85)),
                egui::StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_size(
                    rect.left_top() + Vec2::new(1.0, 6.0),
                    Vec2::new(2.5, rect.height() - 12.0),
                ),
                CornerRadius::same(2),
                ACCENT,
            );
        } else if response.hovered() {
            p.rect_filled(
                rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(255, 255, 255, 11),
            );
        }
        if response.has_focus() {
            p.rect_stroke(
                rect,
                8.0,
                Stroke::new(1.0_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let icon_c = if active {
            ACCENT
        } else if response.hovered() {
            TEXT
        } else {
            MUTED
        };
        let text_c = if active || response.hovered() {
            TEXT
        } else {
            TEXT_DIM
        };
        draw_nav_icon(p, rect.left_center() + Vec2::new(15.5, 0.0), page, icon_c);
        p.text(
            rect.left_center() + Vec2::new(31.0, 0.0),
            egui::Align2::LEFT_CENTER,
            page.nav_label(),
            egui::FontId::proportional(12.0),
            text_c,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{} · {}{}",
            page.nav_label(),
            if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl+"
            },
            page.shortcut()
        ))
}

/// 22nd-century Floating Nano-HUD showing CPU, RAM, Peak Temp with live smooth
/// mini-sparklines and any user-pinned sensors.
pub fn floating_hud(
    ui: &mut egui::Ui,
    s: &Snapshot,
    history: &History,
    gap: Duration,
    pinned: &[String],
    stale_after: Duration,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("HARDWARE HUB · HUD")
                .monospace()
                .size(9.5)
                .strong()
                .color(MUTED),
        );
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match s.updated_at {
                Some(at) if at.elapsed() >= stale_after => chip(ui, "STALE", AMBER),
                Some(_) if s.ready => pill(ui, "LIVE", GREEN),
                _ => chip(ui, "INIT", MUTED),
            },
        );
    });
    ui.add_space(6.0);
    let peak_c = s
        .temperatures
        .iter()
        .filter_map(|t| t.celsius)
        .fold(None::<f32>, |acc, v| Some(acc.map_or(v, |p| p.max(v))));
    ui.columns(3, |cols| {
        let pod = |col: &mut egui::Ui,
                   title: &str,
                   val: &str,
                   color: Color32,
                   bounds: (f64, f64),
                   read: &dyn Fn(&hardware_hub::history::Sample) -> Option<f64>| {
            let f = egui::Frame::NONE
                .fill(INPUT)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(7));
            f.show(col, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).size(8.5).strong().color(MUTED));
                ui.label(
                    RichText::new(val)
                        .family(display_font())
                        .size(16.5)
                        .strong()
                        .color(color),
                );
                let (spark_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(24.0), 18.0),
                    egui::Sense::hover(),
                );
                if ui.is_rect_visible(spark_rect) {
                    smooth_history_trace(
                        ui.painter(),
                        spark_rect.shrink2(Vec2::new(1.0, 2.0)),
                        history,
                        gap,
                        bounds,
                        color,
                        48,
                        read,
                    );
                }
            });
        };

        let cpu_s = if s.ready && !s.cores.is_empty() && s.cpu_usage.is_finite() {
            format!("{:.0}%", s.cpu_usage)
        } else {
            "—".into()
        };
        pod(
            &mut cols[0],
            "CPU",
            &cpu_s,
            load_color(s.cpu_usage / 100.0),
            (0.0, 100.0),
            &|sample| sample.cpu,
        );

        let ram_s = if s.ready && s.memory_total > 0 {
            format!(
                "{:.0}%",
                s.memory_used as f64 * 100.0 / s.memory_total as f64
            )
        } else {
            "—".into()
        };
        pod(
            &mut cols[1],
            "RAM",
            &ram_s,
            VIOLET,
            (0.0, 100.0),
            &|sample| sample.memory,
        );

        let pk_s = peak_c
            .map(|v| format!("{v:.0}°C"))
            .unwrap_or_else(|| "—".into());
        pod(
            &mut cols[2],
            "PEAK",
            &pk_s,
            peak_c.map(temperature_color).unwrap_or(CYAN),
            (25.0, 105.0),
            &hottest_sample,
        );
    });
    if !pinned.is_empty() {
        ui.add_space(6.0);
        page_rule(ui);
        ui.add_space(4.0);
        for key in pinned {
            if let Some(t) = s.temperatures.iter().find(|t| &t.key == key) {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(truncate(&t.label, 20))
                            .size(10.5)
                            .color(TEXT_DIM),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let val = t
                            .celsius
                            .map(|v| format!("{v:.0} °C"))
                            .unwrap_or_else(|| "—".into());
                        ui.label(
                            RichText::new(val)
                                .monospace()
                                .size(11.0)
                                .strong()
                                .color(t.celsius.map(temperature_color).unwrap_or(MUTED)),
                        );
                    });
                });
            } else if let Some(f) = s.fans.iter().find(|f| &f.key == key) {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(truncate(&f.label, 20))
                            .size(10.5)
                            .color(TEXT_DIM),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let val = f
                            .rpm
                            .map(|v| format!("{v:.0} RPM"))
                            .unwrap_or_else(|| "—".into());
                        ui.label(RichText::new(val).monospace().size(11.0).color(TEXT));
                    });
                });
            }
        }
    }
}
