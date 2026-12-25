//! Per-script fonts for editor and answers. UI and math remain independent.
mod picker;
use crate::font_list::{self, Face};
use eframe::egui::{self, FontDefinitions, FontFamily, FontId, text::LayoutJob};
use picker::{picker, sized_picker};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Once, OnceLock};

pub(crate) const DEFAULT_SIZE: u8 = 15;
const LATIN: &str = "LineSum expression";
const HAN: &str = "LineSum Chinese";
const INTERFACE: &str = "LineSum UI";
const ANNOTATIONS: &str = "LineSum annotations";

#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Choices {
    joined: bool,
    mono: bool,
    numbers: Option<Face>,
    chinese: Option<Face>,
    both: Option<Face>,
    interface: Option<Face>,
    number_size: Option<u8>,
    text_size: Option<u8>,
    unified_size: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Numbers,
    Chinese,
    Both,
    Ui,
}
impl Role {
    fn accepts(self, face: &Face, mono: bool) -> bool {
        if mono && !face.mono {
            return false;
        }
        // Portable Latin fonts can style variables and unit symbols too.
        // Missing glyphs fall through to the existing expression families.
        if face.local_filename().is_some() {
            return self != Self::Ui;
        }
        match self {
            Self::Numbers => face.digits,
            Self::Chinese => face.cjk,
            Self::Both => face.cjk && face.digits,
            Self::Ui => face.cjk || face.digits,
        }
    }
}

fn catalogue(ctx: &egui::Context) -> Option<&'static [Face]> {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    static START: Once = Once::new();
    START.call_once(|| {
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        if std::thread::Builder::new()
            .name("font-list".into())
            .spawn(move || {
                let _ = FACES.set(font_list::scan());
                ctx.request_repaint_of(viewport);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            })
            .is_err()
        {
            let _ = FACES.set(Vec::new());
        }
    });
    FACES.get().map(Vec::as_slice)
}

fn is_han(c: char) -> bool {
    matches!(c,'\u{2e80}'..='\u{9fff}'|'\u{f900}'..='\u{faff}'|'\u{ff01}'..='\u{ff60}'|'\u{20000}'..='\u{323af}')
}

fn load(face: &Face, chinese: bool) -> Option<egui::FontData> {
    let mut data = egui::FontData {
        font: face.bytes()?,
        index: face.index,
        tweak: Default::default(),
    };
    // Align outline centers without assuming common ascenders or line gaps.
    let font = ttf_parser::Face::parse(&data.font, data.index).ok()?;
    let a = f32::from(font.ascender());
    let d = f32::from(font.descender());
    let gap = f32::from(font.line_gap());
    if a <= d || font.units_per_em() == 0 {
        return None;
    }
    let samples = if chinese {
        "海里转米中"
    } else {
        "0123456789"
    };
    let mut n = 0.;
    let mut sum = 0.;
    for c in samples.chars() {
        if let Some(bounds) = font
            .glyph_index(c)
            .and_then(|id| font.glyph_bounding_box(id))
        {
            sum += f32::from(bounds.y_min) + f32::from(bounds.y_max);
            n += 1.;
        }
    }
    if n > 0. {
        data.tweak.y_offset_factor = ((sum / n - a - d + gap) / (2. * (a - d))).clamp(-0.2, 0.2);
    }
    Some(data)
}

