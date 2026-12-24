//! Compact opaque sRGB picker shared by syntax, row and window colors.
use eframe::egui::{
    self, Color32, Id, Key, Mesh, Rect, Response, Sense, Stroke, StrokeKind, Ui, ecolor::Hsva,
    pos2, vec2,
};

type Rgb = [u8; 3];

fn hex_code([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn rgb_code([r, g, b]: Rgb) -> String {
    format!("{r}, {g}, {b}")
}

fn parse_hex(text: &str) -> Option<Rgb> {
    let raw = text.trim();
    let raw = raw.strip_prefix('#').unwrap_or(raw);
    if !matches!(raw.len(), 3 | 6) || !raw.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut channels = [0; 3];
    let n = raw.len() / 3;
    for (i, channel) in channels.iter_mut().enumerate() {
        let byte = u8::from_str_radix(&raw[i * n..(i + 1) * n], 16).ok()?;
        *channel = if n == 1 { byte * 17 } else { byte };
    }
    Some(channels)
}

fn parse_rgb(text: &str) -> Option<Rgb> {
    let raw = text.trim();
    let raw = if let Some((name, components)) = raw.split_once('(') {
        if !name.trim().eq_ignore_ascii_case("rgb") {
            return None;
        }
        components.strip_suffix(')')?
    } else {
        raw
    };
    let mut fields = raw.split([',', '，']).map(str::trim);
    let mut channels = [0; 3];
    for channel in &mut channels {
        let digits = fields.next()?;
        if !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *channel = digits.parse().ok()?;
    }
    fields.next().is_none().then_some(channels)
}

fn color([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// HSV on display bytes, matching the white → hue, transparent → black ramp.
fn hsv(rgb: Rgb) -> Hsva {
    Hsva::from_rgb(rgb.map(|x| f32::from(x) / 255.))
}

fn rgb(hsv: Hsva) -> Rgb {
    hsv.to_rgb().map(|x| (x * 255.).round() as u8)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Hex,
    Rgb,
}

/// A partial edit may change the preview and the other field, but never
/// the persisted value. Each popup owns its own draft while open.
#[derive(Clone, Default)]
struct Picker {
    original: Rgb,
    applied: Rgb,
    wheel: Hsva,
    hex: String,
    rgb: String,
    dirty: Option<Field>,
}

impl Picker {
    fn new(value: Rgb) -> Self {
        Self {
            original: value,
            applied: value,
            wheel: hsv(value),
            hex: hex_code(value),
            rgb: rgb_code(value),
            dirty: None,
        }
    }

    fn preview(&self) -> Option<Rgb> {
        match self.dirty {
            Some(Field::Hex) => parse_hex(&self.hex),
            Some(Field::Rgb) => parse_rgb(&self.rgb),
            None => Some(self.applied),
        }
    }

    fn edited(&mut self, field: Field) {
        self.dirty = Some(field);
        let draft = self.preview().unwrap_or(self.applied);
        let previous_hue = self.wheel.h;
        self.wheel = hsv(draft);
        if self.wheel.s == 0. {
            self.wheel.h = previous_hue;
        }
        match field {
            Field::Hex => self.rgb = rgb_code(draft),
            Field::Rgb => self.hex = hex_code(draft),
        }
    }

    fn update(&mut self, value: Rgb) {
        self.applied = value;
        self.hex = hex_code(value);
        self.rgb = rgb_code(value);
        self.dirty = None;
    }

    fn commit(&mut self) {
        if self.dirty.is_some()
            && let Some(value) = self.preview()
        {
            self.update(value);
        }
    }

    fn field(&mut self, ui: &mut Ui, popup: Id, field: Field) {
        ui.horizontal(|ui| {
            let (label, text, hint) = match field {
                Field::Hex => ("HEX", &mut self.hex, "#AABBCC、AABBCC 或 #ABC"),
                Field::Rgb => ("RGB", &mut self.rgb, "12, 34, 56 或 rgb(12, 34, 56)"),
            };
            ui.add_sized(
                [34., 24.],
                egui::Label::new(egui::RichText::new(label).monospace().size(13.)),
            );
            let id = popup.with(field);
            let edit = egui::TextEdit::singleline(text)
                .id(id)
                .char_limit(80)
                .font(egui::TextStyle::Monospace)
                .vertical_align(egui::Align::Center);
            let response = ui
                .add_sized([ui.available_width() - 55., 25.], edit)
                .on_hover_text(hint);
            if response.gained_focus() {
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(text.chars().count()),
                    )));
                state.store(ui.ctx(), id);
            }
            if response.changed() {
                self.edited(field);
                ui.ctx().request_repaint();
            }
            // Focus can move to a control drawn later in the same frame.
            // On the next frame lost_focus() alone may no longer report it.
            if self.dirty == Some(field)
                && !response.has_focus()
                && self.preview().is_some()
                && !ui.input(|i| i.key_pressed(Key::Escape))
            {
                self.commit();
                ui.ctx().request_repaint();
            }
            let preview = self.preview();
            if self.dirty == Some(field) && preview.is_none() {
                ui.painter().rect_stroke(
                    response.rect,
                    3.,
                    Stroke::new(1_f32, ui.visuals().error_fg_color),
                    StrokeKind::Inside,
                );
            }
            if ui
                .add_enabled(preview.is_some(), egui::Button::new("复制"))
                .clicked()
                && let Some(value) = preview
            {
                ui.ctx().copy_text(match field {
                    Field::Hex => hex_code(value),
                    Field::Rgb => rgb_code(value),
                });
            }
        });
    }

    fn panel(&mut self, ui: &mut Ui, id: Id) {
        ui.set_width(264.);
        ui.spacing_mut().item_spacing = vec2(6., 5.);
        ui.spacing_mut().button_padding = vec2(6., 3.);
        ui.spacing_mut().interact_size.y = 23.;
        ui.horizontal(|ui| {
            ui.strong("颜色");
            ui.separator();
            let swatch = |ui: &mut Ui, rgb: Rgb| {
                let (rect, _) = ui.allocate_exact_size(vec2(36., 19.), Sense::hover());
                ui.painter().rect(
                    rect,
                    4.,
                    color(rgb),
                    ui.visuals().window_stroke,
                    StrokeKind::Inside,
                );
            };
            ui.weak("原色");
            swatch(ui, self.original);
            ui.weak("预览");
            swatch(ui, self.preview().unwrap_or(self.applied));
            if ui
                .small_button("还原")
                .on_hover_text("还原打开前的颜色")
                .clicked()
            {
                *self = Self::new(self.original);
            }
        });
        if spectrum(ui, &mut self.wheel) {
            self.update(rgb(self.wheel));
            ui.ctx().request_repaint();
        }
        self.field(ui, id, Field::Hex);
        self.field(ui, id, Field::Rgb);
        ui.horizontal(|ui| {
            let valid = self.preview().is_some();
            if valid {
                ui.weak("回车或离开输入框应用");
            } else {
                let hint = match self.dirty {
                    Some(Field::Hex) => "请输入 3 或 6 位十六进制数",
                    _ => "请输入 3 个 0–255 的整数",
                };
                ui.colored_label(ui.visuals().error_fg_color, hint);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(valid, egui::Button::new("完成")).clicked() {
                    self.commit();
                    ui.memory_mut(|m| m.close_popup());
                }
            });
        });
    }
}

