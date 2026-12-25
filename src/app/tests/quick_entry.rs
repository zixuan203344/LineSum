use super::*;

#[test]
fn hotkey_appends_without_replacing_selected_text_or_carrying_the_result() {
    let original = "单价=5元\n单价×3";
    let mut t = UiTest::new(original);
    t.app.settings.carry = true;
    t.app.settings.spacing = true;
    t.select(0, 2);
    t.app.focus_quick_entry(&t.ctx);
    assert!(t.app.scroll_to_cursor);
    t.run(vec![], Modifiers::NONE);
    assert!(t.ctx.memory(|m| m.has_focus(editor_id())));
    assert_eq!(t.app.document, format!("{original}\n"));
    assert!(t.app.selection.is_empty());
    assert_eq!(t.app.caret, t.app.book.chars);
    assert!(t.app.history.is_empty());
    t.text("42");
    assert_eq!(t.app.document, format!("{original}\n42"));
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, format!("{original}\n"));
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, original);
}

#[test]
fn repeated_hotkey_reuses_an_unlocked_blank_tail_without_dirtying_the_file() {
    for source in ["", "1\n", "2\n \t", "3\n\n"] {
        let mut t = UiTest::new(source);
        t.app.set_cursor(&t.ctx, 0);
        for _ in 0..2 {
            t.app.focus_quick_entry(&t.ctx);
            t.run(vec![], Modifiers::NONE);
            assert_eq!(t.app.document, source);
            assert!(t.app.dirty.is_none());
            assert_eq!(t.app.caret, t.app.book.rows.last().unwrap().start);
        }
    }
    let mut t = UiTest::new("1\n");
    t.app.book.locks.insert(1);
    t.app.focus_quick_entry(&t.ctx);
    t.text("7");
    assert_eq!(t.app.document, "1\n\n7");
    assert!(t.app.book.locks.contains(&1));
}

#[test]
fn quick_entry_reveals_the_last_section_and_dismisses_search_and_completions() {
    let mut t = UiTest::new("12\n--- [测试]\n4\n");
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, "测试"));
    t.click(label_center(&frame, "测试"));
    for _ in 0..34 {
        t.run(vec![], Modifiers::NONE);
    }
    assert!(t.app.groups.hidden(3));
    t.key(Key::F, Modifiers::COMMAND);
    assert!(t.app.search.is_open());
    t.app.focus_quick_entry(&t.ctx);
    t.run(vec![], Modifiers::NONE);
    assert!(!t.app.search.is_open());
    assert!(!t.app.groups.hidden(3));
    assert_eq!(t.app.row(), 3);
    t.text("sin");
    assert!(!t.app.candidates.is_empty());
    t.app.focus_quick_entry(&t.ctx);
    assert!(t.app.candidates.is_empty());
    t.text("8");
    assert_eq!(t.app.document, "12\n--- [测试]\n4\nsin\n8");
}

#[test]
fn quick_entry_scrolls_the_new_row_into_view_in_a_long_notebook() {
    let first = "1+".repeat(140) + "1";
    let source = first.clone() + &"\n2+2".repeat(98);
    for wrap in [false, true] {
        let mut t = UiTest::new(&source);
        t.app.settings.wrap_expressions = wrap;
        t.app.set_cursor(&t.ctx, first.len());
        for _ in 0..4 {
            t.run(vec![], Modifiers::NONE);
        }
        let before = t.ctx.read_response(editor_id()).unwrap().rect.left();
        assert_eq!(before < 0., !wrap);
        t.app.focus_quick_entry(&t.ctx);
        for _ in 0..3 {
            t.run(vec![], Modifiers::NONE);
        }
        let frame = t.frame(vec![], Modifiers::NONE);
        let last = label_center(&frame, "100");
        assert!((0.0..680.0).contains(&last.y));
        assert_eq!(t.app.row(), 99);
        assert!(t.ctx.read_response(editor_id()).unwrap().rect.left() > 0.);
    }
}

#[test]
fn quick_entry_never_detaches_an_active_ime_composition() {
    let mut t = UiTest::new("1\n2");
    t.app.set_cursor(&t.ctx, 0);
    t.event(Event::Ime(egui::ImeEvent::Enabled));
    t.event(Event::Ime(egui::ImeEvent::Preedit("shui".into())));
    let selection = t.app.selection.clone();
    t.app.focus_quick_entry(&t.ctx);
    assert_eq!(t.app.selection, selection);
    t.event(Event::Ime(egui::ImeEvent::Commit("税".into())));
    assert_eq!(t.app.document, "税1\n2");
}
