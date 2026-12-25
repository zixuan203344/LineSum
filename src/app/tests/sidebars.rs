use super::*;

fn frame(t: &mut UiTest, width: f32, monitor: f32, maximized: bool) -> Option<f32> {
    let size = egui::vec2(width, 680.);
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.monitor_size = Some(egui::vec2(monitor, 900.));
    viewport.outer_rect = Some(egui::Rect::from_min_size(
        egui::pos2((monitor - width) / 2., 0.),
        size,
    ));
    viewport.maximized = Some(maximized);
    let out = t.ctx.run(input, |ctx| {
        t.app.update(ctx, &mut eframe::Frame::_new_kittest())
    });
    out.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .iter()
        .find_map(|c| match c {
            egui::ViewportCommand::InnerSize(size) => Some(size.x),
            _ => None,
        })
}

fn wrap(t: &UiTest) -> f32 {
    t.app.galley.as_ref().unwrap().job.wrap.max_width
}

#[test]
fn opening_either_panel_preserves_the_editor_and_closing_restores_window_width() {
    let mut t = UiTest::new("1+2\n--- [组]\n5");
    t.app.settings.wrap_expressions = true;
    assert_eq!(frame(&mut t, 980., 1920., false), None);
    let start = wrap(&t);
    let initial = t.frame(vec![], Modifiers::NONE);
    let files = label_center(&initial, "列表");
    let outline = label_center(&initial, "大纲");
    assert!(files.x < outline.x && outline.x < label_center(&initial, "导入").x);
    let mut width = 980.;
    for (list, outline, delta) in [
        (false, true, 185.),
        (true, true, 185.),
        (true, false, -185.),
        (false, false, -185.),
    ] {
        if t.app.files_shown() != list {
            t.app.toggle_files(&t.ctx);
        }
        if t.app.settings.show_outline != outline {
            t.app.toggle_outline(&t.ctx);
        }
        let requested = frame(&mut t, width, 1920., false).unwrap();
        assert!((requested - width - delta).abs() <= 1.);
        width = requested;
        assert_eq!(frame(&mut t, width, 1920., false), None);
        assert_eq!(wrap(&t), start);
    }
    assert_eq!(width, 980.);
}

#[test]
fn bounded_and_maximized_windows_preserve_wrapping_and_never_over_shrink() {
    let mut t = UiTest::new("1+2\n--- [组]\n5");
    t.app.settings.wrap_expressions = true;
    frame(&mut t, 980., 1100., false);
    let initial = wrap(&t);
    t.app.toggle_files(&t.ctx);
    assert_eq!(frame(&mut t, 980., 1100., false), Some(1100.));
    frame(&mut t, 1100., 1100., false);
    assert_eq!(wrap(&t), initial);
    t.app.toggle_outline(&t.ctx);
    assert_eq!(frame(&mut t, 1100., 1100., false), None);
    assert_eq!(wrap(&t), initial);
    t.app.toggle_files(&t.ctx);
    t.app.toggle_outline(&t.ctx);
    assert_eq!(frame(&mut t, 1100., 1100., false), Some(980.));
    frame(&mut t, 980., 1100., false);
    frame(&mut t, 1100., 1100., true);
    let full = wrap(&t);
    t.app.toggle_outline(&t.ctx);
    assert_eq!(frame(&mut t, 1100., 1100., true), None);
    assert_eq!(wrap(&t), full);
    assert_eq!(frame(&mut t, 980., 1100., false), Some(1100.));
}

#[test]
fn the_toolbar_switches_independently_and_does_not_change_the_document() {
    let mut t = UiTest::new("--- [组]\n3");
    for (button, list, outline) in [
        ("大纲", false, true),
        ("列表", true, true),
        ("列表", false, true),
        ("大纲", false, false),
    ] {
        let f = t.frame(vec![], Modifiers::NONE);
        t.click(label_center(&f, button));
        assert_eq!(
            (t.app.files_shown(), t.app.settings.show_outline),
            (list, outline)
        );
    }
    assert_eq!(t.app.document, "--- [组]\n3");
    assert!(t.app.dirty.is_none());
}
