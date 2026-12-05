//! Reusable, high-performance UI widgets for Monitor Hub.
//!
//! Includes:
//! - **Liquid / Water-Fill CPU Core Grid**: scales cleanly from 4 to 128+ threads
//! - **Scalable Multi-DIMM / Unified Memory Visualizer**: 1–4 sticks, 5–16+ rack, or unified memory
//! - **Hardware Sensor Table**: Min–Current–Max visual range bar, hot-spot highlight, provenance badge, click-to-plot, HUD pin
//! - **Circular Progress Ring & Mini Arc Gauges**
//! - **Virtualized Process & Driver Tables** (`ScrollArea::show_rows`)

use crate::ui::{theme::*, Page, Workspace};
use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use monitor_hub::{
    history::{History, Sample},
    specs::{DriverSpec, MemoryProfile},
    stress::{Config, ErrorDetail, Kind, RunMode},
    telemetry::{Fan, MetricReading, Process, Snapshot, Temperature},
};
use std::{f32::consts::TAU, sync::Arc};

// ---------------------------------------------------------------- text & buttons
pub fn elided(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: egui::FontId::proportional(size),
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: width.max(12.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.fonts(|fonts| fonts.layout_job(job))
}

pub fn text_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    text_field_enabled(ui, true, text, hint, width)
}

pub fn text_field_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::TextEdit::singleline(text)
            .hint_text(RichText::new(hint).size(11.5).color(MUTED))
            .margin(egui::Margin::symmetric(9, 5))
            .background_color(INPUT)
            .desired_width(width),
    )
}

pub fn primary_button(
    ui: &mut egui::Ui,
    text: &str,
    full_width: bool,
    height: f32,
) -> egui::Response {
    let mut button = egui::Button::new(
        RichText::new(text)
            .family(display_font())
            .size(12.5)
            .strong()
            .color(ACTION_INK),
    )
    .fill(ACCENT)
    .stroke(Stroke::new(
        1.0_f32,
        lerp_color(ACCENT, Color32::WHITE, 0.35),
    ))
    .corner_radius(CornerRadius::same(9));
    if full_width {
        button = button.min_size(egui::vec2(ui.available_width(), height));
    } else {
        button = button.min_size(egui::vec2(0.0, height));
    }
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() && ui.is_rect_visible(response.rect) {
        ui.painter().rect_stroke(
            response.rect.expand(1.5),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, tint_alpha(ACCENT, 70)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

pub fn danger_button(
    ui: &mut egui::Ui,
    text: &str,
    full_width: bool,
    height: f32,
) -> egui::Response {
    let mut button = egui::Button::new(
        RichText::new(text)
            .family(display_font())
            .size(12.5)
            .strong()
            .color(ACTION_INK),
    )
    .fill(RED)
    .stroke(Stroke::new(1.0_f32, lerp_color(RED, Color32::WHITE, 0.30)))
    .corner_radius(CornerRadius::same(9));
    if full_width {
        button = button.min_size(egui::vec2(ui.available_width(), height));
    } else {
        button = button.min_size(egui::vec2(0.0, height));
    }
    let response = ui
        .add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() && ui.is_rect_visible(response.rect) {
        ui.painter().rect_stroke(
            response.rect.expand(1.5),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, tint_alpha(RED, 75)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

pub fn ghost_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(11.5).color(TEXT_DIM))
            .fill(Color32::from_rgba_unmultiplied(17, 25, 35, 190))
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(8)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui.fonts(|fonts| {
        fonts.layout_no_wrap(label.to_owned(), font.clone(), ui.visuals().text_color())
    });
    let height: f32 = 22.0;
    let width = ui.available_width().min(galley.size().x + 42.0).max(120.0);
    let (rect, mut response) = ui.allocate_exact_size(
        egui::vec2(width, height.max(galley.size().y)),
        egui::Sense::click(),
    );
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let on = animated_bool(ctx, response.id.with("on"), *value, MOTION_FAST);
        let painter = ui.painter();
        // Sleek pill switch (28x16)
        let track = Rect::from_center_size(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Vec2::new(28.0, 15.0),
        );
        let fill = lerp_color(TRACK, ACCENT, on);
        painter.rect_filled(track, CornerRadius::same(8), fill);
        let knob_x = track.left() + 7.5 + on * (track.width() - 15.0);
        painter.circle_filled(Pos2::new(knob_x, track.center().y), 5.5, TEXT);
        let text_color = if *value || response.hovered() {
            TEXT
        } else {
            TEXT_DIM
        };
        painter.galley(
            Pos2::new(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
            galley,
            text_color,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    current: &mut T,
    options: &[(T, &'static str)],
) -> bool {
    let mut changed = false;
    let font = egui::FontId::proportional(11.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label)| {
            ui.fonts(|fonts| {
                fonts
                    .layout_no_wrap((*label).to_owned(), font.clone(), TEXT_DIM)
                    .size()
                    .x
            })
        })
        .collect();
    let seg_h = 23.0;
    let pad_x = 18.0;
    let total: f32 = widths.iter().sum::<f32>() + pad_x * options.len() as f32 + 4.0;
    let (rect, group) = ui.allocate_exact_size(Vec2::new(total, seg_h + 4.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return changed;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(8), INPUT);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + 2.0;
    for (index, (value, label)) in options.iter().enumerate() {
        let w = widths[index] + pad_x;
        let seg = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(w, seg_h));
        let response = ui.interact(seg, group.id.with(index), egui::Sense::click());
        let selected = *current == *value;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                *label,
            )
        });
        if response.clicked() && !selected {
            *current = *value;
            changed = true;
        }
        if selected {
            ui.painter()
                .rect_filled(seg, CornerRadius::same(6), ACCENT_SOFT);
            ui.painter().rect_stroke(
                seg,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, tint_alpha(ACCENT, 130)),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(
                seg,
                CornerRadius::same(6),
                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            );
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                seg,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            seg.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            if selected { ACCENT } else { TEXT_DIM },
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        x += w;
    }
    changed
}

pub fn picker<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    current: &mut T,
    choices: &[(T, &'static str)],
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.0).color(MUTED));
        egui::ComboBox::from_id_salt(id)
            .selected_text(
                RichText::new(
                    choices
                        .iter()
                        .find(|(v, _)| *v == *current)
                        .map(|(_, s)| *s)
                        .unwrap_or("—"),
                )
                .size(11.0),
            )
            .show_ui(ui, |ui| {
                for (value, text) in choices {
                    ui.selectable_value(current, *value, *text);
                }
            });
    });
}

// ---------------------------------------------------------------- badges & headers
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    let ink = badge_ink(color);
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(10.5), ink);
    let size = galley.size() + Vec2::new(24.0, 8.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        tint(color),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same((rect.height() / 2.0) as u8),
        Stroke::new(1.0_f32, tint_alpha(color, 95)),
        egui::StrokeKind::Inside,
    );
    let dot_center = rect.left_center() + Vec2::new(9.5, 0.0);
    painter.circle_filled(dot_center, 4.5, tint_alpha(color, 46));
    painter.circle_filled(dot_center, 2.6, color);
    painter.galley(
        rect.left_center() + Vec2::new(17.0, -galley.size().y / 2.0),
        galley,
        ink,
    );
}

pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    let ink = badge_ink(color);
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(10.0), ink);
    let size = galley.size() + Vec2::new(14.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), tint(color));
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, tint_alpha(color, 80)),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.left_top() + Vec2::new(7.0, 3.0), galley, ink);
}

pub fn mono_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let ink = badge_ink(color);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), egui::FontId::monospace(9.5), ink);
    let size = galley.size() + Vec2::new(10.0, 5.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), INPUT);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.left_top() + Vec2::new(5.0, 2.5), galley, ink);
}

pub fn legend_dot(ui: &mut egui::Ui, label: &str, color: Color32) {
    let galley = ui.fonts(|fonts| {
        fonts.layout_no_wrap(label.to_owned(), egui::FontId::proportional(10.5), TEXT_DIM)
    });
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 15.0, 16.0),
        egui::Sense::hover(),
    );
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.circle_filled(Pos2::new(rect.left() + 4.0, rect.center().y), 3.0, color);
    painter.galley(
        Pos2::new(rect.left() + 11.0, rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT_DIM,
    );
}

pub fn keycap(ui: &mut egui::Ui, text: &str) {
    let font = egui::FontId::monospace(10.0);
    let galley = ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), font, TEXT_DIM));
    let size = galley.size() + Vec2::new(14.0, 7.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), INPUT);
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, TEXT_DIM);
}

pub fn chevron(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let c = rect.center();
        let color = if response.hovered() { ACCENT } else { MUTED };
        let points = if open {
            vec![
                c + Vec2::new(-4.0, -2.0),
                c + Vec2::new(4.0, -2.0),
                c + Vec2::new(0.0, 2.6),
            ]
        } else {
            vec![
                c + Vec2::new(-2.0, -4.0),
                c + Vec2::new(2.6, 0.0),
                c + Vec2::new(-2.0, 4.0),
            ]
        };
        ui.painter()
            .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn collapsible_header(
    ui: &mut egui::Ui,
    title: &str,
    hint: Option<&str>,
    open: bool,
    right: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut toggled = false;
    ui.horizontal(|ui| {
        toggled |= chevron(ui, open).clicked();
        let title_r = ui.add(
            egui::Label::new(RichText::new(title).heading().size(14.5).color(TEXT))
                .sense(egui::Sense::click()),
        );
        toggled |= title_r.clicked();
        if let Some(hint) = hint {
            let hint_r = ui.add(
                egui::Label::new(RichText::new(hint).size(10.5).color(MUTED))
                    .sense(egui::Sense::click()),
            );
            toggled |= hint_r.clicked();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            right(ui);
        });
    });
    toggled
}

pub fn section_title(ui: &mut egui::Ui, title: &str, hint: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(title).heading().size(14.5).color(TEXT));
        if let Some(hint) = hint {
            ui.add(egui::Label::new(RichText::new(hint).size(10.5).color(MUTED)).wrap());
        }
    });
    ui.add_space(2.0);
}

pub fn empty_note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(MUTED).italics());
}

pub fn page_rule(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, HAIRLINE);
}