impl Choices {
    pub(crate) fn wheel(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        legacy: u8,
    ) -> bool {
        let before = (self.number_size, self.text_size, self.unified_size);
        let roles = if self.joined {
            &[Role::Both][..]
        } else {
            &[Role::Numbers, Role::Chinese][..]
        };
        let mut pointer = ctx.pointer_hover_pos();
        raw.events.retain(|event| {
            match event {
                egui::Event::PointerMoved(p) => pointer = Some(*p),
                egui::Event::PointerGone => pointer = None,
                egui::Event::MouseWheel {
                    delta, modifiers, ..
                } if delta.y != 0. => {
                    for role in roles {
                        let id = ctx
                            .data(|d| d.get_temp::<egui::Id>(egui::Id::new(("size-field", role))));
                        let hit = id.and_then(|id| {
                            ctx.data(|d| d.get_temp::<(egui::Rect, egui::LayerId)>(id))
                        });
                        if hit.is_some_and(|(r, l)| {
                            pointer.is_some_and(|p| r.contains(p) && ctx.layer_id_at(p) == Some(l))
                        }) {
                            let slot = match role {
                                Role::Numbers => &mut self.number_size,
                                Role::Chinese => &mut self.text_size,
                                _ => &mut self.unified_size,
                            };
                            let step = if modifiers.ctrl || modifiers.command {
                                5
                            } else {
                                1
                            };
                            *slot = Some(
                                (slot.unwrap_or(legacy) as i16
                                    + if delta.y > 0. { step } else { -step })
                                .clamp(12, 28) as u8,
                            );
                            return false;
                        }
                    }
                }
                _ => {}
            }
            true
        });
        before != (self.number_size, self.text_size, self.unified_size)
    }
    pub(crate) fn number_size(&self, legacy: u8) -> f32 {
        (if self.joined {
            self.unified_size
        } else {
            self.number_size
        })
        .unwrap_or(legacy)
        .clamp(12, 28) as f32
    }
    pub(crate) fn text_size(&self, legacy: u8) -> f32 {
        (if self.joined {
            self.unified_size
        } else {
            self.text_size
        })
        .unwrap_or(legacy)
        .clamp(12, 28) as f32
    }
    pub(crate) fn same_fonts(&self, other: &Self) -> bool {
        // Size-only edits invalidate the app's galley through Appearance's
        // equality check. Avoid reloading font bytes and rebuilding the atlas.
        self.interface == other.interface && self.same_expression_fonts(other)
    }
    fn same_expression_fonts(&self, other: &Self) -> bool {
        self.joined == other.joined
            && self.numbers == other.numbers
            && self.chinese == other.chinese
            && self.both == other.both
    }
    pub(crate) fn interface_ui(&mut self, ui: &mut egui::Ui) {
        picker(ui, Role::Ui, &mut self.interface, self.mono);
        ui.weak("用于菜单、工具栏和设置；缺少的字形由系统字体补齐。");
    }
    pub(crate) fn settings_ui(&mut self, ui: &mut egui::Ui, legacy: u8) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.joined, false, "分别设置");
            ui.selectable_value(&mut self.joined, true, "统一设置");
            ui.separator();
            ui.checkbox(&mut self.mono, "仅等宽字体")
                .on_hover_text("仅过滤候选列表，不更改已选字体。");
        });
        if self.joined {
            let mut size = self.unified_size.unwrap_or(legacy);
            sized_picker(ui, Role::Both, &mut self.both, self.mono, &mut size);
            if size != self.unified_size.unwrap_or(legacy) {
                self.unified_size = Some(size);
            }
        } else {
            let mut n = self.number_size.unwrap_or(legacy);
            let mut t = self.text_size.unwrap_or(legacy);
            sized_picker(ui, Role::Numbers, &mut self.numbers, self.mono, &mut n);
            sized_picker(ui, Role::Chinese, &mut self.chinese, self.mono, &mut t);
            if n != self.number_size.unwrap_or(legacy) {
                self.number_size = Some(n);
            }
            if t != self.text_size.unwrap_or(legacy) {
                self.text_size = Some(t);
            }
        }
        // egui installs new font definitions at the next frame boundary.
        let sample = "1 海里 转 m   =   1,852 m".to_owned();
        let id = FontId::monospace(self.number_size(legacy));
        let color = ui.visuals().text_color();
        let galley = self.label(ui.painter(), sample, id, color, self.text_size(legacy));
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 4., ui.visuals().extreme_bg_color);
        ui.painter_at(rect)
            .galley(rect.center() - galley.size() * 0.5, galley, color);
    }

    fn custom(&self) -> bool {
        self.joined || self.numbers.is_some() || self.chinese.is_some()
    }

    pub(crate) fn apply(&self, ctx: &egui::Context, previous: &Self) {
        let mut defs = ctx.fonts(|f| f.lock().fonts.definitions().clone());
        if self.interface != previous.interface {
            self.install_interface(&mut defs);
        }
        if !self.same_expression_fonts(previous) {
            self.install_expression(&mut defs);
        }
        ctx.set_fonts(defs);
        ctx.request_repaint();
    }

    pub(crate) fn install(&self, defs: &mut FontDefinitions) {
        self.install_interface(defs);
        self.install_expression(defs);
    }

    fn install_interface(&self, defs: &mut FontDefinitions) {
        let mut family = defs.families[&FontFamily::Proportional].clone();
        family.retain(|key| key != INTERFACE);
        defs.font_data.remove(INTERFACE);
        let annotations = FontFamily::Name(ANNOTATIONS.into());
        defs.families.remove(&annotations);
        if let Some(face) = &self.interface {
            // Preserve the notebook's proportional comment face even when
            // controls and dialog labels use a different proportional font.
            defs.families.insert(annotations, family.clone());
            if let Some(data) = load(face, face.cjk) {
                defs.font_data.insert(INTERFACE.into(), data.into());
                family.insert(0, INTERFACE.into());
            }
        }
        defs.families.insert(FontFamily::Proportional, family);
    }

    fn install_expression(&self, defs: &mut FontDefinitions) {
        for name in [LATIN, HAN] {
            defs.font_data.remove(name);
            defs.families.remove(&FontFamily::Name(name.into()));
        }
        if !self.custom() {
            return;
        }
        let defaults = defs.families[&FontFamily::Monospace].clone();
        let mut chinese = defaults.clone();
        if defs.font_data.contains_key("cjk") {
            chinese.retain(|s| s != "cjk");
            chinese.insert(0, "cjk".to_owned());
        }
        let mut latin = defaults;
        let one = if self.joined {
            self.both.as_ref()
        } else {
            self.numbers.as_ref()
        };
        if let Some(data) = one.and_then(|f| load(f, false)) {
            defs.font_data.insert(LATIN.into(), data.into());
            latin.insert(0, LATIN.to_owned());
            if self.joined {
                chinese = latin.clone();
            }
        } else if self.joined {
            latin = chinese.clone();
        }
        if !self.joined
            && let Some(data) = self.chinese.as_ref().and_then(|f| load(f, true))
        {
            defs.font_data.insert(HAN.into(), data.into());
            chinese.insert(0, HAN.to_owned());
        }
        defs.families.insert(FontFamily::Name(LATIN.into()), latin);
        defs.families.insert(FontFamily::Name(HAN.into()), chinese);
    }

    // Split on script changes without changing source, colors, folds or math.
    pub(crate) fn style_job(&self, job: &mut LayoutJob) {
        if self.interface.is_some() {
            let annotations = FontFamily::Name(ANNOTATIONS.into());
            for section in &mut job.sections {
                if section.format.font_id.family == FontFamily::Proportional {
                    section.format.font_id.family = annotations.clone();
                }
            }
        }
        if !self.custom() {
            return;
        }
        let latin = FontFamily::Name(LATIN.into());
        let chinese = FontFamily::Name(HAN.into());
        let portable_text = self
            .chinese
            .as_ref()
            .and_then(Face::local_filename)
            .is_some();
        let is_text = |c: char| is_han(c) || (portable_text && c.is_alphabetic());
        let old = std::mem::take(&mut job.sections);
        job.sections.reserve(old.len());
        for mut section in old {
            if section.format.color == egui::Color32::TRANSPARENT
                || section.format.font_id.family != FontFamily::Monospace
                || section.byte_range.is_empty()
            {
                job.sections.push(section);
                continue;
            }
            let start = section.byte_range.start;
            let text = &job.text[section.byte_range.clone()];
            let mut han = !self.joined && text.starts_with(is_text);
            if !self.joined {
                for (offset, c) in text.char_indices().skip(1) {
                    if is_text(c) != han {
                        let mut head = section.clone();
                        head.byte_range.end = start + offset;
                        head.format.font_id.family =
                            if han { chinese.clone() } else { latin.clone() };
                        job.sections.push(head);
                        section.byte_range.start = start + offset;
                        section.leading_space = 0.;
                        han = !han;
                    }
                }
            }
            section.format.font_id.family = if han { chinese.clone() } else { latin.clone() };
            job.sections.push(section);
        }
    }

    pub(crate) fn label(
        &self,
        painter: &egui::Painter,
        text: String,
        font: FontId,
        color: egui::Color32,
        text_size: f32,
    ) -> Arc<egui::Galley> {
        let number_size = font.size;
        let mut job = LayoutJob::simple_singleline(text, font, color);
        let ready = !self.custom()
            || painter
                .ctx()
                .fonts(|f| f.families().contains(&FontFamily::Name(LATIN.into())));
        if ready {
            self.style_job(&mut job);
        }
        self.style_sizes(&mut job, number_size, text_size);
        painter.layout_job(job)
    }

    pub(crate) fn style_sizes(&self, job: &mut LayoutJob, number_size: f32, text_size: f32) {
        let delta = text_size - number_size;
        if delta == 0. {
            return;
        }
        let old = std::mem::take(&mut job.sections);
        for mut section in old {
            if section.format.color == egui::Color32::TRANSPARENT || section.byte_range.is_empty() {
                job.sections.push(section);
                continue;
            }
            let proportional = matches!(&section.format.font_id.family, FontFamily::Proportional)
                || section.format.font_id.family == FontFamily::Name(ANNOTATIONS.into());
            if proportional {
                section.format.font_id.size = (section.format.font_id.size + delta).max(8.);
                job.sections.push(section);
                continue;
            }
            let start = section.byte_range.start;
            let text = &job.text[section.byte_range.clone()];
            let mut is_text = text.starts_with(char::is_alphabetic);
            for (offset, c) in text.char_indices().skip(1) {
                if c.is_alphabetic() != is_text {
                    let mut head = section.clone();
                    head.byte_range.end = start + offset;
                    if is_text {
                        head.format.font_id.size = (head.format.font_id.size + delta).max(8.);
                    }
                    job.sections.push(head);
                    section.byte_range.start = start + offset;
                    section.leading_space = 0.;
                    is_text = !is_text;
                }
            }
            if is_text {
                section.format.font_id.size = (section.format.font_id.size + delta).max(8.);
            }
            job.sections.push(section);
        }
    }
}

