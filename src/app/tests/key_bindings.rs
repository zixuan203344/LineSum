use super::shortcuts::{Action::*, Bindings};
use super::*;

#[test]
fn dismissing_completion_or_rebinding_escape_keeps_the_editor_focused() {
    for rebind in [false, true] {
        let mut t = UiTest::new("");
        if rebind {
            t.app
                .settings
                .shortcuts
                .configure(Close, Key::F7, Modifiers::NONE, true)
                .unwrap();
        }
        t.text("sq");
        assert!(!t.app.candidates.is_empty());
        t.key(Key::Escape, Modifiers::NONE);
        assert!(t.ctx.memory(|m| m.has_focus(editor_id())));
        assert_eq!(t.app.candidates.is_empty(), !rebind);
        if rebind {
            t.key(Key::F7, Modifiers::NONE);
            assert!(t.app.candidates.is_empty());
        }
        t.text("3");
        assert_eq!(t.app.document, "sq3");
    }
}

fn click_label(t: &mut UiTest, label: &str) {
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, label));
}

#[test]
fn record_toggle_and_restore_one_shortcut_without_editing_or_running_it() {
    let mut t = UiTest::new("3+4");
    t.app.open_settings(&t.ctx);
    t.run(vec![], Modifiers::NONE);
    click_label(&mut t, "快捷键");
    click_label(&mut t, "Ctrl+D");
    assert!(t.app.shortcut_editor.recording());
    t.key(Key::F2, Modifiers::NONE);
    assert!(t.app.shortcut_editor.recording()); // conflict with rename
    assert_eq!(t.app.settings.shortcuts.label(Duplicate), "Ctrl+D");
    t.key(Key::J, Modifiers::COMMAND);
    assert!(!t.app.shortcut_editor.recording());
    assert_eq!(t.app.settings.shortcuts.label(Duplicate), "Ctrl+J");
    assert_eq!(t.app.settings.shortcuts.label(RenameGroup), "F2");
    assert_eq!(t.app.document, "3+4");
    click_label(&mut t, "复制当前行");
    assert!(t.app.settings.shortcuts.label(Duplicate).is_empty());
    click_label(&mut t, "复制当前行");
    assert_eq!(t.app.settings.shortcuts.label(Duplicate), "Ctrl+J");
    click_label(&mut t, "Ctrl+J");
    t.key(Key::Escape, Modifiers::NONE);
    assert!(!t.app.shortcut_editor.recording());
    assert!(t.app.show_settings);
    assert_eq!(t.app.settings.shortcuts.label(Duplicate), "Ctrl+J");
    click_label(&mut t, "默认");
    assert_eq!(t.app.settings.shortcuts.label(Duplicate), "Ctrl+D");
    click_label(&mut t, "计算与窗口");
    click_label(&mut t, "Ctrl+F");
    t.key(Key::F3, Modifiers::NONE);
    assert_eq!(t.app.settings.shortcuts.label(Find), "F3");
    assert!(!t.app.search.is_open());
    assert_eq!(t.app.document, "3+4");
}

#[test]
fn customized_bindings_persist_and_only_match_exact_modifiers() {
    let mut t = UiTest::new("4");
    let keys = &mut t.app.settings.shortcuts;
    keys.configure(Duplicate, Key::D, Modifiers::COMMAND, false)
        .unwrap();
    keys.configure(RenameGroup, Key::F3, Modifiers::NONE, true)
        .unwrap();
    keys.configure(Find, Key::F2, Modifiers::NONE, true)
        .unwrap();
    assert!(
        keys.configure(Duplicate, Key::F2, Modifiers::NONE, true)
            .is_err()
    );
    assert!(
        keys.configure(Duplicate, Key::A, Modifiers::NONE, true)
            .is_err()
    );
    assert!(
        keys.configure(Duplicate, Key::V, Modifiers::COMMAND, true)
            .is_err()
    );
    let encoded = serde_json::to_string(&t.app.settings).unwrap();
    assert!(
        t.app
            .settings
            .shortcuts
            .configure(Duplicate, Key::Delete, Modifiers::COMMAND, true)
            .is_err()
    );
    t.app.settings = serde_json::from_str(&encoded).unwrap();
    assert_eq!(t.app.settings.shortcuts.label(Find), "F2");
    t.key(Key::D, Modifiers::COMMAND);
    assert_eq!(t.app.document, "4");
    t.app
        .settings
        .shortcuts
        .configure(Duplicate, Key::J, Modifiers::CTRL, true)
        .unwrap();
    t.key(Key::J, Modifiers::COMMAND | Modifiers::SHIFT);
    t.key(Key::D, Modifiers::COMMAND);
    assert_eq!(t.app.document, "4");
    t.key(Key::J, Modifiers::COMMAND | Modifiers::CTRL);
    assert_eq!(t.app.document, "4\n4");
    t.key(Key::F, Modifiers::COMMAND);
    assert!(!t.app.search.is_open());
    t.key(Key::F2, Modifiers::NONE);
    t.run(vec![], Modifiers::NONE);
    assert!(t.app.search.is_open());
    t.key(Key::J, Modifiers::COMMAND);
    assert_eq!(t.app.document, "4\n4");
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.shortcuts.label(Duplicate), "Ctrl+D");
}

