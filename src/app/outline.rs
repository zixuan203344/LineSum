//! A view of the notebook's existing separator index. No second copy of the
//! document or its titles; only visible rows need title parsing and layout.
use super::{NotebookApp, egui, shortcuts};
use crate::engine::separator_title;
use egui::{Align2, FontId, Id, Rect, RichText, Sense, Ui, pos2, vec2};

const ROW_HEIGHT: f32 = 29.;

enum Action {
    Jump(usize, Id),
    Rename(usize),
    Hide,
}

impl NotebookApp {
    pub(crate) fn toggle_outline(&mut self, ctx: &egui::Context) {
        self.settings.show_outline = !self.settings.show_outline;
        ctx.request_repaint();
    }

    pub(super) fn outline_panel(&mut self, ctx: &egui::Context) {
        if !self.settings.show_outline {
            return;
        }
        let max = (ctx.available_rect().width() - 424.).clamp(140., 360.);
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(egui::Margin::symmetric(8, 6));
        let panel = egui::SidePanel::left(Id::new("linesum-outline"))
            .frame(frame)
            .resizable(true)
            .default_width(185.)
            .width_range(140.0..=max)
            .show(ctx, |ui| self.outline_contents(ui));

        let Some(action) = panel.inner else { return };
        let row = match action {
            Action::Jump(n, _) | Action::Rename(n) => n,
            Action::Hide => {
                self.toggle_outline(ctx);
                return;
            }
        };
        self.candidates.clear();
        self.hover = None;
        self.set_cursor(ctx, self.book.range(row).end);
        match action {
            Action::Jump(n, id) if self.groups.header_click.is_pair(ctx, id) => {
                self.toggle_group(ctx, n)
            }
            Action::Rename(n) => self.rename_group(ctx, n),
            _ => {}
        }
        ctx.request_repaint();
    }

    fn outline_contents(&self, ui: &mut Ui) -> Option<Action> {
        let headers = self.book.separators();
        let mut action = None;
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        ui.spacing_mut().button_padding = vec2(4., 3.);
        ui.horizontal(|ui| {
            ui.strong("分组大纲");
            if ui.available_width() >= 78. {
                ui.weak(headers.len().to_string());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("隐藏大纲").clicked() {
                    action = Some(Action::Hide);
                }
            });
        });
        ui.separator();
        if headers.is_empty() {
            ui.add_space((ui.available_height() * 0.22).min(42.));
            ui.vertical_centered(|ui| {
                ui.weak("暂无分组");
                ui.label(RichText::new("单独一行输入 --- 新建分组").size(12.).weak());
            });
            return action;
        }

        let current = self.row();
        let active = headers.partition_point(|&n| n <= current).checked_sub(1);
        let hint = ui.available_height() > 130.;
        let height = (ui.available_height() - if hint { 24. } else { 0. }).max(1.);
        ui.spacing_mut().item_spacing.y = 2.;
        ui.spacing_mut().scroll.floating = false;
        ui.spacing_mut().scroll.bar_width = 5.;
        let rows_id = Id::new(("outline-rows", &self.document_path));
        // show_rows has a known height. Never inherit an animated scrollbar
        // from the much smaller viewport reported during minimize/restore.
        let gap = ui.spacing().item_spacing.y;
        let stride = ROW_HEIGHT + gap;
        let overflow = stride * headers.len() as f32 - gap > height + 0.5;
        let scroll_id = rows_id.with(overflow);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .scroll_bar_visibility(if overflow {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            } else {
                egui::scroll_area::ScrollBarVisibility::AlwaysHidden
            })
            .auto_shrink([false, false])
            .min_scrolled_height(ROW_HEIGHT.min(height))
            .max_height(height);

        // Follow keyboard navigation without fighting manual scrolling or
        // moving an already visible item between clicks of a double-click.
        let active_id = ui.id().with("outline-active");
        let changed = ui.data_mut(|d| {
            let last = d.get_temp::<(Id, Option<usize>)>(active_id);
            if last == Some((scroll_id, active)) {
                return false;
            }
            d.insert_temp(active_id, (scroll_id, active));
            true
        });
        if !overflow {
            scroll = scroll.vertical_scroll_offset(0.);
        } else if changed {
            // A caret above the first header belongs at the top too.
            let index = active.unwrap_or(0);
            let offset =
                egui::scroll_area::State::load(ui.ctx(), ui.make_persistent_id(Id::new(scroll_id)))
                    .map_or(0., |s| s.offset.y);
            let top = index as f32 * stride;
            if top < offset || top + ROW_HEIGHT > offset + height {
                scroll = scroll.vertical_scroll_offset((top - (height - ROW_HEIGHT) * 0.5).max(0.));
            }
        }
        scroll.show_rows(ui, ROW_HEIGHT, headers.len(), |ui, range| {
            for index in range {
                let n = headers[index];
                let title = separator_title(&self.book.rows[n].source)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("未命名分组");
                let selected = active == Some(index);
                let folded = self.groups.hidden(n + 1);
                let response = outline_row(ui, rows_id.with(n), n, title, selected, folded);
                if response.clicked() {
                    // A partially visible row must stay under the pointer for
                    // the second click, not re-center as for a keyboard jump.
                    ui.data_mut(|d| d.insert_temp(active_id, (scroll_id, Some(index))));
                    action = Some(Action::Jump(n, response.id));
                }
                response.context_menu(|ui| {
                    let key = self
                        .settings
                        .shortcuts
                        .label(shortcuts::Action::RenameGroup);
                    if ui
                        .add(egui::Button::new("重命名分组").shortcut_text(key))
                        .clicked()
                    {
                        action = Some(Action::Rename(n));
                        ui.close_menu();
                    }
                });
            }
        });
        if hint {
            ui.add_space(3.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("单击定位 · 双击折叠").size(12.).weak());
            });
        }
        action
    }
}

fn outline_row(
    ui: &mut Ui,
    id: Id,
    row: usize,
    title: &str,
    selected: bool,
    folded: bool,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    let y = rect.center().y;
    let accent = visuals.hyperlink_color;
    if selected {
        painter.rect_filled(rect, 5., visuals.selection.bg_fill);
        painter.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 1.5, y), vec2(3., 17.)),
            2.,
            accent,
        );
    } else if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 5., visuals.widgets.hovered.bg_fill);
    }
    let ink = if selected {
        accent
    } else {
        visuals.text_color()
    };
    let number = painter.text(
        pos2(rect.right() - 6., y),
        Align2::RIGHT_CENTER,
        (row + 1).to_string(),
        FontId::monospace(12.),
        if selected {
            accent
        } else {
            visuals.weak_text_color()
        },
    );
    let center = pos2(rect.left() + 12., y);
    let points = if folded {
        [vec2(-2., -3.), vec2(1., 0.), vec2(-2., 3.)]
    } else {
        [vec2(-3., -1.), vec2(0., 2.), vec2(3., -1.)]
    };
    for pair in points.windows(2) {
        painter.line_segment([center + pair[0], center + pair[1]], (1.5, ink));
    }
    let x = rect.left() + 23.;
    let text = egui::WidgetText::from(RichText::new(title).size(13.5).color(ink));
    let galley = text.into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (number.left() - x - 6.).max(1.),
        egui::TextStyle::Body,
    );
    painter.galley(pos2(x, y - galley.size().y * 0.5), galley, ink);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.set_max_width(320.);
            ui.add(egui::Label::new(title).wrap());
            let verb = if folded { "展开" } else { "折叠" };
            ui.weak(format!("第 {} 行 · 双击{verb} · 右键重命名", row + 1));
        })
}
