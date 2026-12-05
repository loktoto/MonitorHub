//! Monitor Hub design tokens, theme installation, formatting helpers, and
//! native Windows dark titlebar integration.

use egui::{Color32, CornerRadius, Stroke};
use monitor_hub::stress::Status;
use std::{fs, path::PathBuf, sync::OnceLock};

// ---------------------------------------------------------------- surface tokens
// Optical Obsidian dark hierarchy: void canvas < rail < chrome panel < glass card < hover sheen.
pub const BG: Color32 = Color32::from_rgb(8, 12, 17);
pub const RAIL: Color32 = Color32::from_rgb(11, 16, 23);
pub const PANEL: Color32 = Color32::from_rgb(13, 19, 27);
pub const CARD: Color32 = Color32::from_rgb(17, 25, 35);
pub const CARD_TOP: Color32 = Color32::from_rgb(23, 33, 46);
pub const CARD_HI: Color32 = Color32::from_rgb(27, 39, 53);
pub const BORDER: Color32 = Color32::from_rgb(39, 54, 71);
pub const SPECULAR: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const HAIRLINE: Color32 = Color32::from_rgb(26, 37, 49);
pub const INPUT: Color32 = Color32::from_rgb(10, 15, 22);
pub const TRACK: Color32 = Color32::from_rgb(35, 49, 64);

// ---------------------------------------------------------------- text tokens
pub const TEXT: Color32 = Color32::from_rgb(242, 247, 252);
pub const TEXT_DIM: Color32 = Color32::from_rgb(188, 203, 216);
pub const MUTED: Color32 = Color32::from_rgb(132, 151, 169);

// ---------------------------------------------------------------- semantic palette
pub const ACCENT: Color32 = Color32::from_rgb(78, 242, 202);
pub const CYAN: Color32 = Color32::from_rgb(88, 213, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(19, 52, 52);
pub const ACTION_INK: Color32 = Color32::from_rgb(6, 12, 16);
pub const GREEN: Color32 = Color32::from_rgb(98, 235, 156);
pub const AMBER: Color32 = Color32::from_rgb(255, 190, 92);
pub const RED: Color32 = Color32::from_rgb(255, 104, 118);
pub const VIOLET: Color32 = Color32::from_rgb(174, 146, 255);

/// Subtle rounded row tint.
pub const STRIPE: Color32 = Color32::from_rgba_premultiplied(7, 10, 14, 12);

// ---------------------------------------------------------------- motion tokens
pub const MOTION_FAST: f32 = 0.10;
pub const MOTION_MEDIUM: f32 = 0.16;

// ---------------------------------------------------------------- typography ramp
pub const TYPE_OVERLINE: f32 = 9.5;
pub const TYPE_TITLE: f32 = 26.0;
pub const TYPE_SUBTITLE: f32 = 12.0;
pub const TYPE_BODY: f32 = 12.5;

pub fn display_font() -> egui::FontFamily {
    egui::FontFamily::Name("Inter Display".into())
}

/// Lightweight SFNT/TrueType/OpenType/TTC header check (zero external parser crate).
fn is_valid_sfnt_or_ttc(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    match &bytes[0..4] {
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" => {
            let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            num_tables > 0 && bytes.len() >= 12 + num_tables * 16
        }
        b"ttcf" => {
            let num_fonts = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
            num_fonts > 0 && bytes.len() >= 12 + num_fonts.min(64) * 4
        }
        _ => false,
    }
}

