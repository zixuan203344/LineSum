use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, FontId, RichText, TextFormat, text::LayoutJob};
use serde::{Deserialize, Serialize};

use crate::engine::{
    LineResult, Unit, evaluate_document, format_value, remove_thousands_separators,
};

const STARTER: &str = "# Facit — a live calculation notebook\nhours = 37.5\nrate = $48\ngross = hours * rate\ntax = gross * 0.24\nnet = gross - tax\n\nduration = 2 hours\nduration as seconds\n\ndistance = 500 km\ntime = 2 h\nspeed = distance / time\nspeed as m/s";

pub struct FacitApp {
    document: String,
    precision: usize,
    document_path: PathBuf,
    status: Option<(String, Instant)>,
    focus_editor: bool,
}

#[derive(Serialize, Deserialize)]
struct PersistedSettings {
    precision: usize,
}

#[derive(Deserialize)]
struct LegacyState {
    document: String,
    precision: usize,
}

impl Default for FacitApp {
    fn default() -> Self {
        Self {
            document: STARTER.into(),
            precision: 2,
            document_path: portable_document_path(),
            status: None,
            focus_editor: true,
        }
    }
}

impl FacitApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let legacy: Option<LegacyState> = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, eframe::APP_KEY));
        let settings: Option<PersistedSettings> = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, eframe::APP_KEY));
        let precision = legacy
            .as_ref()
            .map(|state| state.precision)
            .or_else(|| settings.map(|state| state.precision))
            .unwrap_or(2)
            .min(8);
        let fallback_document = legacy
            .map(|state| state.document)
            .unwrap_or_else(|| STARTER.to_owned());
        let document_path = portable_document_path();
        let (document, status) = match std::fs::read_to_string(&document_path) {
            Ok(document) => (document, None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let status = std::fs::write(&document_path, &fallback_document)
                    .err()
                    .map(|error| {
                        (
                            format!("Portable save unavailable: {error}"),
                            Instant::now(),
                        )
                    });
                (fallback_document, status)
            }
            Err(error) => (
                fallback_document,
                Some((format!("Could not load facit.txt: {error}"), Instant::now())),
            ),
        };
        Self {
            document,
            precision,
            document_path,
            status,
            focus_editor: true,
        }
    }

    fn save_document(&mut self) -> bool {
        match std::fs::write(&self.document_path, &self.document) {
            Ok(()) => true,
            Err(error) => {
                self.set_status(format!("Portable save unavailable: {error}"));
                false
            }
        }
    }

    fn import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Calculation document", &["txt", "calc", "numi", "md"])
            .pick_file()
        {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    self.document = text;
                    if self.save_document() {
                        self.set_status(format!(
                            "Imported {} and saved to facit.txt",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                }
                Err(e) => self.set_status(format!("Import failed: {e}")),
            }
        }
    }

    fn export(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("calculations.facit.txt")
            .add_filter("Plain text", &["txt"])
            .save_file()
        {
            match std::fs::write(&path, &self.document) {
                Ok(()) => self.set_status(format!(
                    "Exported {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
                Err(e) => self.set_status(format!("Export failed: {e}")),
            }
        }
    }

    fn set_status(&mut self, message: String) {
        self.status = Some((message, Instant::now()));
    }
}

impl eframe::App for FacitApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_document();
        eframe::set_value(
            storage,
            eframe::APP_KEY,
            &PersistedSettings {
                precision: self.precision,
            },
        );
    }
    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let command = ctx.input(|i| i.modifiers.command);
        let import_shortcut = ctx.input(|i| command && i.key_pressed(egui::Key::O));
        let export_shortcut = ctx.input(|i| command && i.key_pressed(egui::Key::S));
        if import_shortcut {
            self.import();
        }
        if export_shortcut {
            self.export();
        }

        handle_borderless_resize(ctx);
        paint_window_backdrop(ctx);
        let title_bar_bottom = show_title_bar(ctx, self);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(14, 18, 25))
                    .corner_radius(bottom_window_corners(ctx))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                let results = evaluate_document(&self.document);
                let line_count = results.len().max(1);
                let line_height = 22.0;
                // Keep the text editor itself as tall as the visible notebook.
                // Otherwise the unused space below a short document belongs to
                // the surrounding ScrollArea and clicks there cannot place the
                // editor caret.
                let viewport_height = (ui.available_height() - 22.0).max(line_height + 18.0);
                let content_height = (line_count as f32 * line_height + 18.0).max(viewport_height);
                let available = ui.available_width();
                let result_width = (available * 0.31).clamp(190.0, 350.0);

                egui::Frame::new()
                    .fill(Color32::from_rgb(18, 23, 32))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(42, 51, 65)))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("notebook_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    let editor_width =
                                        (ui.available_width() - result_width - 18.0).max(240.0);
                                    let mut layouter =
                                        |ui: &egui::Ui, text: &str, _wrap_width: f32| {
                                            let mut job = highlight(text);
                                            job.wrap.max_width = f32::INFINITY;
                                            ui.fonts(|f| f.layout_job(job))
                                        };
                                    let longest_line =
                                        self.document.lines().map(str::len).max().unwrap_or(0);
                                    let text_width =
                                        (longest_line as f32 * 9.1 + 24.0).max(editor_width - 12.0);
                                    let response = ui
                                        .allocate_ui_with_layout(
                                            [editor_width, content_height].into(),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                egui::ScrollArea::horizontal()
                                                    .id_salt("editor_horizontal")
                                                    .show(ui, |ui| {
                                                        ui.add_sized(
                                                            [text_width, content_height],
                                                            egui::TextEdit::multiline(
                                                                &mut self.document,
                                                            )
                                                            .font(egui::TextStyle::Monospace)
                                                            .code_editor()
                                                            .margin(egui::Margin::same(4))
                                                            .desired_width(text_width)
                                                            .layouter(&mut layouter)
                                                            .frame(false),
                                                        )
                                                    })
                                                    .inner
                                            },
                                        )
                                        .inner;
                                    if self.focus_editor {
                                        response.request_focus();
                                        self.focus_editor = false;
                                    }
                                    if response.changed() && self.save_document() {
                                        self.set_status("Saved to facit.txt".into());
                                    }

                                    ui.add_space(8.0);
                                    let (result_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(result_width, content_height),
                                        egui::Sense::hover(),
                                    );
                                    let painter = ui.painter_at(result_rect);
                                    for (line_index, result) in results.into_iter().enumerate() {
                                        let (text, color, copyable) = match result {
                                            LineResult::Blank => continue,
                                            LineResult::Value(v) => (
                                                format_value(v, self.precision),
                                                Color32::from_rgb(112, 226, 190),
                                                true,
                                            ),
                                            LineResult::Error(e) => {
                                                (e, Color32::from_rgb(245, 123, 133), false)
                                            }
                                        };
                                        // TextEdit has an explicit 4 px top margin and a 22 px
                                        // galley line height. Paint result baselines from those
                                        // same constants, without egui's per-widget item spacing.
                                        let center = egui::pos2(
                                            result_rect.right() - 4.0,
                                            result_rect.top()
                                                + 4.0
                                                + line_index as f32 * line_height
                                                + line_height / 2.0,
                                        );
                                        if copyable {
                                            let row_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    result_rect.left(),
                                                    result_rect.top()
                                                        + 4.0
                                                        + line_index as f32 * line_height,
                                                ),
                                                egui::vec2(result_width, line_height),
                                            );
                                            let click = ui
                                                .interact(
                                                    row_rect,
                                                    ui.id().with(("result", line_index)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text("Click to copy result");
                                            if click.hovered() {
                                                painter.rect_filled(
                                                    row_rect,
                                                    3.0,
                                                    Color32::from_rgba_unmultiplied(
                                                        112, 226, 190, 14,
                                                    ),
                                                );
                                            }
                                            if click.clicked() {
                                                ctx.copy_text(remove_thousands_separators(&text));
                                                self.set_status("Copied result".into());
                                            }
                                        }
                                        paint_result_text(&painter, center, &text, color);
                                    }
                                });
                            });
                    });
            });

        paint_title_bar_separator(ctx, title_bar_bottom);
    }
}

