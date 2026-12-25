use super::*;

fn open(t: &mut UiTest) {
    t.app.rename_group(&t.ctx, 0);
    t.run(vec![], Modifiers::NONE);
    t.run(vec![], Modifiers::NONE);
}

fn click(t: &mut UiTest, label: &str) {
    let frame = t.frame(vec![], Modifiers::NONE);
    t.click(label_center(&frame, label));
}

#[test]
fn date_and_time_insert_at_the_unicode_caret_and_keep_focus() {
    let mut t = UiTest::new("--- [甲🙂乙]\n1");
    open(&mut t);
    t.key(Key::End, Modifiers::NONE);
    t.key(Key::ArrowLeft, Modifiers::NONE);
    let frame = t.frame(vec![], Modifiers::NONE);
    let clear = label_center(&frame, "清除");
    let date = label_center(&frame, "日期");
    let time = label_center(&frame, "时间");
    let cancel = label_center(&frame, "取消");
    assert!(clear.x < date.x && date.x < time.x && time.x < cancel.x);
    assert!((clear.y - date.y).abs() < 1. && (date.y - time.y).abs() < 1.);
    t.click(date);
    t.click(time);
    t.text("续");
    t.key(Key::Enter, Modifiers::NONE);
    assert!(
        regex::Regex::new(
            r"^--- \[甲🙂[0-9]{4}年[0-9]{2}月[0-9]{2}日[0-9]{2}时[0-9]{2}分[0-9]{2}秒续乙\]\n1$"
        )
        .unwrap()
        .is_match(&t.app.document),
        "{}",
        t.app.document
    );
}

#[test]
fn stamps_respect_selection_clear_and_cancel() {
    let original = "--- [原名]\n2";
    let mut t = UiTest::new(original);
    open(&mut t);
    click(&mut t, "清除");
    click(&mut t, "日期");
    click(&mut t, "取消");
    assert_eq!(t.app.document, original);
    open(&mut t);
    // The dialog initially selects the entire name.
    click(&mut t, "时间");
    click(&mut t, "保存");
    assert!(
        regex::Regex::new(r"^--- \[[0-9]{2}时[0-9]{2}分[0-9]{2}秒\]\n2$")
            .unwrap()
            .is_match(&t.app.document),
        "{}",
        t.app.document
    );
}