#[test]
fn disabled_native_aliases_do_not_delete_or_undo_text() {
    let mut t = UiTest::new("123");
    t.text("4");
    let keys = &mut t.app.settings.shortcuts;
    let control = Modifiers::COMMAND | Modifiers::CTRL;
    keys.configure(Units, Key::U, control, false).unwrap();
    keys.configure(AssignX, Key::X, control | Modifiers::SHIFT, false)
        .unwrap();
    keys.configure(Undo, Key::F5, Modifiers::NONE, true)
        .unwrap();
    keys.configure(Redo, Key::F6, Modifiers::NONE, true)
        .unwrap();
    keys.configure(DeleteLine, Key::Delete, Modifiers::NONE, false)
        .unwrap();
    t.key(Key::U, control);
    assert!(!t.app.show_units);
    t.key(Key::Z, control);
    t.select(0, 4);
    t.run(vec![Event::Cut], control | Modifiers::SHIFT);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "1234");
    t.key(Key::F5, Modifiers::NONE);
    assert_eq!(t.app.document, "123");
    t.key(Key::Y, control);
    assert_eq!(t.app.document, "123");
    t.key(Key::F6, Modifiers::NONE);
    assert_eq!(t.app.document, "1234");
    t.select(2, 2);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "124");
}

#[test]
fn independent_editor_and_search_keys_and_remapped_close() {
    let mut t = UiTest::new("4\n4");
    let keys = &mut t.app.settings.shortcuts;
    keys.configure(Split, Key::Enter, Modifiers::COMMAND, false)
        .unwrap();
    keys.configure(Carry, Key::Enter, Modifiers::SHIFT, false)
        .unwrap();
    keys.configure(Close, Key::F7, Modifiers::NONE, true)
        .unwrap();
    keys.configure(Next, Key::F3, Modifiers::NONE, true)
        .unwrap();
    t.key(Key::Enter, Modifiers::COMMAND);
    t.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(t.app.document, "4\n4");
    t.key(Key::F, Modifiers::COMMAND);
    t.run(vec![], Modifiers::NONE);
    t.text("4");
    t.run(vec![], Modifiers::NONE);
    let first = t.app.caret;
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(first, t.app.caret);
    t.key(Key::F3, Modifiers::NONE);
    assert_ne!(first, t.app.caret);
    t.key(Key::Escape, Modifiers::NONE);
    assert!(t.app.search.is_open());
    assert!(super::search::editing(&t.ctx));
    t.key(Key::F7, Modifiers::NONE);
    assert!(!t.app.search.is_open());
}

#[test]
fn alt_shortcut_does_not_insert_its_character() {
    let mut t = UiTest::new("4");
    let mut keys = Bindings::default();
    keys.configure(Duplicate, Key::J, Modifiers::ALT, true)
        .unwrap();
    t.app.settings.shortcuts = keys;
    t.run(
        vec![
            Event::Key {
                key: Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::Text("j".into()),
        ],
        Modifiers::ALT,
    );
    assert_eq!(t.app.document, "4\n4");
}

#[test]
fn shift_delete_cuts_normally_and_disabled_control_k_does_not_erase_text() {
    let mut t = UiTest::new("12+34");
    t.select(2, 2);
    let control = Modifiers::CTRL | Modifiers::COMMAND;
    t.app
        .settings
        .shortcuts
        .configure(Duplicate, Key::K, control, false)
        .unwrap();
    t.key(Key::K, control);
    assert_eq!(t.app.document, "12+34");
    t.select(1, 2);
    t.run(vec![Event::Cut], Modifiers::SHIFT);
    assert_eq!(t.app.document, "1+34");
}
