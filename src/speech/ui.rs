use super::{models::Model, *};
use crate::syntax::settings_group;
use egui::{Button, Color32, RichText, Stroke, TextEdit, Ui, vec2};

fn text(ui: &mut Ui, value: &mut String, hint: &str) -> egui::Response {
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
}

impl Speech {
    fn model_task(&mut self, cfg: &Settings, download: bool) {
        if self.task.is_some() {
            return;
        }
        let (tx, progress) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let abort = cancel.clone();
        let folder = cfg.folder();
        let model = cfg.model;
        let thread = std::thread::Builder::new()
            .name("speech-model".into())
            .spawn(move || {
                let result = (|| {
                    if download {
                        let mut bytes = 0;
                        model.download(|n| {
                            if abort.load(Ordering::Acquire) {
                                return Err("已取消".into());
                            }
                            if n.saturating_sub(bytes) >= 512 * 1024 {
                                bytes = n;
                                tx.send(Progress::Bytes(n)).map_err(|_| "已取消")?;
                            }
                            Ok(())
                        })?;
                    }
                    let files = local::check(&folder)?;
                    let kind = if files[0] == "sense" {
                        "SenseVoice"
                    } else {
                        "Zipformer"
                    };
                    Ok(format!("{kind} 文件已就绪 · {}", folder.display()))
                })();
                let _ = tx.send(Progress::Done(result));
            });
        self.notice = match thread {
            Ok(_) => {
                self.task = Some(Task { progress, cancel });
                if download {
                    "正在连接 GitHub…"
                } else {
                    "正在检查模型文件…"
                }
                .into()
            }
            Err(e) => e.to_string(),
        };
    }

