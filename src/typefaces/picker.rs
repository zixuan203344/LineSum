//! An editable font picker. Only an open picker touches the shared catalogue;
//! the selected face and the in-progress search string are kept independent.
use super::{Role, catalogue};
use crate::font_list::{Face, search_key};
use eframe::egui::{
    self, AboveOrBelow, Button, Event, ImeEvent, Key, Modifiers, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

const ROW: f32 = 26.;

#[derive(Clone, Default)]
struct Edit {
    text: String,
    original: Option<Face>,
    typed: bool,
    moved: bool,
    composing: bool,
    waiting: bool,
    filter: Option<(String, bool)>,
    hits: Vec<(u8, &'static Face)>,
    cursor: usize,
    offset: f32,
}

impl Edit {
    // The list is already alphabetized. A stable rank sort keeps that order
    // within each class: exact, prefix, substring, including English aliases.
    fn refresh(&mut self, faces: &'static [Face], role: Role, mono: bool) -> bool {
        let query = if self.typed {
            search_key(&self.text)
        } else {
            String::new()
        };
        if self
            .filter
            .as_ref()
            .is_some_and(|(q, m)| q == &query && *m == mono)
        {
            return false;
        }
        self.hits.clear();
        for face in faces.iter().filter(|f| role.accepts(f, mono)) {
            if query.is_empty() {
                self.hits.push((0, face));
            } else if let Some(rank) = face.match_rank(&query) {
                self.hits.push((rank, face));
            }
        }
        self.cursor = 0;
        self.moved = false;
        if query.is_empty() {
            if let Some(old) = &self.original {
                self.cursor = self
                    .hits
                    .iter()
                    .position(|(_, f)| f.name == old.name)
                    .unwrap_or(0);
            }
        } else {
            self.hits.sort_by_key(|&(rank, _)| rank);
        }
        self.filter = Some((query, mono));
        true
    }

    fn exact(&self) -> bool {
        self.filter.as_ref().is_some_and(|(q, _)| !q.is_empty())
            && self.hits.first().is_some_and(|(rank, _)| *rank < 2)
    }

    fn current(&self) -> Option<Face> {
        self.hits.get(self.cursor).map(|&(_, face)| face.clone())
    }

    fn step(&mut self, up: bool) {
        let count = self.hits.len();
        if count != 0 {
            self.cursor = (self.cursor + if up { count - 1 } else { 1 }) % count;
            self.moved = true;
        }
    }

    fn scroll_to_cursor(&mut self, height: f32, center: bool) {
        let y = self.cursor as f32 * ROW;
        let top = if center {
            y - (height - ROW) * 0.5
        } else {
            self.offset.clamp(y + ROW - height, y)
        };
        self.offset = top.clamp(0., (self.hits.len() as f32 * ROW - height).max(0.));
    }
}

pub(super) fn picker(ui: &mut Ui, role: Role, selected: &mut Option<Face>, mono: bool) {
    let (label, hint) = match role {
        Role::Numbers => ("数值字体", "默认 · Hack"),
        Role::Chinese => ("中文字体", "系统默认中文字体"),
        Role::Both => ("统一字体", "系统默认中文字体"),
        Role::Ui => ("界面字体", "默认界面字体"),
    };
    let id = ui.make_persistent_id(("font-picker", role));
    let popup = id.with("options");
    let was_open = ui.memory(|m| m.is_popup_open(popup));
    let mut edit = ui
        .data_mut(|d| d.remove_temp::<Edit>(id))
        .unwrap_or_default();
    if !was_open && !edit.waiting {
        edit = Edit {
            text: selected
                .as_ref()
                .map_or_else(String::new, |s| s.name.clone()),
            ..Default::default()
        };
    }

    // Intercept navigation before TextEdit can move its caret. IME candidate
    // navigation and the Enter used to commit Chinese belong to the IME.
    let mut ime = edit.composing;
    let mut key = None;
    if was_open || ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|input| {
            for event in &input.events {
                if let Event::Ime(event) = event {
                    ime = true;
                    edit.composing = matches!(event, ImeEvent::Preedit(s) if !s.is_empty());
                }
            }
            if was_open && !ime {
                key = [Key::ArrowDown, Key::ArrowUp, Key::Enter, Key::Escape]
                    .into_iter()
                    .find(|&k| input.consume_key(Modifiers::NONE, k));
            }
        });
    }

    let (mut field, arrow, reset) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().interact_size.y = ROW;
            let width = (ui.available_width() - 72. - ROW - 54. - 12.).max(58.);
            ui.add_sized([72., ROW], egui::Label::new(label).truncate());
            let field = TextEdit::singleline(&mut edit.text)
                .id(id)
                .hint_text(hint)
                .desired_width(width - 12.)
                .min_size(egui::vec2(width, ROW))
                .margin(egui::Margin::symmetric(6, 2))
                .vertical_align(egui::Align::Center)
                .return_key(None)
                .show(ui);
            let arrow = ui.add_sized([ROW, ROW], Button::new(""));
            let color = ui.style().interact(&arrow).text_color();
            let center = arrow.rect.center();
            let dy = if was_open { -2.5 } else { 2.5 };
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    center + egui::vec2(-4., -dy),
                    center + egui::vec2(4., -dy),
                    center + egui::vec2(0., dy),
                ],
                color,
                egui::Stroke::NONE,
            ));
            let reset = ui.add_sized([54., ROW], Button::new("默认")).clicked();
            (field, arrow, reset)
        })
        .inner;
    let input = &field.response;
    let close = || {
        ui.memory_mut(|m| {
            if m.is_popup_open(popup) {
                m.close_popup();
            }
        });
        input.surrender_focus();
        ui.ctx().request_repaint();
    };
    if reset || key == Some(Key::Escape) {
        *selected = if reset { None } else { edit.original };
        close();
        return;
    }

    let opening = !was_open
        && (arrow.clicked() || input.clicked() || input.gained_focus() || input.changed());
    if opening {
        edit.original = selected.clone();
        edit.waiting = false;
        ui.memory_mut(|m| m.open_popup(popup));
        input.request_focus();
        if !input.changed() {
            field.state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(edit.text.chars().count()),
            )));
            field.state.store(ui.ctx(), id);
        }
    } else if !was_open && !edit.waiting {
        return;
    }
    if input.changed() && !edit.composing {
        edit.typed = true;
    }
    let fonts = catalogue(ui.ctx());
    let refreshed = fonts.is_some_and(|faces| !edit.composing && edit.refresh(faces, role, mono));
    if refreshed && edit.exact() {
        *selected = edit.current();
    }
    let stepping = matches!(key, Some(Key::ArrowUp | Key::ArrowDown));
    if stepping {
        edit.step(key == Some(Key::ArrowUp));
    }
    let mut accept = key == Some(Key::Enter);
    let mut blur = was_open && arrow.clicked();
    if !edit.waiting && !accept && !blur {
        let mut anchor = input.union(arrow);
        anchor.rect = anchor.rect.union(input.interact_rect);
        let screen = ui.ctx().screen_rect();
        let above = anchor.rect.top() - screen.top();
        let below = screen.bottom() - anchor.rect.bottom();
        let side = if below >= above {
            AboveOrBelow::Below
        } else {
            AboveOrBelow::Above
        };
        let height = (above.max(below) - 22.).clamp(ROW, 440.);
        if refreshed || stepping {
            edit.scroll_to_cursor(height, refreshed);
        }
        let _ = egui::popup::popup_above_or_below_widget(
            ui,
            popup,
            &anchor,
            side,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                if fonts.is_none() {
                    ui.weak("正在读取系统字体…");
                } else if edit.hits.is_empty() {
                    ui.weak("未找到匹配字体");
                } else {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.spacing_mut().interact_size.y = ROW;
                    ui.spacing_mut().button_padding.y = 1.;
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(popup)
                        .min_scrolled_height(ROW)
                        .max_height(height);
                    if refreshed || stepping {
                        scroll = scroll.vertical_scroll_offset(edit.offset);
                    }
                    let list = scroll.show_rows(ui, ROW, edit.hits.len(), |ui, range| {
                        for i in range {
                            let face = edit.hits[i].1;
                            if ui.selectable_label(i == edit.cursor, &face.name).clicked() {
                                edit.cursor = i;
                                accept = true;
                            }
                        }
                    });
                    edit.offset = list.state.offset.y;
                }
            },
        );
        // Don't close on pointer down: rows and the scrollbar receive the
        // release in a later frame, after the text edit has already lost focus.
        let lost = input.lost_focus();
        blur = !ui.memory(|m| m.is_popup_open(popup))
            || ui.input(|i| !i.focused || (lost && !i.pointer.any_down()));
    }
    if edit.waiting || accept || blur {
        let apply =
            accept || edit.waiting || edit.moved || (edit.typed && !edit.text.trim().is_empty());
        if !edit.waiting {
            close();
        }
        if !apply || edit.composing {
            *selected = edit.original;
            return;
        }
        if fonts.is_some() {
            *selected = edit.current().or(edit.original);
            return;
        }
        // A very fast paste + Enter may finish before the background scan.
        edit.waiting = true;
    }
    ui.data_mut(|d| d.insert_temp(id, edit));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn samples() -> &'static [Face] {
        static FACES: OnceLock<Vec<Face>> = OnceLock::new();
        FACES.get_or_init(|| {
            let mut mono = Face::test_face("等距字体", "Mono One");
            mono.mono = true;
            let mut latin = Face::test_face("Arial", "Arial Regular");
            latin.cjk = false;
            vec![
                latin,
                Face::test_face("A Microsoft YaHei", "Another"),
                Face::test_face("Microsoft YaHei UI", "微软雅黑 UI"),
                Face::test_face("微软雅黑", "Microsoft YaHei"),
                mono,
            ]
        })
    }

    #[test]
    fn exact_alias_beats_prefix_and_substring_and_navigation_wraps() {
        let mut edit = Edit {
            typed: true,
            text: "ＭiCro SOFT　ya hei".into(),
            ..Default::default()
        };
        assert!(edit.refresh(samples(), Role::Ui, false));
        assert!(edit.exact());
        assert_eq!(edit.current().unwrap().name, "微软雅黑");
        edit.step(false);
        assert_eq!(edit.current().unwrap().name, "Microsoft YaHei UI");
        edit.text = "microsoftyahei".into();
        assert!(!edit.refresh(samples(), Role::Ui, false));
        assert_eq!(edit.cursor, 1);
        edit.step(false);
        assert_eq!(edit.current().unwrap().name, "A Microsoft YaHei");
        edit.step(false);
        assert_eq!(edit.cursor, 0);
        edit.step(true);
        assert_eq!(edit.cursor, 2);
        edit.text = " 微 软 ".into();
        edit.refresh(samples(), Role::Ui, false);
        assert!(!edit.exact());
        assert_eq!(edit.current().unwrap().name, "微软雅黑");
    }

    #[test]
    fn opening_centers_the_selection_and_obeys_role_and_mono_filters() {
        let mut edit = Edit {
            original: Some(samples()[4].clone()),
            ..Default::default()
        };
        edit.refresh(samples(), Role::Both, false);
        assert_eq!(edit.hits.len(), 4);
        assert_eq!(edit.current().unwrap().name, "等距字体");
        edit.scroll_to_cursor(2. * ROW, true);
        assert_eq!(edit.offset, 2. * ROW);
        edit.step(false);
        edit.scroll_to_cursor(2. * ROW, false);
        assert_eq!(edit.offset, 0.);
        edit.refresh(samples(), Role::Both, true);
        assert_eq!(edit.hits.len(), 1);
        edit.typed = true;
        edit.text = "Arial".into();
        edit.refresh(samples(), Role::Both, false);
        assert!(edit.current().is_none());
        edit.step(false);
        assert_eq!(edit.cursor, 0);
    }
}
