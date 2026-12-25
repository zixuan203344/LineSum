//! An editable font picker. Only an engaged picker touches the shared catalogue;
//! the selected face and the in-progress search string are kept independent.
use super::{Role, catalogue};
use crate::font_list::{Face, search_key};
use eframe::egui::{
    self, Button, Event, ImeEvent, Key, Modifiers, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

const ROW: f32 = 26.;
const RESET_WIDTH: f32 = 54.;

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
    pending_steps: i32,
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
                    .position(|(_, f)| {
                        f.name == old.name && f.local_filename() == old.local_filename()
                    })
                    .unwrap_or(0);
            }
        } else {
            // Prefer local faces for equivalent matches. A fully typed
            // system name still outranks a local prefix or substring.
            self.hits
                .sort_by_key(|&(rank, f)| (rank / 2, f.local_filename().is_none(), rank));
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
        let top = if center
            && self.filter.as_ref().is_some_and(|(q, _)| q.is_empty())
            && self
                .hits
                .first()
                .is_some_and(|(_, f)| f.local_filename().is_some())
            && self
                .hits
                .get(self.cursor)
                .is_some_and(|(_, f)| f.local_filename().is_none())
        {
            // Keep portable choices visible when opening on a system font.
            // Arrow keys still follow the cursor.
            0.
        } else if center {
            y - (height - ROW) * 0.5
        } else {
            self.offset.clamp(y + ROW - height, y)
        };
        self.offset = top.clamp(0., (self.hits.len() as f32 * ROW - height).max(0.));
    }

    fn show_rows(
        &mut self,
        ui: &mut Ui,
        popup: egui::Id,
        height: f32,
        loading: bool,
        follow_cursor: bool,
    ) -> bool {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.spacing_mut().interact_size.y = ROW;
        ui.spacing_mut().button_padding.y = 1.;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        if self.hits.is_empty() {
            let status = if loading {
                "正在读取字体…"
            } else {
                "未找到匹配字体"
            };
            ui.add_sized(
                [ui.available_width(), ROW],
                egui::Label::new(egui::RichText::new(status).weak()),
            );
            return false;
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(popup)
            .min_scrolled_height(height)
            .max_height(height);
        if follow_cursor {
            scroll = scroll.vertical_scroll_offset(self.offset);
        }
        let list = scroll.show_rows(ui, ROW, self.hits.len(), |ui, range| {
            let mut clicked = false;
            for i in range {
                let face = self.hits[i].1;
                let row = if let Some(file) = face.local_filename() {
                    let label = format!("本地 · {}  ({file})", face.name);
                    ui.selectable_label(i == self.cursor, label.as_str())
                        .on_hover_text(label)
                } else {
                    ui.selectable_label(i == self.cursor, &face.name)
                };
                if row.clicked() {
                    self.cursor = i;
                    clicked = true;
                }
            }
            clicked
        });
        self.offset = list.state.offset.y;
        list.inner
    }
}

pub(super) fn picker(ui: &mut Ui, role: Role, selected: &mut Option<Face>, mono: bool) {
    picker_impl(ui, role, selected, mono, catalogue, None);
}

pub(super) fn sized_picker(
    ui: &mut Ui,
    role: Role,
    selected: &mut Option<Face>,
    mono: bool,
    size: &mut u8,
) {
    picker_impl(ui, role, selected, mono, catalogue, Some(size));
}

#[cfg(test)]
fn picker_with_catalogue(
    ui: &mut Ui,
    role: Role,
    selected: &mut Option<Face>,
    mono: bool,
    catalogue: impl FnOnce(&egui::Context) -> Option<&'static [Face]>,
) {
    picker_impl(ui, role, selected, mono, catalogue, None);
}

