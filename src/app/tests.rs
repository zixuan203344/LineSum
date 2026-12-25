//! Exercise the same event stream used by eframe, without a native window.
mod duplicate;
mod key_bindings;
mod marker_input;
mod outline;
mod quick_entry;
mod rename_date;
mod sidebars;

use super::*;
use eframe::App;

struct UiTest {
    app: NotebookApp,
    ctx: egui::Context,
}
impl UiTest {
    fn new(src: &str) -> Self {
        let mut app = NotebookApp::from_document(src.into(), Settings::default());
        app.document_path = PathBuf::new(); // never write the portable document in tests
        let mut test = Self {
            app,
            ctx: egui::Context::default(),
        };
        test.run(vec![], Modifiers::NONE);
        test
    }
    fn run(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.frame(events, modifiers);
    }
    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(980., 680.),
            )),
            modifiers,
            events,
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut input);
        self.ctx.run(input, |ctx| {
            self.app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }
    fn click(&mut self, pos: egui::Pos2) {
        self.event(Event::PointerMoved(pos));
        for pressed in [true, false] {
            self.event(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.run(vec![], Modifiers::NONE);
    }
    fn event(&mut self, e: Event) {
        self.run(vec![e], Modifiers::NONE);
    }
    fn text(&mut self, s: &str) {
        self.event(Event::Text(s.into()));
    }
    fn select(&mut self, anchor: usize, caret: usize) {
        let mut state = egui::TextEdit::load_state(&self.ctx, editor_id()).unwrap();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(anchor),
            CCursor::new(caret),
        )));
        state.store(&self.ctx, editor_id());
        self.run(vec![], Modifiers::NONE);
        assert_eq!(self.app.selection, anchor.min(caret)..anchor.max(caret));
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.run(
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            modifiers,
        );
    }
}
#[test]
fn a_thousand_voice_entries_insert_and_undo_as_one_edit() {
    let mut t = UiTest::new("旧值\n7");
    t.select(0, 2);
    let line = vec!["52"; 1000].join("+");
    t.app.insert_speech(&t.ctx, &line);
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.document, format!("{line}\n7"));
    assert!(t.app.book.rows[0].calculated.is_some());
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "旧值\n7");
    t.app.book.locks.insert(0);
    t.app.insert_speech(&t.ctx, "123");
    assert_eq!(t.app.document, "旧值\n7");
}

#[test]
fn starter_and_steady_state() {
    let mut t = UiTest::new(STARTER);
    for row in &t.app.book.rows {
        assert!(
            !matches!(
                &row.calculated.as_ref().unwrap().result,
                crate::engine::LineResult::Error(_)
            ),
            "{}",
            row.source
        );
    }
    let first = t.app.galley.clone().unwrap();
    t.run(vec![], Modifiers::NONE);
    assert!(Arc::ptr_eq(&first, t.app.galley.as_ref().unwrap()));
    assert!(t.app.dirty.is_none());
}
#[test]
fn ime_then_variable_and_function_completion() {
    let mut t = UiTest::new("税后收入 = 12元\n");
    t.event(Event::Ime(egui::ImeEvent::Enabled));
    t.event(Event::Ime(egui::ImeEvent::Preedit("shui".into())));
    assert!(t.app.candidates.is_empty());
    t.event(Event::Ime(egui::ImeEvent::Commit("税".into())));
    assert_eq!(
        t.app.candidates.first().map(|s| s.name.as_str()),
        Some("税后收入")
    );
    t.key(Key::Tab, Modifiers::NONE);
    assert_eq!(t.app.document, "税后收入 = 12元\n税后收入");
    t.text("*");
    t.text("sq");
    t.key(Key::Enter, Modifiers::NONE);
    assert!(
        t.app.document.ends_with("税后收入*sqrt()"),
        "{}",
        t.app.document
    );
    t.text("4");
    assert_eq!(t.app.book.rows[1].labels, ["24 元"]);
}
#[test]
fn manual_commit_carry_and_history() {
    let mut t = UiTest::new("");
    t.app.settings.live = false;
    t.app.settings.carry = true;
    t.text("1/3");
    assert!(t.app.book.rows[0].calculated.is_none());
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "1/3\n(1/3)");
    assert_eq!(t.app.history.len(), 1);
    t.text("*3");
    t.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(t.app.document, "1/3\n(1/3)*3\n1");
    t.key(Key::Enter, Modifiers::COMMAND);
    assert!(t.app.document.ends_with("1\n"));
}
#[test]
fn brackets_and_slashes_preserve_annotations() {
    let mut t = UiTest::new("3");
    t.app.settings.spacing = true;
    t.text("【");
    assert_eq!(t.app.document, "3[]");
    t.text("房租。");
    t.text("】");
    t.text("/");
    t.text("/");
    t.text("本月。");
    assert_eq!(t.app.document, "3[房租。] // 本月。");
    assert_eq!(t.app.book.rows[0].labels, ["3"]);
    assert!(t.app.candidates.is_empty());
}
#[test]
fn bulk_actions_and_undo() {
    let mut t = UiTest::new("10000");
    t.event(Event::Paste("\n20,000元 // 甲".into()));
    assert_eq!(t.app.book.rows.len(), 2);
    t.key(Key::A, Modifiers::COMMAND);
    t.app.pending = Some(Command::Convert(Unit::Yuan, Unit::WanYuan));
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.book.rows[0].labels.last().unwrap(), "1 万元");
    assert_eq!(t.app.book.rows[1].labels.last().unwrap(), "2 万元");
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "10000\n20,000元 // 甲");
    t.key(Key::S, Modifiers::COMMAND);
    assert!(
        t.app.document.ends_with("\n[合计] 30000 元"),
        "{}",
        t.app.document
    );
}
#[test]
fn locked_source_survives_clear_and_delete() {
    let mut t = UiTest::new("1\n2");
    t.key(Key::L, Modifiers::COMMAND);
    t.key(Key::A, Modifiers::COMMAND);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "1\n2");
    t.app.pending = Some(Command::Clear);
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.document, "\n2");
}

#[test]
fn delete_whole_lines_includes_one_separator_and_undo_restores_them() {
    let source = "6元\n价格=3\n价格*2\n8";
    for (anchor, caret, expected, position) in [
        (0, 2, "价格=3\n价格*2\n8", 0),
        (3, 7, "6元\n价格*2\n8", 3),
        (8, 3, "6元\n价格*2\n8", 3),
        (12, 3, "6元\n8", 3),
        (3, 13, "6元\n8", 3),
        (13, 14, "6元\n价格=3\n价格*2", 12),
        (14, 8, "6元\n价格=3", 7),
        (0, 14, "", 0),
    ] {
        let mut t = UiTest::new(source);
        t.select(anchor, caret);
        t.key(Key::Delete, Modifiers::NONE);
        assert_eq!(t.app.document, expected, "selected {anchor} to {caret}");
        assert_eq!(t.app.selection, position..position);
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, source);
    }
}

