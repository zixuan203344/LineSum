use super::*;
use crate::syntax::{AppearancePage, settings_group};
use Command::*;
use shortcuts::Action as Hot;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum SettingsTab {
    #[default]
    General,
    Input,
    Appearance,
    Hover,
    Speech,
    Ai,
    Help,
    About,
}

impl SettingsTab {
    const ALL: [(Self, &'static str); 8] = [
        (Self::General, "常规"),
        (Self::Input, "输入与计算"),
        (Self::Appearance, "外观"),
        (Self::Hover, "悬浮卡"),
        (Self::Speech, "语音"),
        (Self::Ai, "AI 服务"),
        (Self::Help, "帮助"),
        (Self::About, "关于"),
    ];

    fn id() -> egui::Id {
        egui::Id::new("settings-tab")
    }

    fn page_id(self) -> egui::Id {
        Self::id().with(self)
    }
}

#[path = "help.rs"]
mod help;
#[path = "history.rs"]
mod history;
use help::input_help;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum GeneralPage {
    #[default]
    Startup,
    Files,
    Shortcuts,
}

const GENERAL_PAGES: [(GeneralPage, &str); 3] = [
    (GeneralPage::Startup, "启动与窗口"),
    (GeneralPage::Files, "文件与保存"),
    (GeneralPage::Shortcuts, "快捷键"),
];

fn settings_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("facit-settings")
}

const SETTINGS_MARGIN: i8 = 14;
const SETTINGS_INSETS: f32 = 2. * SETTINGS_MARGIN as f32;

// The all-pages layout test exercises every tab at this size. Fonts with
// separate Latin and Chinese selectors is the tallest normal layout. Reserve
// both selectors even in unified mode so toggling it needs no window resize.
// Paths scroll inside a single-line field. Measure only text here: a hidden
// pass over live controls would also consume input and query Windows.
fn settings_height(ctx: &egui::Context) -> f32 {
    let style = ctx.style();
    let body = egui::TextStyle::Body.resolve(&style);
    let padding = 2. * style.spacing.button_padding.y;
    ctx.fonts(|fonts| {
        let text_height = |text: &str, font: FontId| {
            fonts
                .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
                .size()
                .y
        };
        let label = text_height("界面字体", body);
        let title = text_height("字号与行距", FontId::proportional(13.));
        let button = (label + padding).max(22.);
        let navigation = button.max(28.) + (title + padding).max(24.) + 18.;
        // Group frame + title, gaps between groups, then title/row gaps.
        let groups = 4. * (18. + title) + 3. * 9. + 9. * 5.;
        let font_page = groups
            + 3. * button.max(24.)
            + 3. * button.max(26.)
            + 30. // expression preview
            + label
            + label.max(22.);
        // Small allowance for rounding rows independently at fractional DPI.
        (SETTINGS_INSETS + navigation + font_page + 8.).ceil()
    })
}

fn settings_builder(ctx: &egui::Context) -> egui::ViewportBuilder {
    let (parent, monitor) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
    let available = monitor.map_or(egui::Vec2::INFINITY, |m| {
        (m - egui::vec2(64., 106.)).max(egui::vec2(320., 190.))
    });
    let minimum = egui::vec2(540., 420.).min(available);
    let size = egui::vec2(660., settings_height(ctx))
        .min(available)
        .max(minimum);
    let mut builder = egui::ViewportBuilder::default()
        .with_title(concat!(env!("APP_ZH"), " · 设置"))
        .with_icon(crate::app_icon())
        .with_active(true)
        .with_inner_size(size)
        .with_min_inner_size(minimum)
        .with_resizable(true);
    if let Some(parent) = parent {
        let mut pos = parent.center() - size * 0.5;
        // Keep the title bar reachable when LineSum is against an edge. For
        // secondary monitors don't assume that their origin is (0,0).
        if let Some(m) = monitor
            && egui::Rect::from_min_size(egui::Pos2::ZERO, m).contains(parent.center())
        {
            pos = pos.clamp(
                egui::pos2(0., 0.),
                (m - size - egui::vec2(16., 78.))
                    .max(egui::Vec2::ZERO)
                    .to_pos2(),
            );
        }
        builder = builder.with_position(pos);
    }
    builder
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum HelpPage {
    #[default]
    Input,
    Sections,
    Formulas,
    Accounts,
    Files,
    Desktop,
}

const APPEARANCE_PAGES: [(AppearancePage, &str); 3] = [
    (AppearancePage::Colors, "主题配色"),
    (AppearancePage::Fonts, "字体与行距"),
    (AppearancePage::RowsAndWindow, "行样式与窗口"),
];
const HELP_PAGES: [(HelpPage, &str); 6] = [
    (HelpPage::Input, "快速输入"),
    (HelpPage::Sections, "分段与查找"),
    (HelpPage::Formulas, "函数与公式"),
    (HelpPage::Accounts, "换算与核账"),
    (HelpPage::Files, "文件管理"),
    (HelpPage::Desktop, "外观与窗口"),
];

fn subpages<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &mut egui::Ui,
    id: egui::Id,
    current: &mut T,
    choices: &[(T, &str)],
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let count = choices.len() as f32;
        let width = (ui.available_width() - (count - 1.) * 4.) / count;
        let accent = ui.visuals().hyperlink_color;
        for &(page, label) in choices {
            let active = page == *current;
            let mut text = RichText::new(label).size(13.);
            if active {
                text = text.color(accent).strong();
            }
            let response = ui.add_sized([width, 24.], egui::Button::new(text).frame(false));
            if active || response.hovered() {
                let color = if active {
                    accent
                } else {
                    ui.visuals().window_stroke.color
                };
                ui.painter().hline(
                    response.rect.shrink(6.).x_range(),
                    response.rect.bottom() - 1.,
                    egui::Stroke::new(2_f32, color),
                );
            }
            if response.clicked() && !active {
                *current = page;
                ui.data_mut(|d| d.insert_temp(id, page));
            }
        }
    });
}

// Align both toolbars with the notebook frame, including at the 580 pt minimum.
fn bar_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(10, 2))
}

