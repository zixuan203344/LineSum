//! A live, bounded view over the current dictation. Only the user can
//! commit the reviewed expression; changing views never changes its text.
use super::{Draft, Settings, Speech, session::Session};
use crate::engine::{self, Angle, LineResult, Radix};
use eframe::egui::{
    self, Align, Button, Color32, Context, Frame, Label, Layout, RichText, ScrollArea, Stroke,
    TextEdit, Ui, vec2,
};
use std::{sync::mpsc, time::Duration};

#[derive(Default)]
pub(super) struct Preview {
    format: Option<(usize, Angle, Radix)>,
    stale: bool,
    value: Option<String>,
    pending: Option<mpsc::Receiver<Option<String>>>,
}

fn evaluate(expr: &str, (precision, angle, radix): (usize, Angle, Radix)) -> Option<String> {
    if expr.is_empty() || expr.contains('\n') {
        return None;
    }
    let row = engine::evaluate_row_with_angle(expr, &mut Default::default(), angle);
    if !matches!(row.result, LineResult::Value(_)) {
        return None;
    }
    Some(row.format_step(row.steps.len().checked_sub(1)?, precision, radix))
}

impl Preview {
    pub(super) fn invalidate(&mut self) {
        self.stale = true;
        self.value = None;
    }

    // Coalesce long calculations and never accept a result made stale by
    // further dictation or manual corrections. No worker survives the batch.
    fn update(&mut self, ctx: &Context, expr: &str, format: (usize, Angle, Radix)) {
        if self.format != Some(format) {
            self.format = Some(format);
            self.invalidate();
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(value) if !self.stale => self.value = value,
                _ => {}
            }
            self.pending = None;
        }
        if !self.stale {
            return;
        }
        self.stale = false;
        if expr.len() <= 256 {
            self.value = evaluate(expr, format);
        } else {
            let expr = expr.to_owned();
            let wake = ctx.clone();
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("dictation-preview".into())
                .spawn(move || {
                    let _ = tx.send(evaluate(&expr, format));
                    wake.request_repaint_of(egui::ViewportId::ROOT);
                })
                .is_ok()
            {
                self.pending = Some(rx);
            }
        }
    }
}

pub(super) struct Entry {
    raw: String,
    label: String,
    value: String,
}

impl Draft {
    pub(super) fn collect_entries(&mut self, delta: &str) {
        // ASR can stop after any operator. Keep the unfinished additive term
        // across results so a later multiplier never looks like a new expense.
        let first = self.entries.len().saturating_sub(1);
        for c in delta.chars() {
            let unary = self.entry_break.is_none()
                && self
                    .entries
                    .last()
                    .is_some_and(|e| e.raw.ends_with(['*', '/', '^', '-']));
            if !self.entry_note && self.entry_depth == 0 && matches!(c, '+' | '-') && !unary {
                self.entry_break = Some(c);
                continue;
            }
            if self.entries.is_empty() || self.entry_break.is_some() {
                let raw = match self.entry_break.take() {
                    Some('-') => "-".into(),
                    _ => String::new(),
                };
                self.entries.push(Entry {
                    raw,
                    label: String::new(),
                    value: String::new(),
                });
            }
            self.entries.last_mut().unwrap().raw.push(c);
            match c {
                '[' => self.entry_note = true,
                ']' => self.entry_note = false,
                '(' if !self.entry_note => self.entry_depth += 1,
                ')' if !self.entry_note => self.entry_depth = self.entry_depth.saturating_sub(1),
                _ => {}
            }
        }
        for entry in &mut self.entries[first..] {
            let (sign, text) = entry
                .raw
                .strip_prefix('-')
                .map_or(("", entry.raw.as_str()), |s| ("-", s));
            if let Some((label, value)) = text
                .strip_prefix('[')
                .and_then(|s| s.split_once(']'))
                .filter(|(_, v)| !v.is_empty() && !v.contains('['))
            {
                entry.label = label.into();
                entry.value = format!("{sign}{value}");
            } else {
                entry.label.clear();
                entry.value.clone_from(&entry.raw);
            }
        }
    }