#[test]
fn delete_partial_selection_or_single_character_never_expands_to_a_row() {
    let mut t = UiTest::new("22\n商品价格\n88");
    t.app.set_cursor(&t.ctx, 4);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "22\n商价格\n88");
    t.select(3, 5);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "22\n格\n88");
    t.select(6, 3);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "22\n8");
}

#[test]
fn delete_whole_wrapped_row_preserves_locks_and_recalculates_following_lines() {
    let long = "1+".repeat(120) + "1";
    let mut t = UiTest::new(&format!("3\n{long}\nans+1"));
    t.app.settings.wrap_expressions = true;
    t.app.galley = None;
    t.app.book.locks.insert(2);
    t.select(2, 2 + long.len());
    assert!(t.app.wrapped_lines.range(1).len() > 1);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "3\nans+1");
    assert_eq!(t.app.book.rows[1].labels, ["4"]);
    assert!(t.app.book.locks.contains(&1));
    t.key(Key::Z, Modifiers::COMMAND);
    assert!(t.app.book.locks.contains(&2));

    let mut t = UiTest::new("5\n5");
    t.app.book.locks.insert(0);
    t.select(0, 1);
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "5\n5");
}

#[test]
#[ignore = "local release-mode latency check; run with --ignored --nocapture"]
fn notebook_latency() {
    let t0 = Instant::now();
    let ctx = egui::Context::default();
    configure_style(&ctx);
    let mut t = UiTest {
        ctx,
        app: NotebookApp::default(),
    };
    t.app.document_path = PathBuf::new();
    t.run(vec![], Modifiers::NONE);
    let start = t0.elapsed();
    let doc = "单价=120元\n".to_owned() + &"单价 * 3 // 采购\n".repeat(1000);
    t.app = NotebookApp::from_document(doc, Settings::default());
    t.app.document_path = PathBuf::new();
    t.app.set_cursor(&t.ctx, t.app.book.chars);
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.row(), 1001);
    let mut edits = Vec::new();
    for i in 0..30 {
        let time = Instant::now();
        if i % 2 == 0 {
            t.text("1");
        } else {
            t.key(Key::Backspace, Modifiers::NONE);
        }
        assert_eq!(t.app.row(), 1001);
        edits.push(time.elapsed());
    }
    edits.sort_unstable();
    let t0 = Instant::now();
    for _ in 0..100 {
        t.run(vec![], Modifiers::NONE);
    }
    eprintln!(
        "CJK + initial egui frame: {start:?}, 1000-line tail edit median {:?}, p95 {:?}, unchanged frame avg {:?}",
        edits[15],
        edits[28],
        t0.elapsed() / 100
    );
    t.text("8米转h");
    t.run(vec![], Modifiers::NONE);
    let mut unit_edits = Vec::new();
    for i in 0..40 {
        let time = Instant::now();
        if i % 2 == 0 {
            t.text("l");
        } else {
            t.key(Key::Backspace, Modifiers::NONE);
        }
        unit_edits.push(time.elapsed());
        if i % 2 == 0 {
            assert_eq!(t.app.candidates[0].unit, Some(Unit::NauticalMile));
        }
    }
    unit_edits.sort_unstable();
    eprintln!(
        "1000-line pinyin conversion completion median {:?}, p95 {:?}",
        unit_edits[20], unit_edits[37]
    );
    let doc: String = (1..=1000)
        .map(|n| format!("1+2 $\\frac{{{n}}}{{2}}$\n"))
        .collect();
    t.app = NotebookApp::from_document(doc, Settings::default());
    t.app.document_path = PathBuf::new();
    t.app.set_cursor(&t.ctx, t.app.book.chars);
    for _ in 0..6 {
        t.run(vec![], Modifiers::NONE);
    }
    let mut math_edits = Vec::new();
    for i in 0..30 {
        let time = Instant::now();
        if i % 2 == 0 {
            t.text("3");
        } else {
            t.key(Key::Backspace, Modifiers::NONE);
        }
        math_edits.push(time.elapsed());
        assert_eq!(t.app.row(), 1000);
    }
    math_edits.sort_unstable();
    eprintln!(
        "1000 distinct inline fractions, tail edit median {:?}, p95 {:?}",
        math_edits[15], math_edits[28]
    );
    t.app.settings.wrap_expressions = true;
    t.run(vec![], Modifiers::NONE);
    let mut wrapped_edits = Vec::new();
    for _ in 0..24 {
        let start = Instant::now();
        t.text("3");
        wrapped_edits.push(start.elapsed());
        t.key(Key::Backspace, Modifiers::NONE);
    }
    wrapped_edits.sort_unstable();
    eprintln!(
        "1000 fractions with wrapping: median {:?}, p95 {:?}",
        wrapped_edits[12], wrapped_edits[22]
    );
}

#[test]
fn ime_fullwidth_pair_and_comment_shortcuts() {
    let mut t = UiTest::new("8");
    for value in ["【", "测试。", "】"] {
        t.event(Event::Ime(egui::ImeEvent::Enabled));
        t.event(Event::Ime(egui::ImeEvent::Commit(value.into())));
    }
    t.text("+2");
    assert_eq!(t.app.document, "8[测试。]+2");
    assert_eq!(t.app.book.rows[0].labels, ["10"]);
    t.key(Key::Enter, Modifiers::NONE);
    t.key(Key::Slash, Modifiers::COMMAND);
    t.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(t.app.document, "8[测试。]+2\n");
}

#[test]
fn variable_shortcut_and_paste_undo() {
    let mut t = UiTest::new("1+3");
    t.run(vec![Event::Cut], Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(t.app.document, "X = 1+3");
    t.event(Event::Paste("\nX*2\nX*3".into()));
    assert_eq!(t.app.book.rows[2].labels, ["12"]);
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "X = 1+3");
}

#[test]
fn tiny_values_have_a_rounding_indicator() {
    let t = UiTest::new("1元 转 万元\n0元");
    assert!(t.app.book.rows[0].rounded_to_zero());
    assert!(!t.app.book.rows[1].rounded_to_zero());
}

#[test]
fn enter_splits_at_a_unicode_caret_without_carrying_or_overwriting() {
    for live in [true, false] {
        let mut t = UiTest::new("单价=238+1\n单价*2");
        t.app.settings.live = live;
        t.app.settings.carry = true;
        t.app.book.locks.insert(1);
        t.app.set_cursor(&t.ctx, 5);
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, "单价=23\n8+1\n单价*2");
        assert_eq!(t.app.caret, 6);
        assert_eq!(t.app.book.rows[1].labels, ["9"]);
        assert_eq!(t.app.book.rows[2].labels, ["46"]);
        assert!(t.app.book.locks.contains(&2));
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, "单价=238+1\n单价*2");
        assert!(t.app.book.locks.contains(&1));
    }
}

