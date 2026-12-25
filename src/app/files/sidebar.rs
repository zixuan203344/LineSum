//! Presentation only: the parent owns file operations, dialogs and persistence.
use super::{Action, Entry};
use crate::app::row_click::RowClick;
use eframe::egui::{self, Color32, Id, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::path::{Path, PathBuf};

const ROW_HEIGHT: f32 = 29.;
const GUTTER: i8 = 8;

// Keep only source indices. The hot path never copies/scans all filenames and
// show_rows only lays out visible ones, even for a large imported folder.
#[derive(Default, Clone)]
struct List {
    source: Option<(usize, usize, bool)>,
    visible: Vec<usize>,
    selected: Option<(usize, PathBuf)>,
    active: PathBuf,
    active_index: Option<usize>,
    click: RowClick,
}

impl List {
    fn refresh(&mut self, entries: &[Entry], active: &Path, archived: bool) -> Option<usize> {
        let source = (entries.as_ptr() as usize, entries.len(), archived);
        let active_changed = self.active != active;
        let tab_changed = self.source.is_some_and(|(_, _, old)| old != archived);
        let selection_changed = self.selected.as_ref().is_some_and(|(i, path)| {
            entries
                .get(*i)
                .is_none_or(|e| e.path != *path || e.archived != archived)
        });
        if self.source == Some(source) && !active_changed && !selection_changed {
            return None;
        }

        let mut current = None;
        self.click = RowClick::default();
        let mut selected = None;
        self.visible.clear();
        for (i, entry) in entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.archived == archived)
        {
            if entry.path == active {
                current = Some(self.visible.len());
            }
            if !active_changed
                && self
                    .selected
                    .as_ref()
                    .is_some_and(|(_, p)| entry.path == *p)
            {
                selected = Some(i);
            }
            self.visible.push(i);
        }
        // A manually typed Windows path can differ in case from the library
        // entry. Resolve that only on cache misses, never for each painted row.
        if cfg!(windows) && current.is_none() {
            current = self
                .visible
                .iter()
                .position(|&i| super::same_path(&entries[i].path, active));
        }
        self.active = active.to_owned();
        self.active_index = current.map(|index| self.visible[index]);
        self.selected = selected
            .or(self.active_index)
            .map(|i| (i, entries[i].path.clone()));
        self.source = Some(source);
        if active_changed || tab_changed {
            current
        } else {
            None
        }
    }
}

pub(super) fn show(
    ctx: &egui::Context,
    entries: &[Entry],
    active: &Path,
    archived: &mut bool,
    dirty: bool,
) -> Option<Action> {
    let max = (ctx.available_rect().width() - 424.).clamp(140., 360.);
    let id = Id::new("facit-file-list");
    // Move the cache out rather than cloning the index vector every frame.
    let mut list = ctx
        .data_mut(|d| d.remove_temp::<List>(id))
        .unwrap_or_default();
    let mut action = None;
    let frame = egui::Frame::new()
        .fill(ctx.style().visuals.panel_fill)
        .inner_margin(egui::Margin::symmetric(GUTTER, 6));
    egui::SidePanel::left(id)
        .frame(frame)
        .resizable(true)
        .default_width(185.)
        .width_range(140.0..=max)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            ui.spacing_mut().button_padding = vec2(4., 3.);
            let compact = ui.available_height() < 210.;
            heading(ui, compact, &mut action);
            if !compact {
                shortcuts(ui, &mut action);
            }

            let mut reveal = list.refresh(entries, active, *archived);
            let count = list.visible.len();
            if tabs(ui, archived, count, entries.len() - count) {
                reveal = list.refresh(entries, active, *archived);
            }
            ui.separator();
            if list.visible.is_empty() {
                empty(ui, *archived);
                return;
            }

            let hint = ui.available_height() > 130.;
            let height = (ui.available_height() - if hint { 24. } else { 0. }).max(1.);
            // Reserve a slim gutter for the scrollbar so that it never covers
            // the ellipsis at the end of a row.
            ui.spacing_mut().scroll.floating = false;
            ui.spacing_mut().scroll.bar_width = 5.;
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("file-rows", *archived))
                .auto_shrink([false, false])
                .min_scrolled_height(ROW_HEIGHT.min(height))
                .max_height(height);
            ui.spacing_mut().item_spacing.y = 2.;
            if let Some(index) = reveal {
                let stride = ROW_HEIGHT + ui.spacing().item_spacing.y;
                scroll = scroll.vertical_scroll_offset(
                    (index as f32 * stride - (height - stride) * 0.5).max(0.),
                );
            }
            scroll.show_rows(ui, ROW_HEIGHT, list.visible.len(), |ui, range| {
                for &i in &list.visible[range] {
                    let entry = &entries[i];
                    let selected = list.selected.as_ref().is_some_and(|(n, _)| i == *n);
                    if row(
                        ui,
                        entry,
                        list.active_index == Some(i),
                        selected,
                        dirty,
                        &mut list.click,
                        &mut action,
                    ) {
                        list.selected = Some((i, entry.path.clone()));
                        ui.ctx().request_repaint();
                    }
                }
            });
            if hint {
                ui.add_space(3.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("双击打开 · 右键管理").size(12.).weak());
                });
            }
        });

    list.click.finish_frame(ctx);
    if action.is_some() {
        // Actions may mutate membership or reorder entries without reallocating.
        list.source = None;
    }
    ctx.data_mut(|d| d.insert_temp(id, list));
    action
}