fn load_first_font(
    candidates: Vec<PathBuf>,
    max_bytes: u64,
    scale: f32,
) -> Option<std::sync::Arc<egui::FontData>> {
    candidates.into_iter().find_map(|path| {
        let metadata = fs::metadata(&path).ok()?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > max_bytes {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        if !is_valid_sfnt_or_ttc(&bytes) {
            return None;
        }
        let mut data = egui::FontData::from_owned(bytes);
        data.tweak.scale = scale;
        Some(data.into())
    })
}

fn system_ui_font() -> Option<std::sync::Arc<egui::FontData>> {
    static FONT: OnceLock<Option<std::sync::Arc<egui::FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let (candidates, scale): (Vec<PathBuf>, f32) = match std::env::consts::OS {
            "windows" => {
                let directory = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
                // Segoe UI reports a taller Windows OS/2 line box (~1.33em) than Inter (~1.21em).
                (
                    ["segoeui.ttf", "SegUIVar.ttf", "arial.ttf", "tahoma.ttf"]
                        .map(|file| directory.join(file))
                        .into(),
                    0.90,
                )
            }
            "macos" => (
                [
                    "/System/Library/Fonts/SFNS.ttf",
                    "/System/Library/Fonts/HelveticaNeue.ttc",
                    "/System/Library/Fonts/Helvetica.ttc",
                    "/Library/Fonts/Arial.ttf",
                ]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
                1.0,
            ),
            "linux" => (
                [
                    "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans.ttf",
                    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                ]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
                1.0,
            ),
            _ => (Vec::new(), 1.0),
        };
        load_first_font(candidates, 16 * 1024 * 1024, scale)
    })
    .clone()
}

fn system_display_font() -> Option<std::sync::Arc<egui::FontData>> {
    static FONT: OnceLock<Option<std::sync::Arc<egui::FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let (candidates, scale): (Vec<PathBuf>, f32) = match std::env::consts::OS {
            "windows" => {
                let directory = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
                (
                    ["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"]
                        .map(|file| directory.join(file))
                        .into(),
                    0.90,
                )
            }
            "macos" => (
                [
                    "/System/Library/Fonts/SFNS.ttf",
                    "/System/Library/Fonts/HelveticaNeue.ttc",
                    "/System/Library/Fonts/Helvetica.ttc",
                ]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
                1.0,
            ),
            "linux" => (
                [
                    "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
                ]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
                1.0,
            ),
            _ => (Vec::new(), 1.0),
        };
        load_first_font(candidates, 16 * 1024 * 1024, scale)
    })
    .clone()
}

fn system_cjk_font() -> Option<std::sync::Arc<egui::FontData>> {
    static FONT: OnceLock<Option<std::sync::Arc<egui::FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let candidates: Vec<PathBuf> = match std::env::consts::OS {
            "windows" => {
                let directory = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
                ["msjh.ttc", "msyh.ttc", "meiryo.ttc", "malgun.ttf"]
                    .map(|file| directory.join(file))
                    .into()
            }
            "macos" => [
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
            "linux" => [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
            _ => Vec::new(),
        };
        load_first_font(candidates, 40 * 1024 * 1024, 1.0)
    })
    .clone()
}

fn system_mono_font() -> Option<std::sync::Arc<egui::FontData>> {
    static FONT: OnceLock<Option<std::sync::Arc<egui::FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let candidates: Vec<PathBuf> = match std::env::consts::OS {
            "windows" => {
                let directory = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
                ["consola.ttf", "CascadiaMono.ttf", "lucon.ttf"]
                    .map(|file| directory.join(file))
                    .into()
            }
            "macos" => [
                "/System/Library/Fonts/Menlo.ttc",
                "/System/Library/Fonts/SFNSMono.ttf",
                "/System/Library/Fonts/Monaco.ttf",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
            "linux" => [
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
            _ => Vec::new(),
        };
        load_first_font(candidates, 16 * 1024 * 1024, 1.0)
    })
    .clone()
}

