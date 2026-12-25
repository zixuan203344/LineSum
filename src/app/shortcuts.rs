//! Persist overrides by action, never by index. New commands pick up their
//! defaults when an older settings file is loaded.
use super::{Command, DesktopSettings, Event, Key, Modifiers, NotebookApp, editor_id, egui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod settings;
pub(super) use settings::Editor;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Chord {
    key: Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Chord {
    const fn new(key: Key, ctrl: bool, shift: bool) -> Self {
        Self {
            key,
            ctrl,
            alt: false,
            shift,
        }
    }

    fn read(event: &Event, frame: Modifiers) -> Option<Self> {
        let (key, mods) = match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => (*key, *modifiers),
            // egui-winit sends clipboard commands instead of Ctrl(+Shift)+C/X.
            Event::Copy => (Key::C, frame | Modifiers::COMMAND),
            // Windows Shift+Delete is also a Cut event. It must not assign X.
            Event::Cut if frame.shift && !(frame.ctrl || frame.command) => return None,
            Event::Cut => (Key::X, frame | Modifiers::COMMAND),
            _ => return None,
        };
        Some(Self {
            key,
            ctrl: mods.command || mods.ctrl,
            shift: mods.shift,
            alt: mods.alt,
        })
    }

    fn label(self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(match self.key {
            Key::Escape => "Esc",
            Key::Space => "空格",
            Key::Slash => "/",
            key => key.name(),
        });
        out
    }
}

macro_rules! shortcuts {
    ($($name:ident: $title:literal, $key:ident, $ctrl:literal, $shift:literal;)*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
        pub(crate) enum Action { $($name,)* }
        impl Action {
            const ALL: &'static [Self] = &[$(Self::$name,)*];
            fn title(self) -> &'static str {
                match self { $(Self::$name => $title,)* }
            }
            fn default_key(self) -> Chord {
                match self { $(Self::$name => Chord::new(Key::$key, $ctrl, $shift),)* }
            }
        }
    };
}
shortcuts! {
    Duplicate: "复制当前行", D, true, false;
    RenameGroup: "分组重命名", F2, false, false;
    Copy: "复制到剪贴板", C, true, false;
    CopyExpression: "复制算式", C, true, true;
    Lock: "行锁", L, true, false;
    DeleteLine: "删除选中行", Delete, false, false;
    Comment: "添加注释", Slash, true, false;
    Complete: "自动补全", Space, true, false;
    Split: "强制拆行", Enter, true, false;
    Carry: "向下续算", Enter, false, true;
    Undo: "撤销", Z, true, false;
    Redo: "重做", Y, true, false;

    Find: "查找替换", F, true, false;
    Files: "文件列表", F, true, true;
    Previous: "查找上一处", Enter, false, true;
    Next: "查找下一处", Enter, false, false;
    Import: "导入", O, true, false;
    Export: "导出", S, true, true;
    Total: "合计", S, true, false;
    Units: "单位换算", U, true, false;
    AssignX: "赋值 X", X, true, true;
    AssignY: "赋值 Y", Y, true, true;
    AssignZ: "赋值 Z", Z, true, true;
    Close: "关闭弹窗", Escape, false, false;
    Quit: "保存退出", Q, true, false;
    Speech: "语音快捷键", F9, false, false;
}
use Action::*;