    fn rows(&mut self, ui: &mut Ui, active: bool) {
        let raw = self.show_raw || !self.math;
        let count = if raw {
            self.transcript.len()
        } else {
            self.entries.len()
        };
        ui.horizontal(|ui| {
            if self.math {
                ui.selectable_value(&mut self.show_raw, false, "识别明细");
                ui.selectable_value(&mut self.show_raw, true, "语音原文");
            } else {
                ui.strong("语音原文");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.math {
                    let pen = ui.visuals().hyperlink_color;
                    ui.colored_label(pen, format!("已识别 {} 笔", self.parser.count()));
                } else {
                    ui.weak(format!("{} 段", self.transcript.len()));
                }
                if raw && count > 0 && ui.small_button("复制原文").clicked() {
                    ui.ctx().copy_text(self.transcript.join("\n"));
                }
            });
        });
        let accent = ui.visuals().hyperlink_color;
        let line_height = ui.text_style_height(&egui::TextStyle::Body).max(20.) + 7.;
        let height = (ui.ctx().screen_rect().height() * 0.23).clamp(78., 160.);
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .corner_radius(7.)
            .inner_margin(egui::Margin::symmetric(9, 6))
            .stroke(ui.visuals().window_stroke)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if count == 0 {
                    ui.vertical_centered(|ui| {
                        ui.add_space(10.);
                        if active && self.transcript.is_empty() {
                            ui.strong(if self.math {
                                "试着说「买菜五十二，吃饭一百零八」"
                            } else {
                                "请开始说话"
                            });
                            ui.weak(if self.math {
                                "逐笔报数请稍作停顿，也可以直接说「加」。"
                            } else {
                                "录音会自动分段，停顿不会结束收音。"
                            });
                        } else if !self.transcript.is_empty() {
                            ui.strong(if self.parser.is_sum() {
                                "已进入连续求和模式"
                            } else {
                                "尚未提取到算式"
                            });
                            ui.weak("可切换到「语音原文」核对。");
                        } else {
                            ui.weak("暂无录音内容");
                        }
                        ui.add_space(10.);
                    });
                    return;
                }
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::vertical()
                    .id_salt(("speech-detail", raw))
                    .stick_to_bottom(true)
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show_rows(ui, line_height, count, |ui, rows| {
                        for index in rows {
                            ui.horizontal(|ui| {
                                ui.set_height(line_height);
                                ui.add_sized(
                                    [39., line_height],
                                    Label::new(
                                        RichText::new(format!("{:02}", index + 1)).weak().size(12.),
                                    ),
                                );
                                if raw {
                                    let src = &self.transcript[index];
                                    ui.add(Label::new(src).truncate()).on_hover_text(src);
                                } else {
                                    let item = &self.entries[index];
                                    if !item.label.is_empty() {
                                        let width = ui.available_width() * 0.55;
                                        ui.allocate_ui(vec2(width, line_height), |ui| {
                                            ui.add(Label::new(&item.label).truncate())
                                                .on_hover_text(&item.label);
                                        });
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(&item.value).color(accent).strong(),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&item.value);
                                    });
                                }
                            });
                        }
                    });
            });
    }

    fn formula(&mut self, ui: &mut Ui, active: bool) {
        if !self.math && active {
            return;
        }
        if self.transcript.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.strong(match (self.math, active) {
                (true, true) => "实时算式",
                (true, false) => "核对算式",
                _ => "核对文字",
            });
            if !active {
                ui.weak(if self.edited {
                    "已手动修改"
                } else {
                    "可编辑"
                });
            }
            if self.math {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(value) = &self.preview.value {
                        ui.add(
                            Label::new(
                                RichText::new(format!("= {value}"))
                                    .color(ui.visuals().hyperlink_color)
                                    .strong()
                                    .size(18.),
                            )
                            .truncate(),
                        )
                        .on_hover_text("按当前精度和进制预览，插入后以文档计算结果为准");
                    } else if !self.expression.is_empty() {
                        ui.weak(if self.preview.pending.is_some() {
                            "计算中…"
                        } else {
                            "待补全"
                        });
                    }
                });
            }
        });
        if active {
            let start = self
                .expression
                .char_indices()
                .rev()
                .nth(104)
                .map_or(0, |(i, _)| i);
            ui.label(format!(
                "{}{}",
                if start > 0 { "…" } else { "" },
                &self.expression[start..]
            ));
        } else {
            ScrollArea::vertical()
                .id_salt("voice-draft")
                .max_height(86.)
                .show(ui, |ui| {
                    let r = ui.add(
                        TextEdit::multiline(&mut self.expression)
                            .desired_width(f32::INFINITY)
                            .hint_text("可对照原文补充或更正")
                            .desired_rows(2),
                    );
                    if r.changed() {
                        self.edited = true;
                        self.confirm_clear = false;
                        self.preview.invalidate();
                        ui.ctx().request_repaint();
                    }
                });
        }
    }
}

fn meter(ui: &mut Ui, level: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(76., 18.), egui::Sense::hover());
    for i in 0..16 {
        let height = 5. + (i as f32) * 0.77;
        let center = egui::pos2(rect.min.x + 2. + i as f32 * 4.75, rect.center().y);
        let fill = if (i as f32) < level * 16. {
            color
        } else {
            ui.visuals().weak_text_color().gamma_multiply(0.24)
        };
        ui.painter().rect_filled(
            egui::Rect::from_center_size(center, vec2(3., height)),
            1.5,
            fill,
        );
    }
}

fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn status(ui: &mut Ui, d: &Draft, active: Option<&Session>, key: &str) {
    let recording = active.is_some_and(Session::recording);
    let label = match active {
        Some(_) if !recording => {
            if d.failed.is_some() {
                "待重试"
            } else {
                "处理录音中"
            }
        }
        Some(s) if !s.ready() => "准备麦克风",
        Some(_) => "正在收音",
        None if !d.issue.is_empty() && d.transcript.is_empty() => "收音未开始",
        None if d.transcript.is_empty() => "已停止收音",
        None => "等待核对",
    };
    let accent = ui.visuals().hyperlink_color;
    let ink = ui.visuals().window_fill;
    let color = if recording {
        ui.visuals().error_fg_color
    } else {
        accent
    };
    Frame::new()
        .fill(ink.lerp_to_gamma(color, 0.07))
        .stroke(Stroke::new(1_f32, ink.lerp_to_gamma(color, 0.24)))
        .corner_radius(8.)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10., 12.), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4., color);
                ui.strong(label);
                ui.label(
                    RichText::new(clock(
                        d.elapsed + active.map_or(Duration::ZERO, Session::elapsed),
                    ))
                    .size(16.)
                    .strong(),
                );
                if let Some(session) = active {
                    if recording {
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                        if ui.available_width() > 220. {
                            meter(ui, session.level(), color);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let stop = if key.is_empty() {
                                "停止收音".to_owned()
                            } else {
                                format!("停止收音  {key}")
                            };
                            if ui
                                .add(
                                    Button::new(RichText::new(stop).color(color).strong())
                                        .stroke(Stroke::new(1_f32, color))
                                        .min_size(vec2(86., 27.)),
                                )
                                .clicked()
                            {
                                session.stop();
                            }
                        });
                    } else {
                        ui.spinner();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.weak(if !d.math {
                    "纯文字"
                } else if d.parser.is_sum() {
                    "连续求和"
                } else {
                    "自动算式"
                });
                ui.separator();
                ui.weak(if d.source.is_empty() {
                    d.route.label()
                } else {
                    &d.source
                });
                if let Some(s) = active
                    && s.seconds() > 0
                {
                    ui.separator();
                    ui.weak(format!("待处理约 {} 秒", s.seconds()));
                }
            });
        });
}

