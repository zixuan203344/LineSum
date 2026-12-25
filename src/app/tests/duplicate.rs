use super::*;
use std::collections::BTreeSet;

#[test]
fn two_duplicate_presses_in_one_frame_keep_both_copies_and_undo_steps() {
    let mut t = UiTest::new("1+2");
    let duplicate = Event::Key {
        key: Key::D,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    t.run(vec![duplicate; 2], Modifiers::COMMAND);
    assert_eq!(t.app.document, "1+2\n1+2\n1+2");
    assert_eq!(t.app.row(), 2);
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "1+2\n1+2");
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "1+2");
}

#[test]
fn duplicate_copies_the_raw_logical_line_and_moves_the_selection_with_it() {
    let line = "[🍎单价] 1200元×3 // 原样保留";
    let source = format!("9\n{line}\n7");
    let len = line.chars().count();
    for (anchor, caret) in [(0, 0), (3, 3), (len, len), (5, 2), (0, len), (0, len + 1)] {
        let mut t = UiTest::new(&source);
        t.app.settings.spacing = true;
        t.app.settings.grouping = true;
        t.app.settings.carry = true;
        t.select(2 + anchor, 2 + caret);
        t.key(Key::D, Modifiers::COMMAND);
        let expected = format!("9\n{line}\n{line}\n7");
        assert_eq!(t.app.document, expected);
        assert_eq!(t.app.book.original(), expected);
        assert!(t.app.history.is_empty());
        assert_eq!(t.app.book.rows[1].labels, t.app.book.rows[2].labels);
        let start = 2 + len + 1;
        let a = start + anchor;
        let b = start + caret.min(len);
        assert_eq!(t.app.selection, a.min(b)..a.max(b));
        assert_eq!(t.app.caret, b);

        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, source);
        t.key(Key::Y, Modifiers::COMMAND);
        assert_eq!(t.app.document, expected);
        assert_eq!(t.app.selection, a.min(b)..a.max(b));
    }
}

#[test]
fn duplicate_inserts_even_on_empty_and_last_rows() {
    for (src, pos, after, next_pos) in [
        ("", 0, "\n", 1),
        ("1\n", 2, "1\n\n", 3),
        ("1\n\n2", 2, "1\n\n\n2", 3),
        ("1\n  \n2", 3, "1\n  \n  \n2", 6),
        ("1\n甲+2", 3, "1\n甲+2\n甲+2", 7),
    ] {
        let mut t = UiTest::new(src);
        t.select(pos, pos);
        t.key(Key::D, Modifiers::COMMAND);
        assert_eq!(t.app.document, after);
        assert_eq!(t.app.caret, next_pos);
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, src);
    }
}

#[test]
fn duplicate_keeps_locks_and_respects_calculation_mode() {
    for live in [false, true] {
        let mut t = UiTest::new("1\nans+1\nans*2");
        t.app.settings.live = live;
        t.app.book.locks.extend([1, 2]);
        t.select(4, 4);
        t.key(Key::D, Modifiers::COMMAND);
        assert_eq!(t.app.document, "1\nans+1\nans+1\nans*2");
        assert_eq!(t.app.row(), 2);
        assert_eq!(t.app.book.locks, BTreeSet::from([1, 3]));
        if live {
            assert_eq!(t.app.book.rows[2].labels, ["3"]);
            assert_eq!(t.app.book.rows[3].labels, ["6"]);
        } else {
            assert!(t.app.book.rows[2].calculated.is_none());
            assert!(t.app.book.rows[3].calculated.is_none());
        }
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, "1\nans+1\nans*2");
        assert_eq!(t.app.book.locks, BTreeSet::from([1, 2]));
    }

    let mut t = UiTest::new("22\n22\n33");
    t.app.book.locks.insert(1);
    t.select(0, 0);
    t.key(Key::D, Modifiers::COMMAND);
    assert_eq!(t.app.document, "22\n22\n22\n33");
    assert!(!t.app.book.locks.contains(&t.app.row()));
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "22\n22\n33");
    assert_eq!(t.app.book.locks, BTreeSet::from([1]));
}

#[test]
fn duplicate_wrapped_expression_preserves_the_following_fold() {
    let long = "1+".repeat(100) + "1";
    let mut t = UiTest::new(&format!("{long}\n--- [乙]\n2+3"));
    t.app.settings.wrap_expressions = true;
    let frame = t.frame(vec![], Modifiers::NONE);
    let header = label_center(&frame, "乙");
    t.click(header);
    t.click(header);
    assert!(t.app.groups.hidden(2));
    t.app.set_cursor(&t.ctx, 90);
    t.key(Key::D, Modifiers::COMMAND);
    assert_eq!(t.app.document, format!("{long}\n{long}\n--- [乙]\n2+3"));
    assert_eq!(t.app.caret, long.len() + 1 + 90);
    assert!(t.app.groups.hidden(3));
    assert!(!t.app.groups.hidden(1));
}