#[test]
fn each_shortcut_can_be_rebound_disabled_and_restored_independently() {
    let mut keys = Bindings::default();
    for &action in Action::ALL {
        let scope = action.scope();
        let default = action.default_key();
        let custom = Chord::new(Key::F10, false, false);
        assert_eq!(keys.lookup(default, scope), Some(action));
        keys.configure(action, Key::F10, Modifiers::NONE, true)
            .unwrap();
        assert_eq!(keys.lookup(default, scope), None);
        assert_eq!(keys.lookup(custom, scope), Some(action));
        keys.configure(action, Key::F10, Modifiers::NONE, false)
            .unwrap();
        assert_eq!(keys.lookup(custom, scope), None);
        assert!(keys.label(action).is_empty());
        keys.set(
            action,
            Binding {
                enabled: true,
                chord: default,
            },
            &DesktopSettings::default(),
        )
        .unwrap();
        assert!(keys.overrides.is_empty());
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    Main,
    Editor,
    Search,
}
impl Action {
    fn scope(self) -> Scope {
        match self {
            Find | Files | Quit | Close | Speech => Scope::Main,
            Previous | Next => Scope::Search,
            _ => Scope::Editor,
        }
    }
    fn overlaps(self, other: Self) -> bool {
        self.scope() == Scope::Main || other.scope() == Scope::Main || self.scope() == other.scope()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Binding {
    enabled: bool,
    chord: Chord,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Bindings {
    overrides: BTreeMap<Action, Binding>,
}

impl Bindings {
    #[cfg(test)]
    pub(super) fn configure(
        &mut self,
        a: Action,
        key: Key,
        mods: Modifiers,
        enabled: bool,
    ) -> Result<(), String> {
        let chord = Chord::read(&pressed(key, mods), mods).unwrap();
        self.set(a, Binding { enabled, chord }, &DesktopSettings::default())
    }

    fn binding(&self, action: Action) -> Binding {
        self.overrides
            .get(&action)
            .copied()
            .unwrap_or_else(|| Binding {
                // Never take F9 away from a shortcut customized in a
                // version that predates the speech feature.
                enabled: action != Speech
                    || !self
                        .overrides
                        .values()
                        .any(|binding| binding.enabled && binding.chord == Speech.default_key()),
                chord: action.default_key(),
            })
    }

    pub(crate) fn label(&self, action: Action) -> String {
        let b = self.binding(action);
        if b.enabled {
            b.chord.label()
        } else {
            String::new()
        }
    }

    pub(crate) fn hint(&self, text: &str, action: Action) -> String {
        let label = self.label(action);
        if label.is_empty() {
            text.to_owned()
        } else {
            format!("{text}  {label}")
        }
    }

    fn lookup(&self, chord: Chord, scope: Scope) -> Option<Action> {
        Action::ALL.iter().copied().find(|&a| {
            let b = self.binding(a);
            (a.scope() == Scope::Main || a.scope() == scope) && b.enabled && b.chord == chord
        })
    }
}

// TextEdit owns the undo stack and clipboard selection. Forward canonical
// events only after matching the user's actual, exact modifier combination.
fn pressed(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}

impl NotebookApp {
    /// Resolve app commands once, before egui widgets consume their shortcuts.
    /// Ordinary typing, IME preedit and other text fields remain native.
    pub(super) fn route_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        if self.ime
            || (self.show_settings && ctx.embed_viewports() && self.shortcut_editor.recording())
            || !ctx.input(|i| {
                i.focused
                    && !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
                    && i.events.iter().any(|e| {
                        matches!(
                            e,
                            Event::Key { pressed: true, .. } | Event::Copy | Event::Cut
                        )
                    })
            })
        {
            return false;
        }
        let scope = if ctx.memory(|m| m.has_focus(editor_id())) {
            Scope::Editor
        } else if self.search.is_open() && super::search::editing(ctx) {
            Scope::Search
        } else {
            Scope::Main
        };
        let mut command = None;
        let mut extra_copies = 0;
        ctx.input_mut(|i| {
            let mut suppress_text = false;
            i.events.retain_mut(|e| {
                if matches!(e, Event::Text(_)) && std::mem::take(&mut suppress_text) {
                    return false;
                }
                let Some(chord) = Chord::read(e, i.modifiers) else {
                    return true;
                };
                suppress_text = false;
                // A physical Delete edits a character or partial selection
                // normally. Only whole-line selections use the application key.
                let full_line = scope == Scope::Editor
                    && chord.key == Key::Delete
                    && self.whole_lines_selected();
                let Some(action) = self.settings.shortcuts.lookup(chord, scope) else {
                    if chord == Close.default_key() {
                        return false;
                    }
                    if chord.key == Key::Enter
                        && (scope == Scope::Search
                            || scope == Scope::Editor && (chord.ctrl || chord.alt || chord.shift))
                    {
                        return false;
                    }
                    if scope != Scope::Editor {
                        return true;
                    }
                    // Prevent disabled or rebound defaults from invoking
                    // TextEdit's implicit redo, cut or Emacs-style deletions.
                    if chord == DeleteLine.default_key() && full_line {
                        return false;
                    }
                    if chord.ctrl
                        && matches!(
                            chord.key,
                            Key::Z | Key::Y | Key::U | Key::C | Key::K | Key::W | Key::H
                        )
                        || chord.ctrl && chord.shift && chord.key == Key::X
                    {
                        return false;
                    }
                    return true;
                };
                if action == Speech && !self.settings.speech.enabled {
                    return true;
                }
                suppress_text = chord.alt;
                // Holding the key should not immediately stop the recording
                // just started, nor should capturing a binding invoke it.
                if action == Speech
                    && (self.shortcut_editor.recording()
                        || matches!(e, Event::Key { repeat: true, .. }))
                {
                    return false;
                }
                if action == DeleteLine && !self.whole_lines_selected() {
                    return chord == DeleteLine.default_key();
                }
                match action {
                    Undo => *e = pressed(Key::Z, Modifiers::COMMAND),
                    Redo => *e = pressed(Key::Y, Modifiers::COMMAND),
                    Copy => *e = Event::Copy,
                    Close => *e = pressed(Key::Escape, Modifiers::NONE),
                    Next => *e = pressed(Key::Enter, Modifiers::NONE),
                    Previous => *e = pressed(Key::Enter, Modifiers::SHIFT),
                    _ => {
                        // Key auto-repeat and two fast presses can share a
                        // frame. Keep a separate undo step for each copy.
                        if command == Some(Duplicate) && action == Duplicate {
                            extra_copies += 1;
                        } else {
                            extra_copies = 0;
                        }
                        command = Some(action);
                        return false;
                    }
                }
                true
            });
        });
        let Some(action) = command else { return false };
        for _ in 0..extra_copies {
            self.execute(ctx, Command::Duplicate);
        }
        self.candidates.clear();
        match action {
            Quit => return true,
            Speech => self.toggle_speech(ctx),
            Files => self.toggle_files(ctx),
            Find => self.open_search(ctx),
            Complete => self.suggest(true),
            RenameGroup => self.rename_group(ctx, self.row()),
            DeleteLine => self.delete_selected_lines(ctx),
            _ => {
                self.pending = Some(match action {
                    Duplicate => Command::Duplicate,
                    Lock => Command::Lock,
                    Total => Command::Total,
                    Units => Command::Units,
                    Comment => Command::Comment,
                    Import => Command::Import,
                    Export => Command::Export,
                    CopyExpression => Command::CopyExpression,
                    AssignX => Command::Assign('X'),
                    AssignY => Command::Assign('Y'),
                    AssignZ => Command::Assign('Z'),
                    Split | Carry => Command::Commit {
                        shift: action == Carry,
                        split: action == Split,
                    },
                    _ => unreachable!("native text events are forwarded directly"),
                })
            }
        }
        false
    }
}