pub fn bar(ui: &mut egui::Ui, id: &str, fraction: f32, color: Color32, height: f32) {
    let width = ui.available_width().max(24.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let radius = CornerRadius::same((height / 2.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, INPUT);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(0.75_f32, HAIRLINE),
        egui::StrokeKind::Inside,
    );
    let fraction = animated_value(
        ui.ctx(),
        egui::Id::new(("bar", id)),
        fraction.clamp(0.0, 1.0),
        MOTION_MEDIUM,
    );
    if fraction > 0.003 {
        let fill_w = (rect.width() * fraction).max(height);
        let filled = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
        let mut mesh = egui::Mesh::default();
        let start_col = lerp_color(color, INPUT, 0.25);
        mesh.colored_vertex(filled.left_top(), start_col);
        mesh.colored_vertex(filled.left_bottom(), start_col);
        mesh.colored_vertex(filled.right_top(), color);
        mesh.colored_vertex(filled.right_bottom(), color);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.with_clip_rect(filled).add(egui::Shape::mesh(mesh));
        painter.circle_filled(
            Pos2::new(filled.right() - height * 0.5, filled.center().y),
            (height * 0.42).max(1.5),
            lerp_color(color, TEXT, 0.45),
        );
    }
}

pub fn scroll_fade(ui: &egui::Ui, viewport: Rect, color: Color32) {
    let height = 32.0_f32.min(viewport.height() * 0.3);
    if height <= 1.0 {
        return;
    }
    let bottom = viewport.bottom().min(ui.clip_rect().bottom());
    let solid = 10.0_f32.min(height * 0.35);
    ui.painter().rect_filled(
        Rect::from_min_max(
            Pos2::new(viewport.left(), bottom - solid),
            Pos2::new(viewport.right(), bottom),
        ),
        0.0,
        color,
    );
    let bottom = bottom - solid;
    let top = bottom - (height - solid);
    let clear = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    let half = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 145);
    let left = viewport.left();
    let right = viewport.right();
    let mid = top + height * 0.45;
    let mut mesh = egui::Mesh::default();
    for (y, t) in [(top, clear), (mid, half), (bottom, color)] {
        mesh.colored_vertex(Pos2::new(left, y), t);
        mesh.colored_vertex(Pos2::new(right, y), t);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh.add_triangle(2, 3, 4);
    mesh.add_triangle(2, 4, 5);
    ui.painter().add(egui::Shape::mesh(mesh));
}

// ---------------------------------------------------------------- gauges
/// Draw a 22nd-century Precision Reactor Arc Gauge with radial calibration ticks,
/// bioluminescent arc bloom, and leading-edge beacon.
pub fn circular_progress(
    ui: &mut egui::Ui,
    id: &str,
    fraction: Option<f32>,
    center_text: &str,
    sub_text: &str,
    diameter: f32,
    color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    let center = rect.center();
    let outer_tick_r = diameter * 0.48;
    let radius = diameter * 0.40;
    let thickness = (diameter * 0.075).clamp(4.0, 7.5);

    // Subtle recessed dial core
    painter.circle_filled(center, radius - thickness * 0.75, INPUT);
    painter.circle_stroke(center, radius, Stroke::new(thickness, TRACK));

    // Active arc (animated when determinate; rotating sweep when continuous/None)
    let (start_angle, sweep, lit_ratio) = match fraction {
        Some(f) => {
            let eased = animated_value(
                ui.ctx(),
                egui::Id::new(("ring", id)),
                f.clamp(0.0, 1.0),
                MOTION_MEDIUM,
            );
            // Guarantee a crisp visible ember even at 0.5–1% right after start
            let visible = if f > 0.0 { eased.max(0.025) } else { eased };
            (-TAU * 0.25, visible * TAU, visible)
        }
        None => {
            let t = ui.ctx().input(|i| i.time) as f32;
            if motion_enabled(ui.ctx()) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(60));
            }
            (-TAU * 0.25 + (t * 0.95) % TAU, TAU * 0.34, 1.0)
        }
    };

    // 24 precision calibration ticks around perimeter
    let tick_count = 24usize;
    for t_idx in 0..tick_count {
        let ratio = t_idx as f32 / tick_count as f32;
        let angle = -TAU * 0.25 + ratio * TAU;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let is_major = t_idx % 6 == 0;
        let inner = outer_tick_r - if is_major { 4.2 } else { 2.6 };
        let lit = fraction.is_some() && ratio <= lit_ratio && lit_ratio > 0.001;
        let tick_col = if lit {
            tint_alpha(color, 195)
        } else if is_major {
            BORDER
        } else {
            HAIRLINE
        };
        painter.line_segment(
            [center + dir * inner, center + dir * outer_tick_r],
            Stroke::new(if is_major { 1.4_f32 } else { 1.0_f32 }, tick_col),
        );
    }

    if sweep > 0.008 {
        let steps = ((sweep / TAU) * 56.0).ceil().clamp(8.0, 56.0) as usize;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start_angle + sweep * (i as f32 / steps as f32);
                Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect();
        // Soft bioluminescent bloom + crisp main arc
        painter.add(egui::Shape::line(
            pts.clone(),
            Stroke::new(thickness + 4.0, tint_alpha(color, 34)),
        ));
        painter.add(egui::Shape::line(
            pts.clone(),
            Stroke::new(thickness, color),
        ));
        if let Some(&tip) = pts.last() {
            painter.circle_filled(tip, thickness * 0.9, tint_alpha(color, 72));
            painter.circle_filled(tip, (thickness * 0.48).max(2.2), TEXT);
        }
    }

    let main_size = (diameter * 0.21).clamp(13.0, 22.0);
    let galley = split_metric_galley(ui, center_text, main_size, TEXT, TEXT_DIM);
    let y_off = if sub_text.is_empty() { 0.0 } else { -6.5 };
    painter.galley(
        Pos2::new(
            center.x - galley.size().x * 0.5,
            center.y + y_off - galley.size().y * 0.5,
        ),
        galley,
        TEXT,
    );
    if !sub_text.is_empty() {
        painter.text(
            Pos2::new(center.x, center.y + main_size * 0.62),
            egui::Align2::CENTER_CENTER,
            sub_text,
            egui::FontId::monospace((diameter * 0.105).clamp(9.0, 10.5)),
            MUTED,
        );
    }
}

// ---------------------------------------------------------------- liquid water-fill CPU grid
/// Adaptive CPU Core Liquid / Water-Fill Grid.
///
/// Renders each core tile with a smooth rising liquid water-fill level (`0..100%`)
/// and scales gracefully across 4-core laptops, 16–32 thread hybrid CPUs, and
/// 64–128+ thread workstations without overflowing the screen.
pub fn liquid_core_grid(ui: &mut egui::Ui, id_prefix: &str, snapshot: &Snapshot, compact: bool) {
    let cores = &snapshot.cores;
    if cores.is_empty() {
        empty_note(ui, "Waiting for logical processor usage.");
        return;
    }
    let has_core_temperature = snapshot.core_celsius.iter().any(Option::is_some);
    let description = if has_core_temperature {
        "Load by logical processor. Threads on the same physical core share its temperature."
    } else if snapshot.temperatures.iter().any(|sensor| sensor.cpu_core) {
        "Load by logical processor. Measured CPU core temperatures are listed in the sensor table."
    } else if snapshot
        .temperatures
        .iter()
        .any(|sensor| sensor.source == "ACPI")
    {
        "Load by logical processor. Motherboard ACPI zones appear under Board & Displays and Thermals."
    } else {
        "Load by logical processor. Per-core temperatures are unavailable from this provider."
    };
    ui.label(RichText::new(description).size(10.5).color(TEXT_DIM));
    ui.add_space(6.0);
    let count = cores.len();
    let width = ui.available_width().max(180.0);

    // For high-core-count workstations (>32 threads), show a Top-4 Busiest strip first
    // so hot threads jump out immediately even when the micro-tile grid is dense.
    if count > 32 {
        let mut ranked: Vec<(usize, f32)> = cores
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, load)| load.is_finite())
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("BUSIEST THREADS")
                    .size(9.5)
                    .strong()
                    .color(MUTED),
            );
            for &(idx, pct) in ranked.iter().take(4) {
                let tone = load_color(pct / 100.0);
                mono_badge(ui, &format!("LP {idx} {}", thread_load_text(pct)), tone);
            }
        });
        ui.add_space(6.0);
    }

    let (columns, tile_h, micro) = core_grid_layout(count, width, compact);

    let gap = if micro { 4.0 } else { 7.0 };
    let tile_w = ((width - gap * columns.saturating_sub(1) as f32) / columns as f32).max(28.0);
    let rows = count.div_ceil(columns);
    let render_row = |ui: &mut egui::Ui, row_idx: usize| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let start = row_idx * columns;
            let end = (start + columns).min(count);
            for (core_idx, raw_usage) in cores.iter().enumerate().take(end).skip(start) {
                let usage = raw_usage.clamp(0.0, 100.0);
                let mhz = snapshot.core_mhz.get(core_idx).copied().filter(|m| *m > 0);
                let temperature = snapshot.core_celsius.get(core_idx).copied().flatten();
                liquid_core_tile(
                    ui,
                    id_prefix,
                    core_idx,
                    usage,
                    mhz,
                    temperature,
                    Vec2::new(tile_w, tile_h),
                    micro,
                );
            }
        });
    };

    if rows > 8 {
        // Virtualize huge 64–256 thread arrays so frame time stays <1ms.
        egui::ScrollArea::vertical()
            .id_salt((id_prefix, "liquid-cores-scroll"))
            .max_height(260.0)
            .auto_shrink([false, true])
            .show_rows(ui, tile_h + gap, rows, |ui, range| {
                ui.spacing_mut().item_spacing.y = gap;
                for r in range {
                    render_row(ui, r);
                }
            });
    } else {
        ui.spacing_mut().item_spacing.y = gap;
        for r in 0..rows {
            render_row(ui, r);
        }
    }
}

fn thread_load_text(usage: f32) -> String {
    match usage {
        v if !v.is_finite() => "—".into(),
        v if v > 0.0 && v < 1.0 => "<1%".into(),
        v => format!("{v:.0}%"),
    }
}