#[test]
fn enter_at_line_end_reuses_whitespace_without_changing_the_document() {
    for blank in ["", "  ", "\t　"] {
        let doc = format!("甲=3\n{blank}\n甲+2");
        let mut t = UiTest::new(&doc);
        t.app.set_cursor(&t.ctx, 3);
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, doc);
        assert_eq!(t.app.caret, 4);
        assert_eq!(t.app.selection, 4..4);
        assert!(t.app.dirty.is_none());
        assert_eq!(t.app.history.len(), 1);
    }
}

#[test]
fn enter_at_line_end_inserts_before_occupied_row_and_undo_restores_it() {
    for live in [true, false] {
        let mut t = UiTest::new("甲=3\n甲+2");
        t.app.settings.live = live;
        t.app.book.locks.insert(1);
        t.app.set_cursor(&t.ctx, 3);
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, "甲=3\n\n甲+2");
        assert_eq!(t.app.caret, 4);
        assert_eq!(t.app.selection, 4..4);
        assert_eq!(t.app.book.rows[2].labels, ["5"]);
        assert!(t.app.book.locks.contains(&2));
        assert_eq!(t.app.history.len(), 1);
        t.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(t.app.document, "甲=3\n甲+2");
        assert_eq!(t.app.caret, 3);
        assert!(t.app.book.locks.contains(&1));
    }
}

#[test]
fn enter_before_a_folded_group_keeps_its_body_hidden() {
    let mut t = UiTest::new("甲=3\n--- [乙]\n2+3");
    let frame = t.frame(vec![], Modifiers::NONE);
    let header = label_center(&frame, "乙");
    t.click(header);
    t.click(header);
    assert!(t.app.groups.hidden(2));
    t.app.settings.spacing = true;
    t.app.set_cursor(&t.ctx, 3);
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "甲 = 3\n\n--- [乙]\n2+3");
    assert_eq!(t.app.caret, 6);
    assert!(!t.app.groups.hidden(1));
    assert!(t.app.groups.hidden(3));
}

#[test]
fn enter_in_the_middle_blank_row_inserts_without_replacing_the_following_row() {
    for live in [true, false] {
        let mut t = UiTest::new("甲=3\n\n甲+2");
        t.app.book.locks.insert(2);
        t.app.settings.live = live;
        t.app.settings.carry = true;
        t.app.set_cursor(&t.ctx, 4);
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, "甲=3\n\n\n甲+2");
        assert_eq!(t.app.caret, 5);
        assert!(t.app.book.locks.contains(&3));
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, "甲=3\n\n\n\n甲+2");
        assert_eq!(t.app.book.rows[4].labels, ["5"]);
    }
}

#[test]
fn display_modes_invalidate_correct_caches() {
    let mut t = UiTest::new("角值=sin(30)\n角值*10\n0xFF\nbin(12)");
    assert_eq!(t.app.book.rows[1].labels, ["5"]);
    t.app.settings.angle = Angle::Radians;
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.book.rows[1].labels, ["-9.88"]);
    t.app.settings.radix = Radix::Octal;
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.book.rows[2].labels, ["0o377"]);
    assert_eq!(t.app.book.rows[3].labels, ["0b1100"]);
    t.app.settings.live = false;
    t.text("+");
    t.app.settings.angle = Angle::Degrees;
    t.app.settings.radix = Radix::Decimal;
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.book.rows[1].labels, ["5"]);
    assert!(t.app.book.rows[3].calculated.is_none());
}

#[test]
fn conversion_dialog_and_function_picker() {
    let mut t = UiTest::new("2海里");
    t.key(Key::U, Modifiers::COMMAND);
    assert!(t.app.show_units);
    assert_eq!(t.app.conversion, (Unit::NauticalMile, Unit::Kilometer));
    t.app.pending = Some(Command::Convert(Unit::NauticalMile, Unit::Meter));
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.book.rows[0].labels.last().unwrap(), "3 704 米");
    let mut t = UiTest::new("-3");
    t.app.show_functions = true;
    t.run(vec![], Modifiers::NONE);
    t.key(Key::A, Modifiers::COMMAND);
    t.app.pending = Some(Command::Function("abs"));
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.document, "abs(-3)");
    assert_eq!(t.app.book.rows[0].labels.last().unwrap(), "3");
    assert!(!t.app.show_functions);
}

#[test]
fn unit_completion_after_ime_and_conversion_uses_both_languages() {
    let mut t = UiTest::new("航程 = 20 海里\n1");
    t.event(Event::Ime(egui::ImeEvent::Enabled));
    t.event(Event::Ime(egui::ImeEvent::Preedit("hai".into())));
    assert!(t.app.candidates.is_empty());
    t.event(Event::Ime(egui::ImeEvent::Commit("海".into())));
    let first = t.app.candidates.first().unwrap();
    assert_eq!(first.unit.map(Unit::symbol), Some("nmi"));
    assert_eq!(first.name, "海里");
    t.key(Key::Tab, Modifiers::NONE);
    assert_eq!(t.app.document, "航程 = 20 海里\n1海里");
    t.text("转");
    assert_eq!(t.app.candidates[0].unit, Some(Unit::Kilometer));
    assert!(t.app.candidates.len() > 8);
    t.key(Key::ArrowUp, Modifiers::NONE);
    assert_eq!(t.app.selected, Some(t.app.candidates.len() - 1));
    t.text("KILOM");
    assert_eq!(t.app.candidates.len(), 1);
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "航程 = 20 海里\n1海里转km");
    assert_eq!(t.app.book.rows[1].labels, ["1.85 km"]);
    t.key(Key::Enter, Modifiers::NONE);
    t.text("航程 / 2小时 转 ");
    assert!(t.app.candidates.iter().any(|s| s.unit == Some(Unit::Kmh)));
    assert!(t.app.candidates.iter().all(|s| {
        s.unit
            .is_some_and(|u| u != Unit::Knot && u.compatible(Unit::Knot))
    }));
    t.text("米");
    t.key(Key::Tab, Modifiers::NONE);
    assert!(t.app.document.ends_with("转 米/秒"));
    assert!(t.app.book.rows[2].value().is_some());
}

#[test]
fn unit_suggestions_never_steal_enter_from_complete_values() {
    let mut t = UiTest::new("");
    for text in ["5 min", "25s", "12千", "5k", "1m转cm", "5.4 nmi", "3 "] {
        t.text(text);
        assert_eq!(t.app.selected, None, "{text}");
        t.key(Key::Enter, Modifiers::NONE);
        assert!(
            t.app.document.ends_with(&format!("{text}\n")),
            "{text}: {}",
            t.app.document
        );
    }
    t.app.settings.autocomplete = false;
    t.text("2 m 转");
    assert!(t.app.candidates.is_empty());
    t.key(Key::Space, Modifiers::COMMAND);
    assert_eq!(t.app.candidates[0].unit, Some(Unit::Kilometer));
    t.key(Key::Escape, Modifiers::NONE);
    assert!(t.app.candidates.is_empty());
}

