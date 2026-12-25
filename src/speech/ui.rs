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

enum ModelJob {
    Check,
    Download,
    ChangeRoot(String),
    Migrate(PathBuf, models::Migration),
}

fn save_location(cfg: &mut Settings, root: &std::path::Path) {
    let old = cfg.storage_root();
    if let Some(model) = Model::ALL
        .into_iter()
        .find(|m| m.folder(&old) == std::path::Path::new(&cfg.active_folder))
    {
        cfg.active_folder = model.folder(root).to_string_lossy().into_owned();
    }
    cfg.model_root = if root == models::default_root() {
        String::new()
    } else {
        root.to_string_lossy().into_owned()
    };
}

#[derive(Copy, Clone)]
enum LocationChoice {
    Move,
    SwitchOnly,
    Cancel,
}

impl Speech {
    fn model_task(&mut self, ctx: &egui::Context, cfg: &Settings, job: ModelJob) {
        if self.task.is_some() || self.prompt.is_some() {
            return;
        }
        let (tx, progress) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let abort = cancel.clone();
        let root = cfg.storage_root();
        let folder = cfg.selected_folder();
        let model = cfg.model;
        let moving = matches!(job, ModelJob::Migrate(..));
        let status = match job {
            ModelJob::Migrate(..) => "正在迁移模型…",
            ModelJob::ChangeRoot(_) => "正在检查存放路径…",
            ModelJob::Download => "正在准备模型下载…",
            ModelJob::Check => "正在检查模型文件…",
        };
        let repaint = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("speech-model".into())
            .spawn(move || {
                let result = match job {
                    ModelJob::ChangeRoot(input) => {
                        Progress::Root(models::prepare_root(&input).and_then(|to| {
                            let plan = models::plan_migration(&root, &to)?;
                            Ok(RootChange { root: to, plan })
                        }))
                    }
                    ModelJob::Migrate(to, plan) => {
                        let mut last = 0;
                        let result = plan.execute(|bytes, total| {
                            if abort.load(Ordering::Acquire) {
                                return Err("已取消迁移".into());
                            }
                            if bytes.saturating_sub(last) >= 1024 * 1024
                                || (bytes == total && bytes > last)
                            {
                                last = bytes;
                                tx.send(Progress::Moving(bytes, total))
                                    .map_err(|_| "已取消迁移")?;
                            }
                            Ok(())
                        });
                        Progress::Moved(to, result)
                    }
                    ModelJob::Download | ModelJob::Check => Progress::Done((|| {
                        if matches!(job, ModelJob::Download) {
                            let mut bytes = 0;
                            model.download(&root, |n| {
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
                    })(
                    )),
                };
                let _ = tx.send(result);
                repaint.request_repaint_of(egui::ViewportId::ROOT);
            });
        self.notice = match thread {
            Ok(_) => {
                self.task = Some(Task {
                    progress,
                    cancel,
                    moving,
                });
                status.into()
            }
            Err(e) => e.to_string(),
        };
    }

    // Poll on the main window too: closing settings while a path is being
    // validated must not lose a successful change or persist invalid input.
    pub(crate) fn poll_model(&mut self, cfg: &mut Settings) {
        let Some(task) = &self.task else { return };
        self.notice = loop {
            match task.progress.try_recv() {
                Ok(Progress::Bytes(n)) => {
                    self.notice =
                        format!("已下载 {:.1} MiB · 正在下载或校验…", n as f64 / 1048576.);
                }
                Ok(Progress::Root(result)) => {
                    if task.cancel.load(Ordering::Acquire) {
                        break "已取消，存放路径未变更".into();
                    }
                    match result {
                        Ok(change) if change.plan.is_some() => {
                            self.prompt = Some(change);
                            break "发现已下载的模型，请选择是否迁移".into();
                        }
                        Ok(change) => {
                            save_location(cfg, &change.root);
                            self.root_edit = None;
                            break format!("已保存存放路径 · {}", cfg.folder().display());
                        }
                        Err(e) => break format!("{e} 存放路径未变更。"),
                    }
                }
                Ok(Progress::Moving(n, total)) => {
                    self.notice = format!(
                        "正在迁移并校验 · {:.1} / {:.1} MiB",
                        n as f64 / 1048576.,
                        total as f64 / 1048576.
                    );
                }
                Ok(Progress::Moved(to, result)) => {
                    // A late cancel must never point the app back to a source
                    // directory that the worker has already finished moving.
                    match result {
                        Ok(note) => {
                            save_location(cfg, &to);
                            self.root_edit = None;
                            break format!("{note} · {}", to.display());
                        }
                        Err(e) => break format!("{e} 存放路径未变更。"),
                    }
                }
                Ok(Progress::Done(result)) => {
                    if result.is_ok() {
                        if cfg.custom && !cfg.saved_folders.contains(&cfg.folder) {
                            cfg.saved_folders.push(cfg.folder.clone());
                        }
                        self.library.invalidate();
                    }
                    break result.unwrap_or_else(|e| e);
                }
                Err(mpsc::TryRecvError::Disconnected) => break "模型任务已中断".into(),
                Err(mpsc::TryRecvError::Empty) => return,
            }
        };
        self.task = None;
    }

    fn storage_ui(&mut self, ui: &mut Ui, cfg: &mut Settings) {
        ui.horizontal(|ui| {
            let saved = cfg.storage_root().to_string_lossy().into_owned();
            ui.label("存放路径")
                .on_hover_text("选择存放各个模型的父目录。发现旧模型时将询问是否迁移。");
            let edit = self.root_edit.get_or_insert_with(|| saved.clone());
            // Reserve the actual widths of the buttons first, even with a
            // custom UI font. Long paths scroll inside the remaining field.
            let (reset, confirm, browse, r) = ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let reset = ui
                        .button("恢复默认")
                        .on_hover_text(models::default_root().display().to_string())
                        .clicked();
                    let confirm = ui
                        .add_enabled(*edit != saved, Button::new("确定"))
                        .clicked();
                    let browse = ui.button("浏览…").clicked();
                    let r = ui
                        .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            text(ui, edit, "输入模型存放目录的绝对路径")
                                .on_hover_text(format!("当前路径：{saved}"))
                        })
                        .inner;
                    (reset, confirm, browse, r)
                })
                .inner;
            if r.changed() {
                self.notice.clear();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let changed = *edit != saved;
            if reset {
                let path = models::default_root().to_string_lossy().into_owned();
                self.root_edit = Some(path.clone());
                self.model_task(ui.ctx(), cfg, ModelJob::ChangeRoot(path));
            } else {
                let input = if browse {
                    rfd::FileDialog::new()
                        .set_title("选择模型存放目录（各模型将分文件夹保存）")
                        .pick_folder()
                        .map(|p| p.to_string_lossy().into_owned())
                } else if changed && (enter || confirm) {
                    Some(edit.clone())
                } else {
                    None
                };
                if let Some(path) = input {
                    self.root_edit = Some(path.clone());
                    self.model_task(ui.ctx(), cfg, ModelJob::ChangeRoot(path));
                }
            }
        });
    }