// Four corners in reading order. A horizontal ramp and a translucent black
// overlay reproduce the saturation/value plane without a per-pixel texture.
fn gradient(mesh: &mut Mesh, rect: Rect, [tl, tr, bl, br]: [Color32; 4]) {
    let start = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), tl);
    mesh.colored_vertex(rect.right_top(), tr);
    mesh.colored_vertex(rect.left_bottom(), bl);
    mesh.colored_vertex(rect.right_bottom(), br);
    mesh.add_triangle(start, start + 1, start + 2);
    mesh.add_triangle(start + 1, start + 3, start + 2);
}

fn spectrum(ui: &mut Ui, wheel: &mut Hsva) -> bool {
    let before = *wheel;
    let (area, square) =
        ui.allocate_exact_size(vec2(ui.available_width(), 96.), Sense::click_and_drag());
    let (bar, slider) =
        ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::click_and_drag());
    if let Some(p) = square.interact_pointer_pos() {
        wheel.s = ((p.x - area.left()) / area.width()).clamp(0., 1.);
        wheel.v = ((area.bottom() - p.y) / area.height()).clamp(0., 1.);
    }
    if let Some(p) = slider.interact_pointer_pos() {
        wheel.h = ((p.x - bar.left()) / bar.width()).clamp(0., 1.);
    }
    square.on_hover_cursor(egui::CursorIcon::Crosshair);
    slider.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hue = |h| color(rgb(Hsva::new(h, 1., 1., 1.)));
    let full = hue(wheel.h);
    let mut mesh = Mesh::default();
    gradient(
        &mut mesh,
        area,
        [Color32::WHITE, full, Color32::WHITE, full],
    );
    gradient(
        &mut mesh,
        area,
        [
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            Color32::BLACK,
            Color32::BLACK,
        ],
    );
    for i in 0..6 {
        let u = i as f32 / 6.;
        let v = (i + 1) as f32 / 6.;
        let rect = Rect::from_min_max(bar.lerp_inside(vec2(u, 0.)), bar.lerp_inside(vec2(v, 1.)));
        gradient(&mut mesh, rect, [hue(u), hue(v), hue(u), hue(v)]);
    }
    let painter = ui.painter();
    painter.add(mesh);
    let point = area.lerp_inside(vec2(wheel.s, 1. - wheel.v));
    let cursor = Rect::from_center_size(
        pos2(bar.left() + wheel.h * bar.width(), bar.center().y),
        vec2(5., bar.height() + 3.),
    );
    for (width, ink) in [(3_f32, Color32::BLACK), (1.5_f32, Color32::WHITE)] {
        let stroke = Stroke::new(width, ink);
        painter.circle_stroke(point, 4., stroke);
        painter.rect_stroke(cursor, 2., stroke, StrokeKind::Middle);
    }
    before != *wheel
}

