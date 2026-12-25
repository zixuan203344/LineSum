use super::*;
use crate::syntax::settings_group;

#[derive(Default)]
pub(in crate::app) struct Editor {
    listening: Option<Action>,
    message: Option<String>,
    other: bool,
}

impl Bindings {
    pub(super) fn set(
        &mut self,
        action: Action,
        binding: Binding,
        desktop: &DesktopSettings,
    ) -> Result<(), String> {
        let chord = binding.chord;
        let function = (Key::F1..=Key::F24).contains(&chord.key);
        if chord != action.default_key()
            && ((!function && !chord.ctrl && !chord.alt)
                || matches!(
                    chord.key,
                    Key::Escape
                        | Key::Tab
                        | Key::Backspace
                        | Key::Delete
                        | Key::Copy
                        | Key::Cut
                        | Key::Paste
                )
                || chord.ctrl && matches!(chord.key, Key::V | Key::Insert)
                || chord.ctrl && !chord.shift && matches!(chord.key, Key::A | Key::X)
                || chord.alt && chord.key == Key::F4
                || chord.shift && chord.key == Key::Insert)
        {
            return Err("请选择功能键或带 Ctrl、Alt 的组合键，避开系统编辑键。".into());
        }
        if binding.enabled {
            if let Some(other) = Action::ALL.iter().copied().find(|&other| {
                let b = self.binding(other);
                other != action && action.overlaps(other) && b.enabled && b.chord == chord
            }) {
                return Err(format!(
                    "{} 已用于「{}」，请先禁用或修改该项。",
                    chord.label(),
                    other.title()
                ));
            }
            if desktop
                .active_hotkey()
                .is_some_and(|global| global == chord.label())
            {
                return Err(format!("{} 已用于全局快捷唤起。", chord.label()));
            }
        }
        if binding.enabled && chord == action.default_key() {
            self.overrides.remove(&action);
        } else {
            self.overrides.insert(action, binding);
        }
        Ok(())
    }

    pub(in crate::app) fn close_settings(&self, ctx: &egui::Context) -> bool {
        let binding = self.binding(Close);
        binding.enabled
            && ctx.input_mut(|i| {
                let mut close = false;
                i.events.retain(|e| {
                    if Chord::read(e, i.modifiers) == Some(binding.chord) {
                        close = true;
                        false
                    } else {
                        true
                    }
                });
                close
            })
    }
}

impl Editor {
    pub(in crate::app) fn recording(&self) -> bool {
        self.listening.is_some()
    }

    pub(in crate::app) fn reset(&mut self) {
        self.listening = None;
        self.message = None;
    }

    // The OS settings viewport has its own input stream. Capture here, not
    // just in the root window's raw_input_hook. Never replay a recorded key.
    pub(in crate::app) fn capture(
        &mut self,
        ctx: &egui::Context,
        bindings: &mut Bindings,
        desktop: &DesktopSettings,
    ) {
        let Some(action) = self.listening else { return };
        let mut chord = None;
        ctx.input_mut(|i| {
            if !i.focused {
                self.reset();
                return;
            }
            i.events.retain(|e| {
                match e {
                    Event::Key { repeat: true, .. } | Event::Text(_) | Event::Ime(_) => {
                        return false;
                    }
                    Event::Paste(_) => {
                        self.message = Some("粘贴键由系统保留，请换一个组合。".into());
                        return false;
                    }
                    _ => {}
                }
                if let Some(key) = Chord::read(e, i.modifiers) {
                    chord.get_or_insert(key);
                    false
                } else {
                    true
                }
            });
        });
        if let Some(chord) = chord {
            if chord.key == Key::Escape {
                self.reset();
            } else {
                let binding = Binding {
                    chord,
                    ..bindings.binding(action)
                };
                match bindings.set(action, binding, desktop) {
                    Ok(()) => self.reset(),
                    Err(e) => self.message = Some(e),
                }
            }
            ctx.request_repaint();
        }
    }

