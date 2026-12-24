//! Notebook appearance controls. Keep presentation settings (serialized) separate
//! from transient focus, draft text, and wheel hit-testing (egui context data).
use super::{Appearance, Kind, THEMES};
use eframe::egui::{self, Align, Color32, Event, Id, Rect, Shape, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

/// A full-width group inside the tab's scroll area. Keep child ids stable as
/// neighboring sections expand, collapse, or add theme-specific controls.
pub(crate) fn settings_group(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let visuals = ui.visuals();
    let accent = visuals.hyperlink_color;
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 8))
        .corner_radius(7.)
        .fill(visuals.window_fill.lerp_to_gamma(visuals.panel_fill, 0.5))
        .stroke(Stroke::new(1_f32, visuals.window_stroke.color));
    ui.push_id(title, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6., 5.);
            ui.label(egui::RichText::new(title).size(13.).color(accent).strong());
            body(ui);
        });
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum RowMode {
    Rule,
    Alternating,
    Fill,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum LineStyle {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct RowColors {
    rule: [u8; 3],
    base: [u8; 3],
    alternate: [u8; 3],
}

impl RowColors {
    fn for_theme(index: usize) -> Self {
        let t = THEMES[index];
        let rgb = |c: Color32| [c.r(), c.g(), c.b()];
        Self {
            rule: rgb(t.ink.lerp_to_gamma(t.border, 0.75)),
            base: rgb(t.ink.lerp_to_gamma(t.accent, 0.03)),
            alternate: rgb(t.ink.lerp_to_gamma(t.accent, 0.09)),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct RowSettings {
    enabled: bool,
    group_colors: bool,
    mode: RowMode,
    style: LineStyle,
    width: u8,
    custom: [Option<RowColors>; THEMES.len()],
}

impl Default for RowSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            group_colors: false,
            mode: RowMode::Rule,
            style: LineStyle::Solid,
            width: 1,
            custom: [None; THEMES.len()],
        }
    }
}

impl RowSettings {
    fn colors(&self, index: usize) -> RowColors {
        self.custom[index].unwrap_or_else(|| RowColors::for_theme(index))
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui, index: usize) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.group_colors, "分组变色")
                .on_hover_text("按分隔行给输入区分组着色，不改变行号和结果区。");
            let ink = THEMES[index].ink;
            for n in 0..GROUP_TINTS.len() {
                let (rect, _) = ui.allocate_exact_size(vec2(24., 14.), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 3., ink.blend(group_tint(ink, n)));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.enabled, "行间隔线");
            ui.add_enabled_ui(self.enabled, |ui| {
                ui.selectable_value(&mut self.mode, RowMode::Rule, "间隔线");
                ui.selectable_value(&mut self.mode, RowMode::Alternating, "交错行");
                ui.selectable_value(&mut self.mode, RowMode::Fill, "行底色");
            });
            if self.custom[index].is_some() && ui.small_button("恢复行配色").clicked() {
                self.custom[index] = None;
            }
        });
        if !self.enabled {
            return;
        }
        let mut colors = self.colors(index);
        ui.horizontal_wrapped(|ui| {
            if self.mode == RowMode::Rule {
                ui.selectable_value(&mut self.style, LineStyle::Solid, "实线");
                ui.selectable_value(&mut self.style, LineStyle::Dashed, "虚线");
                ui.selectable_value(&mut self.style, LineStyle::Dotted, "点线");
                ui.separator();
                ui.label("粗细");
                ui.add(
                    egui::DragValue::new(&mut self.width)
                        .range(1..=4)
                        .suffix(" px"),
                );
                ui.label("线色");
                crate::colors::button(ui, &mut colors.rule);
            } else {
                ui.label("行底色");
                crate::colors::button(ui, &mut colors.base);
                if self.mode == RowMode::Alternating {
                    ui.label("交错底色");
                    crate::colors::button(ui, &mut colors.alternate);
                }
            }
        });
        self.custom[index] = (colors != RowColors::for_theme(index)).then_some(colors);
    }
}