    fn model_ui(&mut self, ui: &mut Ui, cfg: &mut Settings) {
        // The download selector must not change the model used for recognition.
        if cfg.active_folder.is_empty() {
            cfg.active_folder = cfg.selected_folder().to_string_lossy().into_owned();
        }
        if self.task.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(180));
        }
        let pending = !cfg.custom
            && self
                .root_edit
                .as_deref()
                .is_some_and(|s| s != cfg.storage_root().to_string_lossy());
        ui.horizontal(|ui| {
            ui.add_enabled_ui(self.task.is_none(), |ui| {
                egui::ComboBox::from_id_salt("local-kind")
                    .width(206.)
                    .selected_text(if cfg.custom {
                        "加载已有模型"
                    } else {
                        cfg.model.label()
                    })
                    .show_ui(ui, |ui| {
                        for model in Model::ALL {
                            if ui
                                .selectable_label(!cfg.custom && cfg.model == model, model.label())
                                .on_hover_text(model.description())
                                .clicked()
                            {
                                cfg.custom = false;
                                cfg.model = model;
                                self.notice.clear();
                            }
                        }
                        if ui.selectable_label(cfg.custom, "加载已有模型").clicked() {
                            cfg.custom = true;
                            self.notice.clear();
                        }
                    });
                if !cfg.custom
                    && ui
                        .add_enabled(!pending, Button::new("下载模型"))
                        .on_hover_text("从 sherpa-onnx 官方 GitHub 下载并校验")
                        .on_disabled_hover_text("请先确认新的存放路径")
                        .clicked()
                {
                    self.model_task(ui.ctx(), cfg, ModelJob::Download);
                }
                if ui
                    .button("加载已有…")
                    .on_hover_text("直接选择已解压的模型，不改变下载存放路径")
                    .clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title("选择含 ONNX 模型及 tokens.txt 的文件夹")
                        .pick_folder()
                {
                    cfg.custom = true;
                    cfg.folder = p.to_string_lossy().into_owned();
                    self.model_task(ui.ctx(), cfg, ModelJob::Check);
                }
                if ui.add_enabled(!pending, Button::new("检查")).clicked() {
                    self.model_task(ui.ctx(), cfg, ModelJob::Check);
                }
            });
            if let Some(task) = &self.task
                && ui.button("取消").clicked()
            {
                task.cancel.store(true, Ordering::Release);
                self.notice = "正在取消…".into();
            }
        });
        if !cfg.custom {
            ui.add(egui::Label::new(RichText::new(cfg.model.description()).weak()).truncate())
                .on_hover_text(cfg.model.description());
        }
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            if cfg.custom {
                ui.horizontal(|ui| {
                    ui.label("模型目录");
                    if text(ui, &mut cfg.folder, "含 tokens.txt 和 .onnx 文件的目录").changed()
                    {
                        self.notice.clear();
                    }
                });
            } else {
                self.storage_ui(ui, cfg);
            }
        });
        let msg = if !self.notice.is_empty() {
            self.notice.clone()
        } else if cfg.custom {
            "选择已解压的模型目录。切回内置模型即可设置下载存放路径。".into()
        } else if pending {
            "点击「确定」检查新路径，发现已有模型时可选择迁移。".into()
        } else {
            format!("下载和读取：{}", cfg.folder().display())
        };
        ui.add(egui::Label::new(RichText::new(&msg).weak()).truncate())
            .on_hover_text(msg);
        self.library_ui(ui, cfg);
    }

    fn library_ui(&mut self, ui: &mut Ui, cfg: &mut Settings) {
        self.library.refresh(ui.ctx(), cfg);
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("已下载的模型");
            if ui.small_button("刷新").clicked() {
                self.library.invalidate();
            }
            ui.weak("同一时间仅启用一个");
        });
        self.installed_rows(ui, cfg);
        if self.library.entries.is_empty() {
            ui.weak(if self.library.loading() {
                "正在检查已下载模型…"
            } else {
                "暂无已下载模型，请下载或加载已有模型。"
            });
        }
    }

    fn installed_rows(&mut self, ui: &mut Ui, cfg: &mut Settings) {
        let active = cfg.folder();
        egui::ScrollArea::vertical()
            .id_salt("installed-model-list")
            .auto_shrink([false, true])
            .max_height(112.)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                let width = ui.available_width();
                let height = ui.spacing().interact_size.y.max(22.);
                let flexible = (width - 44. - 68. - 3. * 8.).max(0.);
                let columns = [44., flexible * 0.58, flexible * 0.42, 68.];
                let row = |ui: &mut Ui, shaded: bool| {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
                    if shaded {
                        ui.painter()
                            .rect_filled(rect, 3., ui.visuals().faint_bg_color);
                    }
                    let mut left = rect.left();
                    columns.map(|w| {
                        let cell = egui::Rect::from_min_size(
                            egui::pos2(left, rect.top()),
                            vec2(w, height),
                        );
                        left += w + 8.;
                        cell
                    })
                };
                let header = row(ui, true);
                for (rect, title) in header
                    .into_iter()
                    .zip(["序号", "模型", "支持的语言", "状态"])
                {
                    ui.painter_at(rect).text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        egui::TextStyle::Body.resolve(ui.style()),
                        ui.visuals().weak_text_color(),
                    );
                }
                for (index, item) in self.library.entries.iter().enumerate() {
                    let [number, model, languages, action] = row(ui, index % 2 == 1);
                    let enabled = !cfg.offline_disabled && active == item.path;
                    ui.put(number, egui::Label::new((index + 1).to_string()));
                    ui.put(model, egui::Label::new(&item.name).truncate())
                        .on_hover_text(format!("{}\n{}", item.name, item.path.display()));
                    ui.put(languages, egui::Label::new(item.languages).truncate())
                        .on_hover_text(item.languages);
                    let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(action).layout(
                        egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    ));
                    if cell
                        .add_enabled(
                            self.session.is_none() && self.task.is_none(),
                            Button::new(if enabled { "禁用" } else { "启用" }).selected(enabled),
                        )
                        .on_disabled_hover_text("请先结束当前录音或模型任务")
                        .clicked()
                    {
                        cfg.toggle_offline(&item.path);
                        self.notice = if enabled {
                            "已禁用离线模型".into()
                        } else {
                            format!("已启用 {}", item.name)
                        };
                    }
                }
            });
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
        let mixed = matches!(cfg.route, Route::LocalFirst | Route::CloudFirst);
        let page_id = ui.make_persistent_id("speech-service-page");
        let mut online = ui.data(|d| d.get_temp::<bool>(page_id)).unwrap_or(false);
        if mixed {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut online, false, "本地离线模型");
                ui.selectable_value(&mut online, true, "在线语音 API");
            });
            ui.data_mut(|d| d.insert_temp(page_id, online));
        }
        if cfg.route != Route::Cloud && !(mixed && online) {
            settings_group(ui, "本地离线模型", |ui| self.model_ui(ui, cfg));
        }
        if cfg.route == Route::Cloud || (mixed && online) {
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

    pub(crate) fn storage_prompt(&mut self, ctx: &egui::Context, cfg: &mut Settings) {
        let Some(change) = &self.prompt else { return };
        let Some(plan) = &change.plan else { return };
        let idle = self.session.is_none();
        let modal = egui::Modal::new(egui::Id::new("speech-move-files")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 72.).clamp(220., 440.));
            ui.spacing_mut().item_spacing.y = 9.;
            ui.heading("要将已下载的模型迁移到新路径吗？");
            ui.colored_label(ui.visuals().hyperlink_color, plan.description());
            egui::Frame::group(ui.style())
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (label, path) in [
                        ("原路径", cfg.storage_root()),
                        ("新路径", change.root.clone()),
                    ] {
                        ui.horizontal(|ui| {
                            ui.weak(label);
                            let p = path.display().to_string();
                            ui.add(egui::Label::new(&p).truncate()).on_hover_text(p);
                        });
                    }
                });
            ui.label("迁移会先复制并校验，成功后再清理原模型文件。仅切换路径会保留原文件。");
            if !idle {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "请先停止收音，等待本批识别完成后再迁移。",
                );
            }
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(idle, Button::new(RichText::new("迁移并切换").strong()))
                    .clicked()
                {
                    choice = Some(LocationChoice::Move);
                }
                if ui.button("仅切换路径").clicked() {
                    choice = Some(LocationChoice::SwitchOnly);
                }
                if ui.button("取消").clicked() {
                    choice = Some(LocationChoice::Cancel);
                }
            });
            choice
        });
        if let Some(choice) = modal
            .inner
            .or_else(|| modal.should_close().then_some(LocationChoice::Cancel))
        {
            self.choose_location(ctx, cfg, choice);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    fn choose_location(&mut self, ctx: &egui::Context, cfg: &mut Settings, choice: LocationChoice) {
        let Some(change) = self.prompt.take() else {
            return;
        };
        match choice {
            LocationChoice::Move => {
                if let Some(plan) = change.plan {
                    self.model_task(ctx, cfg, ModelJob::Migrate(change.root, plan));
                }
            }
            LocationChoice::SwitchOnly => {
                save_location(cfg, &change.root);
                self.root_edit = None;
                self.notice = format!("已切换路径，原文件保留 · {}", change.root.display());
            }
            LocationChoice::Cancel => {
                self.root_edit = None;
                self.notice = "已取消，仍使用原存放路径".into();
            }
        }
    }

    pub(crate) fn inserted(&mut self) {
        self.draft = Default::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_table_spans_panel_and_keeps_actions_aligned_on_resize() {
        let ctx = egui::Context::default();
        let mut speech = Speech::default();
        let mut cfg = Settings::default();
        speech.library.entries = Model::ALL
            .iter()
            .map(|model| library::Installed {
                path: model.folder(&cfg.storage_root()),
                name: "很长的自定义模型名称".repeat(12),
                languages: "中 / 英 / 日 / 韩 / 粤",
            })
            .collect();
        for width in [540., 660., 940.] {
            let mut panel = egui::Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 420.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        panel = ui.available_rect_before_wrap();
                        speech.installed_rows(ui, &mut cfg);
                    });
                },
            );
            let mut actions = 0;
            let mut header = false;
            for shape in &output.shapes {
                if let egui::Shape::Rect(r) = &shape.shape
                    && (r.rect.top() - panel.top()).abs() < 1.
                    && (r.rect.width() - panel.width()).abs() < 1.
                {
                    header = true;
                }
                if let egui::Shape::Text(t) = &shape.shape
                    && matches!(t.galley.text(), "启用" | "禁用" | "状态")
                {
                    let center = t.pos + t.galley.size() * 0.5;
                    assert!(
                        (panel.right() - 34. - center.x).abs() <= 2.,
                        "{width}: {center:?}"
                    );
                    assert!(shape.clip_rect.contains(center));
                    actions += 1;
                }
            }
            assert!(header);
            assert_eq!(actions, 4);
        }
    }

    #[test]
    fn installed_models_table_displays_languages_and_only_one_active_row() {
        let ctx = egui::Context::default();
        let mut speech = Speech::default();
        let mut cfg = Settings::default();
        let mut output = None;
        // Preload only UI fixtures, avoiding model files or microphones.
        for _ in 0..2 {
            speech.library.entries = Model::ALL
                .iter()
                .map(|m| library::Installed {
                    path: m.folder(&cfg.storage_root()),
                    name: m.label().into(),
                    languages: "中 / 英",
                })
                .collect();
            output = Some(ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| speech.installed_rows(ui, &mut cfg));
            }));
        }
        let output = output.unwrap();
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect();
        assert!(texts.contains(&"序号") && texts.contains(&"支持的语言"));
        assert_eq!(texts.iter().filter(|&&s| s == "禁用").count(), 1);
        assert_eq!(texts.iter().filter(|&&s| s == "启用").count(), 2);
    }

    fn finish_model_task(speech: &mut Speech, cfg: &mut Settings) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while speech.task.is_some() {
            assert!(std::time::Instant::now() < deadline);
            speech.poll_model(cfg);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn moving_switching_and_cancelling_require_a_decision_before_changing_paths() {
        use std::fs;
        let ctx = egui::Context::default();
        let base = std::env::temp_dir().join(format!(
            "linesum-prompt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let from = base.join("原目录");
        let to = base.join("新目录");
        let model = Model::SenseVoice;
        let old = model.folder(&from);
        let new = model.folder(&to);
        fs::create_dir_all(&old).unwrap();
        for name in ["tokens.txt", "model.int8.onnx"] {
            fs::write(old.join(name), b"fixture").unwrap();
        }
        for choice in [
            LocationChoice::Cancel,
            LocationChoice::SwitchOnly,
            LocationChoice::Move,
        ] {
            let mut speech = Speech::default();
            let mut cfg = Settings {
                model_root: from.to_string_lossy().into_owned(),
                ..Default::default()
            };
            speech.model_task(
                &ctx,
                &cfg,
                ModelJob::ChangeRoot(to.to_string_lossy().into_owned()),
            );
            finish_model_task(&mut speech, &mut cfg);
            assert!(speech.prompt.is_some());
            assert_eq!(cfg.storage_root(), from);
            assert!(old.exists() && !new.exists());
            speech.choose_location(&ctx, &mut cfg, choice);
            finish_model_task(&mut speech, &mut cfg);
            assert!(speech.prompt.is_none());
            assert_eq!(
                cfg.storage_root(),
                if matches!(choice, LocationChoice::Cancel) {
                    from.clone()
                } else {
                    to.clone()
                }
            );
            assert_eq!(old.exists(), !matches!(choice, LocationChoice::Move));
            assert_eq!(new.exists(), matches!(choice, LocationChoice::Move));
        }
        for name in ["tokens.txt", "model.int8.onnx"] {
            assert_eq!(fs::read(new.join(name)).unwrap(), b"fixture");
            fs::remove_file(new.join(name)).unwrap();
        }
        for dir in [new, from, to, base] {
            fs::remove_dir(dir).unwrap();
        }
    }

    #[test]
    fn validated_path_survives_closing_settings_and_rejected_edit() {
        let mut cfg = Settings::default();
        let mut speech = Speech::default();
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir();
        let mut submit = |cfg: &mut Settings, path: String| {
            speech.root_edit = Some(path.clone());
            speech.model_task(&ctx, cfg, ModelJob::ChangeRoot(path));
            finish_model_task(&mut speech, cfg);
        };
        submit(&mut cfg, dir.to_string_lossy().into_owned());
        assert_eq!(cfg.storage_root(), dir);
        submit(&mut cfg, String::from("relative"));
        assert_eq!(cfg.storage_root(), dir);
        assert!(speech.notice.contains("未变更"));
    }
}
