//! A virtualized bottom panel that spans both columns, including the sidebar.
use super::{Appearance, Command, NotebookApp, Record, bar_frame, remove_thousands_separators};
use eframe::egui::{self, Button, FontId, RichText, Sense, Ui, pos2, vec2};

const ROW_HEIGHT: f32 = 28.;
const ACTION_WIDTH: f32 = 46.;

impl NotebookApp {
    pub(in crate::app) fn history_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("history")
            .frame(bar_frame(ctx))
            .resizable(true)
            .default_height(196.)
            .height_range(88.0..=(ctx.screen_rect().height() * 0.5).max(88.))
            .show(ctx, |ui| {
                let theme = self.settings.appearance.theme();
                ui.spacing_mut().item_spacing = vec2(5., 2.);
                ui.horizontal(|ui| {
                    ui.set_height(26.);
                    ui.strong("计算历史");
                    ui.label(
                        RichText::new(format!("{} 条", self.history.len())).color(theme.accent),
                    );
                    if ui.available_width() >= 410. {
                        ui.label(RichText::new("单击插入算式 · 右键复制结果").color(theme.muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("收起").clicked() {
                            self.settings.history_open = false;
                            self.focus_editor = true;
                        }
                        let unlocked = self.history.iter().any(|record| !record.locked);
                        if ui
                            .add_enabled(unlocked, Button::new("清除未锁定记录").small())
                            .clicked()
                        {
                            self.history.retain(|record| record.locked);
                        }
                    });
                });
                if self.history.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.weak("按 Enter 提交算式后，记录会显示在这里。");
                    });
                    return;
                }
                let mut delete = None;
                let mut copied = false;
                egui::ScrollArea::vertical()
                    .id_salt("history-list")
                    .auto_shrink([false, false])
                    .min_scrolled_height(ROW_HEIGHT)
                    .show_rows(ui, ROW_HEIGHT, self.history.len(), |ui, rows| {
                        for i in rows {
                            let record = &mut self.history[i];
                            ui.horizontal(|ui| {
                                let hit = entry(ui, &self.settings.appearance, record, i);
                                if hit.clicked() {
                                    self.pending = Some(Command::Insert(record.expression.clone()));
                                }
                                if hit.secondary_clicked() {
                                    ctx.copy_text(remove_thousands_separators(&record.result));
                                    copied = true;
                                }
                                let size = vec2(ACTION_WIDTH, 24.);
                                let name = if record.locked { "解锁" } else { "锁定" };
                                if ui
                                    .add_sized(size, Button::new(name).selected(record.locked))
                                    .clicked()
                                {
                                    record.locked = !record.locked;
                                }
                                if ui
                                    .add_enabled(!record.locked, Button::new("删除").min_size(size))
                                    .clicked()
                                {
                                    delete = Some(i);
                                }
                            });
                        }
                    });
                if let Some(i) = delete {
                    self.history.remove(i);
                }
                if copied {
                    self.set_status("已复制历史结果");
                }
            });
    }
}

