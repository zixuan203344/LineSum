use super::*;

#[test]
fn marker_uses_replacement_start_even_if_selection_ends_in_a_note() {
    for (from, to) in [(2, 8), (8, 2)] {
        let mut t = UiTest::new("1\n2\n# 备注\n3");
        t.select(from, to);
        t.event(Event::Paste("－－－".into()));
        assert_eq!(
            t.app.document,
            format!("1\n－－－ [{}]\n3", datetime::default_name())
        );
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, "1\n2\n# 备注\n3");
        t.select(from, to);
        t.run(
            vec![Event::Text("－".into()), Event::Text("--".into())],
            Modifiers::NONE,
        );
        assert_eq!(
            t.app.document,
            format!("1\n--- [{}]\n3", datetime::default_name())
        );
    }
}

#[test]
fn adjacent_input_in_a_busy_frame_cannot_date_arithmetic_or_comments() {
    for (a, b) in [
        ("1", "---"),
        ("---", "2"),
        ("// ", "---"),
        ("[", "---]"),
        ("---", " [保留]"),
    ] {
        let mut t = UiTest::new("");
        t.run(
            vec![Event::Text(a.into()), Event::Text(b.into())],
            Modifiers::NONE,
        );
        assert_eq!(t.app.document, format!("{a}{b}"));
    }
}

#[test]
fn annotation_pair_replaces_either_selection_direction_at_its_start() {
    for (from, to, open) in [(4, 8, "["), (8, 4, "【")] {
        let mut t = UiTest::new("[甲]1原始文字+2");
        t.select(from, to);
        t.text(open);
        assert_eq!(t.app.document, "[甲]1[]+2");
        assert_eq!(t.app.selection, 5..5);
        t.text("收入");
        t.text("】");
        assert_eq!(t.app.document, "[甲]1[收入]+2");
        assert_eq!(t.app.selection, 8..8);
        assert_eq!(t.app.book.rows[0].labels, ["3"]);

        let mut t = UiTest::new("[甲]1原始文字+2");
        t.select(from, to);
        t.text(open);
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, "[甲]1原始文字+2");
    }
}

#[test]
fn batched_arithmetic_does_not_turn_division_into_a_comment() {
    for spacing in [true, false] {
        let mut t = UiTest::new("48/");
        t.app.settings.spacing = spacing;
        t.run(
            ["2", "/", "3", "＋", "4", "*", "５", "-", "6"]
                .into_iter()
                .map(|s| Event::Text(s.into()))
                .collect(),
            Modifiers::NONE,
        );
        assert_eq!(t.app.book.rows[0].labels, ["22"], "{}", t.app.document);
        assert!(!t.app.document.contains("//"));
    }
}

#[test]
fn enter_submits_only_preceding_digits_in_a_busy_frame() {
    let mut t = UiTest::new("12+");
    t.app.settings.carry = false;
    t.app.settings.spacing = false;
    t.run(
        vec![
            Event::Text("３".into()),
            Event::Text("4".into()),
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("5".into()),
        ],
        Modifiers::NONE,
    );
    assert_eq!(t.app.document, "12+34\n5");
    assert_eq!(t.app.book.rows[0].labels, ["46"]);
    assert_eq!(t.app.book.rows[1].labels, ["5"]);
}

#[test]
fn final_dash_and_enter_in_one_frame_submit_the_marker_above_the_cursor() {
    for (prefix, dash) in [("--", "-"), ("－－", "－"), ("", "---")] {
        let mut t = UiTest::new(prefix);
        t.run(
            vec![
                Event::Text(dash.into()),
                Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        assert_eq!(t.app.book.separators(), &[0]);
        assert_eq!(
            crate::engine::separator_title(&t.app.book.rows[0].source),
            Some(datetime::default_name().as_str())
        );
        assert_eq!(t.app.row(), 1);
        assert!(t.app.book.rows[1].source.is_empty());
        assert!(t.app.candidates.is_empty());
    }
}

#[test]
fn raw_paste_normalizes_newlines_without_rewriting_existing_empty_groups() {
    let mut t = UiTest::new("---\n");
    t.app.settings.smart_paste = false;
    t.event(Event::Paste("1\r\n---\r2 // ---\r\n--- [已有]".into()));
    assert_eq!(
        t.app.document,
        format!(
            "---\n1\n--- [{}]\n2 // ---\n--- [已有]",
            datetime::default_name()
        )
    );
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "---\n");
}