    fn model_ui(&mut self, ui: &mut Ui, cfg: &mut Settings) {
        if let Some(task) = &self.task {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(180));
            loop {
                match task.progress.try_recv() {
                    Ok(Progress::Bytes(n)) => {
                        self.notice =
                            format!("已下载 {:.1} MiB · 正在下载或校验…", n as f64 / 1048576.)
                    }
                    Ok(Progress::Done(result)) => {
                        self.notice = result.unwrap_or_else(|e| e);
                        self.task = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.notice = "模型任务已中断".into();
                        self.task = None;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        let busy = self.task.is_some();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("local-kind")
                    .width(220.)
                    .selected_text(if cfg.custom {
                        "自定义模型文件夹"
                    } else {
                        cfg.model.label()
                    })
                    .show_ui(ui, |ui| {
                        for model in [Model::SenseVoice, Model::Zipformer] {
                            if ui
                                .selectable_label(!cfg.custom && cfg.model == model, model.label())
                                .clicked()
                            {
                                cfg.custom = false;
                                cfg.model = model;
                                self.notice.clear();
                            }
                        }
                        if ui
                            .selectable_label(cfg.custom, "自定义模型文件夹")
                            .clicked()
                        {
                            cfg.custom = true;
                            self.notice.clear();
                        }
                    });
                if !cfg.custom
                    && ui
                        .button("下载模型")
                        .on_hover_text("从 sherpa-onnx 官方 GitHub 下载并校验")
                        .clicked()
                {
                    self.model_task(cfg, true);
                }
                if ui.button("选择文件夹…").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title("选择含 ONNX 模型及 tokens.txt 的文件夹")
                        .pick_folder()
                {
                    cfg.custom = true;
                    cfg.folder = p.to_string_lossy().into_owned();
                    self.notice.clear();
                    self.model_task(cfg, false);
                }
                if ui.button("检查").clicked() {
                    self.model_task(cfg, false);
                }
            });
            if let Some(task) = &self.task
                && ui.button("取消").clicked()
            {
                task.cancel.store(true, Ordering::Release);
                self.notice = "正在取消…".into();
            }
        });
        if cfg.custom {
            ui.add_enabled_ui(!busy, |ui| {
                if text(ui, &mut cfg.folder, "含 tokens.txt 和 .onnx 文件的目录").changed() {
                    self.notice.clear();
                }
            });
        }
        let msg = if self.notice.is_empty() {
            if cfg.custom {
                "支持 SenseVoice 或流式 Zipformer，选择已解压的模型目录。".into()
            } else {
                format!("按需下载至 {}", cfg.folder().display())
            }
        } else {
            self.notice.clone()
        };
        ui.add(egui::Label::new(RichText::new(&msg).weak()).truncate())
            .on_hover_text(msg);
    }

    pub(crate) fn settings_ui(
        &mut self,
        ui: &mut Ui,
        cfg: &mut Settings,
        shortcut: impl FnOnce(&mut Ui),
    ) {
        ui.spacing_mut().item_spacing.y = 6.;
        settings_group(ui, "语音输入", |ui| {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut cfg.enabled, "开启语音输入").changed() {
                    if let Some(session) = &self.session {
                        session.stop();
                    }
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
                ui.separator();
                ui.checkbox(&mut cfg.math, "自动转为算式");
                ui.add_enabled_ui(cfg.math, |ui| {
                    ui.checkbox(&mut cfg.sum, "默认连续求和")
                        .on_hover_text("也可直接说「我报数字你求和」");
                });
            });
            shortcut(ui);
            ui.horizontal(|ui| {
                ui.label("识别顺序");
                egui::ComboBox::from_id_salt("route")
                    .width(165.)
                    .selected_text(cfg.route.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            Route::Local,
                            Route::Cloud,
                            Route::LocalFirst,
                            Route::CloudFirst,
                        ] {
                            ui.selectable_value(&mut cfg.route, mode, mode.label());
                        }
                    });
                ui.weak(match cfg.route {
                    Route::Local => "录音只在本机处理",
                    Route::LocalFirst => "本地失败或无结果时上传该段",
                    Route::CloudFirst => "先上传，失败时本地重试",
                    Route::Cloud => "录音分段上传至所选服务",
                });
            });
        });
        if cfg.route != Route::Cloud {
            settings_group(ui, "本地离线模型", |ui| self.model_ui(ui, cfg));
        }
        if cfg.route != Route::Local {
            settings_group(ui, "在线语音 API", |ui| {
                ui.horizontal(|ui| {
                    let old = cfg.dashscope;
                    egui::ComboBox::from_id_salt("provider")
                        .width(124.)
                        .selected_text(if old {
                            "阿里云百炼"
                        } else {
                            "兼容转写接口"
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut cfg.dashscope, true, "阿里云百炼");
                            ui.selectable_value(&mut cfg.dashscope, false, "兼容转写接口");
                        });
                    if old != cfg.dashscope {
                        cfg.key.clear();
                        cfg.endpoint = if cfg.dashscope {
                            cloud::DASH_URL.into()
                        } else {
                            String::new()
                        };
                        cfg.api_model = if cfg.dashscope {
                            cloud::DASH_MODEL.into()
                        } else {
                            "whisper-1".into()
                        };
                    }
                    ui.label("模型");
                    text(ui, &mut cfg.api_model, "模型名称");
                });
                ui.horizontal(|ui| {
                    ui.label("地址");
                    if text(
                        ui,
                        &mut cfg.endpoint,
                        "完整 HTTPS 地址，如 …/v1/audio/transcriptions",
                    )
                    .changed()
                    {
                        cfg.key.clear();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("密钥");
                    ui.add(
                        TextEdit::singleline(&mut cfg.key)
                            .password(true)
                            .hint_text("API Key · 仅本次运行有效，不保存到磁盘")
                            .desired_width(f32::INFINITY),
                    );
                });
            });
        }
        if self.session.is_some() {
            ui.weak("本次录音沿用启动配置；新设置在重试或下次启动时生效。");
        } else {
            ui.weak("点击底部话筒开始或停止。逐笔报数请稍作停顿；停止后核对并插入。");
        }
    }

    pub(crate) fn footer(&mut self, ui: &mut Ui, hint: &str) -> bool {
        let active = self.session.as_ref().is_some_and(|s| s.recording());
        let (rect, r) = ui.allocate_exact_size(vec2(28., 24.), egui::Sense::click());
        let visual = ui.style().interact(&r);
        let color = if active {
            Color32::from_rgb(225, 74, 81)
        } else {
            visual.fg_stroke.color
        };
        let p = ui.painter();
        if r.hovered() {
            p.rect_filled(rect, 4., visual.weak_bg_fill);
        }
        let c = rect.center();
        p.rect_filled(
            egui::Rect::from_center_size(c - vec2(0., 3.), vec2(6., 10.)),
            3.,
            color,
        );
        let stroke = Stroke::new(1.5_f32, color);
        p.add(egui::Shape::line(
            [
                (-6., -2.),
                (-6., 0.),
                (-5., 3.),
                (-3., 4.5),
                (0., 5.),
                (3., 4.5),
                (5., 3.),
                (6., 0.),
                (6., -2.),
            ]
            .into_iter()
            .map(|(x, y)| c + vec2(x, y))
            .collect(),
            stroke,
        ));
        p.line_segment([c + vec2(0., 5.), c + vec2(0., 8.)], stroke);
        p.line_segment([c + vec2(-3., 8.), c + vec2(3., 8.)], stroke);
        if self.session.is_some()
            || !self.draft.expression.is_empty()
            || !self.draft.transcript.is_empty()
        {
            let state = if self.draft.failed.is_some() {
                "待重试"
            } else if active {
                "收音中"
            } else if self.session.is_some() {
                "处理中"
            } else {
                "待核对"
            };
            if ui
                .small_button(state)
                .on_hover_text("显示语音明细")
                .clicked()
            {
                self.draft.open = true;
            }
        }
        r.on_hover_text(hint).clicked()
    }

    pub(crate) fn review(&mut self, ctx: &egui::Context, cfg: &Settings) -> Option<String> {
        if !self.draft.open {
            return None;
        }
        let mut open = true;
        let mut insert = false;
        let mut clear = false;
        let mut resume = false;
        let d = &mut self.draft;
        egui::Window::new("语音输入")
            .id(egui::Id::new("speech-review"))
            .open(&mut open)
            .default_width(450.)
            .resizable(true)
            .collapsible(false)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(session) = &self.session {
                        if session.recording() {
                            ui.colored_label(ui.visuals().error_fg_color, "● 收音中");
                            if ui.button("停止收音").clicked() {
                                session.stop();
                            }
                        } else {
                            ui.strong("已停止收音");
                        }
                        ui.weak(format!("待处理约 {} 秒", session.seconds()));
                        ctx.request_repaint_after(std::time::Duration::from_millis(400));
                    } else {
                        ui.strong("录音已结束");
                    }
                    if d.math {
                        ui.separator();
                        ui.label(format!(
                            "{} · 已识别 {} 笔",
                            if d.parser.is_sum() {
                                "连续求和"
                            } else {
                                "算式"
                            },
                            d.parser.count()
                        ));
                    }
                    ui.weak(&d.source);
                });
                if let Some(session) = &self.session
                    && let Some(e) = &d.failed
                {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("按当前设置重试").clicked() {
                            session.retry(Some(cfg.clone()));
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
                            "未解析 {} 个短句，手动跳过 {} 段。请对照原文核对。",
                            d.parser.rejected(),
                            d.skipped
                        ),
                    );
                }
                if self.session.is_some() {
                    ui.separator();
                    if d.latest.is_empty() {
                        ui.weak("可说「我报数字你求和」，每笔之间停顿约一秒。");
                    } else {
                        ui.label(format!("最近一段：{}", d.latest));
                    }
                    if !d.expression.is_empty() {
                        let start = d
                            .expression
                            .char_indices()
                            .rev()
                            .nth(126)
                            .map_or(0, |(i, _)| i);
                        ui.strong(format!(
                            "{}{}",
                            if start == 0 { "" } else { "…" },
                            &d.expression[start..]
                        ));
                    }
                    ui.weak("停顿不会结束录音。关闭此面板仍会收音，可从底部重新打开。");
                } else {
                    if !d.transcript.is_empty() {
                        ui.label("识别原文");
                        egui::ScrollArea::vertical()
                            .id_salt("transcript")
                            .max_height(90.)
                            .show(ui, |ui| {
                                ui.label(&d.transcript);
                            });
                        ui.label(if d.math {
                            "核对算式 · 可编辑"
                        } else {
                            "核对文字 · 可编辑"
                        });
                        egui::ScrollArea::vertical()
                            .id_salt("voice-draft")
                            .max_height(120.)
                            .show(ui, |ui| {
                                d.edited |= ui
                                    .add(
                                        TextEdit::multiline(&mut d.expression)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(2),
                                    )
                                    .changed();
                            });
                    } else if d.issue.is_empty() {
                        ui.weak("没有检测到有效语音。请检查默认麦克风及系统录音权限。");
                    }
                    ui.horizontal_wrapped(|ui| {
                        insert = ui
                            .add_enabled(
                                !d.expression.trim().is_empty(),
                                Button::new(if d.math {
                                    "插入算式"
                                } else {
                                    "插入文字"
                                }),
                            )
                            .on_hover_text("插入当前文档光标处，替换所选文本")
                            .clicked();
                        if ui.button("复制").clicked() {
                            ctx.copy_text(d.expression.clone());
                        }
                        if cfg.enabled && !d.edited {
                            resume = ui
                                .button(if d.transcript.is_empty() {
                                    "重新收音"
                                } else {
                                    "继续收音"
                                })
                                .clicked();
                        }
                        clear = ui.button("清空").clicked();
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

    pub(crate) fn inserted(&mut self) {
        self.draft = Default::default();
    }
}
