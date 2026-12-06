//! Diagnostics & Reports workspace: virtualized Processes table, Frame-Time CSV
//! Analysis, System Report export, Run Comparison, and shareable redacted Run Summaries.

use crate::ui::{kind_label, theme::*, widgets::*, Page};
use crate::App;
use egui::{CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use monitor_hub::{
    frames,
    report::{self, Format},
    stress::Kind,
    system_report,
    telemetry::Snapshot,
};
use std::{path::PathBuf, sync::mpsc};

impl App {
    pub fn view_processes(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale
                    .text("Live Processes", "即時處理程序", "实时进程"),
                Some(self.locale.text(
                    "virtualized · OS-reported",
                    "虛擬捲動 · 作業系統回報",
                    "虚拟滚动 · 操作系统报告",
                )),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                text_field(
                    ui,
                    &mut self.process_query,
                    self.locale.text(
                        "Filter by process name or PID…",
                        "依處理程序名稱或 PID 篩選…",
                        "按进程名称或 PID 筛选…",
                    ),
                    240.0,
                );
                ui.add_space(6.0);
                let mut by_memory = self.process_sort_memory;
                if segmented(
                    ui,
                    &mut by_memory,
                    &[
                        (
                            false,
                            self.locale.text("Sort: CPU", "排序：CPU", "排序：CPU"),
                        ),
                        (
                            true,
                            self.locale
                                .text("Sort: Memory", "排序：記憶體", "排序：内存"),
                        ),
                    ],
                ) {
                    self.process_sort_memory = by_memory;
                }
            });
            ui.add_space(4.0);
            let query = self.process_query.to_lowercase();
            let mut processes: Vec<_> = s
                .processes
                .iter()
                .filter(|p| {
                    query.is_empty()
                        || p.name.to_lowercase().contains(&query)
                        || p.pid.to_string().contains(&query)
                })
                .collect();
            if self.process_sort_memory {
                processes.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.pid.cmp(&b.pid)));
            } else {
                processes.sort_by(|a, b| {
                    b.cpu_usage
                        .total_cmp(&a.cpu_usage)
                        .then_with(|| a.pid.cmp(&b.pid))
                });
            }
            ui.label(
                RichText::new(format!(
                    "{} matching process(es) · CPU % is relative to one logical core",
                    processes.len()
                ))
                .monospace()
                .size(10.0)
                .color(MUTED),
            );
            ui.add_space(6.0);
            if processes.is_empty() {
                empty_note(
                    ui,
                    if s.ready {
                        "No matching processes reported."
                    } else {
                        "Collecting process list…"
                    },
                );
            } else {
                process_table(ui, &processes);
            }
        });
    }

    pub fn view_frames(&mut self, ui: &mut egui::Ui) {
        self.poll_frame_analysis();
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale
                    .text("Frame Analysis", "幀時間分析", "帧时间分析"),
                Some(
                    self.locale
                        .text("Frame-time CSV", "幀時間 CSV", "帧时间 CSV"),
                ),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(self.locale.text(
                    "Choose a saved capture with one process and one swap chain.",
                    "選擇包含單一處理程序與單一交換鏈的擷取記錄檔。",
                    "选择包含单个进程与单个交换链的捕获记录文件。",
                ))
                .size(11.0)
                .color(MUTED),
            );
            ui.add_space(8.0);
            text_field(
                ui,
                &mut self.frame_path,
                self.locale.text(
                    "Path to frame-time CSV",
                    "幀時間 CSV 檔案路徑",
                    "帧时间 CSV 文件路径",
                ),
                f32::INFINITY,
            );
            ui.add_space(8.0);
            let loading = self.frame_update.is_some();
            ui.horizontal_wrapped(|ui| {
                if loading {
                    ui.spinner();
                    ui.label(self.locale.text(
                        "Analyzing capture…",
                        "正在分析擷取檔…",
                        "正在分析捕获文件…",
                    ));
                } else {
                    ui.add_enabled_ui(!self.frame_path.trim().is_empty(), |ui| {
                        if primary_button(
                            ui,
                            self.locale
                                .text("Analyze capture", "分析擷取檔", "分析捕获文件"),
                            false,
                            30.0,
                        )
                        .clicked()
                        {
                            self.begin_frame_analysis(ui.ctx());
                        }
                    });
                    if self.frame_summary.is_some()
                        && ghost_button(ui, self.locale.text("Clear", "清除", "清除")).clicked()
                    {
                        self.frame_summary = None;
                    }
                }
            });
            if !self.frame_message.is_empty() {
                ui.add_space(6.0);
                ui.colored_label(AMBER, &self.frame_message);
            }
            if let Some(r) = &self.frame_summary {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "{} · PID {} · swap chain {}",
                        r.application, r.process_id, r.swap_chain
                    ))
                    .size(12.5)
                    .strong()
                    .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "{} valid intervals · {} skipped · {}",
                        r.valid, r.skipped, r.column
                    ))
                    .monospace()
                    .size(10.0)
                    .color(MUTED),
                );
                ui.add_space(8.0);
                let mut rows = vec![
                    (
                        "Average displayed FPS".into(),
                        format!("{:.1} FPS", r.average_fps),
                    ),
                    (
                        "Slowest 1% FPS".into(),
                        format!("{:.1} FPS", r.one_percent_low_fps),
                    ),
                    (
                        "99th percentile frame time".into(),
                        format!("{:.2} ms", r.p99_ms),
                    ),
                ];
                if let Some(v) = r.average_cpu_ms {
                    rows.push(("Mean CPU busy".into(), format!("{v:.2} ms")));
                }
                if let Some(v) = r.average_gpu_ms {
                    rows.push(("Mean GPU busy".into(), format!("{v:.2} ms")));
                }
                spec_grid(ui, "frame-summary-grid", &rows);
                ui.add_space(10.0);
                frame_timeline(ui, r);
            }
        });
    }

    fn begin_frame_analysis(&mut self, ctx: &egui::Context) {
        let path = PathBuf::from(&self.frame_path);
        let ctx = ctx.clone();
        let (send, receive) = mpsc::channel();
        self.frame_summary = None;
        self.frame_message.clear();
        match std::thread::Builder::new()
            .name("frame-analysis".into())
            .spawn(move || {
                let _ = send.send(frames::read(&path));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }) {
            Ok(_) => self.frame_update = Some(receive),
            Err(error) => self.frame_message = format!("Cannot start frame analysis: {error}"),
        }
    }

    fn poll_frame_analysis(&mut self) {
        let Some(receiver) = &self.frame_update else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Frame analysis ended without a result.".into())
            }
        };
        self.frame_update = None;
        match result {
            Ok(summary) => self.frame_summary = Some(summary),
            Err(error) => self.frame_message = error,
        }
    }

    pub fn view_reports(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        // Only the most recent idle run owns the live peak. Earlier records do not store one.
        let (records, peak) = self
            .state
            .lock()
            .map(|state| {
                (
                    state.results.clone(),
                    if state.running { None } else { self.run_peak_c },
                )
            })
            .unwrap_or_default();

        if records.is_empty() {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(self.locale.text(
                            "No stress checks recorded this session",
                            "本次工作階段尚未執行壓力測試",
                            "本次会话尚未执行压力测试",
                        ))
                        .size(13.0)
                        .strong()
                        .color(TEXT_DIM),
                    );
                    ui.label(
                        RichText::new(self.locale.text(
                            "Run any check in Stress Lab to export or compare results here.",
                            "在壓力測試中執行任意項目後，即可在此匯出或比較結果。",
                            "在压力测试中运行任意项目后，即可在此导出或对比结果。",
                        ))
                        .size(11.0)
                        .color(MUTED),
                    );
                    if ghost_button(
                        ui,
                        self.locale
                            .text("Open Stress Lab", "開啟壓力測試", "打开压力测试"),
                    )
                    .clicked()
                    {
                        self.page = Page::Tests;
                    }
                    ui.add_space(10.0);
                });
            });
            ui.add_space(10.0);
            self.inventory_export(ui, snapshot);
            return;
        }

        section_title(
            ui,
            self.locale
                .text("Latest check", "最新測試結果", "最新测试结果"),
            None,
        );
        let latest = records.len() - 1;
        self.run_report(ui, latest, &records[latest], peak);
        if latest > 0 {
            egui::CollapsingHeader::new(format!(
                "{} ({latest})",
                self.locale
                    .text("Earlier checks", "較早的測試", "较早的测试")
            ))
            .show(ui, |ui| {
                for (idx, record) in records[..latest].iter().enumerate().rev() {
                    self.run_report(ui, idx, record, None);
                }
            });
        }
        if records.len() >= 2 {
            ui.add_space(10.0);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(
                    ui,
                    self.locale
                        .text("Compare Runs", "比較測試紀錄", "对比测试记录"),
                    Some(self.locale.text(
                        "side by side · this session",
                        "並列比較 · 本次工作階段",
                        "并排对比 · 本次会话",
                    )),
                );
                ui.add_space(6.0);
                let labels: Vec<String> = records
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        format!(
                            "{} · {} · {}",
                            i + 1,
                            kind_label(r.kind),
                            timestamp_text(r.timestamp)
                        )
                    })
                    .collect();
                self.compare_a = self.compare_a.min(records.len() - 1);
                self.compare_b = self.compare_b.min(records.len() - 1);
                ui.columns(2, |cols| {
                    for (slot, (value, label)) in
                        [(&mut self.compare_a, "A"), (&mut self.compare_b, "B")]
                            .into_iter()
                            .enumerate()
                    {
                        let w = cols[slot].available_width() - 24.0;
                        cols[slot].horizontal(|ui| {
                            ui.label(RichText::new(label).strong().color(MUTED));
                            egui::ComboBox::from_id_salt(format!("cmp-{label}"))
                                .width(w)
                                .selected_text(RichText::new(&labels[*value]).size(10.5))
                                .show_ui(ui, |ui| {
                                    for (i, text) in labels.iter().enumerate() {
                                        ui.selectable_value(value, i, text);
                                    }
                                });
                        });
                    }
                });
                let a = &records[self.compare_a];
                let b = &records[self.compare_b];
                ui.add_space(6.0);
                comparison_row(ui, "Result", &a.status.to_string(), &b.status.to_string());
                comparison_row(
                    ui,
                    "Verified",
                    &format!(
                        "{} {}",
                        a.verified_units
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "?".into()),
                        a.verified_unit
                    ),
                    &format!(
                        "{} {}",
                        b.verified_units
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "?".into()),
                        b.verified_unit
                    ),
                );
                comparison_row(
                    ui,
                    "Errors",
                    &a.error_count.to_string(),
                    &b.error_count.to_string(),
                );
                comparison_row(
                    ui,
                    "Elapsed",
                    &format!("{:.1}s", a.elapsed),
                    &format!("{:.1}s", b.elapsed),
                );
                comparison_row(
                    ui,
                    "Settings",
                    &config_summary(&a.config),
                    &config_summary(&b.config),
                );
            });
        }

        ui.add_space(10.0);
        // Session test results export
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Export session results", Some("never overwrites"));
            ui.add_space(6.0);
            let before = self.report_format;
            segmented(
                ui,
                &mut self.report_format,
                &[(Format::Text, "Text"), (Format::Json, "JSON")],
            );
            if self.report_format != before {
                match self.report_format {
                    Format::Text if self.report == "monitor-hub-report.json" => {
                        self.report = "monitor-hub-report.txt".into();
                    }
                    Format::Json if self.report == "monitor-hub-report.txt" => {
                        self.report = "monitor-hub-report.json".into();
                    }
                    _ => {}
                }
            }
            ui.add_space(6.0);
            text_field(ui, &mut self.report, "Report output path", f32::INFINITY);
            ui.add_space(6.0);
            if primary_button(ui, "Export Results", false, 30.0).clicked() {
                self.message = match report::export(
                    std::path::Path::new(&self.report),
                    self.report_format,
                    &records,
                ) {
                    Ok(()) => format!("Saved {}", self.report),
                    Err(e) => format!("Export failed: {e}"),
                };
            }
        });

        ui.add_space(10.0);
        self.inventory_export(ui, snapshot);
    }

    fn run_report(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        r: &monitor_hub::stress::ResultRecord,
        peak: Option<f32>,
    ) {
        let tone = status_color(&r.status);
        let inner = glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                pill(ui, &r.status.to_string().to_uppercase(), tone);
                ui.label(
                    RichText::new(kind_label(r.kind))
                        .family(display_font())
                        .size(14.0)
                        .strong()
                        .color(TEXT),
                );
                if let Some(units) = r.verified_units {
                    mono_badge(ui, &format!("{units} {}", r.verified_unit), ACCENT);
                }
                if let Some(p) = peak {
                    mono_badge(ui, &format!("Peak {p:.0} °C"), temperature_color(p));
                }
                ui.label(
                    RichText::new(format!(
                        "{:.1}s · {}",
                        r.elapsed,
                        timestamp_text(r.timestamp)
                    ))
                    .monospace()
                    .size(10.5)
                    .color(MUTED),
                );
            });
            ui.add_space(5.0);
            ui.label(RichText::new(&r.detail).size(11.5).color(TEXT_DIM));
            ui.label(
                RichText::new(config_summary(&r.config))
                    .monospace()
                    .size(10.0)
                    .color(MUTED),
            );
            error_details(ui, &r.errors, r.error_count);
            ui.add_space(6.0);
            ui.push_id(format!("cert-{idx}"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    text_field(ui, &mut self.certificate_path, "Run summary path", 290.0);
                    if ghost_button(
                        ui,
                        self.locale
                            .text("Save Run Summary", "儲存測試摘要", "保存测试摘要"),
                    )
                    .clicked()
                    {
                        self.message = match report::export_certificate(
                            std::path::Path::new(&self.certificate_path),
                            r,
                            peak,
                        ) {
                            Ok(()) => format!("Saved {}", self.certificate_path),
                            Err(e) => format!("Export failed: {e}"),
                        };
                    }
                    if ghost_button(ui, self.locale.text("Copy Summary", "複製摘要", "复制摘要"))
                        .clicked()
                    {
                        let summary = format!(
                            "Monitor Hub Verification · {} [{}]\n{} ({:.1}s · {})\nConfig: {}",
                            kind_label(r.kind),
                            r.status.to_string().to_uppercase(),
                            r.detail,
                            r.elapsed,
                            timestamp_text(r.timestamp),
                            config_summary(&r.config)
                        );
                        ui.ctx().copy_text(summary);
                        self.message = "Copied run verification summary to clipboard.".into();
                    }
                });
            });
            ui.push_id(idx, |ui| {
                egui::CollapsingHeader::new("Evidence & system context").show(ui, |ui| {
                    ui.label(format!(
                        "{} · {} logical cores · {:.1} GiB RAM",
                        r.context.cpu,
                        r.context.logical_cpus,
                        gib(r.context.memory_total)
                    ));
                    ui.label(format!("OS: {}", r.context.os));
                    if r.kind == Kind::Disk {
                        ui.label(format!(
                            "Directory: {} · cap {} MiB",
                            r.config.directory.display(),
                            r.config.disk_write_limit_mib
                        ));
                    }
                });
            });
        });
        if ui.is_rect_visible(inner.response.rect) {
            paint_specular_rim(
                ui.painter(),
                inner.response.rect,
                13.0,
                tint_alpha(tone, 110),
            );
        }
        ui.add_space(8.0);
    }

    fn inventory_export(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(
                ui,
                self.locale.text(
                    "System inventory report",
                    "系統硬件規格報告",
                    "系统硬件规格报告",
                ),
                Some(self.locale.text("local export", "本機匯出", "本地导出")),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let before = self.system_report_format;
                segmented(
                    ui,
                    &mut self.system_report_format,
                    &[
                        (Format::Text, self.locale.text("Text", "純文字", "纯文本")),
                        (Format::Json, "JSON"),
                    ],
                );
                if self.system_report_format != before {
                    match self.system_report_format {
                        Format::Text if self.system_report_path.ends_with(".json") => {
                            self.system_report_path =
                                self.system_report_path.replace(".json", ".txt");
                        }
                        Format::Json if self.system_report_path.ends_with(".txt") => {
                            self.system_report_path =
                                self.system_report_path.replace(".txt", ".json");
                        }
                        _ => {}
                    }
                }
                ui.add_space(8.0);
                toggle(
                    ui,
                    &mut self.system_report_redact,
                    self.locale.text(
                        "Redact serials & paths",
                        "遮蔽序號與路徑",
                        "隐藏序列号与路径",
                    ),
                );
            });
            ui.add_space(8.0);
            text_field(
                ui,
                &mut self.system_report_path,
                self.locale.text(
                    "Blank: app reports folder (never overwrites)",
                    "留空：儲存到程式報告資料夾（不覆寫）",
                    "留空：保存到应用报告文件夹（不覆盖）",
                ),
                f32::INFINITY,
            );
            ui.add_space(8.0);
            if primary_button(
                ui,
                self.locale
                    .text("Export System Report", "匯出系統報告", "导出系统报告"),
                false,
                30.0,
            )
            .clicked()
            {
                let specs = self.specs.lock().ok().and_then(|held| held.clone());
                self.message = match specs {
                    Some(specs) => match system_report::export_from_gui(
                        &self.system_report_path,
                        monitor_hub::settings::Settings::config_dir().as_deref(),
                        &specs,
                        snapshot,
                        self.system_report_format,
                        self.system_report_redact,
                    ) {
                        Ok(path) => format!("Saved {}", path.display()),
                        Err(error) => format!("Export failed: {error}"),
                    },
                    None => "The specification sheet is still being collected.".into(),
                };
            }
        });
    }
}