impl NotebookApp {
    pub(super) fn toolbar(&mut self, ctx: &egui::Context) {
        let theme = self.settings.appearance.theme();
        egui::TopBottomPanel::top("tools")
            .frame(bar_frame(ctx))
            .exact_height(39.)
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let wide = ui.available_width() >= 800.;
                    let compact = ui.available_width() < 650.;
                    let spacing = ui.spacing_mut();
                    spacing.item_spacing.x = if compact { 3. } else { 5. };
                    spacing.button_padding = egui::vec2(if compact { 5. } else { 8. }, 3.);
                    spacing.interact_size.y = 26.;
                    let angle = &mut self.settings.angle;
                    let (degrees, radians) = if wide {
                        ("角度 DEG", "弧度 RAD")
                    } else {
                        ("DEG", "RAD")
                    };
                    let label = if *angle == Angle::Degrees {
                        degrees
                    } else {
                        radians
                    };
                    if ui
                        .add_sized(
                            [if wide { 84. } else { 48. }, 26.],
                            egui::Button::new(RichText::new(label).color(theme.accent)),
                        )
                        .on_hover_text("切换角度 DEG / 弧度 RAD，重新计算三角函数")
                        .clicked()
                    {
                        *angle = if *angle == Angle::Degrees {
                            Angle::Radians
                        } else {
                            Angle::Degrees
                        };
                        self.focus_editor = true;
                    }
                    let base = &mut self.settings.radix;
                    egui::ComboBox::from_id_salt("display-base")
                        .width(if wide { 130. } else { 66. })
                        .selected_text(if wide {
                            format!("{}  {}", base.name(), base.short())
                        } else {
                            base.short().into()
                        })
                        .show_ui(ui, |ui| {
                            for r in Radix::ALL {
                                if ui
                                    .selectable_value(
                                        base,
                                        r,
                                        format!("{}    {}", r.short(), r.name()),
                                    )
                                    .clicked()
                                {
                                    self.focus_editor = true;
                                }
                            }
                        })
                        .response
                        .on_hover_text("结果显示进制。原式不变；输入时用 0x、0o、0b 前缀");
                    ui.separator();
                    ui.toggle_value(
                        &mut self.settings.live,
                        if wide { "实时计算" } else { "实时" },
                    )
                    .on_hover_text("关闭后，按 Enter 确认计算");
                    ui.toggle_value(
                        &mut self.settings.carry,
                        if wide { "换行续算" } else { "续算" },
                    )
                    .on_hover_text(
                        self.settings
                            .shortcuts
                            .hint("回车到空行时带入结果，插行续算", Hot::Carry),
                    );
                    ui.separator();
                    for (label, help, command) in [
                        (
                            "求和",
                            self.settings
                                .shortcuts
                                .hint("预览合计；直接插入并复制", Hot::Total),
                            PreviewTotal,
                        ),
                        ("金额", "中文大小写金额".to_owned(), Money),
                        (
                            "换算",
                            self.settings.shortcuts.hint("换算当前或选中行", Hot::Units),
                            Units,
                        ),
                    ] {
                        if ui
                            .add_sized(
                                [if compact { 40. } else { 48. }, 26.],
                                egui::Button::new(label),
                            )
                            .on_hover_text(help)
                            .clicked()
                        {
                            self.pending = Some(command);
                        }
                    }
                    ui.separator();
                    for name in ['X', 'Y', 'Z'] {
                        let label = name.to_string();
                        let response = ui
                            .add_sized(
                                [if compact { 24. } else { 28. }, 26.],
                                egui::Button::new(
                                    RichText::new(&label).monospace().color(theme.accent),
                                ),
                            )
                            .on_hover_ui(|ui| {
                                let value = self
                                    .book
                                    .binding_row(self.row() + 1, &label)
                                    .and_then(|i| self.book.rows[i].labels.last())
                                    .map_or("尚未赋值", String::as_str);
                                let action = match name {
                                    'X' => Hot::AssignX,
                                    'Y' => Hot::AssignY,
                                    _ => Hot::AssignZ,
                                };
                                ui.label(self.settings.shortcuts.hint(
                                    &format!("{label} = {value}\n单击插入，双击赋值"),
                                    action,
                                ));
                            });
                        if response.double_clicked() {
                            self.pending = Some(Assign(name));
                        } else if response.clicked() {
                            // Wait out the double-click interval before inserting;
                            // a second click must not change the expression first.
                            ctx.data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new("var-click"),
                                    (name, Instant::now(), self.caret),
                                )
                            });
                        }
                    }
                    let id = egui::Id::new("var-click");
                    if let Some((name, time, pos)) =
                        ctx.data(|d| d.get_temp::<(char, Instant, usize)>(id))
                    {
                        let delay = Duration::from_secs_f64(
                            ctx.options(|o| o.input_options.max_double_click_delay) + 0.01,
                        );
                        if self.caret != pos || self.pending.is_some() || time.elapsed() >= delay {
                            ctx.data_mut(|d| d.remove::<(char, Instant, usize)>(id));
                            if self.caret == pos && self.pending.is_none() {
                                self.pending = Some(Insert(name.to_string()));
                            }
                        } else {
                            ctx.request_repaint_after(delay.saturating_sub(time.elapsed()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.toggle_value(&mut self.settings.history_open, "历史")
                            .on_hover_text("查看按回车提交的计算记录");
                        let locked = self.book.locks.contains(&self.row());
                        if ui
                            .button(if locked { "解锁" } else { "锁定" })
                            .on_hover_text(
                                self.settings.shortcuts.hint("防止误删当前行", Hot::Lock),
                            )
                            .clicked()
                        {
                            self.pending = Some(Lock);
                        }
                    });
                })
            });
    }

    pub(super) fn footer(&mut self, ctx: &egui::Context) {
        let theme = self.settings.appearance.theme();
        self.constant_alert = self
            .constant_alert
            .take()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(4));
        if self
            .status
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(5))
        {
            self.status = None;
        }
        egui::TopBottomPanel::bottom("status")
            .frame(bar_frame(ctx).corner_radius(bottom_window_corners(ctx)))
            .exact_height(30.)
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().interact_size.y = 24.;
                    ui.spacing_mut().button_padding.y = 2.;
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.label(
                        RichText::new(format!(
                            "第 {} 行  /  {}",
                            self.row() + 1,
                            self.book.rows.len()
                        ))
                        .color(theme.muted),
                    );
                    ui.separator();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .toggle_value(&mut self.show_functions, "ƒx  函数速查")
                            .on_hover_text("按中英文名称搜索，点击插入函数或示例")
                            .changed()
                            && self.show_functions
                        {
                            ctx.data_mut(|d| d.insert_temp(function_search_id(), true));
                            self.candidates.clear();
                        }
                        ui.separator();
                        if self.settings.ai.enabled {
                            if ui
                                .button("AI 助手")
                                .on_hover_text("预览选区或当前行，确认发送后才会联网")
                                .clicked()
                            {
                                self.open_ai();
                            }
                            ui.separator();
                        }
                        if self.settings.speech.enabled {
                            let hint = self
                                .settings
                                .shortcuts
                                .hint("开始 / 停止语音输入", Hot::Speech);
                            if self.speech.footer(ui, &hint) {
                                self.toggle_speech(ctx);
                            }
                            ui.separator();
                        }
                        let message = if let Some((name, _)) = &self.constant_alert {
                            format!("「{name}」是常量，请更换变量名")
                        } else if let Some(preview) = &self.preview {
                            format!("光标前  =  {preview}")
                        } else if let Some((msg, at)) = &self.status {
                            ctx.request_repaint_after(
                                Duration::from_secs(5).saturating_sub(at.elapsed()),
                            );
                            msg.clone()
                        } else if self.book.rows[self.row()].rounded_to_zero() {
                            "非零结果低于当前显示精度，请增加小数位数".into()
                        } else if !self.settings.live {
                            "手动计算  ·  Enter 确认".into()
                        } else if self.dirty.is_some() {
                            "编辑中…".into()
                        } else {
                            self.settings.shortcuts.hint(
                                &format!("自动保存至 {}  ·  补全", self.sheet_title()),
                                Hot::Complete,
                            )
                        };
                        let text = RichText::new(&message);
                        let text = if let Some((_, at)) = &self.constant_alert {
                            flash_warning(ui, text, at.elapsed())
                        } else if self.status.is_some() || self.preview.is_some() {
                            text.color(theme.accent)
                        } else {
                            text.color(theme.muted)
                        };
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(text).truncate())
                                .on_hover_text(message);
                        });
                    });
                })
            });
    }

    pub(super) fn open_hover_settings(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(SettingsTab::id(), SettingsTab::Hover));
        self.open_settings(ctx);
    }

    pub(super) fn open_update_settings(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(SettingsTab::id(), SettingsTab::About));
        self.open_settings(ctx);
    }

    pub(crate) fn files_shown(&self) -> bool {
        self.files.is_shown()
    }

    pub(crate) fn open_settings(&mut self, ctx: &egui::Context) {
        if self.show_settings && !ctx.embed_viewports() {
            let id = settings_viewport_id();
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
        }
        self.show_settings = true;
        self.candidates.clear();
        ctx.request_repaint();
    }

    pub(super) fn font_wheel(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let visible = ctx.data(|d| {
            matches!(d.get_temp(SettingsTab::id()), Some(SettingsTab::Appearance))
                && matches!(
                    d.get_temp(SettingsTab::Appearance.page_id()),
                    Some(AppearancePage::Fonts)
                )
        });
        if visible && self.settings.appearance.font_wheel(ctx, raw) {
            self.galley = None;
        }
    }

    fn settings_window(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<egui::scroll_area::ScrollAreaOutput<()>> {
        // A stable builder lets the OS retain the user's size and position
        // even when the main window is moved, docked, or maximized.
        let builder = self
            .settings_viewport
            .get_or_insert_with(|| settings_builder(ctx))
            .clone()
            .with_window_level(if self.settings.pin {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            });
        let fitted_height = builder.inner_size.unwrap().y - SETTINGS_INSETS;
        let previous = self.settings.appearance.clone();
        let was_grouping = self.settings.grouping;
        let id = settings_viewport_id();
        let page = ctx.show_viewport_immediate(id, builder, |ctx, class| {
            if class == egui::ViewportClass::Embedded {
                // Fallback for integrations that do not support OS windows.
                let screen = ctx.screen_rect();
                let size = egui::vec2(
                    (screen.width() - 88.).clamp(472., 608.),
                    (screen.height() - 82.).min(fitted_height).max(190.),
                );
                let mut open = true;
                let page = egui::Window::new("设置")
                    .open(&mut open)
                    .collapsible(false)
                    .default_pos(screen.center() - size * 0.5 - egui::vec2(0., 16.))
                    .fixed_size(size)
                    .show(ctx, |ui| {
                        ui.set_width(size.x);
                        ui.set_height(size.y);
                        self.settings_content(ui)
                    })
                    .and_then(|window| window.inner);
                self.show_settings &= open;
                return page;
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                self.show_settings = false;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return None;
            }
            let escape_free = !self.shortcut_editor.recording()
                && !ctx.memory(|m| m.any_popup_open() || m.focused().is_some());
            self.shortcut_editor
                .capture(ctx, &mut self.settings.shortcuts, &self.settings.desktop);
            let panel = egui::CentralPanel::default()
                .frame(
                    egui::Frame::central_panel(&ctx.style())
                        .inner_margin(egui::Margin::same(SETTINGS_MARGIN)),
                )
                .show(ctx, |ui| self.settings_content(ui));
            // Give active text fields, drop-downs and popups first use of Esc.
            if escape_free && self.settings.shortcuts.close_settings(ctx) {
                self.show_settings = false;
            }
            Some(panel.inner)
        });
        if was_grouping != self.settings.grouping {
            ctx.request_repaint();
        }
        // Apply shared fonts only after the child has finished using this
        // frame's font atlas, otherwise the parent can draw stale glyphs.
        if !previous.fonts.same_fonts(&self.settings.appearance.fonts) {
            self.settings.appearance.fonts.apply(ctx, &previous.fonts);
            self.formulas = Default::default();
        }
        if previous != self.settings.appearance {
            self.galley = None;
            ctx.request_repaint();
        }
        if !self.show_settings {
            self.shortcut_editor.reset();
            self.settings_viewport = None;
            ctx.request_repaint();
        }
        page
    }

    fn settings_content(&mut self, ui: &mut egui::Ui) -> egui::scroll_area::ScrollAreaOutput<()> {
        let ctx = &ui.ctx().clone();
        self.speech.storage_prompt(ctx, &mut self.settings.speech);
        let mut tab = ctx
            .data(|d| d.get_temp::<SettingsTab>(SettingsTab::id()))
            .unwrap_or_default();
        let mut appearance = ctx
            .data(|d| d.get_temp(SettingsTab::Appearance.page_id()))
            .unwrap_or_default();
        let mut help = ctx
            .data(|d| d.get_temp(SettingsTab::Help.page_id()))
            .unwrap_or_default();
        let mut general = ctx
            .data(|d| d.get_temp(SettingsTab::General.page_id()))
            .unwrap_or_default();
        // Keep the tab strip stationary while scrolling long pages or opening
        // a section such as the custom syntax colors.
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let count = SettingsTab::ALL.len() as f32;
            let available = ui.available_width() - (count - 1.) * 4.;
            let input_width = (available / count).max(90.);
            let other_width = (available - input_width) / (count - 1.);
            ui.spacing_mut().button_padding.x = 4.;
            for (page, label) in SettingsTab::ALL {
                let width = if page == SettingsTab::Input {
                    input_width
                } else {
                    other_width
                };
                if ui
                    .add_sized([width, 28.], egui::SelectableLabel::new(tab == page, label))
                    .clicked()
                {
                    tab = page;
                    ctx.data_mut(|d| d.insert_temp(SettingsTab::id(), tab));
                }
            }
        });
        ui.separator();
        let id = tab.page_id();
        let scroll_id = match tab {
            SettingsTab::General => {
                subpages(ui, id, &mut general, &GENERAL_PAGES);
                id.with(general)
            }
            SettingsTab::Appearance => {
                subpages(ui, id, &mut appearance, &APPEARANCE_PAGES);
                id.with(appearance)
            }
            SettingsTab::Help => {
                subpages(ui, id, &mut help, &HELP_PAGES);
                id.with(help)
            }
            _ => id,
        };
        if tab != SettingsTab::Speech
            && (tab != SettingsTab::General || general != GeneralPage::Shortcuts)
        {
            self.shortcut_editor.reset();
        }
        let scroll = egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, false]);
        scroll.show(ui, |ui| {
            let s = &mut self.settings;
            ui.spacing_mut().item_spacing.y = 9.;
            ui.spacing_mut().interact_size.y = 22.;
            match tab {
                SettingsTab::Input => {
                    settings_group(ui, "计算方式", |ui| {
                        ui.columns(2, |col| {
                            col[0]
                                .checkbox(&mut s.live, "实时计算")
                                .on_hover_text("关闭后，按 Enter 提交计算");
                            col[1]
                                .checkbox(&mut s.carry, "换行续算")
                                .on_hover_text("提交到空行时带入结果");
                        });
                    });
                    settings_group(ui, "输入辅助", |ui| {
                        ui.columns(2, |col| {
                            col[0].checkbox(&mut s.autocomplete, "自动补全");
                            col[1].checkbox(&mut s.smart_paste, "粘贴文字转标签");
                        });
                        ui.weak(s.shortcuts.hint("输入「2 海里转」只列出可换算的长度单位。手动补全",Hot::Complete));
                    });
                    settings_group(ui, "自动格式", |ui| {
                        ui.columns(2, |col| {
                            col[0].checkbox(&mut s.spacing, "运算符自动空格");
                            col[1].checkbox(&mut s.grouping, "显示千分位")
                                .on_hover_text("在已计算成功的算式中显示或隐藏千分位逗号，不改动原文和结果区。");
                            col[0].checkbox(&mut s.wrap_expressions, "自动换行")
                                .on_hover_text("长算式按输入区宽度折行并缩进，不改变原文、行号或结果");
                        });
                    });
                }
                SettingsTab::Appearance => {
                    s.appearance.settings_ui(ui, appearance, &mut s.opacity);
                }
                SettingsTab::Hover => {
                    s.hover.settings_ui(ui);
                }
                SettingsTab::General => self.general_settings(ui, general),
                SettingsTab::Speech => {
                    self.speech.settings_ui(ui,&mut s.speech, |ui| {
                        self.shortcut_editor.speech_ui(ui,&mut s.shortcuts,&s.desktop);
                    });
                }
                SettingsTab::Ai => ai::settings_ui(ui, &mut s.ai, &mut self.ai),
                SettingsTab::Help => input_help(ui, help, &s.shortcuts),
                SettingsTab::About => about(ui, &mut self.updater),
            }
        })
    }

    fn general_settings(&mut self, ui: &mut egui::Ui, general: GeneralPage) {
        let s = &mut self.settings;
        let ctx = ui.ctx().clone();
        match general {
            GeneralPage::Files => self.files.settings_ui(ui, &self.document_path),
            GeneralPage::Startup => {
                settings_group(ui, "启动", |ui| {
                    ui.columns(2, |col| {
                        self.startup.settings_ui(&mut col[0], &mut s.silent_start);
                        col[1]
                            .checkbox(&mut s.update_on_start, "启动时自动检查更新")
                            .on_hover_text("启动时在后台检查新版本。也可在「关于」中手动检查。");
                    });
                });
                settings_group(ui, "窗口行为", |ui| {
                    ui.columns(2, |col| {
                        col[0].checkbox(&mut s.pin, "窗口置顶");
                        col[1].add_enabled(
                            cfg!(windows),
                            egui::Checkbox::new(&mut s.desktop.edge, "贴边且失去焦点时收起"),
                        );
                    });
                    ui.weak("贴边收起后，将鼠标移入屏幕边条即可恢复窗口。");
                });
                settings_group(ui, "关闭与最小化", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("关闭主窗口时");
                        ui.radio_value(&mut s.close_minimizes, false, "退出程序");
                        ui.radio_value(&mut s.close_minimizes, true, "最小化，不退出程序");
                    });
                    ui.weak("适用于主窗口的关闭按钮和 Alt+F4。关闭设置窗口只会返回主窗口。");
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled(
                            cfg!(windows),
                            egui::Checkbox::new(&mut s.desktop.tray, "最小化到系统托盘"),
                        );
                        ui.weak(if !cfg!(windows) {
                            "系统托盘仅适用于 Windows。"
                        } else if s.desktop.tray {
                            "仅留托盘图标，单击恢复，右键打开菜单。"
                        } else {
                            "保留任务栏按钮，托盘图标始终显示。"
                        });
                    });
                });
                settings_group(ui, "退出程序", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(concat!("退出 ", env!("APP_ZH"))).clicked() {
                            self.quit_requested = true;
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Close,
                            );
                        }
                        ui.weak(s.shortcuts.hint("在主窗口保存并退出", Hot::Quit));
                    });
                });
            }
            GeneralPage::Shortcuts => {
                let before = s.desktop;
                self.desktop.hotkey_ui(ui, &mut s.desktop);
                self.shortcut_editor
                    .ui(ui, &mut s.shortcuts, &mut s.desktop, before);
            }
        }
    }

    pub(super) fn dismiss_tool(&mut self, ctx: &egui::Context) {
        if self.ime
            || !self.candidates.is_empty()
            || !ctx.input(|i| {
                i.focused
                    && i.key_pressed(Key::Escape)
                    && !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
            })
            || ctx.memory(|m| m.any_popup_open())
        {
            return;
        }
        let Some(top) = ctx.top_layer_id() else {
            return;
        };
        // Close only the front tool. Popups, IME and search own their own Esc.
        if self.show_functions && top.id == egui::Id::new("函数速查") {
            self.show_functions = false;
        } else if self.show_units && top.id == egui::Id::new("单位换算") {
            self.show_units = false;
        } else if self.money.is_open() && top.id == egui::Id::new("金额转换") {
            self.money.close();
        } else if self.sum_preview.is_some() && top.id == egui::Id::new("求和") {
            self.sum_preview = None;
        } else {
            return;
        }
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        self.focus_editor = true;
        ctx.request_repaint();
    }

    fn sum_window(&mut self, ctx: &egui::Context) {
        let Some(preview) = &self.sum_preview else {
            return;
        };
        let mut open = true;
        let mut copied = false;
        egui::Window::new("求和")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(350.);
                ui.weak("合计每行最后一个结果，跳过已有的合计行");
                ui.add_space(5.);
                match preview {
                    Ok(total) => {
                        ui.add(
                            egui::Label::new(
                                RichText::new(total)
                                    .size(21.)
                                    .color(ui.visuals().hyperlink_color),
                            )
                            .truncate(),
                        )
                        .on_hover_text(total);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("插入并复制").clicked() {
                                self.pending = Some(Total);
                            }
                            if ui.button("仅复制").clicked() {
                                ctx.copy_text(remove_thousands_separators(total));
                                copied = true;
                            }
                            let key = self.settings.shortcuts.label(Hot::Close);
                            if !key.is_empty() {
                                ui.weak(format!("{key} 关闭"));
                            }
                        });
                    }
                    Err(message) => {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                }
            });
        if copied {
            self.set_status("已复制合计");
        }
        if !open || copied || matches!(self.pending, Some(Total)) {
            self.sum_preview = None;
            self.focus_editor = true;
        }
    }

    pub(super) fn windows(&mut self, ctx: &egui::Context) {
        self.sum_window(ctx);
        self.money.show(ctx);
        if self.show_settings {
            let _ = self.settings_window(ctx);
        }
        if self.show_units {
            egui::Window::new("单位换算")
                .default_width(380.)
                .open(&mut self.show_units)
                .resizable(false)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.set_width(380.);
                    ui.label("保留原式，向所选行追加换算步骤");
                    let (from, to) = &mut self.conversion;
                    ui.horizontal(|ui| {
                        ui.label("原单位");
                        if unit_combo(ui, "from", from, |u| u.default_target().is_some())
                            && (!from.compatible(*to) || from == to)
                        {
                            *to = from.default_target().unwrap_or(*to);
                        }
                        if ui.add_sized([98., 26.], egui::Button::new("互换方向")).clicked() {
                            std::mem::swap(from, to);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("换算为");
                        unit_combo(ui, "to", to, |u| from.compatible(u) && *from != u);
                        if ui.add_sized([98., 26.], egui::Button::new("换算")).clicked() {
                            self.pending = Some(Convert(*from, *to));
                        }
                    });
                    ui.separator();
                    ui.weak("人民币快捷换算");
                    ui.columns(2, |cols| {
                        for (i, ui) in cols.iter_mut().enumerate() {
                            ui.weak(if i == 0 {
                                "从元换出"
                            } else {
                                "折算为元"
                            });
                            for unit in [Unit::QianYuan, Unit::WanYuan, Unit::YiYuan] {
                                let (from, to) = if i == 0 {
                                    (Unit::Yuan, unit)
                                } else {
                                    (unit, Unit::Yuan)
                                };
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 26.],
                                        egui::Button::new(format!("{}  →  {}", from.label_zh(), to.label_zh())),
                                    )
                                    .clicked()
                                {
                                    self.pending = Some(Convert(from, to));
                                }
                            }
                        }
                    });
                    ui.separator();
                    ui.weak("原单位仅用于无单位数值。有单位的行按实际单位换算，跳过锁定、目标相同或不兼容的行。");
                });
        }
        if self.show_functions {
            egui::Window::new("函数速查")
                .open(&mut self.show_functions)
                .default_width(430.)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(430.);
                    let changed = function_search(ui, &mut self.function_filter);
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        ui.spacing_mut().button_padding.x = 5.;
                        ui.set_height(28.);
                        ui.add_sized([36., 28.], egui::Label::new(RichText::new("常量").weak()));
                        for item in crate::engine::CONSTANTS {
                            let width = if item.label.len() > 3 { 48. } else { 38. };
                            if ui
                                .add_sized([width, 28.], egui::Button::new(item.label))
                                .on_hover_ui(|ui| {
                                    ui.strong(item.description);
                                    ui.monospace(format!("{} ≈ {}", item.label, item.value));
                                })
                                .clicked()
                            {
                                self.pending = Some(Insert(item.names[0].into()));
                            }
                        }
                    });
                    ui.weak("点名称插入函数或包裹选区，点右侧插入示例。");
                    ui.separator();
                    let filter = self.function_filter.trim().to_ascii_lowercase();
                    let mut list = egui::ScrollArea::vertical()
                        .max_height((ctx.screen_rect().height() - 225.).clamp(102., 376.))
                        .id_salt("functions-list");
                    if changed {
                        list = list.vertical_scroll_offset(0.);
                    }
                    list.show(ui, |ui| {
                        let mut found = false;
                        for &(en, zh, example) in crate::engine::catalog()
                            .filter(|(en, zh, _)| en.contains(&filter) || zh.contains(&filter))
                        {
                            found = true;
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        [86., 26.],
                                        egui::Button::new(RichText::new(en).monospace()),
                                    )
                                    .clicked()
                                {
                                    self.pending = Some(Function(en));
                                }
                                if ui.selectable_label(false, zh).clicked() {
                                    self.pending = Some(Function(zh));
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_sized(
                                                [150., 26.],
                                                egui::Button::new(
                                                    RichText::new(example).monospace(),
                                                ),
                                            )
                                            .clicked()
                                        {
                                            self.pending = Some(Insert(example.into()));
                                        }
                                    },
                                );
                            });
                        }
                        if !found {
                            ui.weak("没有匹配的函数");
                        }
                    });
                });
            if matches!(self.pending, Some(Insert(_) | Function(_))) {
                self.show_functions = false;
            }
        }
    }
}