// Make the entire expression/result band one hit target, including whitespace.
// Reserve the action cells first so a long result cannot push them offscreen.
fn entry(ui: &mut Ui, appearance: &Appearance, record: &Record, index: usize) -> egui::Response {
    let width = ui.available_width() - 2. * (ACTION_WIDTH + ui.spacing().item_spacing.x);
    let (rect, hit) = ui.allocate_exact_size(vec2(width.max(60.), ROW_HEIGHT), Sense::click());
    let theme = appearance.theme();
    let mut fill = theme.ink;
    if hit.hovered() || hit.has_focus() {
        fill = fill.lerp_to_gamma(theme.accent, 0.14);
    } else if record.locked {
        fill = fill.lerp_to_gamma(theme.lock, 0.08);
    } else if index % 2 == 1 {
        fill = fill.lerp_to_gamma(theme.border, 0.12);
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4., fill);
    let y = rect.center().y;
    let x = rect.left() + rect.width() * 0.64;
    let font = FontId::monospace(appearance.font_size().clamp(14., 18.));
    painter.text(
        pos2(x, y),
        egui::Align2::CENTER_CENTER,
        "=",
        font.clone(),
        theme.muted,
    );
    let mut clipped = false;
    for (text, left, right, color, align_right) in [
        (
            &record.expression,
            rect.left() + 8.,
            x - 12.,
            ui.visuals().text_color(),
            false,
        ),
        (
            &record.result,
            x + 12.,
            rect.right() - 8.,
            theme.accent,
            true,
        ),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(1.));
        appearance.fonts.style_job(&mut job);
        appearance.fonts.style_sizes(
            &mut job,
            font.size,
            font.size + appearance.text_size() - appearance.font_size(),
        );
        let galley = painter.layout_job(job);
        clipped |= galley.elided;
        let start = if align_right {
            right - galley.size().x
        } else {
            left
        };
        painter.galley(pos2(start, y - galley.size().y / 2.), galley, color);
    }
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if clipped {
        hit.on_hover_ui(|ui| {
            ui.set_max_width(440.);
            ui.label(&record.expression);
            ui.label(RichText::new(&record.result).color(theme.accent));
        })
    } else {
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use egui::{Context, Event, FullOutput, PointerButton, Pos2, Rect};

    fn setup(count: usize) -> (Context, NotebookApp) {
        let ctx = Context::default();
        crate::app::configure_style(&ctx);
        let mut app = NotebookApp::from_document(String::new(), Default::default());
        app.document_path.clear();
        app.settings.history_open = true;
        app.history = (0..count)
            .map(|i| Record {
                expression: format!("{}+10", 1230 + i),
                result: format!("1 {} 元", 240 + i),
                locked: false,
            })
            .collect();
        (ctx, app)
    }

    fn render(ctx: &Context, app: &mut NotebookApp, width: f32, events: Vec<Event>) -> FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }

    fn bounds(ctx: &Context) -> Rect {
        egui::panel::PanelState::load(ctx, egui::Id::new("history"))
            .unwrap()
            .rect
    }

    fn label(ctx: &Context, output: &FullOutput, name: &str) -> Rect {
        let area = bounds(ctx);
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if area.contains(t.pos) && t.galley.text() == name => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing history label {name}"))
    }

    #[test]
    fn history_spans_the_sidebar_and_reserves_space_for_both_columns() {
        for width in [580., 980.] {
            let (ctx, mut app) = setup(200);
            app.toggle_files(&ctx);
            app.history[0].expression = "1234+".repeat(100);
            app.history[0].result = "82".repeat(120);
            render(&ctx, &mut app, width, vec![]);
            let output = render(&ctx, &mut app, width, vec![]);
            let area = bounds(&ctx);
            assert!(
                area.width() > width - 40. && area.height() >= 190.,
                "{area:?}"
            );
            let eq = label(&ctx, &output, "=");
            let expr = label(&ctx, &output, &app.history[0].expression);
            let result = label(&ctx, &output, &app.history[0].result);
            let next = label(&ctx, &output, &app.history[1].result);
            let lock = label(&ctx, &output, "锁定");
            let delete = label(&ctx, &output, "删除");
            assert!(expr.left() < 50. && expr.right() < eq.left());
            assert!(eq.right() < result.left() && result.right() < lock.left());
            assert!((result.right() - next.right()).abs() < 1.);
            assert!(lock.right() < delete.left() && delete.right() < area.right());
            assert!(delete.right() > width - 65.);
            // The list only lays out the visible rows, not all 200.
            let visible = output
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "="))
                .count();
            assert!((4..10).contains(&visible));
        }
    }

    #[test]
    fn history_actions_do_not_overlap_and_locked_rows_survive_clearing() {
        let (ctx, mut app) = setup(3);
        let draw = |app: &mut NotebookApp| render(&ctx, app, 760., vec![]);
        let click = |app: &mut NotebookApp, pos: Pos2, button| {
            let event = |pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(&ctx, app, 760., vec![Event::PointerMoved(pos), event(true)]);
            render(&ctx, app, 760., vec![event(false)])
        };
        draw(&mut app);
        let frame = draw(&mut app);
        let center = |name| label(&ctx, &frame, name).center();
        let copied = click(&mut app, center("1 240 元"), PointerButton::Secondary);
        assert!(
            copied
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "1240 元"))
        );
        click(&mut app, center("锁定"), PointerButton::Primary);
        draw(&mut app);
        click(&mut app, center("删除"), PointerButton::Primary);
        assert_eq!(app.history.len(), 3);
        click(&mut app, center("清除未锁定记录"), PointerButton::Primary);
        assert_eq!(app.history.len(), 1);
        assert!(app.history[0].locked && app.document.is_empty());
        let blank = center("=") - vec2(80., 0.);
        click(&mut app, blank, PointerButton::Primary);
        draw(&mut app);
        assert_eq!(app.document, "1230+10");
        click(&mut app, center("收起"), PointerButton::Primary);
        assert!(!app.settings.history_open);
    }
}