#[allow(clippy::too_many_arguments)]
fn liquid_core_tile(
    ui: &mut egui::Ui,
    id_prefix: &str,
    index: usize,
    usage: f32,
    mhz: Option<u64>,
    temperature: Option<f32>,
    size: Vec2,
    micro: bool,
) {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let target = if usage.is_finite() {
        usage / 100.0
    } else {
        0.0
    };
    let frac = animated_value(
        ui.ctx(),
        egui::Id::new((id_prefix, "liq", index)),
        target,
        MOTION_MEDIUM,
    );
    let radius = CornerRadius::same(if micro { 5 } else { 8 });
    let painter = ui.painter();

    painter.rect_filled(rect, radius, INPUT);

    // Reserve a dry row above the gauge so the load readout keeps its contrast.
    let well = if micro {
        rect.shrink(2.0)
    } else {
        Rect::from_min_max(
            rect.left_top() + Vec2::new(5.0, 22.0),
            rect.right_bottom() - Vec2::splat(5.0),
        )
    };
    painter.rect_filled(well, CornerRadius::same(3), HAIRLINE);
    if frac > 0.005 {
        let surface = well.bottom() - well.height() * frac;
        let amplitude = ((surface - well.top()).min(well.bottom() - surface) * 0.68)
            .min(if micro { 1.4 } else { 3.4 });
        let phase = if motion_enabled(ui.ctx()) {
            frac * TAU * 1.6
        } else {
            0.0
        };
        let surface_color = load_color(frac);
        let deep_color = lerp_color(surface_color, INPUT, 0.55);
        let segments = if micro { 6 } else { 12 };
        let mut mesh = egui::Mesh::default();
        let mut crest = Vec::with_capacity(segments + 1);
        for segment in 0..=segments {
            let x = segment as f32 / segments as f32;
            let wave =
                ((TAU * x + phase).sin() * 0.74 + (2.0 * TAU * x - phase).sin() * 0.26) * amplitude;
            let point = Pos2::new(well.left() + well.width() * x, surface + wave);
            crest.push(point);
            mesh.colored_vertex(point, surface_color);
            mesh.colored_vertex(Pos2::new(point.x, well.bottom()), deep_color);
            if segment > 0 {
                let base = (segment as u32 - 1) * 2;
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 2, base + 3);
            }
        }
        let clipped = painter.with_clip_rect(well);
        clipped.add(egui::Shape::mesh(mesh));
        clipped.add(egui::Shape::line(
            crest,
            Stroke::new(1.2_f32, lerp_color(surface_color, TEXT, 0.38)),
        ));
    }

    if micro {
        let load_rect = Rect::from_center_size(rect.center(), Vec2::new(27.0, 13.0));
        painter.rect_filled(load_rect, CornerRadius::same(4), tint_alpha(INPUT, 232));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            thread_load_text(usage),
            egui::FontId::monospace(9.5),
            TEXT,
        );
    } else {
        painter.text(
            rect.left_top() + Vec2::new(6.0, 5.0),
            egui::Align2::LEFT_TOP,
            format!("LP {index}"),
            egui::FontId::monospace(10.0),
            TEXT_DIM,
        );
        painter.text(
            rect.right_top() + Vec2::new(-6.0, 4.0),
            egui::Align2::RIGHT_TOP,
            thread_load_text(usage),
            egui::FontId::monospace(12.0),
            TEXT,
        );
        if let Some(temp) = temperature {
            let badge =
                Rect::from_min_size(well.left_top() + Vec2::new(2.0, 2.0), Vec2::new(36.0, 13.0));
            painter.rect_filled(badge, CornerRadius::same(3), INPUT);
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                format!("{temp:.0} °C"),
                egui::FontId::monospace(9.0),
                TEXT,
            );
        }
    }

    // Crisp outer border (highlights on hover)
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(
            1.0_f32,
            if response.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 72)
            } else {
                BORDER
            },
        ),
        egui::StrokeKind::Inside,
    );

    response.on_hover_text(format!(
        "Logical processor {index} · {} load\nReported clock: {}\nPhysical core temperature: {}",
        if usage.is_finite() {
            format!("{usage:.1}%")
        } else {
            "unavailable".into()
        },
        mhz.map(clock_text).unwrap_or_else(|| "unavailable".into()),
        temperature
            .map(|temp| format!("{temp:.1} °C"))
            .unwrap_or_else(|| "unavailable".into()),
    ));
}

// ---------------------------------------------------------------- scalable multi-DIMM visualizer
/// Renders installed RAM slots cleanly for 0 (Unified), 1–4 (Visual DIMMs), or
/// 5–16+ (Channel Rack / Dense Table) memory configurations.
pub fn memory_slots_view(ui: &mut egui::Ui, memory: &MemoryProfile, compact: bool) {
    // Summary bar
    ui.horizontal_wrapped(|ui| {
        if let Some(total) = memory.total_bytes {
            chip(ui, &ram_size_text(total), VIOLET);
        }
        if let (Some(used), Some(total)) = (memory.slots_used, memory.slots_total) {
            chip(
                ui,
                &format!("{used} / {total} SLOTS POPULATED"),
                if used < total { ACCENT } else { GREEN },
            );
        } else if !memory.modules.is_empty() {
            chip(ui, &format!("{} MODULES", memory.modules.len()), ACCENT);
        }
        if !memory.channel_mode.is_empty() {
            chip(ui, &memory.channel_mode.to_uppercase(), CYAN);
        }
        if let Some(ecc) = memory.ecc {
            chip(
                ui,
                if ecc { "ECC ON" } else { "NON-ECC" },
                if ecc { GREEN } else { MUTED },
            );
        }
        if let Some(max) = memory.max_capacity_bytes {
            mono_badge(ui, &format!("Max {}", ram_size_text(max)), MUTED);
        }
    });
    ui.add_space(8.0);

    if memory.modules.is_empty() {
        // Unified / soldered memory card (Apple Silicon / thin laptops / Linux standard user)
        let frame = egui::Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::same(12));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                chip(ui, "UNIFIED / SOLDERED", VIOLET);
                ui.label(
                    RichText::new("No removable DIMM records exposed by the OS.")
                        .size(11.5)
                        .color(TEXT_DIM),
                );
            });
        });
        return;
    }

    let total_slots = memory
        .slots_total
        .map(|s| (s as usize).max(memory.modules.len()))
        .unwrap_or(memory.modules.len());

    if total_slots <= 4 && !compact {
        // Visual DIMM stick cards (including ghosted empty slots!)
        let cols = total_slots.clamp(1, 4);
        ui.columns(cols, |columns| {
            for (slot_idx, col) in columns.iter_mut().enumerate() {
                if let Some(m) = memory.modules.get(slot_idx) {
                    draw_dimm_card(col, m, slot_idx);
                } else {
                    draw_empty_dimm_card(col, slot_idx);
                }
            }
        });
    } else {
        // Scalable multi-DIMM rack table for 5–16+ slot workstations & servers (or compact mode)
        let frame = egui::Frame::NONE
            .fill(INPUT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::same(8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("dimm-rack-table")
                .max_height(210.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (idx, m) in memory.modules.iter().enumerate() {
                        let slot = m.display_slot(idx);
                        let cap = m
                            .size_bytes
                            .map(ram_size_text)
                            .unwrap_or_else(|| "—".into());
                        let speed = m
                            .configured_mhz
                            .or(m.speed_mhz)
                            .map(|s| format!("{s} MT/s"))
                            .unwrap_or_else(|| "—".into());
                        ui.horizontal_wrapped(|ui| {
                            mono_badge(ui, &truncate(&slot, 22), VIOLET);
                            ui.label(
                                RichText::new(cap)
                                    .monospace()
                                    .strong()
                                    .size(11.5)
                                    .color(TEXT),
                            );
                            if !m.kind.is_empty() {
                                ui.label(RichText::new(&m.kind).size(11.0).color(TEXT_DIM));
                            }
                            ui.label(RichText::new(speed).monospace().size(11.0).color(CYAN));
                            if let Some(rank) = m.rank {
                                mono_badge(ui, &format!("{rank}R"), MUTED);
                            }
                            if !m.manufacturer.is_empty() {
                                ui.label(
                                    RichText::new(truncate(&m.manufacturer, 16))
                                        .size(10.5)
                                        .color(TEXT_DIM),
                                );
                            }
                            if !m.part_number.is_empty() {
                                ui.label(
                                    RichText::new(truncate(&m.part_number, 24))
                                        .monospace()
                                        .size(10.0)
                                        .color(MUTED),
                                );
                            }
                        });
                        if idx + 1 < memory.modules.len() {
                            page_rule(ui);
                        }
                    }
                    let empty_count = total_slots.saturating_sub(memory.modules.len());
                    if empty_count > 0 {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("+ {empty_count} empty slot(s) available"))
                                .size(10.5)
                                .color(MUTED),
                        );
                    }
                });
        });
    }
}

fn draw_dimm_card(ui: &mut egui::Ui, m: &monitor_hub::specs::MemoryModule, index: usize) {
    let frame = egui::Frame::NONE
        .fill(INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Stylized DIMM PCB illustration (dark emerald/slate strip with memory IC blocks)
        let (pcb, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), egui::Sense::hover());
        if ui.is_rect_visible(pcb) {
            let p = ui.painter();
            p.rect_filled(pcb, CornerRadius::same(4), Color32::from_rgb(26, 40, 36));
            p.rect_stroke(
                pcb,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, Color32::from_rgb(44, 78, 66)),
                egui::StrokeKind::Inside,
            );
            // Draw 6 IC packages along the stick
            let chips = 6usize;
            let pad = 6.0;
            let gap = 4.0;
            let cw = ((pcb.width() - pad * 2.0 - gap * (chips - 1) as f32) / chips as f32).max(6.0);
            for c in 0..chips {
                let x = pcb.left() + pad + c as f32 * (cw + gap);
                let r = Rect::from_min_size(Pos2::new(x, pcb.top() + 5.0), Vec2::new(cw, 11.0));
                p.rect_filled(r, CornerRadius::same(2), Color32::from_rgb(46, 52, 62));
            }
            // Gold contact pins strip along bottom edge
            p.hline(
                egui::Rangef::new(pcb.left() + 6.0, pcb.right() - 6.0),
                pcb.bottom() - 2.0,
                Stroke::new(2.0_f32, Color32::from_rgb(196, 160, 72)),
            );
        }
        ui.add_space(6.0);
        let slot = truncate(&m.display_slot(index), 24);
        let cap = m
            .size_bytes
            .map(ram_size_text)
            .unwrap_or_else(|| "—".into());
        ui.horizontal(|ui| {
            ui.label(RichText::new(slot).size(11.0).strong().color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(cap)
                        .monospace()
                        .strong()
                        .size(11.5)
                        .color(VIOLET),
                );
            });
        });
        let mut line = Vec::new();
        if !m.kind.is_empty() {
            line.push(m.kind.clone());
        }
        if let Some(spd) = m.configured_mhz.or(m.speed_mhz) {
            line.push(format!("{spd} MT/s"));
        }
        if let Some(rank) = m.rank {
            line.push(format!("{rank}R"));
        }
        if !m.manufacturer.is_empty() {
            line.push(truncate(&m.manufacturer, 16));
        }
        ui.label(
            RichText::new(if line.is_empty() {
                "Installed".into()
            } else {
                line.join(" · ")
            })
            .size(10.0)
            .color(TEXT_DIM),
        );
        if !m.part_number.is_empty() {
            ui.label(
                RichText::new(format!("Model: {}", truncate(&m.part_number, 24)))
                    .monospace()
                    .size(9.5)
                    .color(CYAN),
            );
        }
        if let Some(mv) = m.configured_voltage_mv {
            ui.label(
                RichText::new(format!("{:.3} V", mv as f64 / 1000.0))
                    .monospace()
                    .size(9.5)
                    .color(MUTED),
            );
        }
    });
}

