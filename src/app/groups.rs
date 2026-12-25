//! Folding changes only the view. All source lines, their locks, and their
//! calculated values stay in the notebook.
use super::*;
use crate::engine::separator_title;
use egui::{Align2, Rect, Sense, Stroke, pos2, vec2};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Groups {
    // Sorted by header; the two endpoints are always visible.
    folds: Vec<Fold>,
    last_header_click: Option<(usize, f64)>,
    rename: Option<Rename>,
}

struct Fold {
    header: usize,
    end: usize,
    title: String,
    ordinal: usize,
    occurrences: usize,
}

struct Rename {
    header: usize,
    draft: String,
    select_all: bool,
    composing: bool,
}

// Walk just the separators, not all of the document's calculation rows.
fn headers(book: &Notebook) -> HashMap<&str, Vec<usize>> {
    let mut index = HashMap::<_, Vec<_>>::new();
    let mut n = 0;
    while let Some(row) = book.rows.get(n) {
        if let Some(title) = separator_title(&row.source) {
            index.entry(title).or_default().push(n);
        }
        n = book.section_end(n);
    }
    index
}

impl Groups {
    pub(super) fn has_folds(&self) -> bool {
        !self.folds.is_empty()
    }

    fn containing(&self, row: usize) -> Option<usize> {
        let i = self
            .folds
            .partition_point(|f| f.header < row)
            .checked_sub(1)?;
        (row < self.folds[i].end).then_some(i)
    }

    pub(super) fn hidden(&self, row: usize) -> bool {
        self.containing(row).is_some()
    }

    pub(super) fn reveal(&mut self, row: usize) -> bool {
        let Some(i) = self.containing(row) else {
            return false;
        };
        self.folds.remove(i);
        true
    }

    fn toggle(&mut self, book: &Notebook, header: usize) {
        let Some(row) = book.rows.get(header) else {
            return;
        };
        let Some(title) = separator_title(&row.source) else {
            return;
        };
        let end = book.section_end(header);
        if header + 1 >= end || self.reveal(header + 1) {
            return;
        }
        let index = headers(book);
        let same = &index[title];
        let i = self.folds.partition_point(|f| f.header < header);
        self.folds.insert(
            i,
            Fold {
                header,
                end,
                title: title.to_owned(),
                ordinal: same.partition_point(|&n| n < header),
                occurrences: same.len(),
            },
        );
    }

    pub(super) fn sync(&mut self, book: &Notebook) {
        // An edit can put an unrelated separator at the same row.
        self.last_header_click = None;
        self.rename = None;
        if self.folds.is_empty() {
            return;
        }
        let index = headers(book);
        self.folds.retain_mut(|fold| {
            let Some(same) = index.get(fold.title.as_str()) else {
                return false;
            };
            // Repeated anonymous headers are common. Don't transfer a fold to
            // a different one after an ambiguous insertion/deletion.
            if same.len() != fold.occurrences {
                return false;
            }
            let header = same[fold.ordinal];
            let end = book.section_end(header);
            // In particular, deleting the following header must not silently
            // swallow the newly joined section.
            if end - header != fold.end - fold.header {
                return false;
            }
            fold.header = header;
            fold.end = end;
            true
        });
        self.folds.sort_unstable_by_key(|f| f.header);
    }
}

impl NotebookApp {
    pub(super) fn toggle_group(&mut self, ctx: &egui::Context, header: usize) {
        self.groups.toggle(&self.book, header);
        if self.groups.hidden(self.row()) {
            self.set_cursor(ctx, self.book.range(header).end);
        }
        self.hover = None;
        self.candidates.clear();
        self.focus_editor = true;
        self.galley = None;
        ctx.request_repaint();
    }