#[test]
fn completion_uses_current_row_and_keeps_the_conversion_marker() {
    let mut t = UiTest::new("金额=5元\n金额转");
    t.key(Key::Space, Modifiers::COMMAND);
    assert!(
        t.app
            .candidates
            .iter()
            .all(|s| s.unit.is_some_and(Unit::is_cny))
    );
    t.text("万");
    t.key(Key::Tab, Modifiers::NONE);
    assert_eq!(t.app.document, "金额=5元\n金额转万元");
    t.key(Key::Enter, Modifiers::NONE);
    t.text("1 海里 to");
    t.key(Key::Tab, Modifiers::NONE);
    assert!(t.app.document.ends_with("1 海里 to km"));
    assert!(t.app.book.rows[2].value().is_some());
}

#[test]
fn mouse_click_accepts_unit_and_returns_focus_to_the_editor() {
    let mut t = UiTest::new("7米");
    t.text("转");
    for _ in 0..2 {
        t.run(vec![], Modifiers::NONE);
    }
    let popup = t
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("completions")))
        .unwrap();
    let pos = popup.left_top() + egui::vec2(42., 19.);
    t.click(pos);
    assert_eq!(t.app.document, "7米转公里");
    t.text(" ");
    assert_eq!(t.app.document, "7米转公里 ");
}

#[test]
fn global_completion_and_section_boundary_in_live_editor() {
    let mut t = UiTest::new("@rate = 0.13\nrate = 0.01\n");
    t.app.settings.spacing = true;
    t.text("ra");
    assert!(
        t.app
            .candidates
            .iter()
            .any(|s| s.name == "rate" && s.kind == "局部变量")
    );
    t.key(Key::Tab, Modifiers::NONE);
    assert_eq!(t.app.book.rows[2].labels, ["0.01"]);
    t.key(Key::Enter, Modifiers::NONE);
    for _ in 0..3 {
        t.text("-");
    }
    assert!(crate::engine::is_separator(&t.app.book.rows[3].source));
    assert!(t.app.book.rows[3].labels.is_empty());
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.book.names(4).collect::<Vec<_>>(), ["@rate"]);
    t.text("100 * @ra");
    assert_eq!(t.app.candidates[0].kind, "全局变量");
    t.key(Key::Tab, Modifiers::NONE);
    assert!(
        t.app
            .document
            .ends_with(&format!("--- [{}]\n100 * @rate", datetime::default_name()))
    );
    assert_eq!(t.app.book.rows[4].labels, ["13"]);
    t.key(Key::Enter, Modifiers::NONE);
    t.text("$48");
    assert!(
        t.app.book.rows[5]
            .value()
            .is_some_and(|v| v.unit == Some(Unit::Usd))
    );
}

#[test]
fn only_new_markers_get_the_local_date_in_the_document() {
    let title = datetime::default_name();
    assert_eq!(title.len(), 8);
    assert!(title.bytes().all(|c| c.is_ascii_digit()));
    let mut t = UiTest::new("---\n1\n--- [项目]\n");
    assert!(t.app.dirty.is_none());
    t.app.settings.live = false;
    t.text("－－－");
    let source = format!("---\n1\n--- [项目]\n--- [{title}]");
    assert_eq!(t.app.document, source);
    assert_eq!(t.app.book.separators(), &[0, 2, 3]);
    assert_eq!(t.app.caret, t.app.book.chars);
    t.key(Key::Enter, Modifiers::NONE);
    t.event(Event::Paste("--- [保留名字]\n---\n5-3\n---".into()));
    assert_eq!(
        t.app.document,
        format!("{source}\n--- [保留名字]\n--- [{title}]\n5-3\n--- [{title}]")
    );
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, format!("{source}\n"));
    t.select(0, 0);
    t.key(Key::Enter, Modifiers::NONE);
    assert!(t.app.document.starts_with("\n---\n1\n--- [项目]"));
}

#[test]
fn typing_a_marker_respects_its_neighbours_and_named_pastes() {
    let mut batch = UiTest::new("");
    batch.run(vec![Event::Text("-".into()); 3], Modifiers::NONE);
    assert_eq!(
        batch.app.document,
        format!("--- [{}]", datetime::default_name())
    );
    let mut t = UiTest::new("1\nx\n3");
    t.select(2, 3);
    t.text("---");
    assert_eq!(
        t.app.book.rows[1].source,
        format!("--- [{}]", datetime::default_name())
    );
    let mut t = UiTest::new("2");
    t.select(0, 0);
    t.text("---");
    assert_eq!(t.app.document, "---2");
    t.text("1");
    assert!(t.app.book.separators().is_empty());
    t.key(Key::A, Modifiers::COMMAND);
    t.event(Event::Paste("--- [手写]\n2 // ---\n--- [20200101]".into()));
    assert_eq!(t.app.document, "--- [手写]\n2 // ---\n--- [20200101]");
}

#[test]
fn pinyin_completion_works_on_source_and_on_derived_targets() {
    for prefix in ["hl", "haili"] {
        let mut t = UiTest::new("");
        t.text(prefix);
        assert_eq!(t.app.candidates[0].name, "海里");
        let mut t = UiTest::new("2");
        t.text(prefix);
        t.key(Key::Tab, Modifiers::NONE);
        assert_eq!(t.app.document, "2海里");
        t.text("转gl");
        t.key(Key::Tab, Modifiers::NONE);
        assert_eq!(t.app.document, "2海里转公里");
        assert_eq!(t.app.book.rows[0].labels, ["3.7 公里"]);
    }
    let mut t = UiTest::new("@航程=20km\n---\n");
    t.text("@航程/2小时 转 hl");
    assert_eq!(t.app.candidates[0].unit, Some(Unit::Knot));
    t.key(Key::Tab, Modifiers::NONE);
    assert!(
        t.app.book.rows[2]
            .value()
            .is_some_and(|v| v.unit == Some(Unit::Knot))
    );
    let mut t = UiTest::new("hl=2\n");
    t.text("hl");
    assert!(t.app.candidates.is_empty());
}