fn picker_impl(
    ui: &mut Ui,
    role: Role,
    selected: &mut Option<Face>,
    mono: bool,
    catalogue: impl FnOnce(&egui::Context) -> Option<&'static [Face]>,
    size: Option<&mut u8>,
) {
    let (label, hint) = match role {
        Role::Numbers => ("数值字体", "默认 · Hack"),
        Role::Chinese => ("文本字体", "系统默认中文字体"),
        Role::Both => ("统一字体", "系统默认中文字体"),
        Role::Ui => ("界面字体", "默认界面字体"),
    };
    let id = ui.make_persistent_id(("font-picker", role));
    let popup = id.with("options");
    let was_open = ui.memory(|m| m.is_popup_open(popup));
    let mut edit = ui
        .data_mut(|d| d.remove_temp::<Edit>(id))
        .unwrap_or_default();
    if !was_open && !edit.waiting && !ui.memory(|m| m.had_focus_last_frame(id) || m.has_focus(id)) {
        edit = Edit {
            text: selected
                .as_ref()
                .map_or_else(String::new, |s| match s.local_filename() {
                    Some(file) => format!("{}  ({file})", s.name),
                    None => s.name.clone(),
                }),
            original: selected.clone(),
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
            if !ime {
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
            let gap = ui.spacing().item_spacing.x;
            let tail = if size.is_some() {
                154. + RESET_WIDTH + gap
            } else {
                0.
            };
            ui.add_sized([72., ROW], egui::Label::new(label).truncate());
            let width = (ui.available_width() - ROW - RESET_WIDTH - 2. * gap - tail).max(58.);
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
            let reset = ui
                .add_sized([RESET_WIDTH, ROW], Button::new("默认"))
                .on_hover_text("恢复默认字体")
                .clicked();
            if let Some(size) = size {
                super::size_control(ui, role, size);
                if ui
                    .add_sized([RESET_WIDTH, ROW], Button::new("默认"))
                    .on_hover_text(format!("恢复默认字号（{}）", super::DEFAULT_SIZE))
                    .clicked()
                {
                    *size = super::DEFAULT_SIZE;
                }
            }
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

    let opening = !was_open && arrow.clicked();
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
            field.state.clone().store(ui.ctx(), id);
        }
    }
    if input.changed() && !edit.composing {
        edit.typed = true;
    }
    let engaged = was_open || opening || input.has_focus() || input.lost_focus() || edit.waiting;
    if !engaged {
        return;
    }
    let fonts = catalogue(ui.ctx());
    let mut steps = match key {
        Some(Key::ArrowUp) => -1,
        Some(Key::ArrowDown) => 1,
        _ => 0,
    };
    if matches!(role, Role::Numbers | Role::Chinese | Role::Both)
        && !was_open
        && !opening
        && !ime
        && input.has_focus()
        && ui.rect_contains_pointer(input.interact_rect)
    {
        ui.input_mut(|i| {
            // Count physical events only; egui also emits a smooth scroll tail.
            if i.modifiers.is_none() {
                i.events.retain(|event| {
                    if let Event::MouseWheel {
                        delta, modifiers, ..
                    } = event
                        && modifiers.is_none()
                        && delta.y != 0.
                    {
                        steps += if delta.y > 0. { -1 } else { 1 };
                        return false;
                    }
                    true
                });
                i.smooth_scroll_delta.y = 0.;
                i.raw_scroll_delta.y = 0.;
            }
        });
    }
    if steps != 0 && !was_open && !opening && edit.typed {
        edit.typed = false;
        edit.filter = None;
        edit.original = selected.clone();
    }
    let refreshed = fonts.is_some_and(|faces| !edit.composing && edit.refresh(faces, role, mono));
    if refreshed && edit.exact() {
        *selected = edit.current();
    }
    edit.pending_steps += steps;
    let stepped = fonts.is_some() && edit.pending_steps != 0;
    if stepped {
        let steps = std::mem::take(&mut edit.pending_steps);
        for _ in 0..steps.unsigned_abs() {
            edit.step(steps < 0);
        }
        *selected = edit.current().or_else(|| selected.clone());
        if !was_open && !opening {
            edit.text = selected
                .as_ref()
                .map_or_else(String::new, |f| match f.local_filename() {
                    Some(file) => format!("{}  ({file})", f.name),
                    None => f.name.clone(),
                });
            field.state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(edit.text.chars().count()),
            )));
            field.state.store(ui.ctx(), id);
        }
        ui.ctx().request_repaint();
    }
    let mut accept = key == Some(Key::Enter);
    let mut blur = was_open && arrow.clicked();
    if (was_open || opening) && !edit.waiting && !accept && !blur {
        let anchor = input.union(arrow);
        let frame = egui::Frame::popup(ui.style());
        let field_rect = anchor.rect.union(input.interact_rect);
        let (rect, height) = list_rect(ui, field_rect, frame, edit.hits.len());
        if refreshed || stepped {
            edit.scroll_to_cursor(height, refreshed);
        }
        // egui 0.31 uses the previous Area size as this frame's available
        // space. A one-line loading message or filtered match would otherwise
        // permanently cap the ScrollArea, even with a much larger max_height.
        // Place the top edge explicitly so an upward-opening list can expand
        // on the same frame without painting across the text field.
        let options = egui::Area::new(popup)
            .kind(egui::UiKind::Popup)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .default_size(rect.size())
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                frame.show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        accept = edit.show_rows(
                            ui,
                            popup,
                            height,
                            fonts.is_none(),
                            refreshed || stepped,
                        );
                    });
                });
            });
        // Don't close on pointer down: rows and the scrollbar receive the
        // release in a later frame, after the text edit has already lost focus.
        let lost = input.lost_focus();
        blur = (anchor.clicked_elsewhere() && options.response.clicked_elsewhere())
            || !ui.memory(|m| m.is_popup_open(popup))
            || ui.input(|i| !i.focused || (lost && !i.pointer.any_down()));
    }
    blur |= !was_open && !opening && input.lost_focus();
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