pub fn install_theme(ctx: &egui::Context) {
    // Load crisp native OS UI, display, monospace, and CJK fonts directly from
    // the operating system — zero embedded font bloat in the executable.
    let mut fonts = egui::FontDefinitions::empty();
    let mut proportional = Vec::new();
    let mut heading = Vec::new();
    let mut monospace = Vec::new();

    if let Some(ui_font) = system_ui_font() {
        const NAME: &str = "System UI";
        fonts.font_data.insert(NAME.into(), ui_font);
        proportional.push(NAME.to_owned());
    }
    if let Some(disp_font) = system_display_font() {
        const NAME: &str = "System Display";
        fonts.font_data.insert(NAME.into(), disp_font);
        heading.push(NAME.to_owned());
    }
    if fonts.font_data.contains_key("System UI") {
        heading.push("System UI".to_owned());
    }
    if let Some(mono) = system_mono_font() {
        const NAME: &str = "System Mono";
        fonts.font_data.insert(NAME.into(), mono);
        monospace.push(NAME.to_owned());
    }
    if fonts.font_data.contains_key("System UI") {
        monospace.push("System UI".to_owned());
    }
    if let Some(cjk) = system_cjk_font() {
        const NAME: &str = "System CJK";
        fonts.font_data.insert(NAME.into(), cjk);
        proportional.push(NAME.to_owned());
        heading.push(NAME.to_owned());
        monospace.push(NAME.to_owned());
    }
    fonts
        .families
        .insert(egui::FontFamily::Proportional, proportional);
    fonts.families.insert(display_font(), heading);
    fonts
        .families
        .insert(egui::FontFamily::Monospace, monospace);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style()).clone();
    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = INPUT;
    visuals.faint_bg_color = HAIRLINE;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    visuals.widgets.inactive.weak_bg_fill = CARD_HI;
    visuals.widgets.inactive.bg_fill = INPUT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.weak_bg_fill = CARD_HI;
    visuals.widgets.hovered.bg_fill = CARD_HI;
    visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(78, 242, 202, 110));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACTION_INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    style.text_styles = [
        (
            egui::TextStyle::Heading,
            egui::FontId::new(18.0, display_font()),
        ),
        (egui::TextStyle::Body, egui::FontId::proportional(TYPE_BODY)),
        (egui::TextStyle::Button, egui::FontId::proportional(12.0)),
        (egui::TextStyle::Small, egui::FontId::proportional(10.5)),
        (egui::TextStyle::Monospace, egui::FontId::monospace(11.5)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 160.0;
    style.spacing.slider_rail_height = 4.0;
    style.spacing.interact_size.y = 24.0;
    style.spacing.icon_width = 15.0;
    style.spacing.icon_width_inner = 8.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.menu_margin = egui::Margin::same(8);
    style.animation_time = MOTION_FAST;
    visuals.window_corner_radius = CornerRadius::same(13);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(135),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.widgets.open.corner_radius = CornerRadius::same(8);
    ctx.set_style(style);
}

pub fn motion_enabled(ctx: &egui::Context) -> bool {
    ctx.style().animation_time > 0.0
}

pub fn set_reduce_motion(ctx: &egui::Context, reduce: bool) {
    let mut style = (*ctx.style()).clone();
    style.animation_time = if reduce { 0.0 } else { MOTION_FAST };
    ctx.set_style(style);
}

pub fn set_temp_unit(ctx: &egui::Context, unit: monitor_hub::settings::TempUnit) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("mh_temp_unit"), unit));
}

pub fn get_temp_unit(ctx: &egui::Context) -> monitor_hub::settings::TempUnit {
    ctx.data(|d| d.get_temp(egui::Id::new("mh_temp_unit")))
        .unwrap_or_default()
}

pub fn animated_bool(ctx: &egui::Context, id: egui::Id, target: bool, seconds: f32) -> f32 {
    if motion_enabled(ctx) {
        ctx.animate_bool_with_time(id, target, seconds)
    } else if target {
        1.0
    } else {
        0.0
    }
}

pub fn animated_value(ctx: &egui::Context, id: egui::Id, target: f32, seconds: f32) -> f32 {
    if motion_enabled(ctx) {
        ctx.animate_value_with_time(id, target, seconds)
    } else {
        target
    }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame {
        fill: CARD,
        stroke: Stroke::new(1.0_f32, BORDER),
        corner_radius: CornerRadius::same(13),
        inner_margin: egui::Margin {
            left: 15,
            right: 15,
            top: 13,
            bottom: 13,
        },
        shadow: egui::epaint::Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(52),
        },
        ..Default::default()
    }
}

