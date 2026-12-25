use super::*;

fn panel(t: &UiTest, name: &str) -> egui::Rect {
    egui::panel::PanelState::load(&t.ctx, egui::Id::new(name))
        .unwrap()
        .rect
}

// Restrict matches to the side panel: the editor paints the same titles.
fn labels(t: &mut UiTest, title: &str) -> Vec<egui::Pos2> {
    let frame = t.frame(vec![], Modifiers::NONE);
    let area = panel(t, "linesum-outline");
    frame
        .shapes
        .iter()
        .filter_map(|s| {
            let egui::Shape::Text(text) = &s.shape else {
                return None;
            };
            let center = text.pos + text.galley.size() / 2.;
            (area.contains(center) && text.galley.text() == title).then_some(center)
        })
        .collect()
}

#[test]
fn outline_works_with_or_without_files_and_handles_empty_documents() {
    let mut t = UiTest::new("1+1");
    let initial_files = t.app.files_shown();
    t.app.toggle_outline(&t.ctx);
    assert!(t.app.settings.show_outline);
    assert_eq!(t.app.files_shown(), initial_files);
    assert_eq!(labels(&mut t, "暂无分组").len(), 1);
    if !initial_files {
        t.app.toggle_files(&t.ctx);
    }
    t.run(vec![], Modifiers::NONE);
    assert!(t.app.settings.show_outline && t.app.files_shown());
    assert!(panel(&t, "facit-file-list").right() <= panel(&t, "linesum-outline").left() + 1.);
    let close = labels(&mut t, "×")[0];
    t.click(close);
    assert!(!t.app.settings.show_outline && t.app.files_shown());
    assert_eq!(t.app.document, "1+1");
    assert!(t.app.dirty.is_none());
}

#[test]
fn outline_uses_source_rows_not_names_or_visual_lines() {
    let source = format!("{}\n--- [同名]\n2\n--- [同名]\n3\n---\n4", "1+".repeat(140));
    let mut t = UiTest::new(&source);
    t.app.settings.wrap_expressions = true;
    t.app.toggle_outline(&t.ctx);
    let same = labels(&mut t, "同名");
    assert_eq!(same.len(), 2);
    assert!(same[0].y < same[1].y);
    assert_eq!(labels(&mut t, "未命名分组").len(), 1);
    for line in ["2", "4", "6"] {
        assert_eq!(labels(&mut t, line).len(), 1);
    }
    t.click(same[1]);
    assert_eq!(t.app.row(), 3);
    assert!(!t.app.groups.has_folds());
    t.click(same[1]);
    assert!(t.app.groups.hidden(4));
    assert!(!t.app.groups.hidden(2));
    t.click(same[0]);
    assert_eq!(t.app.row(), 1);
    assert_eq!(t.app.document, source);
    assert!(t.app.dirty.is_none());
    assert_eq!(t.app.book.rows[4].labels, ["3"]);
}

#[test]
fn outline_renames_the_clicked_header_and_updates_immediately() {
    let mut t = UiTest::new("--- [一]\n7\n--- [二]\n9");
    t.app.toggle_outline(&t.ctx);
    let pos = labels(&mut t, "一")[0];
    t.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        t.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    t.run(vec![], Modifiers::NONE);
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, "重命名分组"));
    t.run(vec![], Modifiers::NONE);
    t.text("明细");
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "--- [明细]\n7\n--- [二]\n9");
    assert_eq!(labels(&mut t, "明细").len(), 1);
    assert!(labels(&mut t, "一").is_empty());
}

#[test]
fn outline_renders_only_visible_headers_and_follows_the_caret() {
    let source = "--- [首组]\n1\n".to_owned() + &"--- [普通]\n2\n".repeat(300) + "--- [末组]\n3";
    let mut t = UiTest::new(&source);
    t.app.toggle_outline(&t.ctx);
    assert_eq!(labels(&mut t, "末组").len(), 1);
    assert!(labels(&mut t, "普通").len() < 30);
    t.app.set_cursor(&t.ctx, 0);
    assert_eq!(labels(&mut t, "首组").len(), 1);
    assert!(labels(&mut t, "末组").is_empty());
}