// Three background pulses, not continuous animation. Keep the warning legible
// even between flashes and schedule only the next transition.
fn flash_warning(ui: &egui::Ui, text: RichText, elapsed: Duration) -> RichText {
    let phase = elapsed.as_millis() / 260;
    let error = ui.visuals().error_fg_color;
    let text = text.strong().color(error);
    let next = if phase < 6 {
        Duration::from_millis((phase as u64 + 1) * 260)
    } else {
        Duration::from_secs(4)
    };
    ui.ctx().request_repaint_after(next.saturating_sub(elapsed));
    if phase < 6 && phase.is_multiple_of(2) {
        text.background_color(ui.visuals().panel_fill.lerp_to_gamma(error, 0.20))
    } else {
        text
    }
}

fn function_search_id() -> egui::Id {
    egui::Id::new("function-search")
}

fn function_search(ui: &mut egui::Ui, filter: &mut String) -> bool {
    let id = function_search_id();
    // The first window pass is for sizing only and discards input focus.
    let opening = ui.is_visible() && ui.data_mut(|d| d.remove_temp::<bool>(id)).unwrap_or(false);
    let focused = opening || ui.memory(|m| m.has_focus(id));
    let accent = ui.visuals().hyperlink_color;
    let fill = ui.visuals().window_fill.lerp_to_gamma(accent, 0.07);
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(
            1.5_f32,
            if focused {
                accent
            } else {
                accent.lerp_to_gamma(fill, 0.32)
            },
        ))
        .corner_radius(7.)
        .inner_margin(egui::Margin::symmetric(9, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(26.);
                let (icon, _) = ui.allocate_exact_size(egui::vec2(17., 18.), egui::Sense::hover());
                let center = icon.center() - egui::vec2(2., 2.);
                let stroke = egui::Stroke::new(1.7_f32, accent);
                ui.painter().circle_stroke(center, 5.2, stroke);
                ui.painter().line_segment(
                    [center + egui::vec2(3.7, 3.7), center + egui::vec2(8., 8.)],
                    stroke,
                );
                let label = ui.label(RichText::new("搜索").strong().color(accent));
                let clear_width = 46.;
                let width = ui.available_width() - clear_width - ui.spacing().item_spacing.x;
                let input = ui
                    .add_sized(
                        [width, 26.],
                        egui::TextEdit::singleline(filter)
                            .id(id)
                            .frame(false)
                            .desired_width(width)
                            .hint_text("输入函数名，如 sin、正弦、进制")
                            .vertical_align(egui::Align::Center),
                    )
                    .labelled_by(label.id);
                let icon_clicked = ui
                    .interact(
                        icon.union(label.rect),
                        id.with("icon"),
                        egui::Sense::click(),
                    )
                    .clicked();
                if opening || icon_clicked {
                    input.request_focus();
                }
                if !filter.is_empty()
                    && ui
                        .add_sized([clear_width, 25.], egui::Button::new("清空"))
                        .clicked()
                {
                    filter.clear();
                    input.request_focus();
                    return true;
                }
                input.changed()
            })
            .inner
        })
        .inner
}