pub fn compact_card_frame() -> egui::Frame {
    egui::Frame {
        fill: CARD,
        stroke: Stroke::new(1.0_f32, BORDER),
        corner_radius: CornerRadius::same(11),
        inner_margin: egui::Margin {
            left: 11,
            right: 11,
            top: 9,
            bottom: 9,
        },
        shadow: egui::epaint::Shadow {
            offset: [0, 3],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(36),
        },
        ..Default::default()
    }
}

/// Paint an optical 1px top specular light-catch rim along a card rect.
pub fn paint_specular_rim(painter: &egui::Painter, rect: egui::Rect, radius: f32, color: Color32) {
    let inset = radius.max(6.0);
    if rect.width() > inset * 2.0 {
        painter.hline(
            (rect.left() + inset)..=(rect.right() - inset),
            rect.top() + 0.75,
            Stroke::new(1.0_f32, color),
        );
    }
}

/// Render an optical glass card with a subtle top specular rim highlight.
pub fn glass_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let inner = card_frame().show(ui, add_contents);
    if ui.is_rect_visible(inner.response.rect) {
        paint_specular_rim(ui.painter(), inner.response.rect, 13.0, SPECULAR);
    }
    inner
}

/// Render a compact optical glass card with a subtle top specular rim highlight.
pub fn compact_glass_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let inner = compact_card_frame().show(ui, add_contents);
    if ui.is_rect_visible(inner.response.rect) {
        paint_specular_rim(ui.painter(), inner.response.rect, 11.0, SPECULAR);
    }
    inner
}

/// Split a headline reading (e.g. `"39%"`, `"45 °C"`, `"8.0 GB"`) into a single
/// `LayoutJob` with a bold Display numeric stem and a refined unit suffix, while
/// keeping `galley.job.text` intact for screen readers and unit tests.
pub fn split_metric_galley(
    ui: &egui::Ui,
    text: &str,
    main_size: f32,
    main_color: Color32,
    unit_color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let split_at = text
        .char_indices()
        .find(|&(idx, ch)| {
            idx > 0
                && !ch.is_ascii_digit()
                && ch != '.'
                && ch != ','
                && ch != '-'
                && ch != '+'
                && ch != '<'
        })
        .map(|(idx, _)| idx);

    let mut job = egui::text::LayoutJob::default();
    match split_at {
        Some(idx) if text.as_bytes()[0].is_ascii_digit() || text.starts_with('<') => {
            let (num, unit) = text.split_at(idx);
            job.append(
                num,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::new(main_size, display_font()),
                    color: main_color,
                    ..Default::default()
                },
            );
            job.append(
                unit,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional((main_size * 0.50).clamp(11.0, 17.0)),
                    color: unit_color,
                    ..Default::default()
                },
            );
        }
        _ => {
            job.append(
                text,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::new(main_size, display_font()),
                    color: main_color,
                    ..Default::default()
                },
            );
        }
    }
    ui.fonts(|fonts| fonts.layout_job(job))
}

pub fn tint(color: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36)
}

pub fn tint_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
    )
}

pub fn badge_ink(color: Color32) -> Color32 {
    if [ACCENT, CYAN, GREEN, RED, VIOLET, AMBER].contains(&color) {
        lerp_color(color, TEXT, 0.24)
    } else {
        color
    }
}

// ---------------------------------------------------------------- semantic color helpers
pub fn load_color(fraction: f32) -> Color32 {
    if fraction > 0.90 {
        RED
    } else if fraction > 0.72 {
        AMBER
    } else if fraction > 0.45 {
        CYAN
    } else {
        ACCENT
    }
}

pub fn temperature_color(celsius: f32) -> Color32 {
    if celsius >= 90.0 {
        RED
    } else if celsius >= 75.0 {
        AMBER
    } else {
        GREEN
    }
}

