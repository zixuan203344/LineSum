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
            for pair in actions.chunks(2) {
                ui.columns(2, |cols| {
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
                                    .allocate_ui_with_layout(
                                        egui::vec2(107., 24.),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| ui.add(title),
                                    )
                                    .inner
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
                                    .add_sized([(ui.available_width() - 46.).max(44.), 24.], button)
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