fn handle_borderless_resize(ctx: &egui::Context) {
    if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    let rect = ctx.screen_rect();
    let edge = 5.0;
    let north = pointer.y <= rect.top() + edge;
    let south = pointer.y >= rect.bottom() - edge;
    let west = pointer.x <= rect.left() + edge;
    let east = pointer.x >= rect.right() - edge;
    let resize = match (north, south, west, east) {
        (true, _, true, _) => Some((
            egui::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNwSe,
        )),
        (true, _, _, true) => Some((
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNeSw,
        )),
        (_, true, true, _) => Some((
            egui::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeNeSw,
        )),
        (_, true, _, true) => Some((
            egui::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeNwSe,
        )),
        (true, _, _, _) => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeNorth)),
        (_, true, _, _) => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeSouth)),
        (_, _, true, _) => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeWest)),
        (_, _, _, true) => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeEast)),
        _ => None,
    };
    if let Some((direction, cursor)) = resize {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|input| input.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

fn paint_window_backdrop(ctx: &egui::Context) {
    let corners = if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius::same(10)
    };
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        ctx.screen_rect(),
        corners,
        Color32::from_rgb(14, 18, 25),
    );
}

fn show_title_bar(ctx: &egui::Context, app: &mut FacitApp) -> f32 {
    const BUTTON_WIDTH: f32 = 46.0;
    const TITLE_HEIGHT: f32 = 36.0;
    const APP_CONTROLS_WIDTH: f32 = 330.0;

    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
    let top_corners = if maximized {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        }
    };

    let response = egui::TopBottomPanel::top("custom_title_bar")
        .exact_height(TITLE_HEIGHT)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(15, 19, 27))
                .corner_radius(top_corners)
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(39, 47, 60))),
        )
        .show(ctx, |ui| {
            let title_rect = ui.max_rect();
            let controls_width = BUTTON_WIDTH * 3.0;
            let window_controls_left = title_rect.right() - controls_width;
            let app_controls_left =
                (window_controls_left - APP_CONTROLS_WIDTH).max(title_rect.left() + 105.0);
            let drag_rect = egui::Rect::from_min_max(
                title_rect.min,
                egui::pos2(app_controls_left, title_rect.bottom()),
            );
            let drag = ui.interact(
                drag_rect,
                ui.id().with("window_drag_area"),
                egui::Sense::click_and_drag(),
            );
            if drag.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.painter().text(
                egui::pos2(title_rect.left() + 14.0, title_rect.center().y),
                egui::Align2::LEFT_CENTER,
                "▰  FACIT",
                FontId::proportional(14.0),
                Color32::from_rgb(110, 226, 190),
            );

            let app_controls_rect = egui::Rect::from_min_max(
                egui::pos2(app_controls_left, title_rect.top()),
                egui::pos2(window_controls_left, title_rect.bottom()),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(app_controls_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if ui
                        .button("Export")
                        .on_hover_text("Export document (Ctrl/Cmd+S)")
                        .clicked()
                    {
                        app.export();
                    }
                    if ui
                        .button("Import")
                        .on_hover_text("Import document (Ctrl/Cmd+O)")
                        .clicked()
                    {
                        app.import();
                    }
                    ui.separator();
                    if ui
                        .button("+")
                        .on_hover_text("Increase decimal places")
                        .clicked()
                        && app.precision < 8
                    {
                        app.precision += 1;
                    }
                    ui.label(
                        RichText::new(format!("{} dp", app.precision))
                            .monospace()
                            .color(Color32::from_gray(190)),
                    );
                    if ui
                        .button("−")
                        .on_hover_text("Decrease decimal places")
                        .clicked()
                        && app.precision > 0
                    {
                        app.precision -= 1;
                    }
                    if title_rect.width() > 850.0
                        && let Some((message, at)) = &app.status
                        && at.elapsed() < Duration::from_secs(5)
                    {
                        ui.separator();
                        ui.label(
                            RichText::new(message)
                                .small()
                                .color(Color32::from_gray(145)),
                        );
                    }
                },
            );

            let controls_rect = egui::Rect::from_min_max(
                egui::pos2(window_controls_left, title_rect.top()),
                title_rect.max,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(controls_rect), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal(|ui| {
                    if window_control(
                        ui,
                        WindowControlIcon::Minimize,
                        "Minimize",
                        Color32::from_rgb(48, 58, 73),
                    )
                    .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if window_control(
                        ui,
                        if maximized {
                            WindowControlIcon::Restore
                        } else {
                            WindowControlIcon::Maximize
                        },
                        if maximized { "Restore" } else { "Maximize" },
                        Color32::from_rgb(48, 58, 73),
                    )
                    .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    if window_control(
                        ui,
                        WindowControlIcon::Close,
                        "Close",
                        Color32::from_rgb(196, 43, 55),
                    )
                    .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });

    response.response.rect.bottom()
}

fn paint_title_bar_separator(ctx: &egui::Context, bottom: f32) {
    let screen = ctx.screen_rect();
    let separator = egui::Rect::from_min_max(
        egui::pos2(screen.left(), bottom - 1.0),
        egui::pos2(screen.right(), bottom),
    );
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("title_bar_separator"),
    ))
    .rect_filled(separator, 0.0, Color32::from_rgb(39, 47, 60));
}