fn draw_empty_dimm_card(ui: &mut egui::Ui, index: usize) {
    let frame = egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(20, 22, 27, 160))
        .stroke(Stroke::new(1.0_f32, HAIRLINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (pcb, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), egui::Sense::hover());
        if ui.is_rect_visible(pcb) {
            ui.painter().rect_stroke(
                pcb,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, BORDER),
                egui::StrokeKind::Inside,
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!("Slot {}", index + 1))
                .size(11.0)
                .color(MUTED),
        );
        ui.label(
            RichText::new("Empty slot")
                .size(10.0)
                .italics()
                .color(MUTED),
        );
        ui.add_space(12.0);
    });
}

// ---------------------------------------------------------------- Sensor table
#[derive(Clone, Copy)]
pub struct RowView<'a> {
    pub label: &'a str,
    pub key: &'a str,
    pub source: &'a str,
    pub current: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub average: Option<f32>,
    pub unit: &'a str,
}

impl<'a> From<&'a Temperature> for RowView<'a> {
    fn from(sensor: &'a Temperature) -> Self {
        Self {
            label: &sensor.label,
            key: &sensor.key,
            source: sensor.source,
            current: sensor.celsius,
            min: sensor.min,
            max: sensor.max,
            average: sensor.average,
            unit: "°C",
        }
    }
}

impl<'a> From<&'a Fan> for RowView<'a> {
    fn from(sensor: &'a Fan) -> Self {
        Self {
            label: &sensor.label,
            key: &sensor.key,
            source: sensor.source,
            current: sensor.rpm,
            min: sensor.min,
            max: sensor.max,
            average: None,
            unit: "RPM",
        }
    }
}

impl<'a> From<&'a MetricReading> for RowView<'a> {
    fn from(sensor: &'a MetricReading) -> Self {
        Self {
            label: &sensor.label,
            key: &sensor.key,
            source: sensor.source,
            current: sensor.value,
            min: sensor.min,
            max: sensor.max,
            average: None,
            unit: sensor.unit,
        }
    }
}

pub struct SensorTableOutcome {
    pub clicked_key: Option<String>,
    pub toggled_pin: Option<String>,
}

fn format_sensor_reading(
    value: f32,
    unit: &str,
    with_unit: bool,
    temp_unit: monitor_hub::settings::TempUnit,
) -> String {
    if unit == "°C" {
        return temp_unit.format_reading(value, with_unit);
    }
    if unit == "flag" {
        let active = value >= 0.5;
        return if with_unit {
            if active {
                "1 · Active".into()
            } else {
                "0 · Clear".into()
            }
        } else if active {
            "1".into()
        } else {
            "0".into()
        };
    }
    let num = match unit {
        "V" => format!("{value:.3}"),
        "W" => format!("{value:.2}"),
        _ => format!("{value:.0}"),
    };
    if with_unit {
        format!("{num} {unit}")
    } else {
        num
    }
}

/// Hardware Sensor Table with visual Min–Current–Max range bars,
/// provenance badges (`SMC`/`ACPI`/`hwmon`/`NVAPI`/`NVML`/`NVMe`/`SMU`/`MSR`/`Super-I/O`),
/// click-to-inspect selection, and Pin-to-HUD toggles.
pub fn sensor_table(
    ui: &mut egui::Ui,
    id: &str,
    heading: &str,
    rows: &[RowView<'_>],
    selected_key: Option<&str>,
    pinned: &[String],
    pro_density: bool,
) -> SensorTableOutcome {
    let mut outcome = SensorTableOutcome {
        clicked_key: None,
        toggled_pin: None,
    };
    let temp_unit = get_temp_unit(ui.ctx());
    if !heading.is_empty() {
        ui.label(RichText::new(heading).size(10.5).strong().color(TEXT_DIM));
        ui.add_space(3.0);
    }
    ui.push_id(id, |ui| {
        let large_table = rows.len() > 18;
        let width = (ui.available_width() - if large_table { 12.0 } else { 0.0 }).max(260.0);
        let has_temps = rows.iter().any(|row| row.unit == "°C");
        let dual_temp = has_temps && temp_unit == monitor_hub::settings::TempUnit::Both;
        let show_range_bar = width >= if dual_temp { 520.0 } else { 460.0 };
        let show_minmax = width >= 270.0;
        let show_average = pro_density && width >= 286.0 && has_temps;
        let pin_w = 24.0;
        let stat_w = if width >= 430.0 { 44.0 } else { 32.0 };
        let minmax_w = if show_minmax { stat_w * 2.0 } else { 0.0 };
        let average_w = if show_average { stat_w } else { 0.0 };
        let stats_w = minmax_w + average_w;
        let bar_w = if show_range_bar { 98.0 } else { 0.0 };
        let cur_w = if dual_temp { 114.0 } else { 72.0 };

        let (header, _) = ui.allocate_exact_size(Vec2::new(width, 18.0), egui::Sense::hover());
        let right = header.right() - pin_w;
        if ui.is_rect_visible(header) {
            let painter = ui.painter();
            let font = egui::FontId::proportional(10.0);
            painter.text(
                Pos2::new(header.left() + 6.0, header.center().y),
                egui::Align2::LEFT_CENTER,
                "SENSOR",
                font.clone(),
                MUTED,
            );
            if show_minmax {
                painter.text(
                    Pos2::new(right - average_w - 4.0, header.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "MAX",
                    font.clone(),
                    MUTED,
                );
                painter.text(
                    Pos2::new(right - average_w - stat_w - 4.0, header.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "MIN",
                    font.clone(),
                    MUTED,
                );
            }
            if show_average {
                painter.text(
                    Pos2::new(right - 4.0, header.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "AVG",
                    font.clone(),
                    MUTED,
                );
            }
            if show_range_bar {
                painter.text(
                    Pos2::new(right - stats_w - bar_w * 0.5 - 6.0, header.center().y),
                    egui::Align2::CENTER_CENTER,
                    "RANGE",
                    font.clone(),
                    MUTED,
                );
            }
            painter.text(
                Pos2::new(right - stats_w - bar_w - 10.0, header.center().y),
                egui::Align2::RIGHT_CENTER,
                "CURRENT",
                font,
                MUTED,
            );
        }

        let row_h = if pro_density { 25.0 } else { 30.0 };
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut draw_row = |ui: &mut egui::Ui, index: usize| {
            let row = &rows[index];
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), egui::Sense::hover());
            if !ui.is_rect_visible(rect) {
                return;
            }
            let is_selected = selected_key == Some(row.key);
            let is_pinned = pinned.iter().any(|k| k == row.key);

            // Pin hit region on far right
            let pin_rect =
                Rect::from_min_max(Pos2::new(rect.right() - pin_w, rect.top()), rect.max);
            let label_rect =
                Rect::from_min_max(rect.min, Pos2::new(pin_rect.left(), rect.bottom()));
            let can_plot = row.unit == "°C";
            let can_pin = can_plot || row.unit == "RPM";
            let response = ui.interact(
                label_rect,
                ui.make_persistent_id((index, row.key, "plot")),
                if can_plot {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            if can_plot {
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), row.label)
                });
                if response.clicked() {
                    outcome.clicked_key = Some(row.key.to_owned());
                }
            }

            let painter = ui.painter();
            if is_selected {
                painter.rect_filled(rect, CornerRadius::same(6), tint_alpha(ACCENT, 34));
                painter.rect_filled(
                    Rect::from_min_size(
                        rect.left_top() + Vec2::new(1.0, 4.0),
                        Vec2::new(2.5, rect.height() - 8.0),
                    ),
                    CornerRadius::same(2),
                    ACCENT,
                );
            } else if response.hovered() || response.has_focus() {
                painter.rect_filled(
                    rect,
                    CornerRadius::same(6),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 11),
                );
            }

            let label_max_w = (width - pin_w - stats_w - bar_w - cur_w - 20.0).max(52.0);
            let label_galley = elided(
                ui,
                row.label,
                12.0,
                if is_selected { TEXT } else { TEXT_DIM },
                if pro_density && !row.source.is_empty() {
                    (label_max_w - 46.0).max(56.0)
                } else {
                    label_max_w
                },
            );
            let lx = rect.left() + 8.0;
            painter.galley(
                Pos2::new(lx, rect.center().y - label_galley.size().y / 2.0),
                Arc::clone(&label_galley),
                if is_selected { TEXT } else { TEXT_DIM },
            );
            if pro_density && !row.source.is_empty() && label_max_w > 110.0 {
                let badge_x = lx + label_galley.size().x + 6.0;
                let src_galley = painter.layout_no_wrap(
                    row.source.to_owned(),
                    egui::FontId::monospace(8.5),
                    MUTED,
                );
                let br = Rect::from_min_size(
                    Pos2::new(badge_x, rect.center().y - 7.0),
                    Vec2::new(src_galley.size().x + 8.0, 14.0),
                );
                if br.right() < rect.left() + label_max_w {
                    painter.rect_filled(br, CornerRadius::same(3), INPUT);
                    painter.rect_stroke(
                        br,
                        CornerRadius::same(3),
                        Stroke::new(1.0_f32, BORDER),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(
                        Pos2::new(br.left() + 4.0, br.center().y - src_galley.size().y / 2.0),
                        src_galley,
                        MUTED,
                    );
                }
            }

            let current_text = row
                .current
                .map(|v| format_sensor_reading(v, row.unit, true, temp_unit))
                .unwrap_or_else(|| "—".into());
            let current_color = match row.current {
                Some(v) if row.unit == "°C" => temperature_color(v),
                Some(v) if row.unit == "flag" => {
                    if v >= 0.5 {
                        AMBER
                    } else {
                        MUTED
                    }
                }
                Some(_) => TEXT,
                None => MUTED,
            };
            painter.text(
                Pos2::new(right - stats_w - bar_w - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                current_text,
                egui::FontId::monospace(11.5),
                current_color,
            );

            // Visual Min–Current–Max range bar
            if show_range_bar {
                let bar_rect = Rect::from_min_size(
                    Pos2::new(right - stats_w - bar_w - 4.0, rect.center().y - 3.0),
                    Vec2::new(bar_w - 8.0, 6.0),
                );
                draw_thermal_range_bar(painter, bar_rect, row.current, row.min, row.max, row.unit);
            }

            for (visible, offset, val) in [
                (show_minmax, average_w + stat_w + 4.0, row.min),
                (show_minmax, average_w + 4.0, row.max),
                (show_average, 4.0, row.average),
            ] {
                if visible {
                    painter.text(
                        Pos2::new(right - offset, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        val.map(|v| format_sensor_reading(v, row.unit, false, temp_unit))
                            .unwrap_or_else(|| "—".into()),
                        egui::FontId::monospace(10.5),
                        MUTED,
                    );
                }
            }

            if can_pin {
                let pin = ui.interact(
                    pin_rect,
                    ui.make_persistent_id((index, row.key, "pin")),
                    egui::Sense::click(),
                );
                let label = if is_pinned {
                    "Unpin from floating monitor"
                } else {
                    "Pin to floating monitor"
                };
                pin.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        ui.is_enabled(),
                        is_pinned,
                        format!("{label}: {}", row.label),
                    )
                });
                if pin.clicked() {
                    outcome.toggled_pin = Some(row.key.to_owned());
                }
                let center = pin_rect.center();
                let color = if is_pinned || pin.hovered() || pin.has_focus() {
                    ACCENT
                } else {
                    MUTED
                };
                let stroke = Stroke::new(1.2_f32, color);
                let cap = Rect::from_center_size(center - Vec2::new(0.0, 2.5), Vec2::new(5.0, 5.0));
                if is_pinned {
                    painter.rect_filled(cap, 1.0, color);
                }
                painter.rect_stroke(cap, 1.0, stroke, egui::StrokeKind::Middle);
                painter.hline(center.x - 4.0..=center.x + 4.0, center.y, stroke);
                painter.vline(center.x, center.y..=center.y + 5.0, stroke);
                pin.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(label);
            }

            if index + 1 < rows.len() {
                painter.hline(
                    egui::Rangef::new(rect.left() + 6.0, rect.right() - 6.0),
                    rect.bottom(),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 10)),
                );
            }
            if can_plot && response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            response.on_hover_ui(|ui| {
                let value = |v: Option<f32>| {
                    v.map(|v| format_sensor_reading(v, row.unit, true, temp_unit))
                        .unwrap_or_else(|| "Unavailable".into())
                };
                ui.label(format!(
                    "{} ({})\n{}\nCurrent {} · Min {} · Max {} · Avg {}",
                    row.label,
                    row.source,
                    row.key,
                    value(row.current),
                    value(row.min),
                    value(row.max),
                    value(row.average)
                ));
            });
        };
        if large_table {
            egui::ScrollArea::vertical()
                .id_salt("rows")
                .max_height(row_h * 12.0)
                .show_rows(ui, row_h, rows.len(), |ui, visible| {
                    for i in visible {
                        draw_row(ui, i);
                    }
                });
        } else {
            for i in 0..rows.len() {
                draw_row(ui, i);
            }
        }
    });
    outcome
}