fn color([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// Alternate cooler and warmer hues, including across the end of the cycle.
// Low-alpha overlays preserve alternating rows and the user's own row fills.
const GROUP_TINTS: [[u8; 3]; 6] = [
    [46, 149, 241],
    [245, 161, 50],
    [130, 101, 246],
    [0, 179, 136],
    [246, 101, 162],
    [164, 190, 67],
];

fn group_tint(ink: Color32, section: usize) -> Color32 {
    let strength = if ink.r() < 128 { 22 } else { 26 };
    color(GROUP_TINTS[section % GROUP_TINTS.len()]).gamma_multiply_u8(strength)
}

impl Appearance {
    /// Draw on top of row fills but below the current row and search highlights.
    pub(crate) fn paint_group(&self, shapes: &mut Vec<Shape>, rect: Rect, section: usize) {
        if self.rows.group_colors && rect.is_positive() {
            shapes.push(Shape::rect_filled(
                rect,
                0.,
                group_tint(self.theme().ink, section),
            ));
        }
    }

    /// Called only for visible rows; the caller owns clipping and z-order.
    pub fn paint_rows(&self, shapes: &mut Vec<Shape>, rect: Rect, row: usize) {
        let rows = &self.rows;
        if !rows.enabled || !rect.is_positive() {
            return;
        }
        let colors = rows.colors(self.theme_index());
        if rows.mode != RowMode::Rule {
            let fill = if rows.mode == RowMode::Alternating && row % 2 == 1 {
                colors.alternate
            } else {
                colors.base
            };
            shapes.push(Shape::rect_filled(rect, 0., color(fill)));
            return;
        }

        let width = rows.width.clamp(1, 4) as f32;
        let y = rect.bottom() - width / 2.;
        let line = [pos2(rect.left(), y), pos2(rect.right(), y)];
        let stroke = Stroke::new(width, color(colors.rule));
        match rows.style {
            LineStyle::Solid => shapes.push(Shape::line_segment(line, stroke)),
            LineStyle::Dashed => Shape::dashed_line_many(&line, stroke, 8., 5., shapes),
            LineStyle::Dotted => {
                // Append directly rather than allocating a temporary Vec per line.
                let gap = 5. + width;
                let count = (rect.width() / gap) as usize;
                shapes.extend((0..count).map(|i| {
                    let x = rect.left() + (i as f32 + 0.5) * gap;
                    Shape::circle_filled(pos2(x, y), width / 2., stroke.color)
                }));
            }
        }
    }

    pub(super) fn theme_buttons(&mut self, ui: &mut Ui) {
        let current = self.theme_index();
        for row in 0..2 {
            ui.columns(3, |columns| {
                for (col, ui) in columns.iter_mut().enumerate() {
                    let i = row * 3 + col;
                    let theme = THEMES[i];
                    let selected = i == current;
                    let palette = self.effective_palette(i);
                    let (rect, response) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 34.), egui::Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            theme.name,
                        )
                    });
                    let border = if selected || response.has_focus() {
                        Stroke::new(2_f32, ui.visuals().hyperlink_color)
                    } else if response.hovered() {
                        Stroke::new(1.5_f32, theme.accent)
                    } else {
                        Stroke::new(1_f32, theme.border)
                    };
                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        painter.rect(rect, 6., theme.ink, border, egui::StrokeKind::Inside);
                        let y = rect.center().y;
                        painter.text(
                            pos2(rect.left() + 10., y),
                            egui::Align2::LEFT_CENTER,
                            theme.name,
                            egui::FontId::proportional(14.),
                            color(theme.syntax[0]),
                        );
                        for (n, kind) in [
                            Kind::Number,
                            Kind::Variable,
                            Kind::GlobalVariable,
                            Kind::Function,
                            Kind::Unit,
                        ]
                        .iter()
                        .enumerate()
                        {
                            let center = pos2(rect.left() + 52. + n as f32 * 14., y);
                            painter.rect_filled(
                                Rect::from_center_size(center, vec2(10., 12.)),
                                2.,
                                color(palette[*kind as usize]),
                            );
                        }
                        if selected {
                            let center = pos2(rect.right() - 16., y);
                            painter.circle_filled(center, 7., theme.accent);
                            let stroke = Stroke::new(1.6_f32, theme.ink);
                            let mid = center + vec2(-1., 2.5);
                            painter.line_segment([center + vec2(-3.5, 0.), mid], stroke);
                            painter.line_segment([mid, center + vec2(3.5, -2.5)], stroke);
                        }
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !selected
                    {
                        self.select_theme(i);
                    }
                }
            });
        }
    }

    pub(super) fn font_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("表达式字号");
            let hit = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    let down = ui.add_sized([26., 24.], egui::Button::new("−"));
                    self.font_field(ui);
                    let up = ui.add_sized([26., 24.], egui::Button::new("+"));
                    if down.clicked() || up.clicked() {
                        self.adjust_font(if up.clicked() { 1 } else { -1 });
                        ui.data_mut(|d| d.remove::<String>(font_id()));
                    }
                })
                .response;
            let wheel_area = hit.rect.intersect(ui.clip_rect());
            // Immediate child viewports bypass App::raw_input_hook. Consume
            // wheel notches here, but never through a popup over the field.
            if ui.ctx().viewport_id() != egui::ViewportId::ROOT
                && ui.rect_contains_pointer(wheel_area)
            {
                let before = self.font_size;
                ui.input_mut(|input| {
                    input.smooth_scroll_delta.y = 0.;
                    input.raw_scroll_delta.y = 0.;
                    input.events.retain(|event| {
                        if let Event::MouseWheel {
                            delta, modifiers, ..
                        } = event
                            && delta.y != 0.
                        {
                            let step = if modifiers.ctrl || modifiers.command {
                                5
                            } else {
                                1
                            };
                            self.adjust_font(if delta.y > 0. { step } else { -step });
                            false
                        } else {
                            true
                        }
                    });
                });
                if self.font_size != before {
                    ui.data_mut(|d| d.remove::<String>(font_id()));
                    ui.ctx().request_repaint();
                }
            }
            ui.data_mut(|data| {
                data.insert_temp(wheel_id(), (wheel_area, ui.layer_id()));
            });
            hit.on_hover_text("直接输入 12 至 28，滚轮微调 1，Ctrl+滚轮调节 5");
            ui.add_space(10.);
            ui.label("行距");
            ui.selectable_value(&mut self.spacing, 0, "紧凑");
            ui.selectable_value(&mut self.spacing, 1, "标准");
            ui.selectable_value(&mut self.spacing, 2, "宽松");
        });
    }

    fn font_field(&mut self, ui: &mut Ui) {
        let id = font_id();
        let mut text = ui
            .data_mut(|data| data.remove_temp::<String>(id))
            .unwrap_or_else(|| self.font_size().to_string());
        let response = ui.add_sized(
            [48., 24.],
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .char_limit(3)
                .horizontal_align(Align::Center)
                .vertical_align(Align::Center),
        );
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
        if response.has_focus() {
            // Keep intermediate text (including the empty string) while typing.
            ui.data_mut(|data| data.insert_temp(id, text));
        } else if response.lost_focus()
            && !ui.input(|i| i.key_pressed(egui::Key::Escape))
            && let Ok(value) = text.trim().parse::<i16>()
        {
            self.font_size = value.clamp(12, 28) as u8;
        }
    }

    fn adjust_font(&mut self, step: i16) {
        self.font_size = (self.font_size as i16 + step).clamp(12, 28) as u8;
    }

    /// Consume individual notches before egui turns them into smooth scrolling
    /// or zoom. Only the visible part of the control in the topmost layer owns them.
    pub(crate) fn font_wheel(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) -> bool {
        let Some((rect, layer)) = ctx.data(|d| d.get_temp::<(Rect, egui::LayerId)>(wheel_id()))
        else {
            return false;
        };
        let mut pointer = ctx.pointer_hover_pos();
        let before = self.font_size;
        raw.events.retain(|event| {
            match event {
                Event::PointerMoved(pos) => pointer = Some(*pos),
                Event::PointerGone => pointer = None,
                Event::MouseWheel {
                    delta, modifiers, ..
                } if delta.y != 0.
                    && pointer
                        .is_some_and(|p| rect.contains(p) && ctx.layer_id_at(p) == Some(layer)) =>
                {
                    let step = if modifiers.ctrl || modifiers.command {
                        5
                    } else {
                        1
                    };
                    self.adjust_font(if delta.y > 0. { step } else { -step });
                    ctx.data_mut(|d| d.remove::<String>(font_id()));
                    return false;
                }
                _ => {}
            }
            true
        });
        before != self.font_size
    }
}