#[test]
fn clicking_answer_or_right_line_number_activates_its_expression() {
    let mut t = UiTest::new("12+9\n---\n4+5");
    let output = t.frame(vec![], Modifiers::NONE);
    let labels = |name: &str| {
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = labels("1");
    let third = labels("3");
    assert_eq!(first.len(), 2);
    assert_eq!(third.len(), 2);
    assert!(first[0].x < 80. && first[1].x > 900.);
    assert!((first[0].y - first[1].y).abs() < 1.);
    let result = labels("21")[0];
    assert!(result.x < first[1].x);
    assert!((result.y - first[1].y).abs() < 1.);
    assert_eq!(t.app.row(), 2);
    t.click(result);
    assert_eq!(t.app.row(), 0);
    assert!(t.app.selection.is_empty());
    assert_eq!(t.app.status.as_ref().unwrap().0, "已复制结果");
    let active = t.frame(vec![], Modifiers::NONE);
    assert!(active.shapes.iter().any(|s| {
        match &s.shape {
            egui::Shape::Vec(items) => items.iter().any(|item| {
                matches!(item, egui::Shape::Rect(r)
            if r.rect.contains(first[0]) && r.rect.contains(first[1]) && !r.rect.contains(third[0]))
            }),
            _ => false,
        }
    }));
    t.click(third[1]);
    assert_eq!(t.app.row(), 2);
    assert_eq!(t.app.caret, t.app.book.chars);
    assert_eq!(t.app.selection, t.app.book.range(2));
    assert!(t.app.book.locks.is_empty());
    t.key(Key::Delete, Modifiers::NONE);
    assert_eq!(t.app.document, "12+9\n---");
}

#[test]
fn inline_math_switches_at_the_delimiters_without_changing_the_document() {
    let source = "$48 + $12\n1+2 $\\frac{x^2}{y}$  $\\sqrt[3]{a}$\n7";
    let mut t = UiTest::new(source);
    for _ in 0..4 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.formulas.rendered(), 2);
    assert_eq!(t.app.book.rows[0].value().unwrap().unit, Some(Unit::Usd));
    assert_eq!(t.app.book.rows[1].labels, ["3"]);
    let g = t.app.galley.as_ref().unwrap();
    assert_eq!(g.text(), source);
    assert!(g.rows[1].rect.height() > g.rows[0].rect.height());
    assert!(g.rows[1].x_offset(18) > g.rows[1].x_offset(4) + 5.);
    let opening = t.app.book.rows[1].start + 4;
    t.app.set_cursor(&t.ctx, opening + 1);
    for _ in 0..3 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.formulas.rendered(), 1);
    t.key(Key::ArrowLeft, Modifiers::NONE);
    for _ in 0..3 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.formulas.rendered(), 2);
    assert_eq!(t.app.document, source);
    assert!(t.app.dirty.is_none());
}

#[test]
fn raw_math_preserves_tex_characters_and_variable_line_heights() {
    let mut t = UiTest::new("");
    t.app.settings.spacing = true;
    let formula = r"$\sqrt[3]{a+b}+\frac{1}{2}$";
    for ch in formula.chars() {
        t.text(&ch.to_string());
    }
    assert_eq!(t.app.document, formula);
    t.key(Key::Enter, Modifiers::NONE);
    t.event(Event::Paste(
        r"$\begin{pmatrix}1&2\\3&4\end{pmatrix}$".into(),
    ));
    t.key(Key::Enter, Modifiers::NONE);
    t.text(r"$\unknown{bad}$");
    for _ in 0..4 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.formulas.rendered(), 2);
    assert_eq!(t.app.book.rows[0].source, formula);
    assert!(t.app.book.rows.iter().all(|r| r.labels.is_empty()));
    let g = t.app.galley.as_ref().unwrap();
    assert!(g.rows[1].rect.height() > g.rows[2].rect.height());
    assert!(g.rows[2].rect.width() > 50.);
}

fn label_center(frame: &egui::FullOutput, label: &str) -> egui::Pos2 {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() / 2.)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing label {label}"))
}

#[test]
fn wrapped_math_and_temperature_paste_preserve_positions_and_raw_source() {
    let mut t = UiTest::new("");
    t.app.settings.wrap_expressions = true;
    let source = format!(
        "{}1 $\\frac{{123456789}}{{23456789}}$\n32°F转°C\n１００元×１３％",
        "1+".repeat(23)
    );
    t.event(Event::Paste(source.clone()));
    for _ in 0..4 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.document, editor::normalize(&source));
    assert_eq!(t.app.formulas.rendered(), 1);
    assert_eq!(t.app.book.rows[1].value().unwrap().amount, 0.);
    assert_eq!(t.app.book.rows[2].labels, ["13 元"]);
    let old_width = t.app.galley.as_ref().unwrap().job.wrap.max_width;
    t.app.toggle_files(&t.ctx);
    for _ in 0..3 {
        t.run(vec![], Modifiers::NONE);
    }
    let galley = t.app.galley.as_ref().unwrap();
    assert_eq!(galley.job.wrap.max_width, old_width);
    assert_eq!(galley.text(), t.app.document);
    assert_eq!(t.app.wrapped_lines.line(galley.rows.len() - 1), 2);
}

#[test]
fn wrapping_keeps_one_pair_of_numbers_and_one_answer_per_expression() {
    let first = "1+".repeat(140) + "1";
    let src = format!("{first}\n[第二行] 20元×13%\n0℃转℉");
    let mut t = UiTest::new(&src);
    assert_eq!(t.app.galley.as_ref().unwrap().rows.len(), 3);
    t.app.settings.wrap_expressions = true;
    let frame = t.frame(vec![], Modifiers::NONE);
    let g = t.app.galley.as_ref().unwrap();
    let rows = t.app.wrapped_lines.range(0);
    assert!(rows.len() > 1);
    for part in &g.rows[1..rows.end] {
        assert!(part.rect.left() >= 15.);
        assert!(part.rect.right() <= g.job.wrap.max_width + 21.);
    }
    assert_eq!(g.text(), src);
    assert_eq!(t.app.book.rows[0].labels, ["141"]);
    assert_eq!(t.app.book.rows[1].labels, ["2.6 元"]);
    let answer = label_center(&frame, "141");
    let second = label_center(&frame, "2.6 元");
    assert!(second.y - answer.y >= g.rows[0].rect.height() * (rows.len() as f32 - 0.5));
    for n in ["1", "2", "3"] {
        assert_eq!(
            frame
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Text(v) if v.galley.text() == n))
                .count(),
            2
        );
    }
    let old = g.clone();
    t.run(vec![], Modifiers::NONE);
    assert!(Arc::ptr_eq(t.app.galley.as_ref().unwrap(), &old));
    t.click(second);
    assert_eq!(t.app.row(), 1);
    t.app.set_cursor(&t.ctx, 80);
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.book.rows.len(), 4);
    assert_eq!(t.app.book.rows[0].source.len(), 80);
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, src);
    t.app.settings.wrap_expressions = false;
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.galley.as_ref().unwrap().rows.len(), 3);
}