fn heading(ui: &mut Ui, compact: bool, action: &mut Option<Action>) {
    ui.horizontal(|ui| {
        ui.strong(if compact { "文件" } else { "文件列表" });
        if compact {
            ui.menu_button("＋", |ui| {
                for (label, command) in [
                    ("新建文本文件…", Action::New),
                    ("添加 TXT 文件…", Action::Add),
                    ("添加文件夹…", Action::AddFolder),
                    ("另存为…", Action::SaveAs),
                ] {
                    if ui.button(label).clicked() {
                        *action = Some(command);
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text("新建、添加文件或另存为");
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("收起")
                .on_hover_text("隐藏文件列表")
                .clicked()
            {
                *action = Some(Action::Hide);
            }
        });
    });
}

fn shortcuts(ui: &mut Ui, action: &mut Option<Action>) {
    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
    let narrow = width < 74.;
    for pair in [
        [
            ("新建", "新建文本文件", Action::New),
            ("另存为", "将当前文档另存为新文件", Action::SaveAs),
        ],
        [
            ("添加文件", "添加一个或多个 TXT 文件", Action::Add),
            (
                if narrow {
                    "添加目录"
                } else {
                    "添加文件夹"
                },
                "添加文件夹中的 TXT 文件",
                Action::AddFolder,
            ),
        ],
    ] {
        ui.horizontal(|ui| {
            for (label, tip, command) in pair {
                let mut title = RichText::new(label).size(if narrow { 12. } else { 13. });
                if matches!(command, Action::New) {
                    title = title.color(ui.visuals().hyperlink_color).strong();
                }
                if ui
                    .add_sized([width, 25.], egui::Button::new(title))
                    .on_hover_text(tip)
                    .clicked()
                {
                    *action = Some(command);
                }
            }
        });
    }
}

fn tabs(ui: &mut Ui, archived: &mut bool, visible: usize, other: usize) -> bool {
    let before = *archived;
    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
    ui.horizontal(|ui| {
        for (archive, name) in [(false, "常规"), (true, "已存档")] {
            let count = if before == archive { visible } else { other };
            let title = if width >= 76. && count < 1000 {
                format!("{name} {count}")
            } else {
                name.to_owned()
            };
            if ui
                .add_sized(
                    [width, 25.],
                    egui::SelectableLabel::new(before == archive, RichText::new(title).size(13.)),
                )
                .on_hover_ui(|ui| {
                    ui.label(format!("{name} · {count} 个文件"));
                    if archive {
                        ui.weak("存档只改变列表分类，双击仍可打开。");
                    }
                })
                .clicked()
            {
                *archived = archive;
            }
        }
    });
    before != *archived
}

fn empty(ui: &mut Ui, archived: bool) {
    ui.add_space((ui.available_height() * 0.22).min(42.));
    ui.vertical_centered(|ui| {
        ui.weak(if archived {
            "暂无存档"
        } else {
            "暂无文件"
        });
        if ui.available_height() >= 42. {
            let help = if archived {
                "右键文件即可存档"
            } else {
                "新建或添加 TXT 文件"
            };
            ui.label(RichText::new(help).size(12.).weak());
        }
    });
}

fn row(
    ui: &mut Ui,
    entry: &Entry,
    active: bool,
    selected: bool,
    dirty: bool,
    click: &mut RowClick,
    action: &mut Option<Action>,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let menu_area = Rect::from_min_max(
        pos2(rect.right() - 26., rect.top() + 2.),
        rect.max - vec2(2., 2.),
    );
    let file_area = Rect::from_min_max(rect.min, pos2(menu_area.left(), rect.bottom()));
    let id = ui.id().with(&entry.path);
    let file = ui.interact(file_area, id, Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let name = entry
        .path
        .file_name()
        .unwrap_or(entry.path.as_os_str())
        .to_string_lossy();
    file.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &*name)
    });
    let visuals = ui.visuals();
    let accent = visuals.hyperlink_color;
    let fill = if selected {
        visuals.selection.bg_fill
    } else if hovered || file.has_focus() {
        visuals.widgets.hovered.bg_fill
    } else if active {
        visuals.panel_fill.lerp_to_gamma(accent, 0.08)
    } else {
        Color32::TRANSPARENT
    };
    let ink = if active { accent } else { visuals.text_color() };
    let y = rect.center().y;
    let painter = ui.painter();
    painter.rect_filled(rect, 5., fill);
    if active {
        painter.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 1.5, y), vec2(3., 17.)),
            2.,
            accent,
        );
    }
    let mut x = rect.left() + 8.;
    if rect.width() >= 148. {
        let icon = Rect::from_center_size(pos2(x + 5.5, y), vec2(11., 14.));
        let stroke = Stroke::new(
            1_f32,
            if active {
                accent
            } else {
                visuals.weak_text_color()
            },
        );
        painter.rect_stroke(icon, 2., stroke, egui::StrokeKind::Inside);
        painter.hline((x + 3.)..=(x + 8.), y - 2., stroke);
        painter.hline((x + 3.)..=(x + 7.), y + 1., stroke);
        x += 18.;
    }
    let mut right = file_area.right() - 2.;
    if active && dirty {
        painter.circle_filled(pos2(right - 3., y), 3., visuals.warn_fg_color);
        right -= 11.;
    }
    let title = egui::WidgetText::from(RichText::new(name.as_ref()).size(13.5).color(ink));
    let galley = title.into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (right - x).max(1.),
        egui::TextStyle::Body,
    );
    painter.galley(pos2(x, y - galley.size().y / 2.), galley, ink);

    let mut select = file.clicked() || file.secondary_clicked();
    if file.clicked() && click.is_pair(ui.ctx(), file.id) {
        *action = Some(Action::Open(entry.path.clone()));
    }
    file.context_menu(|ui| menu(ui, entry, active, action));
    file.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.set_max_width(360.);
            if active {
                ui.colored_label(
                    accent,
                    if dirty {
                        "当前文件 · 待保存"
                    } else {
                        "当前文件"
                    },
                );
            }
            ui.add(egui::Label::new(entry.path.to_string_lossy()).wrap());
            ui.weak("双击打开 · 右键管理");
        });

    if selected || active || hovered || select {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with("more"))
                .max_rect(menu_area)
                .layout(egui::Layout::centered_and_justified(
                    egui::Direction::LeftToRight,
                )),
        );
        let dots = egui::menu::menu_custom_button(
            &mut child,
            egui::Button::new(RichText::new("…").size(16.)).frame(false),
            |ui| menu(ui, entry, active, action),
        );
        select |= dots.response.clicked();
        dots.response.on_hover_text("文件操作");
    }
    select
}