fn list_rect(
    ui: &Ui,
    mut field: egui::Rect,
    frame: egui::Frame,
    count: usize,
) -> (egui::Rect, f32) {
    // The viewport, not the containing settings group or scroll area, is
    // available to this foreground layer. Fit whole rows on the larger side.
    if let Some(transform) = ui.ctx().layer_transform_to_global(ui.layer_id()) {
        field = transform * field;
    }
    let screen = ui.ctx().screen_rect();
    let above = field.top() - screen.top();
    let below = screen.bottom() - field.bottom();
    let margin = frame.total_margin().sum().y;
    let capacity = ((above.max(below) - margin - 6.) / ROW)
        .floor()
        .clamp(1., 16.) as usize;
    let height = count.clamp(1, capacity) as f32 * ROW;
    let size = egui::vec2(field.width().min(screen.width()), height + margin);
    let x = field.left().min(screen.right() - size.x).max(screen.left());
    let y = if below >= above {
        field.bottom() + 2.
    } else {
        field.top() - 2. - size.y
    };
    (egui::Rect::from_min_size(egui::pos2(x, y), size), height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2, vec2};
    use std::sync::OnceLock;

    fn many_faces() -> &'static [Face] {
        static FACES: OnceLock<Vec<Face>> = OnceLock::new();
        FACES.get_or_init(|| {
            (0..48)
                .map(|i| Face::test_face(&format!("Sample {i:02}"), "Example"))
                .collect()
        })
    }

    struct PickerUi {
        ctx: egui::Context,
        role: Role,
        screen: Rect,
        top: f32,
        field: Rect,
        popup: egui::Id,
        ready: bool,
        selected: Option<Face>,
    }

    impl PickerUi {
        fn new(role: Role, size: Vec2, top: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                role,
                screen: Rect::from_min_size(Pos2::ZERO, size),
                top,
                field: Rect::NOTHING,
                popup: egui::Id::NULL,
                ready: false,
                selected: None,
            }
        }

        // Simulate the settings viewport: the field is inside a scrolling
        // settings group. Count painted, unclipped glyphs, not virtual rows.
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
            let raw = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let output = self.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_space(self.top);
                        ui.group(|ui| {
                            let id = ui.make_persistent_id(("font-picker", self.role));
                            self.popup = id.with("options");
                            picker_with_catalogue(ui, self.role, &mut self.selected, false, |_| {
                                self.ready.then(many_faces)
                            });
                            self.field = ctx.read_response(id).unwrap().rect;
                        });
                        ui.add_space(400.);
                    });
                });
            });
            if !self.ctx.memory(|m| m.is_popup_open(self.popup)) {
                return Vec::new();
            }
            let options = self.ctx.memory(|m| m.area_rect(self.popup)).unwrap();
            assert!(self.screen.contains_rect(options));
            if self.field.center().y > self.screen.center().y {
                assert!(options.bottom() <= self.field.top());
            } else {
                assert!(options.top() >= self.field.bottom());
            }
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    let egui::Shape::Text(text) = s.shape else {
                        return None;
                    };
                    let pos = text.pos + text.galley.size() * 0.5;
                    let name = text.galley.text();
                    (name.starts_with("Sample ")
                        && options.contains(pos)
                        && s.clip_rect.contains(pos))
                    .then(|| (name.to_owned(), pos))
                })
                .collect()
        }

        fn click(&mut self, pos: Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.frame(vec![]);
        }

        fn open_arrow(&mut self) {
            self.frame(vec![]);
            self.click(self.field.right_center() + vec2(4. + ROW * 0.5, 0.));
            assert!(self.ctx.memory(|m| m.is_popup_open(self.popup)));
        }

        fn key(&mut self, key: Key) {
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
    }

    #[test]
    fn size_and_face_reset_independently_at_minimum_width() {
        for role in [Role::Numbers, Role::Chinese, Role::Both] {
            let ctx = egui::Context::default();
            let face = many_faces()[7].clone();
            let mut selected = Some(face.clone());
            let mut size = 23;
            let mut frame = |events| {
                let mut right = 0.;
                let output =
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 420.))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                let mut row = ui.new_child(egui::UiBuilder::new().max_rect(
                                    Rect::from_min_size(ui.cursor().min, vec2(480., ROW)),
                                ));
                                right = row.available_rect_before_wrap().right();
                                picker_impl(
                                    &mut row,
                                    role,
                                    &mut selected,
                                    false,
                                    |_| Some(many_faces()),
                                    Some(&mut size),
                                );
                            });
                        },
                    );
                let buttons: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        let egui::Shape::Text(t) = &s.shape else {
                            return None;
                        };
                        (t.galley.text() == "默认").then(|| t.pos + t.galley.size() * 0.5)
                    })
                    .collect();
                (buttons, selected.clone(), size, right)
            };
            let (mut buttons, _, _, right) = frame(vec![]);
            buttons.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert_eq!(buttons.len(), 2);
            assert!((buttons[0].y - buttons[1].y).abs() <= 1.);
            assert!(
                buttons[1].x + RESET_WIDTH * 0.5 <= right + 1.,
                "button centers: {buttons:?}, right: {right}"
            );
            for (pos, expected) in [(buttons[1], Some(face)), (buttons[0], None)] {
                frame(vec![Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(vec![Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }]);
                }
                let (_, actual, size, _) = frame(vec![]);
                assert_eq!(actual, expected);
                assert_eq!(size, super::super::DEFAULT_SIZE);
            }
        }
    }

    #[test]
    fn focused_font_field_wheel_previews_only_under_pointer_and_keeps_popup_closed() {
        let wheel = |y| Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., y),
            modifiers: Modifiers::NONE,
        };
        for role in [Role::Numbers, Role::Chinese, Role::Both] {
            let mut test = PickerUi::new(role, vec2(660., 528.), 100.);
            test.ready = true;
            test.selected = Some(many_faces()[7].clone());
            test.frame(vec![]);
            let pos = test.field.center();
            test.click(pos);
            test.frame(vec![wheel(-1.), wheel(-1.)]);
            assert_eq!(test.selected, Some(many_faces()[9].clone()));
            test.frame(vec![wheel(1.)]);
            assert_eq!(test.selected, Some(many_faces()[8].clone()));
            test.frame(vec![Event::PointerMoved(pos + vec2(0., 40.)), wheel(-1.)]);
            assert_eq!(test.selected, Some(many_faces()[8].clone()));
            assert!(!test.ctx.memory(|m| m.is_popup_open(test.popup)));
            let mut unfocused = PickerUi::new(role, vec2(660., 528.), 100.);
            unfocused.ready = true;
            unfocused.frame(vec![]);
            unfocused.frame(vec![
                Event::PointerMoved(unfocused.field.center()),
                wheel(-1.),
            ]);
            assert!(unfocused.selected.is_none());
        }
    }

    #[test]
    fn text_click_and_typing_keep_list_closed_and_arrows_preview_immediately() {
        let mut test = PickerUi::new(Role::Numbers, vec2(660., 528.), 175.);
        test.ready = true;
        test.selected = Some(many_faces()[7].clone());
        test.frame(vec![]);
        test.click(test.field.center());
        assert!(!test.ctx.memory(|m| m.is_popup_open(test.popup)));
        test.key(Key::ArrowDown);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 08");
        test.key(Key::ArrowDown);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 09");
        test.key(Key::ArrowUp);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 08");
        assert!(!test.ctx.memory(|m| m.is_popup_open(test.popup)));
        test.frame(vec![Event::Text("Sample 17".into())]);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 17");
        assert!(!test.ctx.memory(|m| m.is_popup_open(test.popup)));
        test.key(Key::ArrowDown);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 18");
        test.open_arrow();
        test.key(Key::Escape);
        assert_eq!(test.selected.as_ref().unwrap().name, "Sample 18");
    }

    #[test]
    fn arrow_popup_expands_after_loading_and_after_single_match() {
        let normal = vec2(660., 528.);
        let small = vec2(540., 420.);
        for (role, size, top, minimum) in [
            (Role::Numbers, normal, 175., 10),
            (Role::Chinese, normal, 226., 8),
            (Role::Ui, normal, 330., 10),
            (Role::Both, small, 215., 6),
            (Role::Chinese, small, 155., 6),
        ] {
            let mut test = PickerUi::new(role, size, top);
            test.open_arrow();
            assert!(test.frame(vec![]).is_empty()); // one-line loading state
            test.ready = true;
            for _ in 0..3 {
                assert!(test.frame(vec![]).len() >= minimum);
            }
            test.frame(vec![Event::Text("Sample 07".into())]);
            assert_eq!(test.frame(vec![]).len(), 1);
            test.key(Key::Backspace);
            let rows = test.frame(vec![]);
            assert!(rows.len() >= minimum);
            test.click(rows[4].1);
            assert_eq!(test.selected.unwrap().name, rows[4].0);
            assert!(!test.ctx.memory(|m| m.is_popup_open(test.popup)));
        }
    }

    #[test]
    fn popup_wheel_and_keyboard_navigation_reach_offscreen_rows() {
        let mut test = PickerUi::new(Role::Ui, vec2(660., 528.), 330.);
        test.ready = true;
        test.open_arrow();
        let first = test.frame(vec![]);
        test.frame(vec![Event::PointerMoved(first[3].1)]);
        test.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -5. * ROW),
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..20 {
            test.frame(vec![]);
        }
        assert_ne!(test.frame(vec![])[0].0, first[0].0);
        test.key(Key::ArrowUp);
        assert!(
            test.frame(vec![])
                .iter()
                .any(|(name, _)| name == "Sample 47")
        );
        test.key(Key::Enter);
        assert_eq!(test.selected.unwrap().name, "Sample 47");
    }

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
    fn portable_fonts_are_first_searchable_and_distinct_from_installed_names() {
        static FACES: OnceLock<Vec<Face>> = OnceLock::new();
        let faces = FACES.get_or_init(|| {
            let mut local = Face::test_local("Display", "Display-Bold.OTF");
            local.cjk = false;
            let mut mono = Face::test_local("Mono", "Mono.ttf");
            mono.mono = true;
            vec![
                local,
                mono,
                Face::test_face("A", "A"),
                Face::test_face("Display", "Display"),
            ]
        });
        for role in [Role::Numbers, Role::Chinese, Role::Both] {
            let mut edit = Edit {
                original: Some(faces[3].clone()),
                ..Default::default()
            };
            edit.refresh(faces, role, false);
            assert_eq!(edit.hits[0].1.local_filename(), Some("Display-Bold.OTF"));
            assert_eq!(edit.cursor, 3);
            edit.scroll_to_cursor(2. * ROW, true);
            assert_eq!(edit.offset, 0.);
            edit.typed = true;
            for q in ["display", "display-bold.otf"] {
                edit.text = q.into();
                edit.refresh(faces, role, false);
                assert!(edit.exact());
                assert_eq!(edit.current(), Some(faces[0].clone()));
            }
            edit.text.clear();
            edit.refresh(faces, role, true);
            assert_eq!(edit.hits.len(), 1);
            assert_eq!(edit.current(), Some(faces[1].clone()));
        }
        let mut edit = Edit::default();
        edit.refresh(faces, Role::Ui, false);
        assert_eq!(edit.hits.len(), 2);
        assert!(edit.hits.iter().all(|(_, f)| f.local_filename().is_none()));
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