pub fn thermal_safety(celsius: f32, limit_celsius: f32) -> (&'static str, Color32) {
    if celsius >= limit_celsius {
        ("Above limit", RED)
    } else if celsius >= limit_celsius - 12.0 {
        ("Warming", AMBER)
    } else {
        ("Normal", GREEN)
    }
}

pub fn status_color(status: &Status) -> Color32 {
    match status {
        Status::Completed => GREEN,
        Status::Stopped => AMBER,
        Status::Failed => RED,
        Status::Inconclusive => VIOLET,
        Status::Unavailable => MUTED,
    }
}

/// Strict semantic SMART color mapping. Handles both bare words (`Healthy`,
/// `Verified`) and enriched summaries (`Healthy · 41 °C · wear 3%`).
pub fn smart_color(smart: &str) -> Color32 {
    let lower = smart.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return MUTED;
    }
    if lower.contains("unhealthy")
        || lower.contains("fail")
        || lower.contains("bad")
        || lower.contains("error")
    {
        return RED;
    }
    if lower.contains("warn") || lower.contains("caution") || lower.contains("degrad") {
        return AMBER;
    }
    if lower.starts_with("verified")
        || lower.starts_with("healthy")
        || lower.starts_with("good")
        || lower.starts_with("ok")
        || lower.starts_with("passed")
    {
        return GREEN;
    }
    AMBER
}