fn menu(ui: &mut Ui, entry: &Entry, active: bool, action: &mut Option<Action>) {
    ui.set_width(170.);
    ui.spacing_mut().item_spacing.y = 3.;
    ui.spacing_mut().button_padding = vec2(6., 4.);
    if ui.button("打开").clicked() {
        *action = Some(Action::Open(entry.path.clone()));
    }
    if active && ui.button("另存为…").clicked() {
        *action = Some(Action::SaveAs);
    }
    if ui.button("重命名…").clicked() {
        *action = Some(Action::Rename(entry.path.clone()));
    }
    if ui.button("复制完整路径").clicked() {
        *action = Some(Action::CopyPath(entry.path.clone()));
    }
    ui.separator();
    if ui
        .button(if entry.archived {
            "移出存档"
        } else {
            "存档"
        })
        .on_hover_text("仅改变列表分类，不移动磁盘文件")
        .clicked()
    {
        let path = entry.path.clone();
        *action = Some(if entry.archived {
            Action::Restore(path)
        } else {
            Action::Archive(path)
        });
    }
    if ui
        .button("从列表移除")
        .on_hover_text("保留磁盘上的文件")
        .clicked()
    {
        *action = Some(Action::Remove(entry.path.clone()));
    }
    ui.separator();
    if ui
        .button(RichText::new("删除到回收站…").color(ui.visuals().error_fg_color))
        .on_hover_text("从磁盘删除文件并移入回收站")
        .clicked()
    {
        *action = Some(Action::Delete(entry.path.clone()));
    }
    if action.is_some() {
        ui.close_menu();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn active_file_uses_the_library_path_even_if_typed_in_another_case() {
        let entries = [
            Entry {
                path: r"D:\Notes\old.txt".into(),
                archived: true,
                ..Default::default()
            },
            Entry {
                path: r"D:\Notes\账单.txt".into(),
                ..Default::default()
            },
        ];
        let active = Path::new("d:/notes/账单.TXT");
        let mut list = List::default();
        assert_eq!(list.refresh(&entries, active, false), Some(0));
        assert_eq!(list.active_index, Some(1));
        assert_eq!(list.selected, Some((1, entries[1].path.clone())));
        assert_eq!(list.refresh(&entries, active, false), None);
        assert_eq!(list.active_index, Some(1));
        assert_eq!(list.refresh(&entries, active, true), None);
        assert_eq!(list.active_index, None);
        assert_eq!(list.selected, None);
    }

    #[test]
    fn archived_rows_can_be_selected_then_opened_at_minimum_width() {
        let ctx = egui::Context::default();
        let entries = [
            Entry {
                path: "first.txt".into(),
                ..Default::default()
            },
            Entry {
                path: "other.txt".into(),
                archived: true,
                ..Default::default()
            },
            Entry {
                path: "third.txt".into(),
                archived: true,
                ..Default::default()
            },
        ];
        let mut archived = true;
        let mut render = |events| {
            let mut action = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(580., 400.))),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                action = show(ctx, &entries, &entries[0].path, &mut archived, false);
                assert!(ctx.available_rect().width() >= 400.);
            });
            (output, action)
        };
        let (frame, _) = render(vec![]);
        let find = |name: &str| {
            frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("archived file visible")
        };
        let mut click = |pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = render(vec![egui::Event::PointerMoved(pos), button(true)]);
            render(vec![button(false)]).1
        };
        // Two rapid clicks on different files only change the selection.
        assert!(click(find("third.txt")).is_none());
        assert!(click(find("other.txt")).is_none());
        let selected = ctx
            .data(|d| d.get_temp::<List>(Id::new("facit-file-list")))
            .unwrap()
            .selected;
        assert_eq!(selected, Some((1, entries[1].path.clone())));
        assert!(
            matches!(click(find("other.txt")), Some(Action::Open(path)) if path == entries[1].path)
        );
    }
}