#[test]
fn escape_closes_the_active_tool_without_committing_a_preview() {
    let mut t = UiTest::new("1元\n20元");
    for tool in ["求和", "金额", "换算", "ƒx  函数速查"] {
        let frame = t.frame(vec![], Modifiers::NONE);
        t.click(label_center(&frame, tool));
        assert!(
            t.app.show_functions
                || t.app.show_units
                || t.app.sum_preview.is_some()
                || t.app.money.is_open(),
            "{tool}"
        );
        if tool == "求和" {
            assert_eq!(t.app.sum_preview.as_ref().unwrap().as_deref(), Ok("21 元"));
        }
        t.key(Key::Escape, Modifiers::NONE);
        assert!(
            !t.app.show_functions
                && !t.app.show_units
                && t.app.sum_preview.is_none()
                && !t.app.money.is_open(),
            "{tool}"
        );
        assert_eq!(t.app.document, "1元\n20元");
        t.run(vec![], Modifiers::NONE);
    }
}

#[test]
fn all_constant_buttons_align_and_insert_parseable_expressions() {
    let mut t = UiTest::new("");
    t.app.show_functions = true;
    t.run(vec![], Modifiers::NONE);
    let frame = t.frame(vec![], Modifiers::NONE);
    let center = label_center(&frame, "常量").y;
    for item in crate::engine::CONSTANTS {
        let pos = label_center(&frame, item.label);
        assert!(
            (center - pos.y).abs() < 1.5,
            "{} {center} vs {}",
            item.label,
            pos.y
        );
        for name in item.names {
            let row = crate::engine::evaluate_row(name, &mut Default::default());
            assert_eq!(row.steps[0].amount, item.value);
        }
    }
    t.click(label_center(&frame, "√2"));
    assert_eq!(t.app.document, "sqrt2");
    assert_eq!(t.app.book.rows[0].labels, ["1.41"]);
}

#[test]
fn constant_conflict_warns_only_for_edited_assignments_in_either_mode() {
    for live in [true, false] {
        let mut t = UiTest::new("pi=9\n");
        t.app.settings.live = live;
        t.text("圆周率=3");
        let frame = t.frame(vec![], Modifiers::NONE);
        let notice = label_center(&frame, "「圆周率」是常量，请更换变量名");
        assert!(notice.y > 620.);
        let (_, since) = t.app.constant_alert.as_mut().unwrap();
        *since -= Duration::from_secs(5);
        t.run(vec![], Modifiers::NONE);
        assert!(t.app.constant_alert.is_none());
        t.key(Key::A, Modifiers::COMMAND);
        t.event(Event::Paste("[备注] π=4\n3+2".to_owned()));
        assert_eq!(t.app.constant_alert.as_ref().unwrap().0, "π");
        t.key(Key::A, Modifiers::COMMAND);
        t.text("周长=2*pi");
        assert!(t.app.constant_alert.is_none());
    }
    for s in ["π", "PI", "pi", "自然常数", "e", "tau", "τ", "ｐｉ"] {
        assert!(crate::engine::constant_assignment(&format!("【说明】 {s} ＝ 42")).is_some());
    }
    for s in [
        "@pi=4",
        "π值=3",
        "3 // pi=4",
        "[pi=4] 3",
        "$pi=3$ 1",
        "e*2=+2",
    ] {
        assert!(crate::engine::constant_assignment(s).is_none(), "{s}");
    }
}

#[test]
fn combined_main_window_routes_speech_and_ai_independently() {
    let mut t = UiTest::new("52+26+856");
    t.app.settings.ai.enabled = true;
    // A cloud route without its required key fails before opening a device.
    t.app.settings.speech = serde_json::from_str(r#"{"enabled":true,"route":"Cloud"}"#).unwrap();
    let frame = t.frame(vec![], Modifiers::NONE);
    let assistant = label_center(&frame, "AI 助手");
    assert!(assistant.x < label_center(&frame, "ƒx  函数速查").x);
    assert!(t.app.ai.is_none());
    t.click(assistant);
    assert!(t.app.ai.is_some());
    t.key(Key::F9, Modifiers::NONE);
    let frame = t.frame(vec![], Modifiers::NONE);
    label_center(&frame, "请先在设置 → 语音填写百炼 API Key");
    assert!(t.app.ai.is_some());
    assert_eq!(t.app.document, "52+26+856");
    assert_eq!(t.app.book.rows[0].labels, ["934"]);
}

#[test]
fn title_settings_and_pin_and_footer_search_work_without_editing_the_document() {
    let mut t = UiTest::new("3+4");
    let frame = t.frame(vec![], Modifiers::NONE);
    let pin = label_center(&frame, "置顶");
    let settings = label_center(&frame, "设置");
    let functions = label_center(&frame, "ƒx  函数速查");
    assert!(pin.y < 65. && (settings.y - pin.y).abs() < 1.);
    assert!(label_center(&frame, "导出").x < settings.x && settings.x < pin.x);
    assert!(functions.y > 620.);
    assert_eq!(
        frame
            .shapes
            .iter()
            .filter(|s| {
                matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == "设置")
            })
            .count(),
        1
    );
    t.click(pin);
    assert!(t.app.settings.pin && !t.app.show_settings);
    t.click(functions);
    assert!(t.app.show_functions);
    t.text("正弦");
    assert_eq!(t.app.function_filter, "正弦");
    let frame = t.frame(vec![], Modifiers::NONE);
    assert!(label_center(&frame, "搜索").y < label_center(&frame, "sin").y);
    t.click(label_center(&frame, "清空"));
    assert!(t.app.function_filter.is_empty());
    t.text("AVG");
    let frame = t.frame(vec![], Modifiers::NONE);
    label_center(&frame, "avg");
    assert_eq!(t.app.document, "3+4");
    t.click(functions);
    t.click(settings);
    assert!(t.app.show_settings && !t.app.show_functions);
}

#[test]
fn grouping_switch_updates_existing_rows_without_editing_the_document() {
    let source = "1234567.89元\n1,234,567.89元\nmax(1,234)\n1234567+";
    let mut t = UiTest::new(source);
    let widths = |t: &UiTest| {
        let g = t.app.galley.as_ref().unwrap();
        assert_eq!(g.text(), source);
        for (row, line) in g.rows.iter().zip(source.lines()) {
            assert_eq!(row.text(), line);
        }
        g.rows.iter().map(|r| r.rect.width()).collect::<Vec<_>>()
    };
    let before = widths(&t);
    assert_eq!(before[0], before[1]);
    let results = t.app.book.rows[0].labels.clone();
    assert_eq!(results, t.app.book.rows[1].labels);
    assert!(!results.is_empty());
    t.select(1, 6);
    t.app.book.locks.insert(0);
    t.app.open_settings(&t.ctx);
    t.run(vec![], Modifiers::NONE);
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, "输入与计算"));
    let frame = t.frame(vec![], Modifiers::NONE);
    let check = label_center(&frame, "显示千分位");
    t.click(check);
    assert!(t.app.settings.grouping);
    let shown = widths(&t);
    assert!(shown[0] > before[0]);
    assert_eq!(shown[0], shown[1]);
    assert_eq!(shown[2..], before[2..]);
    t.click(check);
    assert!(!t.app.settings.grouping);
    assert_eq!(widths(&t), before);
    assert_eq!(t.app.book.rows[0].labels, results);
    assert!(t.app.book.locks.contains(&0));
    assert_eq!(t.app.selection, 1..6);
    assert_eq!(t.app.document, source);
    assert_eq!(t.app.book.original(), source);
    assert!(t.app.dirty.is_none());
}