fn size_control(ui: &mut egui::Ui, role: Role, size: &mut u8) {
    let id = ui.make_persistent_id(("font-size", role));
    let hit = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.label("字号");
            size_spinner(ui, id, size);
        })
        .response;
    let rect = hit.rect.intersect(ui.clip_rect());
    ui.data_mut(|d| d.insert_temp(id, (rect, ui.layer_id())));
    ui.data_mut(|d| d.insert_temp(egui::Id::new(("size-field", role)), id));
    if ui.ctx().viewport_id() != egui::ViewportId::ROOT && ui.rect_contains_pointer(rect) {
        ui.input_mut(|i| {
            i.smooth_scroll_delta.y = 0.;
            i.raw_scroll_delta.y = 0.;
            i.events.retain(|e| {
                if let egui::Event::MouseWheel {
                    delta, modifiers, ..
                } = e
                    && delta.y != 0.
                {
                    let step = if modifiers.ctrl || modifiers.command {
                        5
                    } else {
                        1
                    };
                    *size = (*size as i16 + if delta.y > 0. { step } else { -step }).clamp(12, 28)
                        as u8;
                    false
                } else {
                    true
                }
            });
        });
    }
    hit.on_hover_text("输入字号，滚轮微调 1，Ctrl+滚轮调节 5");
}