fn draw_thermal_range_bar(
    painter: &egui::Painter,
    rect: Rect,
    current: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    unit: &str,
) {
    painter.rect_filled(rect, CornerRadius::same(3), TRACK);
    let is_temp = unit == "°C";
    let is_pct = unit == "%";
    let is_flag = unit == "flag";
    let (scale_lo, scale_hi) = match unit {
        "°C" => (20.0_f32, 105.0_f32),
        "%" => (0.0_f32, 100.0_f32),
        "V" => (0.0_f32, 15.0_f32),
        "W" => (0.0_f32, 450.0_f32),
        "MHz" => (0.0_f32, 6000.0_f32),
        "flag" => (0.0_f32, 1.0_f32),
        _ => (0.0_f32, 5000.0_f32),
    };
    let norm = |v: f32| ((v - scale_lo) / (scale_hi - scale_lo)).clamp(0.0, 1.0);

    // Draw observed session min..max band
    if let (Some(lo), Some(hi)) = (min, max) {
        let x0 = rect.left() + rect.width() * norm(lo);
        let x1 = (rect.left() + rect.width() * norm(hi)).max(x0 + 4.0);
        let span = Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom()));
        let c_lo = if is_temp {
            temperature_color(lo)
        } else if is_pct {
            load_color(lo / 100.0)
        } else if is_flag {
            if lo >= 0.5 {
                AMBER
            } else {
                GREEN
            }
        } else {
            ACCENT
        };
        let c_hi = if is_temp {
            temperature_color(hi)
        } else if is_pct {
            load_color(hi / 100.0)
        } else if is_flag {
            if hi >= 0.5 {
                AMBER
            } else {
                GREEN
            }
        } else {
            CYAN
        };
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(span.left_top(), c_lo);
        mesh.colored_vertex(span.left_bottom(), c_lo);
        mesh.colored_vertex(span.right_top(), c_hi);
        mesh.colored_vertex(span.right_bottom(), c_hi);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(mesh));
    }
    // Crisp white current-value marker dot
    if let Some(cur) = current {
        let cx = rect.left() + rect.width() * norm(cur);
        painter.circle_filled(Pos2::new(cx, rect.center().y), 3.4, TEXT);
    }
}

// ---------------------------------------------------------------- spec & virtualized tables
pub fn spec_row(
    rows: &mut Vec<(String, String)>,
    label: impl Into<String>,
    value: impl Into<String>,
) {
    let value = value.into();
    if !value.trim().is_empty() {
        rows.push((label.into(), value));
    }
}

pub fn spec_grid(ui: &mut egui::Ui, id: &str, rows: &[(String, String)]) {
    if rows.is_empty() {
        return;
    }
    ui.push_id(id, |ui| {
        let width = ui.available_width();
        let label_w = rows
            .iter()
            .map(|(label, _)| {
                ui.fonts(|fonts| {
                    fonts
                        .layout_no_wrap(label.clone(), egui::FontId::proportional(11.5), MUTED)
                        .size()
                        .x
                })
            })
            .fold(0.0_f32, f32::max)
            .max(120.0)
            .min(width * 0.46)
            + 20.0;
        let row_h = 23.0;
        for (index, (label, value)) in rows.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), egui::Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let painter = ui.painter();
            if index % 2 == 1 {
                painter.rect_filled(
                    rect.expand2(Vec2::new(6.0, 0.5)),
                    CornerRadius::same(6),
                    STRIPE,
                );
            }
            let label_galley = elided(ui, label, 11.5, MUTED, label_w - 22.0);
            painter.galley(
                Pos2::new(
                    rect.left() + 6.0,
                    rect.center().y - label_galley.size().y / 2.0,
                ),
                label_galley,
                MUTED,
            );
            let value_galley = elided(ui, value, 11.5, TEXT_DIM, width - label_w - 6.0);
            painter.galley(
                Pos2::new(
                    rect.left() + label_w,
                    rect.center().y - value_galley.size().y / 2.0,
                ),
                value_galley,
                TEXT_DIM,
            );
        }
    });
}

/// Virtualized driver store table (`ScrollArea::show_rows`) for instant 60fps scrolling.
pub fn driver_table(ui: &mut egui::Ui, drivers: &[&DriverSpec]) {
    let width = ui.available_width();
    let class_w = 114.0;
    let version_w = 112.0;
    let sign_w = 82.0;
    let name_w = (width - class_w - version_w - sign_w).max(140.0);
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), egui::Sense::hover());
    if ui.is_rect_visible(header) {
        let painter = ui.painter();
        let font = egui::FontId::proportional(9.5);
        for (x, text) in [
            (header.left() + 8.0, "DRIVER"),
            (header.left() + name_w, "CLASS"),
            (header.left() + name_w + class_w, "VERSION"),
            (header.right() - sign_w + 8.0, "SIGNATURE"),
        ] {
            painter.text(
                Pos2::new(x, header.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                font.clone(),
                MUTED,
            );
        }
        painter.hline(
            header.x_range(),
            header.bottom() - 0.5,
            Stroke::new(1.0_f32, HAIRLINE),
        );
    }
    egui::ScrollArea::vertical()
        .id_salt("virtual-driver-table")
        .max_height(420.0)
        .auto_shrink([false, true])
        .show_rows(ui, 40.0, drivers.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in range {
                let driver = drivers[index];
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, 40.0), egui::Sense::hover());
                let painter = ui.painter();
                if response.hovered() {
                    painter.rect_filled(
                        rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                    );
                } else if index % 2 == 1 {
                    painter.rect_filled(rect, CornerRadius::same(6), STRIPE);
                }
                let name = elided(ui, &driver.name, 11.5, TEXT, name_w - 18.0);
                painter.galley(Pos2::new(rect.left() + 8.0, rect.top() + 6.0), name, TEXT);
                let mut meta = Vec::new();
                if !driver.provider.is_empty() {
                    meta.push(driver.provider.as_str());
                }
                if !driver.date.is_empty() {
                    meta.push(driver.date.as_str());
                }
                let meta_g = elided(ui, &meta.join(" · "), 10.0, MUTED, name_w - 18.0);
                painter.galley(
                    Pos2::new(rect.left() + 8.0, rect.top() + 23.0),
                    meta_g,
                    MUTED,
                );
                painter.text(
                    Pos2::new(rect.left() + name_w, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    driver_class_label(&driver.class_name),
                    egui::FontId::proportional(11.0),
                    TEXT_DIM,
                );
                painter.text(
                    Pos2::new(rect.left() + name_w + class_w, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    if driver.version.is_empty() {
                        "—"
                    } else {
                        &driver.version
                    },
                    egui::FontId::monospace(10.5),
                    TEXT_DIM,
                );
                if let Some(signed) = driver.signed {
                    let (lbl, col) = if signed {
                        ("SIGNED", GREEN)
                    } else {
                        ("UNSIGNED", AMBER)
                    };
                    let g = ui.fonts(|f| {
                        f.layout_no_wrap(lbl.to_owned(), egui::FontId::proportional(9.5), col)
                    });
                    let cr = Rect::from_min_size(
                        Pos2::new(
                            rect.left() + name_w + class_w + version_w,
                            rect.center().y - 8.0,
                        ),
                        g.size() + Vec2::new(12.0, 6.0),
                    );
                    painter.rect_filled(cr, CornerRadius::same(5), tint(col));
                    painter.galley(cr.min + Vec2::new(6.0, 3.0), g, col);
                }
            }
        });
}