impl Speech {
    pub(crate) fn review(
        &mut self,
        ctx: &Context,
        cfg: &Settings,
        key: &str,
        precision: usize,
        angle: Angle,
        radix: Radix,
    ) -> Option<String> {
        if !self.draft.open {
            return None;
        }
        let mut open = true;
        let mut insert = false;
        let mut clear = false;
        let mut resume = false;
        let d = &mut self.draft;
        let active = self.session.as_ref();
        if d.math {
            d.preview
                .update(ctx, &d.expression, (precision, angle, radix));
        }
        egui::Window::new("语音输入")
            .id(egui::Id::new("speech-review"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .vscroll(true)
            .default_width(506.)
            .min_width(320.)
            .default_height(418.)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(7., 8.);
                status(ui, d, active, key);
                if let Some(session) = active
                    && let Some(e) = &d.failed
                {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("按当前设置重试").clicked() {
                            session.retry(Some(cfg.clone()));
                            d.route = cfg.route;
                            d.failed = None;
                        }
                        if ui.button("跳过此段").clicked() {
                            session.retry(None);
                            d.failed = None;
                            d.skipped += 1;
                        }
                        ui.weak("后续片段已排队");
                    });
                }
                if !d.issue.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &d.issue);
                }
                if d.parser.rejected() + d.skipped > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "未解析 {} 个短句，已跳过 {} 段，请对照原文核对。",
                            d.parser.rejected(),
                            d.skipped
                        ),
                    );
                }
                d.rows(ui, active.is_some());
                d.formula(ui, active.is_some());
                if active.is_some() {
                    if active.is_some_and(Session::recording) {
                        ui.weak(
                            "停止收音后可编辑并插入。关闭面板仍会收音，点击底栏状态可重新打开。",
                        );
                    }
                } else if d.confirm_clear {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("清空本批识别内容？");
                        clear = ui.button("确认清空").clicked();
                        if ui.button("保留").clicked() {
                            d.confirm_clear = false;
                        }
                    });
                } else {
                    if d.transcript.is_empty() && d.issue.is_empty() {
                        ui.weak("没有检测到有效语音，请检查默认麦克风及录音权限。");
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = 28.;
                        let ready = !d.expression.trim().is_empty();
                        let mut button = Button::new(if d.math {
                            "插入算式"
                        } else {
                            "插入文字"
                        });
                        if ready {
                            let accent = ui.visuals().hyperlink_color;
                            let fg = if egui::Rgba::from(accent).intensity() > 0.18 {
                                Color32::BLACK
                            } else {
                                Color32::WHITE
                            };
                            button = Button::new(
                                RichText::new(if d.math {
                                    "插入算式"
                                } else {
                                    "插入文字"
                                })
                                .color(fg)
                                .strong(),
                            )
                            .fill(accent);
                        }
                        insert = ui
                            .add_enabled(ready, button)
                            .on_hover_text("插入当前光标处，替换已选择的文字，可撤销")
                            .clicked();
                        if cfg.enabled && !d.edited {
                            resume = ui
                                .button(if d.transcript.is_empty() {
                                    "重新收音"
                                } else {
                                    "继续收音"
                                })
                                .clicked();
                        }
                        if ui.add_enabled(ready, Button::new("复制")).clicked() {
                            ctx.copy_text(d.expression.clone());
                        }
                        if !d.transcript.is_empty() && ui.button("清空").clicked() {
                            d.confirm_clear = true;
                        }
                    });
                }
            });
        d.open = open;
        if resume {
            self.toggle(ctx, cfg);
        } else if clear {
            self.draft = Default::default();
        } else if insert {
            return Some(self.draft.expression.clone());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_keeps_compound_terms_and_refunds_across_asr_segments() {
        let mut d = Draft::default();
        for chunk in [
            "[买菜]52+",
            "[吃饭]108",
            "*",
            "2-",
            "[退款]3+",
            "(8+",
            "2)*3",
        ] {
            d.collect_entries(chunk);
        }
        let rows: Vec<_> = d
            .entries
            .iter()
            .map(|e| (e.label.as_str(), e.value.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("买菜", "52"),
                ("吃饭", "108*2"),
                ("退款", "-3"),
                ("", "(8+2)*3")
            ]
        );
        assert_eq!(
            evaluate(
                "[买菜]52+[吃饭]108*2-[退款]3+(8+2)*3",
                (2, Angle::default(), Radix::Decimal)
            )
            .as_deref(),
            Some("295")
        );
        let mut signed = Draft::default();
        for chunk in ["[买菜]52*", "-", "2+", "3"] {
            signed.collect_entries(chunk);
        }
        assert_eq!(signed.entries.len(), 2);
        assert_eq!(signed.entries[0].value, "52*-2");
    }

    #[test]
    fn one_thousand_labeled_reports_keep_the_ledger_and_total_in_sync() {
        let mut draft = Draft {
            math: true,
            ..Default::default()
        };
        for _ in 0..200 {
            for chunk in ["买菜52加", "吃饭一百零八，打车63", "退款负三元，咖啡12元"]
            {
                draft.append(super::super::Backend::Local, chunk, false);
            }
        }
        assert_eq!(draft.parser.count(), 1000);
        assert_eq!(draft.parser.rejected(), 0);
        assert_eq!(draft.entries.len(), 1000);
        assert_eq!(draft.entries[998].label, "退款");
        assert_eq!(draft.entries[998].value, "-3元");
        assert_eq!(
            evaluate(&draft.expression, (2, Angle::default(), Radix::Decimal)).as_deref(),
            Some("46 400 元")
        );
    }

    #[test]
    fn review_panel_shows_amounts_and_the_preview_in_both_themes() {
        let mut speech = Speech::default();
        speech.simulate_dictation(&["买菜52+吃饭108+打车63"]);
        speech.draft.open = true;
        let config = Settings {
            enabled: true,
            ..Default::default()
        };
        let ctx = Context::default();
        for dark in [false, true] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut labels = vec![];
            for _ in 0..3 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(680., 580.),
                    )),
                    ..Default::default()
                };
                let out = ctx.run(raw, |ctx| {
                    assert!(
                        speech
                            .review(ctx, &config, "F9", 2, Angle::default(), Radix::Decimal)
                            .is_none()
                    );
                });
                labels = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
            }
            for label in [
                "买菜",
                "吃饭",
                "打车",
                "52",
                "108",
                "63",
                "= 223",
                "插入算式",
            ] {
                assert!(
                    labels.iter().any(|text| text == label),
                    "missing {label}: {labels:?}"
                );
            }
        }
    }

    #[test]
    fn labeled_expenses_are_separate_items_and_keep_the_engine_result() {
        let mut draft = Draft {
            math: true,
            ..Default::default()
        };
        draft.append(
            super::super::Backend::Local,
            "买菜52，吃饭108，打车63",
            false,
        );
        assert_eq!(draft.entries.len(), 3);
        assert_eq!(draft.entries[1].label, "吃饭");
        assert_eq!(draft.entries[1].value, "108");
        assert_eq!(
            evaluate(&draft.expression, (2, Angle::default(), Radix::Decimal)).as_deref(),
            Some("223")
        );
        assert_eq!(clock(Duration::from_secs(3683)), "1:01:23");
    }
}