// ---------------------------------------------------------------- formatting helpers
pub fn uptime_text(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3600;
    let minutes = (seconds % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

pub fn clock_text(mhz: u64) -> String {
    if mhz >= 1000 {
        format!("{:.2} GHz", mhz as f64 / 1000.0)
    } else {
        format!("{mhz} MHz")
    }
}

pub fn short_cpu_name(name: &str) -> String {
    let mut text = name.trim().to_string();
    for prefix in ["Intel(R) Core(TM) ", "Intel(R) ", "AMD ", "Apple "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.to_string();
            break;
        }
    }
    if let Some((head, _)) = text.split_once(" CPU @") {
        text = head.to_string();
    }
    if let Some(idx) = text.find("-Core Processor") {
        if let Some(space) = text[..idx].rfind(' ') {
            text.truncate(space);
        }
    } else if let Some(rest) = text.strip_suffix(" Processor") {
        text = rest.to_string();
    }
    text.trim().to_string()
}

pub fn ram_size_text(v: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    if v >= GIB {
        if v.is_multiple_of(GIB) {
            format!("{} GiB", v / GIB)
        } else {
            format!("{:.1} GiB", v as f64 / GIB as f64)
        }
    } else if v >= MIB {
        format!("{} MiB", v / MIB)
    } else {
        bytes(v)
    }
}

pub fn vendor_text(vendor: &str) -> &str {
    match vendor {
        "GenuineIntel" => "Intel (GenuineIntel)",
        "AuthenticAMD" => "AMD (AuthenticAMD)",
        other => other,
    }
}

pub fn decimal_bytes(v: u64) -> String {
    const BASE: f64 = 1000.0;
    let value = v as f64;
    if value >= BASE * BASE * BASE * BASE {
        let tb = value / (BASE * BASE * BASE * BASE);
        if tb >= 10.0 {
            format!("{tb:.1} TB")
        } else {
            format!("{tb:.2} TB")
        }
    } else if value >= BASE * BASE * BASE {
        format!("{:.1} GB", value / (BASE * BASE * BASE))
    } else if value >= BASE * BASE {
        format!("{:.0} MB", value / (BASE * BASE))
    } else if value >= BASE {
        format!("{:.0} KB", value / BASE)
    } else {
        format!("{v} B")
    }
}

pub fn gib(v: u64) -> f64 {
    v as f64 / 1_073_741_824.0
}

pub fn bytes(v: u64) -> String {
    const KIB: f64 = 1024.0;
    let value = v as f64;
    if value >= KIB * KIB * KIB {
        format!("{:.1} GiB", value / (KIB * KIB * KIB))
    } else if value >= KIB * KIB {
        format!("{:.1} MiB", value / (KIB * KIB))
    } else if value >= KIB {
        format!("{:.0} KiB", value / KIB)
    } else {
        format!("{v} B")
    }
}

pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn driver_class_label(class: &str) -> &str {
    match class {
        "DISPLAY" => "Display",
        "NET" => "Network",
        "HDC" => "Storage controller",
        "SCSIADAPTER" => "Storage adapter",
        "USB" => "USB",
        "BLUETOOTH" => "Bluetooth",
        "BATTERY" => "Battery",
        "MONITOR" => "Monitor",
        "MEDIA" => "Audio",
        "SYSTEM" => "System device",
        "MOUSE" => "Mouse",
        "KEYBOARD" => "Keyboard",
        "FIRMWARE" => "Firmware",
        "CAMERA" => "Camera",
        "" => "Other",
        other => other,
    }
}

pub fn timestamp_text(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let seconds = (unix % 86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

// ---------------------------------------------------------------- native Windows dark titlebar
/// Enable native dark titlebar (`DWMWA_USE_IMMERSIVE_DARK_MODE`) on every
/// top-level window belonging to this process so Windows 10/11 does not render
/// a bright white caption bar above the dark Monitor Hub workspace.
#[cfg(target_os = "windows")]
pub fn apply_dark_titlebar() {
    use std::ffi::c_void;

    type Hwnd = *mut c_void;
    type Bool = i32;
    type Dword = u32;
    type Hresult = i32;

    const DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1: Dword = 19;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: Dword = 20;
    const DWMWA_CAPTION_COLOR: Dword = 35;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: extern "system" fn(Hwnd, isize) -> Bool, lparam: isize) -> Bool;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut Dword) -> Dword;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcessId() -> Dword;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: Hwnd,
            attr: Dword,
            value: *const c_void,
            size: Dword,
        ) -> Hresult;
    }

    extern "system" fn callback(hwnd: Hwnd, target_pid: isize) -> Bool {
        let mut pid: Dword = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid as isize == target_pid {
                let enabled: Bool = 1;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&enabled as *const Bool).cast::<c_void>(),
                    std::mem::size_of::<Bool>() as Dword,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
                    (&enabled as *const Bool).cast::<c_void>(),
                    std::mem::size_of::<Bool>() as Dword,
                );
                // Windows COLORREF is 0x00BBGGRR.
                let caption = u32::from_le_bytes([PANEL.r(), PANEL.g(), PANEL.b(), 0]);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR,
                    (&caption as *const Dword).cast::<c_void>(),
                    std::mem::size_of::<Dword>() as Dword,
                );
            }
        }
        1
    }

    unsafe {
        let pid = GetCurrentProcessId() as isize;
        let _ = EnumWindows(callback, pid);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_dark_titlebar() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn installed_chinese_font_renders_names_in_both_ui_families() {
        if system_cjk_font().is_none() {
            return;
        }
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|fonts| {
                assert!(fonts.has_glyphs(&egui::FontId::proportional(12.0), "乙太網路"));
                assert!(fonts.has_glyphs(&egui::FontId::monospace(12.0), "乙太網路"));
            });
        });
    }

    #[test]
    fn smart_color_handles_enriched_healthy_strings() {
        assert_eq!(smart_color("Healthy"), GREEN);
        assert_eq!(smart_color("Healthy · 41 °C · wear 3%"), GREEN);
        assert_eq!(smart_color("Verified"), GREEN);
        assert_eq!(smart_color("Good"), GREEN);
        assert_eq!(smart_color("Unhealthy"), RED);
        assert_eq!(smart_color("Failing"), RED);
        assert_eq!(smart_color("Warning"), AMBER);
        assert_eq!(smart_color(""), MUTED);
    }
}