/// Virtualized live process table (`ScrollArea::show_rows`) handling 500+ processes effortlessly.
pub fn process_table(ui: &mut egui::Ui, processes: &[&Process]) {
    let width = ui.available_width();
    let pid_w = 72.0;
    let cpu_w = 72.0;
    let mem_w = 90.0;
    let name_w = (width - pid_w - cpu_w - mem_w).max(110.0);
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), egui::Sense::hover());
    if ui.is_rect_visible(header) {
        let painter = ui.painter();
        let font = egui::FontId::proportional(9.5);
        painter.text(
            Pos2::new(header.left() + 8.0, header.center().y),
            egui::Align2::LEFT_CENTER,
            "PROCESS",
            font.clone(),
            MUTED,
        );
        painter.text(
            Pos2::new(header.left() + name_w + pid_w - 8.0, header.center().y),
            egui::Align2::RIGHT_CENTER,
            "PID",
            font.clone(),
            MUTED,
        );
        painter.text(
            Pos2::new(
                header.left() + name_w + pid_w + cpu_w - 8.0,
                header.center().y,
            ),
            egui::Align2::RIGHT_CENTER,
            "CPU",
            font.clone(),
            MUTED,
        );
        painter.text(
            Pos2::new(header.right() - 8.0, header.center().y),
            egui::Align2::RIGHT_CENTER,
            "MEMORY",
            font,
            MUTED,
        );
        painter.hline(
            header.x_range(),
            header.bottom() - 0.5,
            Stroke::new(1.0_f32, HAIRLINE),
        );
    }
    egui::ScrollArea::vertical()
        .id_salt("virtual-process-table")
        .max_height(440.0)
        .auto_shrink([false, true])
        .show_rows(ui, 26.0, processes.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in range {
                let process = processes[index];
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, 26.0), egui::Sense::hover());
                let painter = ui.painter();
                if response.hovered() {
                    painter.rect_filled(
                        rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                    );
                } else if index % 2 == 1 {
                    painter.rect_filled(rect, CornerRadius::same(6), STRIPE);
                }
                let name = elided(ui, &process.name, 11.5, TEXT_DIM, name_w - 14.0);
                painter.galley(
                    Pos2::new(rect.left() + 8.0, rect.center().y - name.size().y / 2.0),
                    name,
                    TEXT_DIM,
                );
                painter.text(
                    Pos2::new(rect.left() + name_w + pid_w - 8.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    process.pid.to_string(),
                    egui::FontId::monospace(10.5),
                    MUTED,
                );
                let cpu_text = if process.cpu_usage.is_finite() {
                    format!("{:.1}%", process.cpu_usage)
                } else {
                    "—".into()
                };
                painter.text(
                    Pos2::new(rect.left() + name_w + pid_w + cpu_w - 8.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    cpu_text,
                    egui::FontId::monospace(10.5),
                    if process.cpu_usage > 50.0 {
                        AMBER
                    } else {
                        TEXT_DIM
                    },
                );
                painter.text(
                    Pos2::new(rect.right() - 8.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    format!("{:.1} MiB", process.memory as f64 / 1_048_576.0),
                    egui::FontId::monospace(10.5),
                    MUTED,
                );
            }
        });
}

// ---------------------------------------------------------------- stress & telemetry charts
pub fn hottest_reading(snapshot: &Snapshot) -> Option<(&Temperature, f32)> {
    snapshot
        .temperatures
        .iter()
        .filter_map(|sensor| {
            sensor
                .celsius
                .filter(|t| t.is_finite())
                .map(|t| (sensor, t))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

pub fn hottest_sample(sample: &Sample) -> Option<f64> {
    sample
        .temperatures
        .iter()
        .filter_map(|(_, value)| *value)
        .filter(|v| v.is_finite())
        .max_by(f64::total_cmp)
}

/// Draw retained samples at their collection times. Missing values and long pauses break both the line and its fill.
#[cfg(test)]
pub fn history_trace(
    painter: &egui::Painter,
    rect: Rect,
    history: &History,
    gap: std::time::Duration,
    (low, high): (f64, f64),
    color: Color32,
    read: fn(&Sample) -> Option<f64>,
) {
    let mut samples = history.samples();
    let Some(first) = samples.next() else { return };
    let last = samples.last().unwrap_or(first);
    let span = last.at.duration_since(first.at).as_secs_f64();
    let mut previous: Option<(std::time::Instant, egui::Pos2)> = None;
    let mut fill = egui::Mesh::default();
    let fill_layer = painter.add(egui::Shape::Noop);
    let baseline = tint_alpha(color, 3);
    let tint = tint_alpha(color, 84);
    for sample in history.samples() {
        let value = read(sample);
        let Some(value) = value.filter(|v| v.is_finite()) else {
            previous = None;
            continue;
        };
        let x = if span > 0.0 {
            sample.at.duration_since(first.at).as_secs_f64() / span
        } else {
            1.0
        };
        let point = egui::pos2(
            rect.left() + rect.width() * x as f32,
            rect.bottom() - rect.height() * ((value - low) / (high - low)).clamp(0.0, 1.0) as f32,
        );
        if let Some((_, prev)) = previous.filter(|(at, _)| sample.at.duration_since(*at) < gap) {
            let base = fill.vertices.len() as u32;
            fill.colored_vertex(prev, tint);
            fill.colored_vertex(point, tint);
            fill.colored_vertex(egui::pos2(prev.x, rect.bottom()), baseline);
            fill.colored_vertex(egui::pos2(point.x, rect.bottom()), baseline);
            fill.add_triangle(base, base + 1, base + 2);
            fill.add_triangle(base + 1, base + 3, base + 2);
            painter.line_segment([prev, point], egui::Stroke::new(1.8_f32, color));
        } else {
            painter.circle_filled(point, 1.3, color);
        }
        if sample.at == last.at {
            painter.circle_filled(point, 5.5, tint_alpha(color, 48));
            painter.circle_filled(point, 2.5, color);
        }
        previous = Some((sample.at, point));
    }
    if !fill.indices.is_empty() {
        painter.set(fill_layer, egui::Shape::mesh(fill));
    }
}

/// Evaluate a clamped Catmull-Rom spline point so telemetry curves flow smoothly
/// without ever overshooting physical bounds (e.g. 0..100%).
fn catmull_rom_pos(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32, y_bounds: (f32, f32)) -> Pos2 {
    let t2 = t * t;
    let t3 = t2 * t;
    let x = 0.5
        * ((2.0 * p1.x)
            + (-p0.x + p2.x) * t
            + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
            + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
    let y = 0.5
        * ((2.0 * p1.y)
            + (-p0.y + p2.y) * t
            + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
            + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
    Pos2::new(x.clamp(p1.x, p2.x), y.clamp(y_bounds.0, y_bounds.1))
}

/// Smooth Catmull-Rom spline telemetry renderer with gap-honest breaks, 2-stop
/// bioluminescent vertical gradient mesh, soft outer bloom, and live pulse beacon.
#[allow(clippy::too_many_arguments)]
pub fn smooth_history_trace(
    painter: &egui::Painter,
    rect: Rect,
    history: &History,
    gap: std::time::Duration,
    (low, high): (f64, f64),
    color: Color32,
    fill_alpha: u8,
    read: &dyn Fn(&Sample) -> Option<f64>,
) {
    let mut samples = history.samples();
    let Some(first) = samples.next() else { return };
    let last = samples.last().unwrap_or(first);
    let span = last.at.duration_since(first.at).as_secs_f64();
    let denom = (high - low).max(1e-6);

    // Partition into gap-honest contiguous runs
    let mut segments: Vec<Vec<Pos2>> = Vec::new();
    let mut current_seg: Vec<Pos2> = Vec::new();
    let mut prev_at: Option<std::time::Instant> = None;
    let mut last_live_pt: Option<Pos2> = None;

    for sample in history.samples() {
        let Some(value) = read(sample).filter(|v| v.is_finite()) else {
            if !current_seg.is_empty() {
                segments.push(std::mem::take(&mut current_seg));
            }
            prev_at = None;
            continue;
        };
        if let Some(at) = prev_at {
            if sample.at.duration_since(at) >= gap && !current_seg.is_empty() {
                segments.push(std::mem::take(&mut current_seg));
            }
        }
        let x = if span > 0.0 {
            (sample.at.duration_since(first.at).as_secs_f64() / span) as f32
        } else {
            1.0
        };
        let norm_y = ((value - low) / denom).clamp(0.0, 1.0) as f32;
        let pt = Pos2::new(
            rect.left() + rect.width() * x,
            rect.bottom() - rect.height() * norm_y,
        );
        if sample.at == last.at {
            last_live_pt = Some(pt);
        }
        current_seg.push(pt);
        prev_at = Some(sample.at);
    }
    if !current_seg.is_empty() {
        segments.push(current_seg);
    }

    let clipped = painter.with_clip_rect(rect.expand2(Vec2::new(4.0, 4.0)));
    let top_tint = tint_alpha(color, fill_alpha);
    let mid_tint = tint_alpha(color, fill_alpha / 4);
    let clear_tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    let y_bounds = (rect.top(), rect.bottom());

    for seg in segments {
        if seg.len() == 1 {
            clipped.circle_filled(seg[0], 1.8, color);
            continue;
        }
        // Subdivide with Catmull-Rom for silky-smooth curves
        let substeps = if rect.width() >= 220.0 { 4 } else { 2 };
        let mut curve = Vec::with_capacity((seg.len() - 1) * substeps + 1);
        for i in 0..seg.len() - 1 {
            let p0 = if i == 0 { seg[0] } else { seg[i - 1] };
            let p1 = seg[i];
            let p2 = seg[i + 1];
            let p3 = if i + 2 < seg.len() {
                seg[i + 2]
            } else {
                seg[i + 1]
            };
            for s in 0..substeps {
                curve.push(catmull_rom_pos(
                    p0,
                    p1,
                    p2,
                    p3,
                    s as f32 / substeps as f32,
                    y_bounds,
                ));
            }
        }
        if let Some(&end) = seg.last() {
            curve.push(end);
        }

        if fill_alpha > 0 && curve.len() >= 2 {
            let mut mesh = egui::Mesh::default();
            for (idx, &pt) in curve.iter().enumerate() {
                let mid_y = pt.y + (rect.bottom() - pt.y) * 0.58;
                mesh.colored_vertex(pt, top_tint);
                mesh.colored_vertex(Pos2::new(pt.x, mid_y), mid_tint);
                mesh.colored_vertex(Pos2::new(pt.x, rect.bottom()), clear_tint);
                if idx > 0 {
                    let b = ((idx - 1) * 3) as u32;
                    mesh.add_triangle(b, b + 1, b + 3);
                    mesh.add_triangle(b + 1, b + 4, b + 3);
                    mesh.add_triangle(b + 1, b + 2, b + 4);
                    mesh.add_triangle(b + 2, b + 5, b + 4);
                }
            }
            clipped.add(egui::Shape::mesh(mesh));
        }

        // Subtle outer bloom + crisp anti-aliased stroke
        clipped.add(egui::Shape::line(
            curve.clone(),
            Stroke::new(3.8_f32, tint_alpha(color, 26)),
        ));
        clipped.add(egui::Shape::line(curve, Stroke::new(1.85_f32, color)));
    }

    if let Some(live_pt) = last_live_pt {
        painter.circle_filled(live_pt, 6.5, tint_alpha(color, 44));
        painter.circle_filled(live_pt, 3.2, color);
        painter.circle_filled(live_pt, 1.4, TEXT);
    }
}

pub struct TelemetrySeries<'a> {
    pub name: &'a str,
    pub color: Color32,
    pub fill_alpha: u8,
    pub read: &'a dyn Fn(&Sample) -> Option<f64>,
}

/// Interactive 22nd-century Optical Telemetry Canvas with non-colliding scale
/// tags, optional dashed threshold line, Catmull-Rom curves, and hover crosshair
/// scrubbing.
#[allow(clippy::too_many_arguments)]
pub fn telemetry_canvas(
    ui: &mut egui::Ui,
    id: &str,
    height: f32,
    history: &History,
    gap: std::time::Duration,
    bounds: (f64, f64),
    unit: &str,
    threshold: Option<(f64, Color32)>,
    series: &[TelemetrySeries<'_>],
) {
    let width = ui.available_width().max(80.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let _ = id;
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), INPUT);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    paint_specular_rim(
        painter,
        rect,
        10.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 12),
    );

    let (low, high) = (bounds.0, bounds.1.max(bounds.0 + 1.0));
    let pad_l = 10.0;
    let pad_r = 44.0;
    let pad_t = 10.0;
    let pad_b = 10.0;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + pad_l, rect.top() + pad_t),
        Pos2::new(
            (rect.right() - pad_r).max(rect.left() + 24.0),
            rect.bottom() - pad_b,
        ),
    );

    // Subtle horizontal calibration lines + right-aligned non-overlapping scale labels
    let mid = (low + high) * 0.5;
    for (frac, val) in [(0.0_f32, high), (0.5_f32, mid), (1.0_f32, low)] {
        let y = plot.top() + frac * plot.height();
        painter.hline(plot.x_range(), y, Stroke::new(0.8_f32, HAIRLINE));
        painter.text(
            Pos2::new(rect.right() - 7.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{val:.0}{unit}"),
            egui::FontId::monospace(9.5),
            MUTED,
        );
    }

    // Optional dashed threshold line (e.g. thermal advisory limit)
    if let Some((lim, lim_col)) = threshold {
        if lim >= low && lim <= high {
            let ly = plot.bottom() - plot.height() * ((lim - low) / (high - low)) as f32;
            let mut x = plot.left();
            while x < plot.right() {
                let x2 = (x + 6.0).min(plot.right());
                painter.line_segment(
                    [Pos2::new(x, ly), Pos2::new(x2, ly)],
                    Stroke::new(1.2_f32, tint_alpha(lim_col, 190)),
                );
                x += 11.0;
            }
        }
    }

    for s in series {
        smooth_history_trace(
            painter,
            plot,
            history,
            gap,
            (low, high),
            s.color,
            s.fill_alpha,
            s.read,
        );
    }

    // Interactive hover crosshair & optical readout pill
    if let Some(pointer) = response.hover_pos().filter(|p| rect.contains(*p)) {
        let samples: Vec<&Sample> = history.samples().collect();
        if let (Some(&first), Some(&last)) = (samples.first(), samples.last()) {
            let span = last.at.duration_since(first.at).as_secs_f64();
            let target_x = ((pointer.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
            let nearest = samples.iter().copied().min_by(|a, b| {
                let xa = if span > 0.0 {
                    (a.at.duration_since(first.at).as_secs_f64() / span) as f32
                } else {
                    1.0
                };
                let xb = if span > 0.0 {
                    (b.at.duration_since(first.at).as_secs_f64() / span) as f32
                } else {
                    1.0
                };
                (xa - target_x).abs().total_cmp(&(xb - target_x).abs())
            });

            if let Some(sample) = nearest {
                let sx = if span > 0.0 {
                    plot.left()
                        + plot.width()
                            * (sample.at.duration_since(first.at).as_secs_f64() / span) as f32
                } else {
                    plot.right()
                };
                painter.vline(
                    sx,
                    plot.y_range(),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 65)),
                );
                let age_s = last.at.duration_since(sample.at).as_secs_f32();
                let mut parts = vec![if age_s < 0.15 {
                    "now".to_owned()
                } else {
                    format!("-{age_s:.1}s")
                }];
                for s in series {
                    if let Some(v) = (s.read)(sample).filter(|v| v.is_finite()) {
                        let sy = plot.bottom()
                            - plot.height() * ((v - low) / (high - low)).clamp(0.0, 1.0) as f32;
                        painter.circle_filled(Pos2::new(sx, sy), 4.0, s.color);
                        painter.circle_filled(Pos2::new(sx, sy), 1.8, TEXT);
                        if series.len() > 1 && !s.name.is_empty() {
                            parts.push(format!("{} {v:.1}{unit}", s.name));
                        } else {
                            parts.push(format!("{v:.1}{unit}"));
                        }
                    }
                }
                if parts.len() > 1 {
                    let tip_text = parts.join("  ·  ");
                    let galley = painter.layout(
                        tip_text,
                        egui::FontId::monospace(10.0),
                        TEXT,
                        rect.width() - 26.0,
                    );
                    let tip_size = galley.size() + Vec2::new(14.0, 8.0);
                    let left = rect.left() + 6.0;
                    let tip_x = (sx - tip_size.x * 0.5)
                        .clamp(left, (rect.right() - tip_size.x - 6.0).max(left));
                    let tip_rect =
                        Rect::from_min_size(Pos2::new(tip_x, rect.top() + 6.0), tip_size);
                    painter.rect_filled(
                        tip_rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(13, 19, 27, 238),
                    );
                    painter.rect_stroke(
                        tip_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, BORDER),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(tip_rect.min + Vec2::new(7.0, 4.0), galley, TEXT);
                }
            }
        }
    }
}

pub fn mini_temperature_graph(
    ui: &mut egui::Ui,
    history: &History,
    gap: std::time::Duration,
    limit_c: Option<f32>,
    height: f32,
) {
    let values: Vec<f64> = history.samples().filter_map(hottest_sample).collect();
    if values.is_empty() {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            egui::Sense::hover(),
        );
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            painter.rect_filled(rect, CornerRadius::same(10), INPUT);
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0_f32, BORDER),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Waiting for temperature telemetry…",
                egui::FontId::proportional(10.5),
                MUTED,
            );
        }
        return;
    }
    let mut min = values
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .min(30.0);
    let mut max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if let Some(lim) = limit_c {
        max = max.max(lim as f64 + 6.0);
    }
    if (max - min) < 12.0 {
        min = (min - 5.0).max(0.0);
        max += 7.0;
    }
    telemetry_canvas(
        ui,
        "mini-temp-canvas",
        height,
        history,
        gap,
        (min.floor(), max.ceil()),
        "°",
        limit_c.map(|lim| (f64::from(lim), AMBER)),
        &[TelemetrySeries {
            name: "Peak",
            color: CYAN,
            fill_alpha: 68,
            read: &hottest_sample,
        }],
    );
}