fn font_id() -> Id {
    Id::new("appearance-font-edit")
}

fn wheel_id() -> Id {
    Id::new("appearance-font-hit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_tints_are_optional_translucent_and_differ_across_wraparound() {
        let mut appearance = Appearance::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(260., 24.));
        let mut shapes = Vec::new();
        appearance.paint_group(&mut shapes, rect, 0);
        assert!(shapes.is_empty());
        appearance.rows.group_colors = true;
        appearance.paint_group(&mut shapes, rect, 0);
        assert!(
            matches!(&shapes[0], Shape::Rect(r) if r.rect == rect && r.fill.a() > 0 && r.fill.a() < 32)
        );
        for theme in THEMES {
            let bg = |n| theme.ink.blend(group_tint(theme.ink, n));
            for n in 0..GROUP_TINTS.len() {
                assert_ne!(bg(n), bg(n + 1));
                assert_ne!(bg(n), theme.ink);
            }
        }
    }

    #[test]
    fn wheel_uses_single_notches_and_does_not_steal_outside_scroll() {
        let ctx = egui::Context::default();
        let mut appearance = Appearance::default();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::Window::new("设置")
                    .fixed_size(vec2(472., 300.))
                    .show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| appearance.font_controls(ui));
                    });
            });
        }
        let (rect, _) = ctx
            .data(|d| d.get_temp::<(Rect, egui::LayerId)>(wheel_id()))
            .unwrap();
        assert!(rect.is_positive());
        for (ctrl, dy, expected) in [
            (false, 1., 16),
            (true, 1., 21),
            (false, -1., 20),
            (true, -1., 15),
            (true, -1., 12),
            (true, -1., 12),
        ] {
            let mut raw = egui::RawInput::default();
            raw.events.push(Event::PointerMoved(rect.center()));
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., dy),
                modifiers: egui::Modifiers {
                    ctrl,
                    ..Default::default()
                },
            };
            raw.events.push(wheel.clone());
            raw.events
                .push(Event::PointerMoved(rect.max + vec2(10., 10.)));
            raw.events.push(wheel);
            appearance.font_wheel(&ctx, &mut raw);
            assert_eq!(appearance.font_size, expected);
            assert_eq!(raw.events.len(), 3);
            assert!(matches!(raw.events.last(), Some(Event::MouseWheel { .. })));
        }
    }

    #[test]
    fn row_styles_and_backwards_compatible_theme_colors() {
        struct Storage(String);
        impl eframe::Storage for Storage {
            fn get_string(&self, _: &str) -> Option<String> {
                Some(self.0.clone())
            }
            fn set_string(&mut self, _: &str, value: String) {
                self.0 = value;
            }
            fn flush(&mut self) {}
        }
        let old_palette = "((1,2,3),(4,5,6),(7,8,9),(10,11,12),(13,14,15),\
                            (16,17,18),(19,20,21),(22,23,24),(25,26,27),(28,29,30))";
        let mut storage = Storage(format!(
            "(font_size:17,palette:{old_palette},custom:(None,None,None,Some({old_palette}),None,None))"
        ));
        let mut appearance: Appearance = eframe::get_value(&storage, "legacy").unwrap();
        assert_eq!(appearance.font_size, 17);
        assert_eq!(appearance.palette[Kind::Number as usize], [4, 5, 6]);
        assert_eq!(appearance.custom[3], Some(appearance.palette));
        let global = Kind::GlobalVariable as usize;
        assert_eq!(appearance.palette_for(0)[global], THEMES[0].global_variable);
        appearance.global_colors[0] = Some([244, 127, 51]);
        assert!(!appearance.rows.group_colors);
        appearance.rows.group_colors = true;
        let row = |a: &Appearance, i| {
            let mut shapes = Vec::new();
            a.paint_rows(
                &mut shapes,
                Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 24.)),
                i,
            );
            shapes
        };
        assert!(row(&appearance, 0).is_empty());
        appearance.rows.enabled = true;
        assert_eq!(row(&appearance, 0).len(), 1);
        for style in [LineStyle::Dashed, LineStyle::Dotted] {
            appearance.rows.style = style;
            assert!(row(&appearance, 0).len() > 1);
        }
        appearance.rows.mode = RowMode::Fill;
        assert_eq!(row(&appearance, 0), row(&appearance, 1));
        appearance.rows.mode = RowMode::Alternating;
        assert_ne!(row(&appearance, 0), row(&appearance, 1));
        let mut colors = appearance.rows.colors(0);
        colors.base = [42, 43, 44];
        appearance.rows.custom[0] = Some(colors);
        let edited = row(&appearance, 0);
        appearance.select_theme(3);
        assert_ne!(row(&appearance, 0), edited);
        assert_eq!(appearance.palette_for(3)[global], THEMES[3].global_variable);
        appearance.select_theme(0);
        assert_eq!(appearance.effective_palette(0)[global], [244, 127, 51]);
        assert_eq!(row(&appearance, 0), edited);
        eframe::set_value(&mut storage, "appearance", &appearance);
        let saved: Appearance = eframe::get_value(&storage, "appearance").unwrap();
        assert!(saved == appearance);
    }
}