fn frame_timeline(ui: &mut egui::Ui, capture: &frames::FrameSummary) {
    section_title(ui, "Frame-time timeline", Some("milliseconds"));
    ui.add_space(4.0);
    let height = 155.0;
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(8), INPUT);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, BORDER),
            egui::StrokeKind::Inside,
        );
        let plot = Rect::from_min_max(
            rect.left_top() + Vec2::new(8.0, 10.0),
            rect.right_bottom() - Vec2::new(42.0, 20.0),
        );
        let max_x = ((capture.valid + capture.skipped) as f64).max(2.0);
        let max_y = capture
            .timeline
            .iter()
            .map(|p| p[1])
            .fold(capture.p99_ms.max(16.7), f64::max)
            * 1.12;
        let to_pos = |x: f64, y: f64| {
            let fx = ((x - 1.0) / (max_x - 1.0).max(1.0)).clamp(0.0, 1.0) as f32;
            let fy = (y / max_y.max(1.0)).clamp(0.0, 1.0) as f32;
            Pos2::new(
                plot.left() + fx * plot.width(),
                plot.bottom() - fy * plot.height(),
            )
        };
        for frac in [0.0_f32, 0.5, 1.0] {
            let y = plot.bottom() - frac * plot.height();
            painter.hline(plot.x_range(), y, Stroke::new(0.75_f32, HAIRLINE));
            painter.text(
                Pos2::new(rect.right() - 5.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{:.0}ms", max_y * f64::from(frac)),
                egui::FontId::monospace(9.0),
                MUTED,
            );
        }
        // Dashed amber P99 reference line
        let p99_y = to_pos(1.0, capture.p99_ms).y;
        let mut dx = plot.left();
        while dx < plot.right() {
            let end = (dx + 6.0).min(plot.right());
            painter.line_segment(
                [Pos2::new(dx, p99_y), Pos2::new(end, p99_y)],
                Stroke::new(1.1_f32, AMBER),
            );
            dx += 11.0;
        }
        // Scatter points
        for &[row, ms] in &capture.timeline {
            let pos = to_pos(row, ms);
            let col = if ms >= capture.p99_ms { AMBER } else { CYAN };
            painter.circle_filled(pos, 2.2_f32, col);
        }
        painter.text(
            Pos2::new(plot.center().x, rect.bottom() - 4.0),
            egui::Align2::CENTER_BOTTOM,
            "CSV data row",
            egui::FontId::proportional(9.5),
            MUTED,
        );
        if let Some(pointer) = response.hover_pos() {
            if let Some(&[row, ms]) = capture.timeline.iter().min_by(|a, b| {
                let da = (to_pos(a[0], a[1]).x - pointer.x).abs();
                let db = (to_pos(b[0], b[1]).x - pointer.x).abs();
                da.total_cmp(&db)
            }) {
                let p = to_pos(row, ms);
                painter.circle_stroke(p, 4.5_f32, Stroke::new(1.2_f32, TEXT));
                response.on_hover_text(format!("Row {row:.0}: {ms:.2} ms"));
            }
        }
    }
    let caption = if capture.rows_per_point > 1 {
        format!(
            "Each point shows the slowest displayed frame per {} rows. Dashes mark P99.",
            capture.rows_per_point
        )
    } else {
        "Each point is a valid displayed frame. Dashes mark P99.".into()
    };
    ui.label(RichText::new(caption).size(10.0).color(MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    #[test]
    fn analyzes_a_saved_capture_in_the_background_and_renders_its_timeline() {
        let dir = std::env::temp_dir().join(format!(
            "monitor-hub-frames-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("capture.csv");
        std::fs::write(
            &path,
            "Application,ProcessID,SwapChainAddress,DisplayedTime\nGame,1,0x1,10\nGame,1,0x1,25\n",
        )
        .unwrap();
        let mut app = App::from_settings(crate::Settings::default(), true);
        let ctx = egui::Context::default();
        crate::ui::theme::install_theme(&ctx);
        app.frame_path = path.to_string_lossy().into_owned();
        app.begin_frame_analysis(&ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.frame_update.is_some() && Instant::now() < deadline {
            app.poll_frame_analysis();
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert_eq!(
            app.frame_summary
                .as_ref()
                .expect(&app.frame_message)
                .timeline,
            [[1.0, 10.0], [2.0, 25.0]]
        );

        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 550.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.view_frames(ui));
            },
        );
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.job.text == "Frame-time timeline",
            _ => false,
        }));
    }
}
