use super::{
    Purpose, Settings, State,
    config::{CUSTOM, PRESETS, Protocol, Task},
    egui::{self, ComboBox, TextEdit, Ui},
    protocol, windows,
};
use crate::syntax::settings_group;

fn profile_picker(ui: &mut Ui, profiles: &[super::Profile], id: &mut u64, inherit: bool) -> bool {
    let old = *id;
    let fallback = if inherit && old == 0 {
        "跟随默认服务"
    } else {
        "请重新选择服务"
    };
    let name = profiles
        .iter()
        .find(|p| p.id == old)
        .map_or(fallback, |p| p.name.as_str());
    ComboBox::from_id_salt("profile")
        .width(169.)
        .truncate()
        .selected_text(name)
        .show_ui(ui, |ui| {
            if inherit {
                ui.selectable_value(id, 0, "跟随默认服务");
            }
            for p in profiles {
                ui.selectable_value(id, p.id, &p.name);
            }
        });
    old != *id
}

fn model_editor(ui: &mut Ui, model: &mut String, list: Option<&Vec<String>>, hint: &str) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 88.).clamp(120., 328.);
        ui.add(
            TextEdit::singleline(model)
                .desired_width(w)
                .hint_text(hint)
                .char_limit(300),
        );
        if let Some(names) = list {
            ComboBox::from_id_salt("model-list")
                .selected_text("列表")
                .width(64.)
                .show_ui(ui, |ui| {
                    ui.set_width(310.);
                    egui::ScrollArea::vertical().max_height(210.).show_rows(
                        ui,
                        24.,
                        names.len(),
                        |ui, range| {
                            for i in range {
                                let name = &names[i];
                                if ui
                                    .add_sized(
                                        [308., 24.],
                                        egui::Button::new(name)
                                            .truncate()
                                            .selected(*model == *name),
                                    )
                                    .on_hover_text(name)
                                    .clicked()
                                {
                                    model.clone_from(name);
                                    ui.close_menu();
                                }
                            }
                        },
                    );
                });
        }
    });
}

pub(in crate::app) fn settings_ui(
    ui: &mut Ui,
    settings: &mut Settings,
    state: &mut Option<Box<State>>,
) {
    ui.horizontal(|ui| {
        ui.checkbox(&mut settings.enabled, "启用 AI 服务");
        ui.weak("手动发送 · 本地计算和补全不联网");
    });
    if !settings.enabled {
        *state = None;
        settings_group(ui, "按需启用", |ui| {
            ui.label("选中算式或文字后，从底栏或右键菜单打开 AI 助手。先预览，再决定是否发送、复制或写入。");
            ui.weak("内置 17 个在线服务预设，也可配置自定义接口。需自行提供 API Key，服务商可能按用量收费。");
            ui.weak("关闭功能将取消本次任务。已保存的服务配置和系统密钥保留。");
        });
        return;
    }
    if settings.profiles.is_empty() {
        settings.add(&PRESETS[0]);
    }
    let state = state.get_or_insert_with(Default::default);
    if settings.profile(state.selected).is_none() {
        state.select(settings.profiles[0].id);
    }
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
        for (i, label) in ["服务商管理", "模型分配", "提示词", "请求选项"]
            .iter()
            .enumerate()
        {
            if ui
                .add_sized(
                    [width, 26.],
                    egui::SelectableLabel::new(i == state.page, *label),
                )
                .clicked()
            {
                state.page = i;
            }
        }
    });
    ui.add_enabled_ui(state.job.is_none(), |ui|{
        match state.page {
            0=>state.profiles_ui(ui,settings),
            1=>state.routing(ui,settings),
            2=>state.prompts(ui,settings),
            _=>settings_group(ui,"请求方式",|ui|{
                ui.checkbox(&mut settings.stream,"流式显示结果");
                ui.horizontal(|ui|{
                    ui.label("请求超时");
                    ui.add(egui::DragValue::new(&mut settings.timeout).range(5..=300).suffix(" 秒"));
                });
                ui.weak("若服务只返回完整 JSON，可关闭流式输出。失败后由你决定是否再次发送，不自动重试或切换服务商。");
                ui.weak("只向选定的服务发送预览框内容、任务提示词和主动添加的图片。不会附带其他行、历史记录或本地文件路径。");
            }),
        }
    });
    if state.job.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("正在请求…");
            if ui.button("取消").clicked() {
                state.cancel("已取消");
            }
        });
    } else if !state.setup_notice.is_empty() && state.page == 0 {
        ui.label(&state.setup_notice);
    }
}