#[test]
fn grouping_follows_successful_evaluation_in_live_and_manual_modes() {
    for live in [true, false] {
        let mut t = UiTest::new("\n");
        t.app.settings.grouping = true;
        t.app.settings.live = live;
        t.select(0, 0);
        let painted = |t: &UiTest| {
            t.app.galley.as_ref().unwrap().rows[0]
                .visuals
                .glyph_vertex_range
                .len()
                / 4
        };
        t.text("1234567");
        assert_eq!(painted(&t), if live { 9 } else { 7 });
        t.key(Key::Enter, Modifiers::NONE);
        assert_eq!(t.app.document, "1234567\n");
        assert_eq!(t.app.history[0].expression, "1234567");
        assert_eq!(painted(&t), 9);
        let cached = t.app.galley.clone().unwrap();
        t.run(vec![], Modifiers::NONE);
        assert!(Arc::ptr_eq(&cached, t.app.galley.as_ref().unwrap()));
        t.select(4, 4);
        t.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(t.app.document, "123567\n");
        assert_eq!(t.app.caret, 3);
        assert_eq!(painted(&t), if live { 7 } else { 6 });
    }
}

#[test]
fn grouping_preserves_wrapping_formula_slots_and_unicode_cursor_offsets() {
    let line = format!("[费用] {}1 $\\frac{{1234}}{{5678}}$", "1234567+".repeat(12));
    let source = format!("{line}\n１２，３４５元\n0,125 + 1234 // 2,345");
    let mut t = UiTest::new(&source);
    t.app.settings.wrap_expressions = true;
    for show in [true, false] {
        t.app.settings.grouping = show;
        for _ in 0..4 {
            t.run(vec![], Modifiers::NONE);
        }
        assert_eq!(t.app.formulas.rendered(), 1);
        assert!(t.app.wrapped_lines.range(0).len() > 1);
        let g = t.app.galley.as_ref().unwrap();
        assert_eq!(g.text(), source);
        let mut raw = String::new();
        for row in &g.rows {
            raw.push_str(&row.text());
            if row.ends_with_newline {
                raw.push('\n');
            }
        }
        assert_eq!(raw, source);
        let second = t.app.wrapped_lines.range(1).start;
        assert_eq!(g.rows[second].glyphs[2].advance_width > 0., show);
        assert_eq!(
            g.from_ccursor(CCursor::new(line.chars().count() + 1))
                .rcursor
                .row,
            second
        );
    }
}

#[test]
fn replace_all_is_one_undo_step() {
    let mut t = UiTest::new("1+1\n1+1");
    t.key(Key::F, Modifiers::COMMAND);
    t.run(vec![], Modifiers::NONE);
    t.text("1");
    t.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new("find-replacement")));
    t.text("3");
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, "全部替换"));
    assert_eq!(t.app.document, "3+3\n3+3");
    t.key(Key::Escape, Modifiers::NONE);
    t.run(vec![], Modifiers::NONE);
    t.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(t.app.document, "1+1\n1+1");
    assert_eq!(t.app.book.rows[1].labels, ["2"]);
}

#[test]
fn clicking_a_separator_only_positions_the_caret_and_f2_renames_it() {
    let mut t = UiTest::new("--- [甲]\n4+5");
    let frame = t.frame(vec![], Modifiers::NONE);
    let pos = label_center(&frame, "甲");
    t.click(pos);
    for _ in 0..34 {
        t.run(vec![], Modifiers::NONE);
    }
    assert_eq!(t.app.row(), 0);
    assert!(!t.app.groups.has_folds());
    assert!(t.app.dirty.is_none());
    t.key(Key::F2, Modifiers::NONE);
    t.run(vec![], Modifiers::NONE);
    t.text("样例");
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "--- [样例]\n4+5");
    assert!(!t.app.groups.has_folds());
}

#[test]
fn only_double_clicks_on_the_same_separator_toggle_its_section() {
    let source = "--- [甲]\n4+5\n--- [乙]\n6+7";
    let mut t = UiTest::new(source);
    let frame = t.frame(vec![], Modifiers::NONE);
    let top = label_center(&frame, "甲");
    let below = label_center(&frame, "乙");
    t.click(top);
    t.click(below);
    assert!(!t.app.groups.has_folds());
    t.click(below);
    assert!(t.app.groups.hidden(3));
    assert!(!t.app.groups.hidden(1));
    t.click(below);
    assert!(t.app.groups.hidden(3));
    t.click(below);
    assert!(!t.app.groups.has_folds());
    assert_eq!(t.app.document, source);
    assert!(t.app.dirty.is_none());
}

#[test]
fn separator_context_menu_renames_the_clicked_group_while_folded() {
    let mut t = UiTest::new("--- [甲]\n4+5\n--- [乙]\n6+7");
    let frame = t.frame(vec![], Modifiers::NONE);
    let pos = label_center(&frame, "甲");
    t.click(pos);
    t.click(pos);
    t.app.set_cursor(&t.ctx, t.app.book.chars);
    t.run(vec![], Modifiers::NONE);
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
    t.text("新组名");
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.document, "--- [新组名]\n4+5\n--- [乙]\n6+7");
    assert!(t.app.groups.hidden(1));
}

#[test]
fn find_opens_at_top_right_and_reveals_collapsed_matches() {
    let mut t = UiTest::new("--- [甲]\n隐藏值=5\n隐藏值+1\n--- [乙]\n2+3");
    let frame = t.frame(vec![], Modifiers::NONE);
    let top = label_center(&frame, "甲");
    let below = label_center(&frame, "乙");
    t.click(top);
    t.click(top);
    assert!(t.app.groups.hidden(1));
    let frame = t.frame(vec![], Modifiers::NONE);
    assert!(label_center(&frame, "乙").y < below.y - 25.);
    assert_eq!(t.app.book.rows[2].labels, ["6"]);
    t.key(Key::F, Modifiers::COMMAND);
    t.run(vec![], Modifiers::NONE);
    assert!(t.app.search.is_open());
    let rect = t
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("find-window")))
        .unwrap();
    assert!(rect.left() > 400. && rect.top() < 155., "{rect:?}");
    t.text("隐藏值");
    for _ in 0..4 {
        t.run(vec![], Modifiers::NONE);
    }
    assert!(!t.app.groups.hidden(1));
    assert_eq!(t.app.search.highlights(1, None).count(), 1);
    assert_eq!(t.app.search.highlights(2, None).count(), 1);
    assert_eq!(t.app.row(), 1);
    t.key(Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.row(), 2);
    t.key(Key::Escape, Modifiers::NONE);
    assert!(!t.app.search.is_open());
}