fn about(ui: &mut egui::Ui, updater: &mut crate::update::Updater) {
    let accent = ui.visuals().hyperlink_color;
    let texture = crate::chrome::brand(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.image((texture.id(), egui::vec2(64., 64.)));
        ui.label(RichText::new(crate::DISPLAY_NAME).size(25.).strong());
        ui.weak("即时计算器");
    });
    settings_group(ui, "项目信息", |ui| {
        egui::Grid::new("about-information")
            .spacing(egui::vec2(28., 10.))
            .show(ui, |ui| {
                ui.weak("版本号");
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .strong()
                        .color(accent),
                );
                ui.end_row();
                ui.weak("作者");
                ui.label(env!("CARGO_PKG_AUTHORS"));
                ui.end_row();
                ui.weak("GitHub");
                let url = env!("CARGO_PKG_REPOSITORY");
                ui.hyperlink_to(url, url)
                    .on_hover_text("在默认浏览器中打开项目仓库");
                ui.end_row();
                ui.weak("许可证");
                ui.label(env!("CARGO_PKG_LICENSE"));
                ui.end_row();
            });
    });
    settings_group(ui, "版本更新", |ui| updater.about_ui(ui));
    ui.vertical_centered(|ui| {
        ui.hyperlink_to(
            "基于 mangefox/Facit 项目深度重构",
            "https://github.com/mangefox/facit",
        )
        .on_hover_text("在浏览器中打开原项目");
    });
}