impl State {
    fn select(&mut self, id: u64) {
        self.selected = id;
        self.new_key.clear();
        self.confirm_delete = false;
        self.setup_notice.clear();
    }

    fn profiles_ui(&mut self, ui: &mut Ui, s: &mut Settings) {
        ui.horizontal_wrapped(|ui| {
            ui.label("当前服务");
            if profile_picker(ui, &s.profiles, &mut self.selected, false) {
                self.select(self.selected);
            }
            ui.menu_button("＋ 添加服务", |ui| {
                if ui.button("自定义 API…").clicked() {
                    self.select(s.add(&CUSTOM));
                    ui.close_menu();
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(250.)
                    .show(ui, |ui| {
                        for preset in PRESETS {
                            if ui.selectable_label(false, preset.0).clicked() {
                                self.select(s.add(preset));
                                ui.close_menu();
                            }
                        }
                    });
            });
            if self.selected == s.default_id {
                ui.strong("默认");
            } else if ui.button("设为默认").clicked() {
                s.default_id = self.selected;
            }
            if ui
                .add_enabled(s.profiles.len() > 1, egui::Button::new("移除"))
                .clicked()
            {
                self.confirm_delete = true;
            }
        });
        let Some(p) = s.profiles.iter_mut().find(|p| p.id == self.selected) else {
            return;
        };
        let id = p.id;
        if self.confirm_delete {
            let mut delete = false;
            ui.horizontal_wrapped(|ui| {
                ui.label("移除该配置及其密钥？已分配的任务需要重新选择。");
                delete = ui.button("确认移除").clicked();
                if ui.button("取消").clicked() {
                    self.confirm_delete = false;
                }
            });
            if delete {
                if p.saved
                    && let Err(e) = windows::remove(p)
                {
                    self.setup_notice = e;
                    return;
                }
                self.keys.remove(&id);
                self.models.remove(&id);
                s.profiles.retain(|p| p.id != id);
                if s.default_id == id {
                    s.default_id = s.profiles[0].id;
                }
                self.select(s.default_id);
            }
            return;
        }
        let has_key = p.saved || self.keys.contains_key(&id);
        let mut run = None;
        ui.push_id(id, |ui| {
            settings_group(ui, "接口配置", |ui| {
                egui::Grid::new("api")
                    .num_columns(2)
                    .spacing([14., 7.])
                    .show(ui, |ui| {
                        ui.label("名称");
                        ui.add(
                            TextEdit::singleline(&mut p.name)
                                .char_limit(45)
                                .desired_width(252.),
                        );
                        ui.end_row();
                        ui.label("接口协议");
                        ComboBox::from_id_salt("api-protocol")
                            .width(258.)
                            .selected_text(p.protocol.title())
                            .show_ui(ui, |ui| {
                                for proto in Protocol::ALL {
                                    ui.selectable_value(&mut p.protocol, proto, proto.title());
                                }
                            });
                        ui.end_row();
                        ui.label("基础地址");
                        if ui
                            .add_enabled(
                                !has_key,
                                TextEdit::singleline(&mut p.base)
                                    .desired_width(385.)
                                    .hint_text("https://…/v1")
                                    .char_limit(1024),
                            )
                            .on_disabled_hover_text("先清除绑定的密钥再编辑地址")
                            .changed()
                        {
                            self.models.remove(&id);
                            self.setup_notice.clear();
                        }
                        ui.end_row();
                        ui.label("API Key");
                        ui.horizontal(|ui| {
                            if has_key {
                                ui.label(if p.saved {
                                    "已存入 Windows 凭据管理器"
                                } else {
                                    "仅本次使用"
                                });
                                if ui.small_button("清除密钥").clicked() {
                                    if p.saved
                                        && let Err(e) = windows::remove(p)
                                    {
                                        self.setup_notice = e;
                                    } else {
                                        p.saved = false;
                                        self.keys.remove(&id);
                                        self.models.remove(&id);
                                        self.setup_notice.clear();
                                    }
                                }
                            } else {
                                ui.add(
                                    TextEdit::singleline(&mut self.new_key)
                                        .password(true)
                                        .desired_width(164.)
                                        .hint_text("密钥不会写入笔记")
                                        .char_limit(2500),
                                );
                                let once = ui.button("仅本次").clicked();
                                let save = ui.button("存入系统").clicked();
                                if save || once {
                                    let key = self.new_key.trim();
                                    if !protocol::valid_key(key) {
                                        self.setup_notice = "请填写有效的 API Key".into();
                                    } else if let Err(e) = protocol::base_url(&p.base) {
                                        self.setup_notice = e;
                                    } else if save && let Err(e) = windows::save(p, key) {
                                        self.setup_notice = e;
                                    } else {
                                        p.saved = save;
                                        if once {
                                            self.keys.insert(id, key.to_owned());
                                        }
                                        self.new_key.clear();
                                        self.setup_notice = "密钥已绑定到当前地址".into();
                                    }
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("默认模型");
                        model_editor(
                            ui,
                            &mut p.model,
                            self.models.get(&id),
                            "输入模型 ID 或接入点 ID",
                        );
                        ui.end_row();
                    });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("获取模型")
                        .on_hover_text("仅请求模型目录，部分平台需手填 ID")
                        .clicked()
                    {
                        run = Some(Purpose::Models);
                    }
                    if ui
                        .button("测试连接")
                        .on_hover_text("发送简短测试消息，可能产生少量费用")
                        .clicked()
                    {
                        run = Some(Purpose::Test);
                    }
                    ui.weak("请核对地域和模型 ID；配置自动保存。");
                });
            });
        });
        if let Some(purpose) = run
            && let Err(e) = self.start(ui.ctx(), s, purpose)
        {
            self.setup_notice = e;
        }
    }

    fn routing(&mut self, ui: &mut Ui, s: &mut Settings) {
        ui.weak("分别指定服务和模型。空白模型沿用所选服务的默认模型。");
        egui::Grid::new("ai-routes")
            .num_columns(3)
            .striped(true)
            .spacing([10., 5.])
            .show(ui, |ui| {
                ui.strong("功能");
                ui.strong("服务商");
                ui.strong("模型 ID");
                ui.end_row();
                for task in Task::ALL {
                    let r = s.routes.entry(task).or_default();
                    ui.label(task.label());
                    ui.push_id(task, |ui| {
                        profile_picker(ui, &s.profiles, &mut r.profile, true);
                    });
                    let id = if r.profile == 0 {
                        s.default_id
                    } else {
                        r.profile
                    };
                    let hint = s
                        .profiles
                        .iter()
                        .find(|p| p.id == id && !p.model.is_empty())
                        .map_or("默认模型", |p| p.model.as_str());
                    ui.push_id(("model", task), |ui| {
                        ui.set_width(254.);
                        model_editor(ui, &mut r.model, self.models.get(&id), hint);
                    });
                    ui.end_row();
                }
            });
    }

    fn prompts(&mut self, ui: &mut Ui, s: &mut Settings) {
        task_picker(ui, &mut self.route_task);
        settings_group(ui, "内置指令", |ui| {
            ui.label(self.route_task.instruction());
        });
        let route = s.routes.entry(self.route_task).or_default();
        ui.label("补充指令");
        ui.add(
            TextEdit::multiline(&mut route.prompt)
                .desired_width(f32::INFINITY)
                .desired_rows(5)
                .hint_text("例如：金额统一按元表示，保留中文变量名。不要填写密钥。")
                .char_limit(4096),
        );
        if ui.button("恢复默认").clicked() {
            route.prompt.clear();
        }
    }

    pub(super) fn review_ui(&mut self, ctx: &egui::Context, s: &Settings) -> Option<bool> {
        let mut open = true;
        let mut write = None;
        egui::Window::new("AI 助手")
            .open(&mut open)
            .default_width(514.)
            .min_width(355.)
            .max_height((ctx.screen_rect().height() - 95.).clamp(220., 620.))
            .vscroll(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let busy = self.job.is_some();
                let mut send = false;
                ui.add_enabled_ui(!busy, |ui| {
                    let r = &mut self.review;
                    task_picker(ui, &mut r.task);
                    match s.resolve(r.task) {
                        Ok((p, model)) => {
                            let host = protocol::base_url(&p.base)
                                .ok()
                                .and_then(|url| url.host_str().map(str::to_owned))
                                .unwrap_or_else(|| "请检查地址".into());
                            ui.add(
                                egui::Label::new(format!("{}  ·  {}  ·  {host}", p.name, model))
                                    .truncate(),
                            )
                            .on_hover_text(&p.base);
                        }
                        Err(e) => {
                            ui.colored_label(ui.visuals().warn_fg_color, e);
                        }
                    }
                    ui.add_space(4.);
                    ui.label("发送预览 · 仅下方内容、所选图片和任务指令");
                    egui::ScrollArea::vertical()
                        .id_salt("draft")
                        .max_height(115.)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut r.input)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("输入问题，或修改要发送的选区…")
                                    .char_limit(protocol::MAX_TEXT),
                            );
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button("附加图片…")
                            .on_hover_text("PNG / JPEG / WebP，最多 6 MiB，需支持图片的模型")
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("图片", &["png", "jpg", "jpeg", "webp"])
                                .pick_file()
                        {
                            r.image = Some(path);
                        }
                        if let Some(path) = &r.image {
                            ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                            if ui.small_button("移除").clicked() {
                                r.image = None;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            send = ui
                                .add_enabled(
                                    s.resolve(r.task).is_ok()
                                        && (!r.input.trim().is_empty() || r.image.is_some()),
                                    egui::Button::new(if r.output.is_empty() {
                                        "发送"
                                    } else {
                                        "重新发送"
                                    }),
                                )
                                .clicked();
                        });
                    });
                });
                if send && let Err(e) = self.start(ctx, s, Purpose::Ask) {
                    self.review.notice = e;
                }
                if self.job.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("等待服务响应…");
                        if ui.button("取消请求").clicked() {
                            self.cancel("已取消，未写入笔记");
                        }
                    });
                }
                let r = &mut self.review;
                if !r.notice.is_empty() {
                    ui.label(&r.notice);
                }
                if !r.output.is_empty() {
                    ui.separator();
                    ui.add(egui::Label::new(format!("结果  ·  {}", r.destination)).truncate());
                    egui::ScrollArea::vertical()
                        .id_salt("review")
                        .max_height(180.)
                        .stick_to_bottom(!r.completed)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&r.output).monospace())
                                    .wrap()
                                    .selectable(true),
                            );
                        });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("复制结果").clicked() {
                            ctx.copy_text(r.output.clone());
                        }
                        ui.add_enabled_ui(r.completed && !busy && r.origin.is_some(), |ui| {
                            if ui.button("插入下方").clicked() {
                                write = Some(true);
                            }
                            if ui.button("替换原文").clicked() {
                                write = Some(false);
                            }
                        });
                    });
                }
            });
        if !open {
            if self
                .job
                .as_ref()
                .is_some_and(|job| job.purpose == Purpose::Ask)
            {
                self.cancel("已取消");
            }
            self.review.open = false;
        }
        write
    }
}

fn task_picker(ui: &mut Ui, task: &mut Task) {
    ui.horizontal(|ui| {
        ui.label("功能");
        ComboBox::from_id_salt("ai-task")
            .width(156.)
            .selected_text(task.label())
            .show_ui(ui, |ui| {
                for t in Task::ALL {
                    ui.selectable_value(task, t, t.label());
                }
            });
    });
}