    pub(in crate::app) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        keys: &mut Bindings,
        desktop: &mut DesktopSettings,
        previous: DesktopSettings,
    ) {
        if previous != *desktop {
            self.reset();
            if let Some(global) = desktop.active_hotkey()
                && let Some(a) = Action::ALL
                    .iter()
                    .copied()
                    .find(|&a| keys.label(a) == global)
            {
                *desktop = previous;
                self.message = Some(format!(
                    "{global} 已用于「{}」，请先修改或禁用。",
                    a.title()
                ));
            }
        }
        settings_group(ui, "应用快捷键", |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6., 5.);
            ui.horizontal(|ui| {
                for (other, label) in [(false, "输入与编辑"), (true, "计算与窗口")] {
                    if ui.selectable_value(&mut self.other, other, label).changed() {
                        self.reset();
                    }
                }
                ui.separator();
                ui.weak("单击按键修改，Esc 取消");
            });
            let actions = if self.other {
                &Action::ALL[12..]
            } else {
                &Action::ALL[..12]
            };
            // allocate_ui_with_layout alone shrinks to the checkbox text.
            // Reserve the same label, key and reset slots across both pages.
            let title_size = egui::vec2(107., 24.);
            let columns = if ui.available_width() >= 438. { 2 } else { 1 };
            let gap = ui.spacing().item_spacing.x;
            let column_width = (ui.available_width() + gap) / columns as f32 - gap;
            let key_size = egui::vec2((column_width - title_size.x - 46.).floor().max(44.), 24.);
            let left =
                egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Min);
            for pair in actions.chunks(columns) {
                ui.columns(columns, |cols| {
                    for (&action, col) in pair.iter().zip(cols) {
                        col.push_id(action, |ui| {
                            ui.horizontal(|ui| {
                                let mut b = keys.binding(action);
                                ui.spacing_mut().button_padding.x = 4.;
                                ui.spacing_mut().item_spacing.x = 4.;
                                let title = egui::Checkbox::new(
                                    &mut b.enabled,
                                    egui::RichText::new(action.title()).size(13.),
                                );
                                if ui
                                    .allocate_ui_with_layout(title_size, left, |ui| {
                                        ui.set_width(title_size.x);
                                        ui.style_mut().wrap_mode =
                                            Some(egui::TextWrapMode::Truncate);
                                        ui.add(title)
                                    })
                                    .inner
                                    .on_hover_text(action.title())
                                    .changed()
                                {
                                    self.reset();
                                    self.message = keys.set(action, b, desktop).err();
                                }
                                let listening = self.listening == Some(action);
                                let label = if listening {
                                    "请按键…".into()
                                } else {
                                    b.chord.label()
                                };
                                let button =
                                    egui::Button::new(egui::RichText::new(&label).size(13.))
                                        .selected(listening)
                                        .truncate();
                                if ui
                                    .allocate_ui_with_layout(key_size, left, |ui| {
                                        ui.add(button.min_size(key_size))
                                    })
                                    .inner
                                    .on_hover_text(format!("{label} · 单击修改，再次单击取消"))
                                    .clicked()
                                {
                                    self.reset();
                                    if !listening {
                                        self.listening = Some(action);
                                    }
                                }
                                let default = action.default_key();
                                if ui
                                    .add_enabled(
                                        b.chord != default || !b.enabled,
                                        egui::Button::new(egui::RichText::new("默认").size(12.))
                                            .small(),
                                    )
                                    .on_hover_text(format!("恢复 {} 并启用", default.label()))
                                    .clicked()
                                {
                                    self.reset();
                                    self.message = keys
                                        .set(
                                            action,
                                            Binding {
                                                enabled: true,
                                                chord: default,
                                            },
                                            desktop,
                                        )
                                        .err();
                                }
                            });
                        });
                    }
                });
            }
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            } else if let Some(a) = self.listening {
                ui.label(format!(
                    "正在设置「{}」：按 F1–F24 或含 Ctrl、Alt 的组合键。",
                    a.title()
                ));
            } else {
                ui.weak("取消勾选只停用快捷键，菜单和按钮仍可使用。");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_fields_have_fixed_left_edges_and_widths_in_both_sections() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let mut keys = Bindings::default();
        let mut desktop = DesktopSettings::default();
        keys.configure(
            Duplicate,
            Key::F10,
            Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT,
            false,
        )
        .unwrap();
        for width in [520., 640., 800.] {
            let mut left = [None, None];
            let mut field_width = None;
            for (other, listen) in [(false, None), (true, None), (false, Some(Duplicate))] {
                editor.other = other;
                editor.listening = listen;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.),
                    )),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let prev = desktop;
                        editor.ui(ui, &mut keys, &mut desktop, prev);
                    });
                });
                let actions = if other {
                    &Action::ALL[12..]
                } else {
                    &Action::ALL[..12]
                };
                for (i, &action) in actions.iter().enumerate() {
                    let label = if Some(action) == listen {
                        "请按键…".into()
                    } else {
                        keys.binding(action).chord.label()
                    };
                    let origin = frame
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos),
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("no key label: {label}"));
                    let rect = frame
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if (r.rect.height() - 24.).abs() < 0.5
                                    && r.rect.contains(origin) =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("no field: {label}"));
                    let x = *left[i % 2].get_or_insert(rect.left());
                    let w = *field_width.get_or_insert(rect.width());
                    assert!(
                        (rect.left() - x).abs() < 0.5 && (rect.width() - w).abs() < 0.5,
                        "{label}: {rect:?}"
                    );
                    assert!((origin.x - x - 4.).abs() < 1., "{label}: {origin:?}");
                }
            }
        }
    }
}