fn size_spinner(ui: &mut egui::Ui, id: egui::Id, size: &mut u8) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(112., 26.), egui::Sense::hover());
    let arrows = egui::Rect::from_min_max(egui::pos2(rect.right() - 22., rect.top()), rect.max);
    let field = egui::Rect::from_min_max(rect.min, egui::pos2(arrows.left(), rect.bottom()));
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = ui
        .data_mut(|d| d.remove_temp::<(String, u8)>(id.with("draft")))
        .filter(|(_, previous)| focused && previous == size)
        .map(|(text, _)| text)
        .unwrap_or_else(|| size.to_string());
    let response = ui.put(
        field,
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .horizontal_align(egui::Align::Center)
            .vertical_align(egui::Align::Center)
            .margin(egui::Margin::symmetric(4, 3))
            .clip_text(true),
    );
    if response.changed()
        && let Ok(n) = text.trim().parse::<u8>()
        && (12..=28).contains(&n)
    {
        *size = n;
    }
    if response.lost_focus()
        || (response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
    {
        if let Ok(n) = text.trim().parse::<i32>() {
            *size = n.clamp(12, 28) as u8;
        }
        text = size.to_string();
    }
    for (up, area) in [
        (
            true,
            egui::Rect::from_min_max(arrows.min, arrows.right_center()),
        ),
        (
            false,
            egui::Rect::from_min_max(arrows.left_center(), arrows.max),
        ),
    ] {
        let r = ui.interact(area, id.with(up), egui::Sense::click());
        let visuals = ui.style().interact(&r);
        ui.painter().rect(
            area,
            2.,
            visuals.bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let center = area.center();
        let dy = if up { -2. } else { 2. };
        ui.painter().add(egui::Shape::line(
            vec![
                center + egui::vec2(-3.5, -dy),
                center + egui::vec2(0., dy),
                center + egui::vec2(3.5, -dy),
            ],
            egui::Stroke::new(1.2_f32, visuals.text_color()),
        ));
        if r.clicked() {
            *size = (*size as i16 + if up { 1 } else { -1 }).clamp(12, 28) as u8;
            text = size.to_string();
        }
    }
    ui.data_mut(|d| d.insert_temp(id.with("draft"), (text, *size)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_spinner_has_wide_text_field_and_stacked_single_step_buttons() {
        let ctx = egui::Context::default();
        let id = egui::Id::new("spinner-test");
        let mut size = 16;
        let mut field = egui::Rect::NOTHING;
        let mut render = |events: Vec<egui::Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| size_spinner(ui, id, &mut size));
                    field = ctx.read_response(id).unwrap().rect;
                },
            );
            (size, field)
        };
        render(vec![]);
        let (_, field) = render(vec![]);
        assert!(field.width() >= 85.);
        for (up, expected) in [(true, 17), (false, 16)] {
            let position = ctx.read_response(id.with(up)).unwrap().rect.center();
            for pressed in [true, false] {
                render(vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(render(vec![]).0, expected);
        }
    }

    #[test]
    fn independent_sizes_preserve_fonts_source_and_legacy_settings() {
        let mut choices: Choices = serde_json::from_str("{}").unwrap();
        assert_eq!((choices.number_size(17), choices.text_size(17)), (17., 17.));
        let previous = choices.clone();
        choices.number_size = Some(13);
        choices.text_size = Some(24);
        assert!(choices.same_fonts(&previous));
        let raw = "买菜52+meal108元转CNY";
        let mut job =
            LayoutJob::simple_singleline(raw.into(), FontId::monospace(13.), egui::Color32::WHITE);
        choices.style_sizes(&mut job, 13., 24.);
        assert_eq!(job.text, raw);
        let mut cursor = 0;
        for section in &job.sections {
            assert_eq!(section.byte_range.start, cursor);
            cursor = section.byte_range.end;
            let text = &job.text[section.byte_range.clone()];
            assert_eq!(
                section.format.font_id.size,
                if text.starts_with(char::is_alphabetic) {
                    24.
                } else {
                    13.
                }
            );
        }
        assert_eq!(cursor, raw.len());
        choices.joined = true;
        assert_eq!((choices.number_size(17), choices.text_size(17)), (17., 17.));
        choices.unified_size = Some(20);
        assert_eq!((choices.number_size(17), choices.text_size(17)), (20., 20.));
        choices.joined = false;
        let restored: Choices =
            serde_json::from_str(&serde_json::to_string(&choices).unwrap()).unwrap();
        assert_eq!(
            (restored.number_size(17), restored.text_size(17)),
            (13., 24.)
        );
    }

    #[test]
    fn each_size_wheel_is_independent_and_respects_popup_layers() {
        let ctx = egui::Context::default();
        let mut choices = Choices::default();
        for _ in 0..2 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| choices.settings_ui(ui, 15));
            });
        }
        for (role, ctrl, delta, expected) in [
            (Role::Numbers, false, 1., 16.),
            (Role::Chinese, true, 1., 20.),
            (Role::Numbers, true, -1., 12.),
        ] {
            let id = ctx
                .data(|d| d.get_temp::<egui::Id>(egui::Id::new(("size-field", role))))
                .unwrap();
            let (rect, _) = ctx
                .data(|d| d.get_temp::<(egui::Rect, egui::LayerId)>(id))
                .unwrap();
            let mut raw = egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(rect.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0., delta),
                        modifiers: egui::Modifiers {
                            ctrl,
                            ..Default::default()
                        },
                    },
                ],
                ..Default::default()
            };
            assert!(choices.wheel(&ctx, &mut raw, 15));
            assert_eq!(raw.events.len(), 1);
            assert_eq!(
                if role == Role::Numbers {
                    choices.number_size(15)
                } else {
                    choices.text_size(15)
                },
                expected
            );
        }
        assert_eq!((choices.number_size(15), choices.text_size(15)), (12., 20.));
    }

    #[test]
    fn portable_text_styles_unit_symbols_and_variables_without_changing_source() {
        let choices = Choices {
            numbers: Some(Face::test_local("Display", "Numbers.ttf")),
            chinese: Some(Face::test_local("Text", "Text.otf")),
            ..Default::default()
        };
        let raw = "rate=12.5海里转km";
        let mut job =
            LayoutJob::simple_singleline(raw.into(), FontId::monospace(16.), egui::Color32::WHITE);
        choices.style_job(&mut job);
        let parts: Vec<_> = job
            .sections
            .iter()
            .map(|s| {
                (
                    &job.text[s.byte_range.clone()],
                    s.format.font_id.family.clone(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("rate", FontFamily::Name(HAN.into())),
                ("=12.5", FontFamily::Name(LATIN.into())),
                ("海里转km", FontFamily::Name(HAN.into())),
            ]
        );
        assert_eq!(job.text, raw);
    }

    #[test]
    #[cfg(windows)]
    fn windows_picker_loads_fonts_and_preserves_expression_offsets() {
        if !std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default())
            .join("Fonts/msyh.ttc")
            .exists()
        {
            return;
        }
        let mut fonts = font_list::scan();
        fonts.retain(|face| face.local_filename().is_none());
        eprintln!(
            "{} fonts, {} CJK, {} monospaced, {} monospaced CJK",
            fonts.len(),
            fonts.iter().filter(|f| f.cjk).count(),
            fonts.iter().filter(|f| f.mono).count(),
            fonts.iter().filter(|f| f.mono && f.cjk).count()
        );
        let number = fonts
            .iter()
            .find(|f| Role::Numbers.accepts(f, true) && !f.cjk)
            .unwrap();
        let chinese = fonts
            .iter()
            .find(|f| Role::Both.accepts(f, false) && !f.mono)
            .unwrap();
        assert!(!Role::Chinese.accepts(chinese, true));
        assert!(!Role::Both.accepts(number, false));
        assert!(Role::Numbers.accepts(number, true));
        assert!(Role::Ui.accepts(chinese, false));
        assert!(!Role::Ui.accepts(chinese, true));
        let interface = Choices {
            interface: Some(chinese.clone()),
            ..Default::default()
        };
        let mut defs = FontDefinitions::default();
        let original = defs.families.clone();
        interface.install(&mut defs);
        assert_eq!(defs.families[&FontFamily::Proportional][0], INTERFACE);
        assert_eq!(
            defs.families[&FontFamily::Monospace],
            original[&FontFamily::Monospace]
        );
        assert!(!defs.font_data.contains_key(LATIN));
        let mut comment = LayoutJob::simple_singleline(
            "备注".into(),
            FontId::proportional(15.),
            egui::Color32::WHITE,
        );
        interface.style_job(&mut comment);
        assert_eq!(
            defs.families[&comment.sections[0].format.font_id.family],
            original[&FontFamily::Proportional]
        );
        Choices::default().install(&mut defs);
        assert_eq!(defs.families, original);
        assert!(!defs.font_data.contains_key(INTERFACE));
        let mut choices = Choices {
            numbers: Some(number.clone()),
            chinese: Some(chinese.clone()),
            ..Default::default()
        };
        let text = "12.5海里转m";
        let ctx = egui::Context::default();
        for joined in [false, true] {
            choices.joined = joined;
            if joined {
                choices.both = Some(chinese.clone());
            }
            let mut defs = FontDefinitions::default();
            choices.install(&mut defs);
            assert!(defs.font_data.contains_key(LATIN));
            assert_eq!(defs.font_data.contains_key(HAN), !joined);
            ctx.set_fonts(defs);
            let _ = ctx.run(Default::default(), |ctx| {
                let mut job = LayoutJob::simple_singleline(
                    text.into(),
                    FontId::monospace(16.),
                    egui::Color32::BLUE,
                );
                choices.style_job(&mut job);
                assert_eq!(job.sections.len(), if joined { 1 } else { 3 });
                if !joined {
                    assert_eq!(&job.text[job.sections[1].byte_range.clone()], "海里转");
                    assert_eq!(
                        job.sections[1].format.font_id.family,
                        FontFamily::Name(HAN.into())
                    );
                }
                assert_eq!(
                    job.sections[0].format.font_id.family,
                    FontFamily::Name(LATIN.into())
                );
                let layout = ctx.fonts(|f| f.layout_job(job));
                assert_eq!(layout.text(), text);
                assert_eq!(layout.rows[0].glyphs.len(), text.chars().count());
                assert!(layout.rows[0].glyphs.iter().all(|g| g.advance_width > 0.));
            });
        }
    }
}