#[test]
#[cfg(windows)]
fn mixed_script_ink_alignment() {
    if !PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default())
        .join("Fonts/msyh.ttc")
        .exists()
    {
        return;
    }
    let ctx = egui::Context::default();
    configure_style(&ctx);
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(dpi);
        let _ = ctx.run(input, |ctx| {
            for size in [12., 15., 16., 18., 20., 24., 28.] {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    "1 海里 转 m8".to_owned(),
                    FontId::monospace(size),
                    Color32::WHITE,
                );
                job.sections[0].format.line_height = Some(size + 7.);
                let line = ctx.fonts(|f| view::notebook_layout(f, job));
                let row = &line.rows[0];
                let y: Vec<_> = row
                    .glyphs
                    .iter()
                    .filter(|g| g.chr != ' ')
                    .map(|g| (g.pos.y + g.uv_rect.offset.y + 0.5 * g.uv_rect.size.y) * dpi)
                    .collect();
                let chinese = (y[1] + y[2] + y[3]) / 3.;
                assert!((y[0] - chinese).abs() <= 1.5, "{dpi}/{size}: {y:?}");
                assert!(
                    (y[0] - row.rect.center().y * dpi).abs() <= 1.5 * dpi + 0.5,
                    "{dpi}/{size}: {y:?}"
                );
                assert_eq!(row.glyphs[0].pos.y, row.glyphs[7].pos.y);
                assert_eq!(row.glyphs[0].advance_width, row.glyphs[8].advance_width);
            }
        });
    }
}

#[test]
fn status_bar_and_hovered_close_button_do_not_square_off_the_shadow() {
    let mut t = UiTest::new("1+1");
    let pos = egui::pos2(945., 28.);
    let hover = Event::PointerMoved(pos);
    t.event(hover.clone());
    let frame = t.frame(vec![hover], Modifiers::NONE);
    let footer = egui::panel::PanelState::load(&t.ctx, egui::Id::new("status"))
        .unwrap()
        .rect;
    let mut found = (false, false);
    let radius = crate::chrome::CORNER_RADIUS;
    for shape in frame.shapes {
        let egui::Shape::Rect(r) = shape.shape else {
            continue;
        };
        if r.rect == footer && r.fill != Color32::TRANSPARENT {
            assert_eq!((r.corner_radius.sw, r.corner_radius.se), (radius, radius));
            found.0 = true;
        }
        if r.rect.contains(pos) && r.fill == t.ctx.style().visuals.error_fg_color {
            assert_eq!(r.corner_radius.ne, radius);
            found.1 = true;
        }
    }
    assert_eq!(found, (true, true));
}

#[test]
fn confirmed_close_hides_before_the_final_save() {
    let mut t = UiTest::new("1+1");
    t.text("+2");
    assert!(t.app.dirty.is_some());
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let output = t.ctx.run(input, |ctx| {
        t.app.update(ctx, &mut eframe::Frame::_new_kittest());
    });
    let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(commands.contains(&egui::ViewportCommand::Visible(false)));
    assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(output.shapes.is_empty());
    assert_eq!(t.app.document, "1+1+2");
    assert!(t.app.dirty.is_some());
}

#[test]
fn close_can_minimize_but_explicit_quit_still_saves_and_exits() {
    let mut t = UiTest::new("12+4");
    t.app.settings.close_minimizes = true;
    let close = |t: &mut UiTest| {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = t.ctx.run(input, |ctx| {
            t.app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .clone()
    };
    let canceled = close(&mut t);
    assert!(canceled.contains(&egui::ViewportCommand::CancelClose));
    assert!(canceled.contains(&egui::ViewportCommand::Minimized(true)));
    assert!(!canceled.contains(&egui::ViewportCommand::Visible(false)));
    t.key(Key::Q, Modifiers::COMMAND);
    assert!(t.app.quit_requested);
    let exiting = close(&mut t);
    assert!(!exiting.contains(&egui::ViewportCommand::CancelClose));
    assert!(exiting.contains(&egui::ViewportCommand::Visible(false)));
    assert_eq!(t.app.document, "12+4");
}

#[test]
fn completion_popup_grows_from_one_match_to_ten_above_a_low_caret() {
    let mut t = UiTest::new(&format!("{}7米", "\n".repeat(14)));
    t.text("转kilom");
    t.run(vec![], Modifiers::NONE);
    assert_eq!(t.app.candidates.len(), 1);
    let popup = |t: &UiTest| {
        t.ctx
            .memory(|m| m.area_rect(egui::Id::new("completions")))
            .unwrap()
    };
    let short = popup(&t);
    for _ in 0..5 {
        t.key(Key::Backspace, Modifiers::NONE);
    }
    assert!(t.app.candidates.len() > 10);
    let tall = popup(&t);
    assert!((tall.height() - short.height() - 9. * 26.).abs() < 1.);
    let output = t.frame(vec![], Modifiers::NONE);
    assert!(tall.bottom() < label_center(&output, "15").y, "{tall:?}");
    let tenth = t.app.candidates[9].name.clone();
    let target = label_center(&output, &tenth);
    assert!(tall.contains(target));
    t.click(target);
    assert!(t.app.document.ends_with(&format!("7米转{tenth}")));
}

#[test]
fn completion_popup_at_minimum_size_shows_complete_rows_and_scrolls_to_selection() {
    let mut t = UiTest::new("\n\n\n\n7米");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(580., 400.));
    let frame = |t: &mut UiTest, events| {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        t.app.raw_input_hook(&t.ctx, &mut input);
        t.ctx.run(input, |ctx| {
            t.app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    };
    frame(&mut t, vec![Event::Text("转".into())]);
    let output = frame(&mut t, vec![]);
    let popup = t
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("completions")))
        .unwrap();
    assert!(screen.contains_rect(popup));
    let margin = egui::Frame::popup(&t.ctx.style()).total_margin().sum().y;
    let rows = (popup.height() - margin) / 26.;
    assert!((5.0..10.0).contains(&rows) && rows.fract().abs() < 0.01);
    assert!(popup.contains(label_center(&output, "公里")));
    let last = t.app.candidates.last().unwrap().name.clone();
    let up = Event::Key {
        key: Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let output = frame(&mut t, vec![up]);
    assert_eq!(t.app.selected, Some(t.app.candidates.len() - 1));
    assert!(popup.shrink(7.).contains(label_center(&output, &last)));
}