pub(crate) fn button(ui: &mut Ui, value: &mut Rgb) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(ui.spacing().interact_size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::ColorButton));
    let id = response.id.with("color-picker");
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let open = ui.memory(|m| m.is_popup_open(id));
    let previous = ui.data_mut(|d| d.remove_temp::<Picker>(id));
    if open || previous.is_some() {
        let mut picker = previous
            .filter(|p| p.applied == *value && !(open && response.clicked()))
            .unwrap_or_else(|| Picker::new(*value));
        if open {
            let side = if rect.center().y > ui.ctx().screen_rect().center().y {
                egui::AboveOrBelow::Above
            } else {
                egui::AboveOrBelow::Below
            };
            let _ = egui::popup_above_or_below_widget(
                ui,
                id,
                &response,
                side,
                egui::PopupCloseBehavior::CloseOnClickOutside,
                |ui| picker.panel(ui, id),
            );
        }
        let still_open = ui.memory(|m| m.is_popup_open(id));
        // Another swatch may have opened before this one got a focus-loss event.
        if !still_open && !ui.input(|i| i.key_pressed(Key::Escape)) {
            picker.commit();
        }
        if *value != picker.applied {
            *value = picker.applied;
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        if still_open {
            ui.data_mut(|d| d.insert_temp(id, picker));
        }
    }

    let stroke = if open || response.hovered() || response.has_focus() {
        Stroke::new(2_f32, ui.visuals().hyperlink_color)
    } else {
        ui.visuals().window_stroke
    };
    ui.painter()
        .rect(rect, 4., color(*value), stroke, StrokeKind::Inside);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.monospace(hex_code(*value));
            ui.weak("点击选色或输入 HEX / RGB");
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_rgb_parsing_and_normalization() {
        for text in ["AABBCC", "  #aaBbCc ", "abc", "#AbC"] {
            assert_eq!(hex_code(parse_hex(text).unwrap()), "#AABBCC");
        }
        for text in ["rgb(12, 34, 56)", "12,34,56", " RGB( 12，34，56 ) "] {
            let value = parse_rgb(text).unwrap();
            assert_eq!(rgb_code(value), "12, 34, 56");
            assert_eq!(hex_code(value), "#0C2238");
        }
        for bad in ["", "#", "12", "##abc", "12FG78", "#11223344", "中文"] {
            assert!(parse_hex(bad).is_none());
        }
        for bad in [
            "",
            "1,2",
            "-1,0,0",
            "0,0,256",
            "0.5,0,1",
            "rgba(1,2,3,4)",
            "rgb(1,2,3",
        ] {
            assert!(parse_rgb(bad).is_none());
        }
    }

    #[test]
    fn invalid_draft_never_overwrites_applied_color() {
        let mut p = Picker::new([10, 20, 30]);
        p.hex = "#abc".into();
        p.edited(Field::Hex);
        assert_eq!(p.rgb, "170, 187, 204");
        assert_eq!(p.applied, p.original);
        p.hex.push('d');
        p.edited(Field::Hex);
        p.commit();
        assert_eq!(p.preview(), None);
        assert_eq!(p.applied, p.original);
        p.rgb = "rgb(12, 34, 56)".into();
        p.edited(Field::Rgb);
        assert_eq!(p.hex, "#0C2238");
        p.commit();
        assert_eq!(p.applied, [12, 34, 56]);
        assert_eq!(p.rgb, "12, 34, 56");
        assert_eq!(rgb(p.wheel), p.applied);
    }

    #[test]
    fn enter_and_focus_transfer_apply_and_normalize() {
        let ctx = egui::Context::default();
        let popup = Id::new("test-picker");
        let mut picker = Picker::new([1, 2, 3]);
        let render = |picker: &mut Picker, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| picker.panel(ui, popup));
            });
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            modifiers,
            pressed: true,
            physical_key: None,
            repeat: false,
        };
        render(&mut picker, vec![]);
        ctx.memory_mut(|m| m.request_focus(popup.with(Field::Hex)));
        render(&mut picker, vec![]);
        render(
            &mut picker,
            vec![
                key(Key::A, egui::Modifiers::COMMAND),
                egui::Event::Paste("abc".into()),
                key(Key::Enter, egui::Modifiers::NONE),
            ],
        );
        assert_eq!(picker.hex, "#AABBCC");
        assert_eq!(picker.applied, [170, 187, 204]);

        ctx.memory_mut(|m| m.request_focus(popup.with(Field::Rgb)));
        render(&mut picker, vec![]);
        render(
            &mut picker,
            vec![
                key(Key::A, egui::Modifiers::COMMAND),
                egui::Event::Paste("rgb(4,5,6)".into()),
            ],
        );
        assert_eq!(picker.applied, [170, 187, 204]);
        assert_eq!(picker.hex, "#040506");
        ctx.memory_mut(|m| m.request_focus(popup.with(Field::Hex)));
        render(&mut picker, vec![]);
        assert_eq!(picker.rgb, "4, 5, 6");
        assert_eq!(picker.applied, [4, 5, 6]);
    }

    #[test]
    fn switching_swatches_commits_only_its_own_valid_draft() {
        let ctx = egui::Context::default();
        let mut values = [[10, 20, 30], [90, 80, 70]];
        let render = |values: &mut [Rgb; 2]| {
            let mut ids = [Id::NULL; 2];
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 300.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for (id, value) in ids.iter_mut().zip(values.iter_mut()) {
                        *id = button(ui, value).id.with("color-picker");
                    }
                });
            });
            ids
        };
        let [first, second] = render(&mut values);
        assert_ne!(first, second);
        ctx.memory_mut(|m| m.open_popup(first));
        render(&mut values);
        ctx.data_mut(|d| {
            let mut p = d.get_temp::<Picker>(first).unwrap();
            p.hex = "#aB0".into();
            p.edited(Field::Hex);
            d.insert_temp(first, p);
        });
        ctx.memory_mut(|m| m.open_popup(second));
        render(&mut values);
        assert_eq!(values, [[170, 187, 0], [90, 80, 70]]);
        assert_eq!(
            ctx.data(|d| d.get_temp::<Picker>(second)).unwrap().hex,
            "#5A5046"
        );
        assert!(ctx.data(|d| d.get_temp::<Picker>(first)).is_none());
    }
}