pub fn error_details(ui: &mut egui::Ui, errors: &[ErrorDetail], total: u64) {
    if errors.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new(format!("MISMATCHES ({total} total)"))
            .size(9.5)
            .strong()
            .color(RED),
    );
    ui.add_space(3.0);
    for error in errors {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&error.location)
                    .monospace()
                    .size(10.0)
                    .color(TEXT_DIM),
            );
            ui.label(
                RichText::new(format!("exp {} / got {}", error.expected, error.actual))
                    .monospace()
                    .size(10.0)
                    .color(MUTED),
            );
        });
    }
    if total > errors.len() as u64 {
        ui.weak(format!("+ {} more not shown", total - errors.len() as u64));
    }
}

pub fn comparison_row(ui: &mut egui::Ui, label: &str, a: &str, b: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.5).color(MUTED));
        ui.add_space(4.0);
        ui.label(RichText::new(a).monospace().size(11.0).strong().color(TEXT));
        ui.add_space(8.0);
        ui.label(RichText::new("vs").size(9.5).color(MUTED));
        ui.add_space(8.0);
        ui.label(RichText::new(b).monospace().size(11.0).strong().color(TEXT));
    });
}

pub fn config_summary(config: &Config) -> String {
    let mode = match config.run_mode {
        RunMode::Timed => monitor_hub::stress::format_duration(config.seconds),
        RunMode::Continuous => "continuous".into(),
        RunMode::Passes => format!("{} passes", config.target_passes),
    };
    match config.kind {
        Kind::Cpu => format!(
            "{} workers · {} · {mode}",
            config.workers,
            config.cpu_workload.label()
        ),
        Kind::Gpu => format!(
            "GPU {} · {} · {mode}",
            config.gpu_adapter.as_deref().unwrap_or("not selected"),
            config.gpu_intensity.label()
        ),
        Kind::Memory => format!(
            "{} MiB · {} · {mode}",
            config.mib,
            config.mem_pattern.label()
        ),
        Kind::Disk => format!(
            "{} MiB file ({} MiB cap) · {mode}",
            config.mib, config.disk_write_limit_mib
        ),
        Kind::Combined => format!("{} workers + {} MiB · {mode}", config.workers, config.mib),
    }
}

pub fn sensor_unavailable_note() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "This firmware reported no ACPI thermal zone. Windows exposes temperature only through ACPI thermal zones without a kernel driver."
    }
    #[cfg(target_os = "macos")]
    {
        "No AppleSMC sensor provider responded on this Mac. Usage, memory, storage and inventory still work."
    }
    #[cfg(target_os = "linux")]
    {
        "No /sys/class/hwmon temperature sensor was exposed by the kernel on this host."
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "No sensor provider is available on this platform."
    }
}