fn bottom_window_corners(ctx: &egui::Context) -> egui::CornerRadius {
    if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 10,
        }
    }
}

#[derive(Clone, Copy)]
enum WindowControlIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn window_control(
    ui: &mut egui::Ui,
    icon: WindowControlIcon,
    label: &'static str,
    hover_fill: Color32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(46.0, 36.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, hover_fill);
    }
    let painter = ui.painter();
    let center = rect.center();
    let stroke = egui::Stroke::new(1.2_f32, Color32::from_rgb(221, 226, 234));
    match icon {
        WindowControlIcon::Minimize => {
            painter.line_segment(
                [
                    egui::pos2(center.x - 5.5, center.y + 4.0),
                    egui::pos2(center.x + 5.5, center.y + 4.0),
                ],
                stroke,
            );
        }
        WindowControlIcon::Maximize => {
            painter.rect_stroke(
                egui::Rect::from_center_size(center, egui::vec2(10.0, 9.0)),
                0.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        WindowControlIcon::Restore => {
            painter.rect_stroke(
                egui::Rect::from_min_size(
                    egui::pos2(center.x - 3.0, center.y - 5.0),
                    egui::vec2(8.0, 7.0),
                ),
                0.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(center.x - 5.0, center.y - 2.0),
                    egui::vec2(8.0, 7.0),
                ),
                0.0,
                Color32::from_rgb(15, 19, 27),
            );
            painter.rect_stroke(
                egui::Rect::from_min_size(
                    egui::pos2(center.x - 5.0, center.y - 2.0),
                    egui::vec2(8.0, 7.0),
                ),
                0.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        WindowControlIcon::Close => {
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.5, center.y - 4.5),
                    egui::pos2(center.x + 4.5, center.y + 4.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x + 4.5, center.y - 4.5),
                    egui::pos2(center.x - 4.5, center.y + 4.5),
                ],
                stroke,
            );
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

fn portable_document_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
        .join("facit.txt")
}

fn paint_result_text(
    painter: &egui::Painter,
    right_center: egui::Pos2,
    text: &str,
    color: Color32,
) {
    let parts: Vec<&str> = text.split(' ').collect();
    let mut job = LayoutJob::default();
    for (index, part) in parts.iter().enumerate() {
        let leading_gap = if index == 0 {
            0.0
        } else {
            let previous_ends_in_digit = parts[index - 1]
                .chars()
                .next_back()
                .is_some_and(|character| character.is_ascii_digit());
            let next_starts_with_digit = part
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit());
            if previous_ends_in_digit && next_starts_with_digit {
                5.0 // visual thousands separator; no glyph is drawn
            } else {
                6.0 // regular separation between a number and its unit
            }
        };
        job.append(
            part,
            leading_gap,
            TextFormat {
                font_id: FontId::monospace(15.0),
                color,
                line_height: Some(22.0),
                ..Default::default()
            },
        );
    }
    let galley = painter.layout_job(job);
    let position = egui::pos2(
        right_center.x - galley.size().x,
        right_center.y - galley.size().y / 2.0,
    );
    painter.galley(position, galley, color);
}