fn unit_combo(
    ui: &mut egui::Ui,
    id: &str,
    selection: &mut Unit,
    accept: impl Fn(Unit) -> bool,
) -> bool {
    let label = |unit: Unit| {
        if unit.label_zh() == unit.symbol() {
            unit.symbol().to_owned()
        } else {
            format!("{}   {}", unit.label_zh(), unit.symbol())
        }
    };
    let before = *selection;
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*selection))
        .width(220.)
        .show_ui(ui, |ui| {
            let mut group = None;
            for &unit in Unit::ALL {
                if !accept(unit) {
                    continue;
                }
                if group != Some(unit.family()) {
                    if group.is_some() {
                        ui.separator();
                    }
                    group = Some(unit.family());
                }
                ui.selectable_value(selection, unit, label(unit));
            }
        });
    *selection != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn silent_start_is_next_to_sign_in_and_independent_of_normal_minimize() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = NotebookApp {
            settings: serde_json::from_str("{}").unwrap(),
            ..Default::default()
        };
        assert!(!app.settings.silent_start);
        let render = |app: &mut NotebookApp, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(472.);
                        app.general_settings(ui, GeneralPage::Startup);
                    });
                },
            )
        };
        let _ = render(&mut app, vec![]);
        let output = render(&mut app, vec![]);
        let label = |name| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let sign_in = label("开机自启动");
        let pos = label("静默启动");
        assert!(pos.x > sign_in.x && (sign_in.y - pos.y).abs() <= 1.);
        for pressed in [true, false] {
            let _ = render(
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let json = serde_json::to_string(&app.settings).unwrap();
        let saved: Settings = serde_json::from_str(&json).unwrap();
        assert!(saved.silent_start);
        assert!(!saved.desktop.tray);
    }

    #[test]
    fn right_numbers_default_on_for_legacy_settings_and_follow_checkbox() {
        struct Storage(String);
        impl eframe::Storage for Storage {
            fn get_string(&self, _: &str) -> Option<String> {
                Some(self.0.clone())
            }
            fn set_string(&mut self, _: &str, value: String) {
                self.0 = value;
            }
            fn flush(&mut self) {}
        }

        // The line-number option must work independently of syntax highlighting.
        let mut storage = Storage("(appearance:(enabled:false,font_size:17))".into());
        let mut settings: Settings = eframe::get_value(&storage, eframe::APP_KEY).unwrap();
        assert!(settings.appearance.show_right_numbers);
        assert_eq!(settings.appearance.font_size(), 17.);

        let ctx = egui::Context::default();
        let render = |settings: &mut Settings, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(472.);
                        settings.appearance.settings_ui(
                            ui,
                            AppearancePage::Colors,
                            &mut settings.opacity,
                        );
                    });
                },
            )
        };
        let _ = render(&mut settings, vec![]);
        let frame = render(&mut settings, vec![]);
        let pos = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "右侧行号" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("右侧行号 checkbox is visible");
        for expected in [false, true] {
            for pressed in [true, false] {
                let _ = render(
                    &mut settings,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(settings.appearance.show_right_numbers, expected);
            eframe::set_value(&mut storage, eframe::APP_KEY, &settings);
            settings = eframe::get_value(&storage, eframe::APP_KEY).unwrap();
            assert_eq!(settings.appearance.show_right_numbers, expected);
        }
    }

    fn native_renderer(ctx: &egui::Context) -> std::rc::Rc<std::cell::Cell<bool>> {
        ctx.set_embed_viewports(false);
        let closing = std::rc::Rc::new(std::cell::Cell::new(false));
        let close = closing.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            assert_eq!(id, settings_viewport_id());
            assert_eq!(viewport.ids.parent, egui::ViewportId::ROOT);
            assert_eq!(viewport.builder.resizable, Some(true));
            let size = viewport.builder.inner_size.unwrap();
            assert!(size.x > 580. && size.y > 400.);
            let mut child = egui::RawInput {
                viewport_id: id,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let child_info = child.viewports.entry(id).or_default();
            child_info.parent = Some(egui::ViewportId::ROOT);
            if close.get() {
                child_info.events.push(egui::ViewportEvent::Close);
            }
            let _ = ctx.run(child, |c| (viewport.viewport_ui_cb)(c));
        });
        closing
    }

    #[test]
    fn independent_settings_resize_and_close_without_closing_the_main_window() {
        let ctx = egui::Context::default();
        let closing = native_renderer(&ctx);
        let mut app = NotebookApp::default();
        app.open_settings(&ctx);
        ctx.data_mut(|d| {
            d.insert_temp(SettingsTab::id(), SettingsTab::Appearance);
            d.insert_temp(SettingsTab::Appearance.page_id(), AppearancePage::Fonts);
        });
        for end in [false, false, true] {
            closing.set(end);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(580., 400.),
                )),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                let page = app.settings_window(ctx);
                assert_eq!(ctx.viewport_id(), egui::ViewportId::ROOT);
                if !end {
                    let page = page.unwrap();
                    assert!(page.content_size.y <= page.inner_rect.height() + 1.);
                    assert!(page.content_size.x <= page.inner_rect.width() + 1.);
                }
            });
            assert_eq!(app.show_settings, !end);
            assert!(
                !out.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .contains(&egui::ViewportCommand::Close)
            );
        }
    }

    #[test]
    fn settings_pages_fit_and_keep_their_size_at_minimum_window_size() {
        check_pages(egui::vec2(580., 400.), false, false);
    }

    #[test]
    fn settings_pages_fit_without_scrolling_at_default_window_size() {
        check_pages(egui::vec2(980., 680.), true, false);
    }

    #[test]
    fn independent_settings_fit_the_tallest_page_on_every_tab() {
        check_pages(egui::vec2(580., 400.), true, true);
    }

    #[test]
    fn list_button_toggles_the_sidebar_and_fits_left_of_import_at_minimum_width() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = NotebookApp::default();
        let render = |app: &mut NotebookApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(580., 400.),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                let appearance = &app.settings.appearance;
                crate::shadow::begin_window(ctx, &appearance.shadow, appearance.theme());
                let (_, action) = show_title_bar(ctx, app);
                assert!(action.is_none());
            })
        };
        let _ = render(&mut app, vec![]);
        let frame = render(&mut app, vec![]);
        let text_rect = |label: &str| {
            frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing title control: {label}"))
        };
        let mut right = 0.;
        for label in [
            env!("APP_ZH"),
            "−",
            "+",
            "列表",
            "大纲",
            "导入",
            "导出",
            "设置",
            "置顶",
        ] {
            let rect = text_rect(label);
            assert!(
                rect.left() > right && rect.right() < 580. - 10. - 3. * 46.,
                "{label}: {rect:?}"
            );
            right = rect.right();
        }
        assert!((text_rect("设置").center().y - text_rect("置顶").center().y).abs() < 1.);
        let pos = text_rect("列表").center();
        let initial = app.files_shown();
        for shown in [!initial, initial] {
            for pressed in [true, false] {
                let _ = render(
                    &mut app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(app.files_shown(), shown);
            assert!(app.pending.is_none());
        }
    }

    #[test]
    fn update_notification_opens_about_even_when_settings_are_already_visible() {
        let ctx = egui::Context::default();
        let mut app = NotebookApp::default();
        app.open_hover_settings(&ctx);
        app.open_update_settings(&ctx);
        assert!(app.show_settings);
        assert!(matches!(
            ctx.data(|d| d.get_temp(SettingsTab::id())),
            Some(SettingsTab::About)
        ));
    }

    #[test]
    fn settings_respect_small_secondary_monitors() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.monitor_size = Some(egui::vec2(720., 480.));
        viewport.outer_rect = Some(egui::Rect::from_min_size(
            egui::pos2(-650., 20.),
            egui::vec2(580., 400.),
        ));
        let _ = ctx.run(input, |ctx| {
            let builder = settings_builder(ctx);
            let size = builder.inner_size.unwrap();
            assert!(size.y <= 480. - 106.);
            assert!(builder.min_inner_size.unwrap().y <= size.y);
            assert!(builder.position.unwrap().x + size.x < 0.);
        });
    }

    fn check_pages(size: egui::Vec2, no_scroll: bool, native: bool) {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        if native {
            native_renderer(&ctx);
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut app = NotebookApp {
            // Even a long file name and path stay in single-line controls.
            document_path: PathBuf::from("月度明细/".repeat(200))
                .join(format!("{}.txt", "账单".repeat(50))),
            ..Default::default()
        };
        // The mixed route shows both model storage and online service controls.
        if native {
            app.settings.speech = serde_json::from_value(serde_json::json!({
                "route": "LocalFirst", "model_root": "语音识别模型/".repeat(100)
            }))
            .unwrap();
        }
        app.open_hover_settings(&ctx);
        assert!(app.show_settings);
        assert!(matches!(
            ctx.data(|d| d.get_temp(SettingsTab::id())),
            Some(SettingsTab::Hover)
        ));

        let mut previous = None;
        let mut smallest_gap = f32::INFINITY;
        let mut check = |tab, label: &str| {
            ctx.data_mut(|d| d.insert_temp(SettingsTab::id(), tab));
            // The first frame gives egui the dimensions of the window and grid.
            let mut bounds = None;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    app.toolbar(ctx);
                    app.footer(ctx);
                    let page = app.settings_window(ctx).unwrap();
                    bounds = Some((page.content_size, page.inner_rect.size()));
                });
            }
            if no_scroll {
                let (content, viewport) = bounds.unwrap();
                smallest_gap = smallest_gap.min(viewport.y - content.y);
                assert!(
                    content.y <= viewport.y + 1. && content.x <= viewport.x + 1.,
                    "{label}: content {content:?} does not fit {viewport:?}"
                );
            }
            let current = if native {
                app.settings_viewport.as_ref().unwrap().inner_size.unwrap()
            } else {
                let rect = ctx.memory(|m| m.area_rect(egui::Id::new("设置"))).unwrap();
                assert!(screen.contains_rect(rect), "{label}: {rect:?}");
                rect.size()
            };
            if let Some(size) = previous.replace(current) {
                assert!(
                    (size - current).abs().max_elem() < 0.5,
                    "{label}: {current:?}"
                );
            }
        };
        for (tab, label) in SettingsTab::ALL {
            match tab {
                SettingsTab::General => {
                    for (page, title) in GENERAL_PAGES {
                        ctx.data_mut(|d| d.insert_temp(tab.page_id(), page));
                        check(tab, title);
                    }
                }
                SettingsTab::Appearance => {
                    for (page, title) in APPEARANCE_PAGES {
                        ctx.data_mut(|d| d.insert_temp(tab.page_id(), page));
                        check(tab, title);
                    }
                }
                SettingsTab::Help => {
                    for (page, title) in HELP_PAGES {
                        ctx.data_mut(|d| d.insert_temp(tab.page_id(), page));
                        check(tab, title);
                    }
                }
                _ => check(tab, label),
            }
        }
        if no_scroll {
            assert!(smallest_gap <= 16., "unused height: {smallest_gap}");
            assert!(
                app.settings_viewport
                    .as_ref()
                    .unwrap()
                    .inner_size
                    .unwrap()
                    .y
                    < 600.
            );
        }
        for bar in ["tools", "status"] {
            let panel = egui::panel::PanelState::load(&ctx, egui::Id::new(bar)).unwrap();
            assert!(screen.contains_rect(panel.rect), "{bar}: {:?}", panel.rect);
        }
    }
}