// ---------------------------------------------------------------- vector icons
pub fn draw_workspace_icon(painter: &egui::Painter, center: Pos2, ws: Workspace, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let faint = Stroke::new(1.1_f32, tint_alpha(color, 145));
    match ws {
        Workspace::Monitor => {
            // Pulse / telemetry waveform inside a clean frame
            let r = Rect::from_center_size(center, Vec2::new(16.0, 14.0));
            painter.rect_stroke(r, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
            let pts = vec![
                center + Vec2::new(-5.5, 1.0),
                center + Vec2::new(-2.5, 1.0),
                center + Vec2::new(-1.0, -3.5),
                center + Vec2::new(1.2, 3.5),
                center + Vec2::new(2.8, 0.0),
                center + Vec2::new(5.5, 0.0),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Workspace::Hardware => {
            // Processor chip icon
            let r = Rect::from_center_size(center, Vec2::new(12.0, 12.0));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::new(4.5, 4.5)),
                CornerRadius::same(1),
                color,
            );
            for d in [-3.5, 0.0, 3.5] {
                painter.line_segment(
                    [center + Vec2::new(d, -8.5), center + Vec2::new(d, -6.2)],
                    faint,
                );
                painter.line_segment(
                    [center + Vec2::new(d, 6.2), center + Vec2::new(d, 8.5)],
                    faint,
                );
                painter.line_segment(
                    [center + Vec2::new(-8.5, d), center + Vec2::new(-6.2, d)],
                    faint,
                );
                painter.line_segment(
                    [center + Vec2::new(6.2, d), center + Vec2::new(8.5, d)],
                    faint,
                );
            }
        }
        Workspace::Stress => {
            // Speedometer / stability gauge icon
            painter.circle_stroke(center, 7.5, stroke);
            painter.line_segment([center, center + Vec2::new(4.2, -3.8)], stroke);
            painter.circle_filled(center, 1.8, color);
        }
        Workspace::Diagnostics => {
            // Document / report lines icon
            let r = Rect::from_center_size(center, Vec2::new(13.0, 15.0));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            for dy in [-3.2, 0.0, 3.2] {
                painter.line_segment(
                    [center + Vec2::new(-3.5, dy), center + Vec2::new(3.5, dy)],
                    faint,
                );
            }
        }
    }
}

pub fn draw_nav_icon(painter: &egui::Painter, center: Pos2, page: Page, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let faint = Stroke::new(1.0_f32, tint_alpha(color, 130));
    let line = |a: Pos2, b: Pos2, s: Stroke| painter.line_segment([a, b], s);
    let box_rect = Rect::from_center_size(center, Vec2::new(12.0, 12.0));
    match page {
        Page::Overview => {
            for (dx, dy) in [(-2.8, -2.8), (2.8, -2.8), (-2.8, 2.8), (2.8, 2.8)] {
                painter.rect_filled(
                    Rect::from_center_size(center + Vec2::new(dx, dy), Vec2::new(4.0, 4.0)),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Page::Cpu => {
            painter.rect_stroke(
                box_rect.shrink(0.5),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(5.0, 5.0)),
                CornerRadius::same(1),
                faint,
                egui::StrokeKind::Inside,
            );
        }
        Page::Gpu => {
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.circle_stroke(center, 3.0, faint);
        }
        Page::Memory => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(14.0, 8.0)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            for dx in [-3.5, 0.0, 3.5] {
                line(
                    center + Vec2::new(dx, 4.0),
                    center + Vec2::new(dx, 6.2),
                    faint,
                );
            }
        }
        Page::Storage => {
            for dy in [-3.5, 0.0, 3.5] {
                painter.rect_stroke(
                    Rect::from_center_size(center + Vec2::new(0.0, dy), Vec2::new(13.0, 2.8)),
                    CornerRadius::same(1),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Page::Thermal => {
            line(
                center + Vec2::new(-1.5, -6.5),
                center + Vec2::new(-1.5, 1.5),
                stroke,
            );
            painter.circle_filled(center + Vec2::new(-1.5, 3.5), 2.8, color);
            line(
                center + Vec2::new(2.0, -3.5),
                center + Vec2::new(4.5, -3.5),
                faint,
            );
            line(
                center + Vec2::new(2.0, 0.0),
                center + Vec2::new(4.5, 0.0),
                faint,
            );
        }
        Page::Motherboard => {
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(-2.5, -2.5), Vec2::new(3.0, 3.0)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(2.5, 2.5), Vec2::new(3.0, 3.0)),
                CornerRadius::same(1),
                color,
            );
        }
        Page::Drivers => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(8.5, 8.5)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            for dy in [-3.0, 3.0] {
                line(
                    center + Vec2::new(-6.5, dy),
                    center + Vec2::new(-4.5, dy),
                    faint,
                );
                line(
                    center + Vec2::new(4.5, dy),
                    center + Vec2::new(6.5, dy),
                    faint,
                );
            }
        }
        Page::Network => {
            painter.circle_filled(center, 1.6, color);
            painter.circle_stroke(center, 4.2, faint);
            painter.circle_stroke(center, 6.8, faint);
        }
        Page::Bluetooth => {
            for (a, b) in [
                (Vec2::new(-1.5, -5.5), Vec2::new(-1.5, 5.5)),
                (Vec2::new(-1.5, -5.5), Vec2::new(3.0, -1.0)),
                (Vec2::new(-1.5, 0.0), Vec2::new(3.0, -4.5)),
                (Vec2::new(-1.5, 0.0), Vec2::new(3.0, 4.5)),
                (Vec2::new(-1.5, 5.5), Vec2::new(3.0, 1.0)),
            ] {
                line(center + a, center + b, stroke);
            }
        }
        Page::Details => {
            painter.circle_stroke(center, 6.0, stroke);
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "i",
                egui::FontId::proportional(9.5),
                color,
            );
        }
        Page::Processes => {
            for dy in [-3.5, 0.0, 3.5] {
                painter.circle_filled(center + Vec2::new(-3.8, dy), 1.3, color);
                line(
                    center + Vec2::new(-1.0, dy),
                    center + Vec2::new(5.5, dy),
                    faint,
                );
            }
        }
        Page::Frames => {
            for (dx, h) in [(-3.6, 4.5), (0.0, 7.5), (3.6, 10.5)] {
                painter.rect_filled(
                    Rect::from_center_size(
                        center + Vec2::new(dx, 5.0 - h / 2.0),
                        Vec2::new(2.6, h),
                    ),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Page::Tests => {
            painter.circle_stroke(center, 6.0, stroke);
            line(center, center + Vec2::new(3.2, -2.8), stroke);
        }
        Page::Reports => {
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            for dy in [-2.8, 0.0, 2.8] {
                line(
                    center + Vec2::new(-3.0, dy),
                    center + Vec2::new(3.5, dy),
                    faint,
                );
            }
        }
    }
}

/// Compute adaptive `(columns, tile_height, micro_mode)` for the liquid CPU
/// core grid so 4-core laptops, 24-thread hybrid CPUs, and 128-thread
/// workstations all stay crisp and readable in both Compact and Expanded modes.
pub fn core_grid_layout(count: usize, width: f32, compact: bool) -> (usize, f32, bool) {
    if compact {
        if count <= 16 {
            let columns = ((width + 7.0) / 80.0).floor() as usize;
            (columns.clamp(1, 4).min(count.max(1)), 52.0, false)
        } else {
            (8, 30.0, true)
        }
    } else if count <= 16 {
        let cols = ((width / 118.0).floor() as usize)
            .clamp(2, 8)
            .min(count.max(1));
        (cols, 58.0, false)
    } else if count <= 32 {
        let cols = ((width / 82.0).floor() as usize).clamp(4, 8);
        (cols, 46.0, false)
    } else {
        let cols = ((width / 46.0).floor() as usize).clamp(8, 16);
        (cols, 30.0, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_leaves_missing_readings_and_collection_pauses_blank() {
        use std::time::{Duration, Instant};
        let mut history = History::default();
        let start = Instant::now();
        for (second, value) in [(0, 20.0), (1, 30.0), (2, f32::NAN), (3, 45.0), (10, 50.0)] {
            let at = start + Duration::from_secs(second);
            history.record(
                &Snapshot {
                    ready: true,
                    updated_at: Some(at),
                    cores: vec![value],
                    cpu_usage: value,
                    ..Default::default()
                },
                at,
            );
        }
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            history_trace(
                &ctx.debug_painter(),
                Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0)),
                &history,
                Duration::from_secs(3),
                (0.0, 100.0),
                CYAN,
                |sample| sample.cpu,
            );
        });
        let lines: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::LineSegment { points, .. } => Some(*points),
                _ => None,
            })
            .collect();
        assert_eq!(lines, vec![[Pos2::new(0.0, 80.0), Pos2::new(10.0, 70.0)]]);
    }

    #[test]
    fn liquid_core_grid_scales_from_4_to_128_threads() {
        // 4T laptop in expanded mode: 4 full liquid tiles
        let (c4, h4, m4) = core_grid_layout(4, 600.0, false);
        assert_eq!((c4, h4, m4), (4, 58.0, false));

        // 16T desktop: full liquid tiles
        let (c16, h16, m16) = core_grid_layout(16, 800.0, false);
        assert!((4..=8).contains(&c16));
        assert_eq!(h16, 58.0);
        assert!(!m16);

        // 24T hybrid CPU: medium tiles, non-micro
        let (c24, h24, m24) = core_grid_layout(24, 700.0, false);
        assert!((4..=8).contains(&c24));
        assert_eq!(h24, 46.0);
        assert!(!m24);

        // 128T Threadripper/EPYC: high-density micro-tile heatmap
        let (c128, h128, m128) = core_grid_layout(128, 800.0, false);
        assert!((8..=16).contains(&c128));
        assert_eq!(h128, 30.0);
        assert!(m128);

        // Compact narrow mode (~380px): 4 cols for <=16T, 8 micro cols for >16T
        assert_eq!(core_grid_layout(8, 360.0, true), (4, 52.0, false));
        assert_eq!(core_grid_layout(16, 270.0, true), (3, 52.0, false));
        assert_eq!(core_grid_layout(32, 360.0, true), (8, 30.0, true));
    }

    #[test]
    fn narrow_history_plot_wraps_long_sensor_labels_on_hover() {
        use monitor_hub::telemetry::Snapshot;
        use std::time::Duration;
        let ctx = egui::Context::default();
        let mut history = History::default();
        let now = std::time::Instant::now();
        history.record(
            &Snapshot {
                ready: true,
                updated_at: Some(now),
                cpu_usage: 42.0,
                ..Default::default()
            },
            now,
        );
        let name = "A long temperature sensor label that exceeds the compact chart width".repeat(2);
        let read = |sample: &Sample| sample.cpu;
        let series = [
            TelemetrySeries {
                name: &name,
                color: CYAN,
                fill_alpha: 0,
                read: &read,
            },
            TelemetrySeries {
                name: &name,
                color: GREEN,
                fill_alpha: 0,
                read: &read,
            },
        ];
        for events in [
            vec![],
            vec![egui::Event::PointerMoved(Pos2::new(90.0, 52.0))],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 220.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        telemetry_canvas(
                            ui,
                            "comparison",
                            164.0,
                            &history,
                            Duration::from_secs(3),
                            (0.0, 100.0),
                            "°",
                            None,
                            &series,
                        );
                    });
                },
            );
        }
    }

    #[test]
    fn thread_load_distinguishes_idle_from_small_or_missing_values() {
        assert_eq!(thread_load_text(0.0), "0%");
        assert_eq!(thread_load_text(0.2), "<1%");
        assert_eq!(thread_load_text(100.0), "100%");
        assert_eq!(thread_load_text(f32::NAN), "—");
    }
}