    pub(super) fn group_header(&mut self, ui: &mut egui::Ui, n: usize, rect: Rect) {
        let Some(title) = separator_title(&self.book.rows[n].source) else {
            return;
        };
        let total = self.book.section_end(n) - n - 1;
        let folded = self.groups.hidden(n + 1);
        let response = ui
            .interact(rect, ui.id().with(("group", n)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let theme = self.settings.appearance.theme();
        let painter = ui.painter_at(rect);
        let fg = if folded || response.hovered() {
            theme.accent
        } else {
            theme.muted
        };
        let y = rect.center().y;
        let size = self
            .settings
            .appearance
            .font_size()
            .min(rect.height() * 0.78)
            .clamp(10., 18.);
        let count = painter.text(
            pos2(rect.right() - 5., y),
            Align2::RIGHT_CENTER,
            format!("{total} 行"),
            FontId::proportional(size.min(13.)),
            fg,
        );
        // A drawn chevron works even with fonts lacking disclosure glyphs.
        let center = pos2(rect.left() + 10., y);
        let points = if folded {
            [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
        } else {
            [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
        };
        for pair in points.windows(2) {
            painter.line_segment(
                [center + pair[0], center + pair[1]],
                Stroke::new(1.7_f32, fg),
            );
        }
        let label = if title.is_empty() {
            "未命名分组"
        } else {
            title
        };
        let x = rect.left() + 23.;
        let mut job = egui::text::LayoutJob::simple_singleline(
            label.to_owned(),
            FontId::proportional(size),
            fg,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((count.left() - x - 30.).max(1.));
        let galley = ui.fonts(|fonts| fonts.layout_job(job));
        let start = x + galley.size().x + 9.;
        let end = count.left() - 9.;
        if start < end {
            painter.hline(start..=end, y, Stroke::new(1_f32, fg.gamma_multiply(0.54)));
        }
        let clipped = galley.elided;
        painter.galley(pos2(x, y - galley.size().y / 2.), galley, fg);
        let response = response.on_hover_ui(|ui| {
            if clipped {
                ui.label(label);
            }
            let action = if folded {
                "双击展开"
            } else {
                "双击折叠"
            };
            let key = self
                .settings
                .shortcuts
                .label(super::shortcuts::Action::RenameGroup);
            ui.label(if key.is_empty() {
                format!("{action} · 右键重命名")
            } else {
                format!("{action} · {key} 或右键重命名")
            });
        });
        let ctx = ui.ctx();
        if response.clicked() || response.secondary_clicked() {
            self.candidates.clear();
            self.set_cursor(ctx, self.book.range(n).end);
            self.scroll_to_cursor = false;
            let previous = self.groups.last_header_click.take();
            if response.clicked() {
                // egui's click count is global: two different headers must
                // never count as a double-click. No delayed single-click action.
                let now = ctx.input(|i| i.time);
                let delay = ctx.options(|o| o.input_options.max_double_click_delay);
                if previous.is_some_and(|(row, time)| row == n && now - time <= delay) {
                    self.toggle_group(ctx, n);
                } else {
                    self.groups.last_header_click = Some((n, now));
                }
            }
        }
        response.context_menu(|ui| {
            let key = self
                .settings
                .shortcuts
                .label(super::shortcuts::Action::RenameGroup);
            if ui
                .add(egui::Button::new("重命名分组").shortcut_text(key))
                .clicked()
            {
                ui.close_menu();
                self.rename_group(ctx, n);
            }
        });
    }

    pub(super) fn rename_group(&mut self, ctx: &egui::Context, header: usize) {
        let Some(title) = self
            .book
            .rows
            .get(header)
            .and_then(|row| separator_title(&row.source))
        else {
            return;
        };
        self.groups.last_header_click = None;
        if self.book.locks.contains(&header) {
            self.set_status("分隔行已锁定，请先解锁再重命名");
            self.focus_editor = true;
        } else {
            self.groups.rename = Some(Rename {
                header,
                draft: title.to_owned(),
                select_all: true,
                composing: false,
            });
            self.focus_editor = false;
            self.candidates.clear();
        }
        ctx.request_repaint();
    }

    pub(super) fn group_window(&mut self, ctx: &egui::Context) {
        if let Some((_, time)) = self.groups.last_header_click
            && ctx.input(|i| i.time != time && i.pointer.any_click())
        {
            self.groups.last_header_click = None;
        }
        let Some(mut edit) = self.groups.rename.take() else {
            return;
        };
        let mut cancel = false;
        let mut save = None;
        let mut ime = edit.composing;
        ctx.input(|i| {
            for event in &i.events {
                if let Event::Ime(value) = event {
                    ime = true;
                    edit.composing = matches!(value, egui::ImeEvent::Preedit(s) if !s.is_empty());
                }
            }
        });
        let dialog = egui::Modal::new(egui::Id::new("rename-group")).show(ctx, |ui| {
            ui.set_width(360.);
            ui.heading("重命名分组");
            ui.add_space(5.);
            let mut field = egui::TextEdit::singleline(&mut edit.draft)
                .id_salt(("name", edit.header))
                .desired_width(f32::INFINITY)
                .hint_text("分组名称")
                .return_key(None)
                .show(ui);
            if edit.select_all {
                edit.select_all = false;
                field.response.request_focus();
                field.state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(edit.draft.chars().count()),
                )));
                field.state.clone().store(ctx, field.response.id);
            }
            let line = group_line(&edit.draft);
            if line.is_some() {
                ui.weak("留空并保存可恢复为未命名分组。");
            } else {
                ui.colored_label(
                    self.settings.appearance.theme().error,
                    "请配对方括号，并使用单行名称。",
                );
            }
            ui.add_space(5.);
            ui.horizontal(|ui| {
                let clear = ui
                    .add_enabled(!ime && !edit.draft.is_empty(), egui::Button::new("清除"))
                    .clicked();
                let date = ui.add_enabled(!ime, egui::Button::new("日期")).clicked();
                let time = ui.add_enabled(!ime, egui::Button::new("时间")).clicked();
                let stamp = if date {
                    datetime::date()
                } else if time {
                    datetime::time()
                } else {
                    None
                };
                if clear || stamp.is_some() {
                    // Clicking a button can blur the field. Its stored cursor
                    // still contains the selection, in Unicode character units.
                    let caret = if let Some(stamp) = stamp {
                        let range = field.state.cursor.char_range().map_or_else(
                            || {
                                let end = edit.draft.chars().count();
                                end..end
                            },
                            |range| {
                                let [a, b] = range.sorted();
                                a.index..b.index
                            },
                        );
                        editor::replace(&mut edit.draft, range, &stamp)
                    } else {
                        edit.draft.clear();
                        0
                    };
                    field
                        .state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
                    field.state.store(ctx, field.response.id);
                    field.response.request_focus();
                    ctx.request_repaint();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let enter = !ime
                        && field.response.has_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui
                        .add_enabled(!ime && line.is_some(), egui::Button::new("保存"))
                        .clicked()
                        || enter
                    {
                        save = line;
                    }
                    cancel = ui.button("取消").clicked();
                });
            });
        });
        if cancel || (!ime && dialog.should_close()) {
            self.focus_editor = true;
        } else if let Some(line) = save {
            self.save_group_name(ctx, edit.header, &line);
            self.focus_editor = true;
        } else {
            self.groups.rename = Some(edit);
        }
    }

    fn save_group_name(&mut self, ctx: &egui::Context, header: usize, line: &str) {
        if self.book.locks.contains(&header) {
            self.set_status("分隔行已锁定，请先解锁再重命名");
            return;
        }
        let Some(row) = self.book.rows.get(header) else {
            return;
        };
        if row.source == line
            || separator_title(&row.source).is_none()
            || separator_title(line).is_none()
        {
            return;
        }
        // Renaming cannot insert or remove rows. Re-key the existing folds
        // after the edit, even if this creates another duplicate title.
        let mut folds = std::mem::take(&mut self.groups.folds);
        self.checkpoint(ctx);
        self.replace(ctx, self.book.range(header), line);
        self.checkpoint(ctx);
        if !folds.is_empty() {
            let index = headers(&self.book);
            for fold in &mut folds {
                if fold.header == header {
                    fold.title = separator_title(&self.book.rows[header].source)
                        .unwrap_or_default()
                        .to_owned();
                }
                let same = &index[fold.title.as_str()];
                fold.ordinal = same.partition_point(|&n| n < fold.header);
                fold.occurrences = same.len();
            }
            self.groups.folds = folds;
        }
        self.galley = None;
        ctx.request_repaint();
    }
}

fn group_line(draft: &str) -> Option<String> {
    let name = draft.trim();
    if draft.contains(['\n', '\r']) {
        return None;
    }
    if name.is_empty() {
        return Some("---".into());
    }
    let line = format!("--- [{name}]");
    (separator_title(&line) == Some(name)).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notebook(text: &str) -> Notebook {
        let mut book = Notebook::default();
        assert!(book.edit(text));
        book
    }

    #[test]
    fn folds_never_hide_headers_and_reveal_is_local() {
        let book = notebook("0\n---\n1\n2\n--- [空组]\n--- [末组]\n3\n4");
        let mut groups = Groups::default();
        for n in [5, 1, 4] {
            groups.toggle(&book, n);
        }
        for i in 0..=book.rows.len() {
            assert_eq!(groups.hidden(i), matches!(i, 2 | 3 | 6 | 7), "{i}");
        }
        assert!(!groups.reveal(5));
        assert!(groups.reveal(3));
        assert!(!groups.hidden(2));
        assert!(groups.hidden(7));
        groups.toggle(&book, 5);
        assert!(!groups.has_folds());
    }

    #[test]
    fn edits_above_shift_folds_but_removed_boundaries_never_swallow_other_rows() {
        let mut book = notebook("--- [甲]\n1\n--- [乙]\n2\n--- [丙]\n3");
        let mut groups = Groups::default();
        groups.toggle(&book, 2);
        assert!(book.edit("9\n8\n--- [甲]\n1\n--- [乙]\n2\n--- [丙]\n3"));
        groups.sync(&book);
        assert!(groups.hidden(5));
        assert!(!groups.hidden(3));
        assert!(book.edit("--- [乙]\n2\n--- [丙]\n3"));
        groups.sync(&book);
        assert!(groups.hidden(1));
        assert!(book.edit("--- [乙]\n2\n3"));
        groups.sync(&book);
        assert!(!groups.has_folds());
        groups.toggle(&book, 0);
        assert!(book.edit("2\n3"));
        groups.sync(&book);
        assert!(!groups.has_folds());
    }

    #[test]
    fn duplicate_unnamed_headers_follow_their_ordinal_or_expand() {
        let mut book = notebook("---\n1\n---\n2");
        let mut groups = Groups::default();
        groups.toggle(&book, 2);
        assert!(book.edit("0\n---\n1\n---\n2"));
        groups.sync(&book);
        assert!(!groups.hidden(2));
        assert!(groups.hidden(4));
        assert!(book.edit("0\n---\n2"));
        groups.sync(&book);
        assert!(!groups.has_folds());
    }

    #[test]
    fn rename_is_undoable_preserves_folding_and_respects_locks() {
        let ctx = egui::Context::default();
        let mut app = NotebookApp::from_document("前\n---\n1\n2".into(), Settings::default());
        app.toggle_group(&ctx, 1);
        assert_eq!(app.caret, app.book.range(1).end);
        let name = group_line("  月账 [一]  ").unwrap();
        assert_eq!(name, "--- [月账 [一]]");
        app.save_group_name(&ctx, 1, &name);
        assert_eq!(app.document, "前\n--- [月账 [一]]\n1\n2");
        assert!(app.groups.hidden(3));
        let state = egui::TextEdit::load_state(&ctx, editor_id()).unwrap();
        let current = (state.cursor.char_range().unwrap(), app.document.clone());
        let mut undo = state.undoer();
        assert_eq!(undo.undo(&current).unwrap().1, "前\n---\n1\n2");
        let clear = group_line("　").unwrap();
        app.book.locks.insert(1);
        app.rename_group(&ctx, 1);
        assert!(app.groups.rename.is_none());
        app.save_group_name(&ctx, 1, &clear);
        assert_eq!(app.book.rows[1].source, name);
        app.book.locks.clear();
        app.save_group_name(&ctx, 1, &clear);
        assert_eq!(app.document, "前\n---\n1\n2");
        assert!(app.groups.hidden(3));
        assert!(group_line("A] + [B").is_none());
        assert!(group_line("分组\n下一行").is_none());
    }
}