fn configure_style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.style_mut(|style| {
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(31, 39, 52);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(43, 54, 70);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(55, 69, 87);
        style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(71, 125, 150, 150);
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(15.0));
    });
}

fn highlight(text: &str) -> LayoutJob {
    let font = FontId::monospace(15.0);
    let mut job = LayoutJob::default();
    job.wrap.break_anywhere = false;
    for line in text.split_inclusive('\n') {
        let comment = line.find('#');
        let code_end = comment.unwrap_or(line.len());
        let code = &line[..code_end];
        let mut i = 0;
        while i < code.len() {
            let ch = code[i..].chars().next().unwrap();
            let start = i;
            let (end, color) = if ch.is_whitespace() {
                i += ch.len_utf8();
                while i < code.len() && code[i..].chars().next().unwrap().is_whitespace() {
                    i += code[i..].chars().next().unwrap().len_utf8();
                }
                (i, Color32::from_rgb(210, 216, 227))
            } else if ch.is_ascii_digit() || matches!(ch, '.' | ',') {
                i += 1;
                while i < code.len() && matches!(code.as_bytes()[i], b'0'..=b'9' | b'.' | b',') {
                    i += 1;
                }
                (i, Color32::from_rgb(229, 187, 120))
            } else if ch.is_alphabetic() || ch == '_' {
                i += ch.len_utf8();
                while i < code.len() {
                    let c = code[i..].chars().next().unwrap();
                    if c.is_alphanumeric() || c == '_' {
                        i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                if i < code.len() && code.as_bytes()[i] == b'/' {
                    let slash = i;
                    i += 1;
                    while i < code.len() {
                        let c = code[i..].chars().next().unwrap();
                        if c.is_alphabetic() {
                            i += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if Unit::parse(&code[start..i]).is_none() {
                        i = slash;
                    }
                }
                let word = &code[start..i];
                let color = if matches!(word, "as" | "ans" | "prev" | "sqrt") {
                    Color32::from_rgb(190, 143, 247)
                } else if matches!(word, "k" | "M" | "B" | "T") {
                    Color32::from_rgb(229, 187, 120)
                } else if Unit::parse(word).is_some() {
                    Color32::from_rgb(126, 201, 166)
                } else {
                    Color32::from_rgb(112, 184, 235)
                };
                (i, color)
            } else {
                i += ch.len_utf8();
                let color = if "+-*/^=".contains(ch) {
                    Color32::from_rgb(225, 126, 171)
                } else if "()".contains(ch) {
                    Color32::from_rgb(137, 180, 250)
                } else if ch == '$' || ch == '€' {
                    Color32::from_rgb(126, 201, 166)
                } else {
                    Color32::from_rgb(245, 123, 133)
                };
                (i, color)
            };
            job.append(
                &code[start..end],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    line_height: Some(22.0),
                    ..Default::default()
                },
            );
        }
        if let Some(pos) = comment {
            job.append(
                &line[pos..],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: Color32::from_rgb(104, 117, 132),
                    line_height: Some(22.0),
                    ..Default::default()
                },
            );
        }
    }
    job
}
