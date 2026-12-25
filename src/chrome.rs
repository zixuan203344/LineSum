use crate::app::{Command, NotebookApp, shortcuts::Action};
use eframe::egui::{self, Color32, FontId, RichText};
use std::path::PathBuf;

pub(crate) const CORNER_RADIUS: u8 = 10;

pub(crate) fn brand(ctx: &egui::Context) -> egui::TextureHandle {
    let key = egui::Id::new("facit-brand");
    if let Some(texture) = ctx.data(|d| d.get_temp(key)) {
        return texture;
    }
    let icon = crate::app_icon();
    let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &icon.rgba);
    let texture = ctx.load_texture(crate::DISPLAY_NAME, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
    texture
}

pub(crate) fn fills_screen(ctx: &egui::Context) -> bool {
    ctx.input(|input| {
        let viewport = input.viewport();
        viewport.maximized == Some(true) || viewport.fullscreen == Some(true)
    })
}

pub fn handle_borderless_resize(ctx: &egui::Context, rect: egui::Rect) {
    if fills_screen(ctx) {
        return;
    }
    let Some(pointer) = ctx.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    // A floating settings window can overlap the shadow. Do not start a
    // native resize through the window when its controls are being used.
    if ctx
        .layer_id_at(pointer)
        .is_some_and(|id| id.order != egui::Order::Background)
    {
        return;
    }
    let margin = rect.left() - ctx.screen_rect().left();
    if let Some((direction, cursor)) = resize_at(pointer, rect, margin) {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|input| input.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

fn resize_at(
    pointer: egui::Pos2,
    rect: egui::Rect,
    margin: f32,
) -> Option<(egui::ResizeDirection, egui::CursorIcon)> {
    // The transparent gutter itself is a resize handle. Only borrow space
    // from the title bar if there are fewer than five points outside it.
    let edge = (5.0 - margin).max(0.0);
    let north = pointer.y <= rect.top() + edge;
    let south = pointer.y >= rect.bottom() - edge;
    let west = pointer.x <= rect.left() + edge;
    let east = pointer.x >= rect.right() - edge;
    match (north, south, west, east) {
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
    }
}

pub fn paint_window_backdrop(ctx: &egui::Context, opacity: f32, rect: egui::Rect) {
    let corners = if fills_screen(ctx) {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius::same(CORNER_RADIUS)
    };
    ctx.layer_painter(egui::LayerId::background()).rect_filled(
        rect,
        corners,
        ctx.style().visuals.panel_fill.gamma_multiply(opacity),
    );
}

pub fn show_title_bar(
    ctx: &egui::Context,
    app: &mut NotebookApp,
) -> (f32, Option<egui::ViewportCommand>) {
    const BUTTON_WIDTH: f32 = 46.0;
    const TITLE_HEIGHT: f32 = 36.0;
    const APP_CONTROLS_WIDTH: f32 = 360.0;

    let maximized = fills_screen(ctx);
    let mut action = None;
    let toggle_size = || {
        if ctx.input(|input| input.viewport().fullscreen == Some(true)) {
            egui::ViewportCommand::Fullscreen(false)
        } else {
            egui::ViewportCommand::Maximized(!maximized)
        }
    };
    let top_corners = if maximized {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius {
            nw: CORNER_RADIUS,
            ne: CORNER_RADIUS,
            sw: 0,
            se: 0,
        }
    };

    let style = ctx.style();
    let visuals = &style.visuals;
    let response = egui::TopBottomPanel::top("custom_title_bar")
        .exact_height(TITLE_HEIGHT)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(visuals.panel_fill)
                .corner_radius(top_corners)
                .stroke(visuals.window_stroke),
        )
        .show(ctx, |ui| {
            let title_rect = ui.max_rect();
            let controls_width = BUTTON_WIDTH * 3.0;
            let window_controls_left = title_rect.right() - controls_width;
            let app_controls_left =
                (window_controls_left - APP_CONTROLS_WIDTH).max(title_rect.left() + 84.0);
            let files_rect = egui::Rect::from_min_max(
                title_rect.min,
                egui::pos2(title_rect.left() + 35., title_rect.bottom()),
            );
            let files = ui
                .interact(
                    files_rect,
                    ui.id().with("files-toggle"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_ui(|ui| {
                    ui.label(
                        app.settings
                            .shortcuts
                            .hint("显示 / 隐藏文件列表", Action::Files),
                    );
                });
            if files.clicked() {
                app.toggle_files(ctx);
            }
            if files.hovered() {
                ui.painter().rect_filled(
                    files_rect.shrink(3.),
                    5.,
                    visuals.widgets.hovered.bg_fill,
                );
            }
            let drag_rect = egui::Rect::from_min_max(
                files_rect.right_top(),
                egui::pos2(app_controls_left, title_rect.bottom()),
            );
            let drag = ui.interact(
                drag_rect,
                ui.id().with("window_drag_area"),
                egui::Sense::click_and_drag(),
            );
            if drag.double_clicked() {
                action = Some(toggle_size());
            } else if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.painter().image(
                brand(ctx).id(),
                egui::Rect::from_center_size(
                    egui::pos2(title_rect.left() + 21., title_rect.center().y),
                    egui::vec2(22., 22.),
                ),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
            let name = if app_controls_left - title_rect.left() >= 300. {
                crate::DISPLAY_NAME
            } else {
                env!("APP_ZH")
            };
            let brand_rect = ui.painter().text(
                egui::pos2(title_rect.left() + 40.0, title_rect.center().y),
                egui::Align2::LEFT_CENTER,
                name,
                FontId::proportional(14.0),
                visuals.hyperlink_color,
            );
            let file_x = brand_rect.right() + 14.;
            let space = app_controls_left - file_x - 12.;
            if space > 40. {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    app.sheet_title(),
                    FontId::proportional(13.),
                    visuals.weak_text_color(),
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(space);
                let galley = ui.painter().layout_job(job);
                ui.painter().galley(
                    egui::pos2(file_x, title_rect.center().y - galley.size().y / 2.),
                    galley,
                    visuals.weak_text_color(),
                );
            }

            let app_controls_rect = egui::Rect::from_min_max(
                egui::pos2(app_controls_left, title_rect.top()),
                egui::pos2(window_controls_left, title_rect.bottom()),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(app_controls_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| {
                    // Leave the brand and draggable strip clear at the 560 pt
                    // minimum content width, even with all six text buttons.
                    let compact = app_controls_rect.width() < APP_CONTROLS_WIDTH - 1.;
                    ui.spacing_mut().item_spacing.x = if compact { 2. } else { 4. };
                    ui.spacing_mut().button_padding.x = if compact { 3. } else { 6. };

                    if ui
                        .toggle_value(&mut app.settings.pin, "置顶")
                        .on_hover_text("让窗口保持在最前面")
                        .changed()
                    {
                        ctx.request_repaint();
                    }
                    if ui.button("设置").on_hover_text("打开程序设置").clicked() {
                        app.open_settings(ctx);
                    }
                    if ui
                        .button("导出")
                        .on_hover_ui(|ui| {
                            ui.label(app.settings.shortcuts.hint("导出文本", Action::Export));
                        })
                        .clicked()
                    {
                        app.pending = Some(Command::Export);
                    }
                    if ui
                        .button("导入")
                        .on_hover_ui(|ui| {
                            ui.label(app.settings.shortcuts.hint("导入文本", Action::Import));
                        })
                        .clicked()
                    {
                        app.pending = Some(Command::Import);
                    }
                    let outline = app.settings.show_outline;
                    if ui
                        .add(egui::Button::new("大纲").selected(outline))
                        .on_hover_text(if outline {
                            "收起分组大纲"
                        } else {
                            "显示当前文档的分组大纲"
                        })
                        .clicked()
                    {
                        app.toggle_outline(ctx);
                    }
                    let shown = app.files_shown();
                    if ui
                        .add(egui::Button::new("列表").selected(shown))
                        .on_hover_ui(|ui| {
                            let label = if shown {
                                "收起文件列表"
                            } else {
                                "显示文件列表"
                            };
                            ui.label(app.settings.shortcuts.hint(label, Action::Files));
                        })
                        .clicked()
                    {
                        app.toggle_files(ctx);
                    }
                    ui.separator();
                    let p = &mut app.settings.precision;
                    if ui
                        .small_button("+")
                        .on_hover_text("增加最大小数位数")
                        .clicked()
                    {
                        *p = (*p + 1).min(8);
                    }
                    ui.label(RichText::new(format!("{} 位", p)).color(visuals.text_color()));
                    if ui
                        .small_button("−")
                        .on_hover_text("减少最大小数位数")
                        .clicked()
                    {
                        *p = p.saturating_sub(1);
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
                        "最小化",
                        visuals.widgets.hovered.bg_fill,
                    )
                    .clicked()
                    {
                        action = Some(egui::ViewportCommand::Minimized(true));
                    }
                    if window_control(
                        ui,
                        if maximized {
                            WindowControlIcon::Restore
                        } else {
                            WindowControlIcon::Maximize
                        },
                        if maximized { "还原" } else { "最大化" },
                        visuals.widgets.hovered.bg_fill,
                    )
                    .clicked()
                    {
                        action = Some(toggle_size());
                    }
                    if window_control(ui, WindowControlIcon::Close, "关闭", visuals.error_fg_color)
                        .clicked()
                    {
                        action = Some(egui::ViewportCommand::Close);
                    }
                });
            });
        });

    (response.response.rect.bottom(), action)
}

pub fn paint_title_bar_separator(ctx: &egui::Context, bottom: f32, rect: egui::Rect) {
    let separator = egui::Rect::from_min_max(
        egui::pos2(rect.left(), bottom - 1.0),
        egui::pos2(rect.right(), bottom),
    );
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("title_bar_separator"),
    ))
    .rect_filled(separator, 0.0, ctx.style().visuals.window_stroke.color);
}

pub fn bottom_window_corners(ctx: &egui::Context) -> egui::CornerRadius {
    if fills_screen(ctx) {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: CORNER_RADIUS,
            se: CORNER_RADIUS,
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
        let mut corners = egui::CornerRadius::ZERO;
        if matches!(icon, WindowControlIcon::Close) && !fills_screen(ui.ctx()) {
            corners.ne = CORNER_RADIUS;
        }
        ui.painter().rect_filled(rect, corners, hover_fill);
    }
    let painter = ui.painter();
    let center = rect.center();
    let stroke = egui::Stroke::new(
        1.2_f32,
        if response.hovered() && matches!(icon, WindowControlIcon::Close) {
            ui.visuals().panel_fill
        } else {
            ui.visuals().text_color()
        },
    );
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
                if response.hovered() {
                    hover_fill
                } else {
                    ui.visuals().panel_fill
                },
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

pub fn portable_document_path() -> PathBuf {
    // Choose once at startup, not on every preference save. The portable
    // folder may be on a network volume.
    static DEFAULT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DEFAULT.get_or_init(find_portable_document).clone()
}

fn find_portable_document() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default();
    // A permissions error is not evidence that the new note is missing.
    let missing = matches!(dir.join(crate::DEFAULT_NOTE).try_exists(), Ok(false));
    let legacy = missing && dir.join(LEGACY_NOTE).is_file();
    dir.join(portable_note_name(missing, legacy))
}

const LEGACY_NOTE: &str = "facit.txt";

fn portable_note_name(default_missing: bool, legacy_is_file: bool) -> &'static str {
    if default_missing && legacy_is_file {
        LEGACY_NOTE
    } else {
        crate::DEFAULT_NOTE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{ResizeDirection::*, pos2};

    #[test]
    fn portable_note_uses_the_old_file_only_when_the_new_one_is_missing() {
        assert_eq!(portable_note_name(true, true), "facit.txt");
        assert_eq!(portable_note_name(true, false), crate::DEFAULT_NOTE);
        assert_eq!(portable_note_name(false, true), crate::DEFAULT_NOTE);
        assert_eq!(portable_note_name(false, false), crate::DEFAULT_NOTE);
    }

    #[test]
    fn transparent_margin_resizes_without_stealing_the_title_drag_region() {
        let body = egui::Rect::from_min_max(pos2(12., 12.), pos2(568., 388.));
        for (point, direction) in [
            (pos2(2., 4.), NorthWest),
            (pos2(500., 8.), North),
            (pos2(571., 1.), NorthEast),
            (pos2(571., 140.), East),
            (pos2(579., 390.), SouthEast),
            (pos2(500., 399.), South),
            (pos2(3., 397.), SouthWest),
            (pos2(11., 120.), West),
        ] {
            assert_eq!(resize_at(point, body, 12.).unwrap().0, direction);
        }
        assert_eq!(resize_at(pos2(60., 14.), body, 12.), None);
        assert_eq!(
            resize_at(pos2(60., 3.), body.expand(12.), 0.).unwrap().0,
            North
        );
    }
}
