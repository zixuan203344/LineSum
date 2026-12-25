use crate::{
    chrome::*,
    desktop::{Desktop, DesktopSettings},
    editor,
    engine::{Angle, Radix, Unit, remove_thousands_separators},
    finance::{HoverSettings, MoneyDialog},
    notebook::{Notebook, literal},
    syntax::{self, Appearance, Suggestion},
};
use eframe::egui::{
    self, Color32, Event, FontId, Key, Modifiers, RichText,
    text::{CCursor, CCursorRange},
};
use serde::{Deserialize, Serialize};
use std::{
    ops::Range,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

mod actions;
mod ai;
mod datetime;
mod duplicate;
mod files;
mod grouping;
mod groups;
mod outline;
mod panels;
mod row_click;
mod search;
pub(crate) mod shortcuts;
mod sidebars;
#[cfg(test)]
mod tests;
mod view;

const STARTER: &str = "# 行算  ·  即时计算\n\n[月度账单]\n单价 = 128 元\n数量 = 35\n销售额 = 单价 × 数量\n销售额 转 万元   // 更换显示单位\n\n[分步计算]\n3500 × 12 = + 8000 = × 0.9\n开方(144) + 绝对值(-8)\n\n[行程]\n路程 = 500 公里\n用时 = 2 小时\n路程 / 用时 转 米/秒\n\n";
const DEBOUNCE: Duration = Duration::from_millis(450);

fn editor_id() -> egui::Id {
    egui::Id::new("facit-notebook")
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub precision: usize,
    angle: Angle,
    radix: Radix,
    live: bool,
    carry: bool,
    spacing: bool,
    wrap_expressions: bool,
    grouping: bool,
    smart_paste: bool,
    autocomplete: bool,
    history_open: bool,
    pub(crate) show_outline: bool,
    pub(crate) pin: bool,
    close_minimizes: bool,
    silent_start: bool,
    update_on_start: bool,
    ai: ai::Settings,
    opacity: u8,
    pub(crate) appearance: Appearance,
    hover: HoverSettings,
    desktop: DesktopSettings,
    speech: crate::speech::Settings,
    pub(crate) shortcuts: shortcuts::Bindings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            precision: 2,
            angle: Angle::default(),
            radix: Radix::default(),
            live: true,
            carry: false,
            spacing: false,
            wrap_expressions: false,
            grouping: false,
            smart_paste: true,
            autocomplete: true,
            history_open: false,
            show_outline: false,
            pin: false,
            close_minimizes: false,
            silent_start: false,
            update_on_start: false,
            ai: Default::default(),
            opacity: 100,
            appearance: Appearance::default(),
            hover: HoverSettings::default(),
            desktop: DesktopSettings::default(),
            speech: Default::default(),
            shortcuts: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    expression: String,
    result: String,
    locked: bool,
}

#[derive(Deserialize)]
struct LegacyState {
    document: String,
}

#[derive(Clone)]
pub(crate) enum Command {
    Import,
    Export,
    PreviewTotal,
    Total,
    Money,
    Units,
    Convert(Unit, Unit),
    Insert(String),
    Function(&'static str),
    Assign(char),
    CopyExpression,
    Duplicate,
    Lock,
    Comment,
    Commit { shift: bool, split: bool },
    Complete(Suggestion),
    Clear,
}

struct Hover {
    step: (usize, usize),
    since: Instant,
    anchor: egui::Rect,
    card: Option<egui::Rect>,
}

pub struct NotebookApp {
    document: String,
    document_path: PathBuf,
    files: files::Library,
    sidebars: sidebars::SidebarLayout,
    book: Notebook,
    dirty: Option<Instant>,
    status: Option<(String, Instant)>,
    constant_alert: Option<(String, Instant)>,
    pub(crate) settings: Settings,
    pub(crate) pending: Option<Command>,
    pub(crate) show_settings: bool,
    ai: Option<Box<ai::State>>,
    settings_viewport: Option<egui::ViewportBuilder>,
    shortcut_editor: shortcuts::Editor,
    speech: crate::speech::Speech,
    quit_requested: bool,
    startup: crate::startup::Startup,
    updater: crate::update::Updater,
    show_units: bool,
    sum_preview: Option<Result<String, String>>,
    conversion: (Unit, Unit),
    show_functions: bool,
    function_filter: String,
    theme: Option<crate::theme::Theme>,
    money: MoneyDialog,
    desktop: Desktop,
    pin: Option<bool>,
    history: Vec<Record>,
    hover: Option<Hover>,
    focus_editor: bool,
    scroll_to_cursor: bool,
    ime: bool,
    ime_caret: Option<usize>,
    caret: usize,
    selection: Range<usize>,
    candidates: Vec<Suggestion>,
    selected: Option<usize>,
    reveal_candidate: bool,
    preview: Option<String>,
    galley: Option<Arc<egui::Galley>>,
    grouping: grouping::DisplayGrouping,
    wrapped_lines: view::WrappedLines,
    formulas: crate::tex::Formulas,
    groups: groups::Groups,
    search: search::Search,
    peek: Option<usize>,
    scale: f32,
}

impl Default for NotebookApp {
    fn default() -> Self {
        Self::from_document(STARTER.to_owned(), Settings::default())
    }
}

impl NotebookApp {
    fn toggle_speech(&mut self, ctx: &egui::Context) {
        self.speech.toggle(ctx, &self.settings.speech);
    }

    fn speech_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            self.speech.storage_prompt(ctx, &mut self.settings.speech);
        }
        if let Some(text) = self.speech.review(
            ctx,
            &self.settings.speech,
            &self.settings.shortcuts.label(shortcuts::Action::Speech),
            self.settings.precision,
            self.settings.angle,
            self.settings.radix,
        ) {
            self.insert_speech(ctx, &text);
        }
    }

    fn insert_speech(&mut self, ctx: &egui::Context, text: &str) {
        let first = self.book.index(self.selection.start);
        let last = self.book.index(self.selection.end);
        if self.ime || self.book.locks.range(first..=last).next().is_some() {
            self.set_status("请先结束输入法编辑并选择未锁定的行");
            return;
        }
        self.checkpoint(ctx);
        self.replace(ctx, self.selection.clone(), text);
        self.checkpoint(ctx);
        self.speech.inserted();
        self.candidates.clear();
        self.focus_editor = true;
        self.scroll_to_cursor = true;
    }

    fn from_document(document: String, settings: Settings) -> Self {
        let mut book = Notebook::default();
        book.configure(settings.angle, settings.radix, settings.precision);
        book.edit(&document);
        book.calculate(settings.precision);
        let caret = book.chars;
        Self {
            document,
            settings,
            book,
            caret,
            selection: caret..caret,
            document_path: portable_document_path(),
            files: Default::default(),
            sidebars: Default::default(),
            dirty: None,
            status: None,
            constant_alert: None,
            pending: None,
            show_settings: false,
            ai: None,
            settings_viewport: None,
            shortcut_editor: Default::default(),
            speech: Default::default(),
            quit_requested: false,
            startup: Default::default(),
            updater: Default::default(),
            show_units: false,
            sum_preview: None,
            conversion: (Unit::Yuan, Unit::WanYuan),
            show_functions: false,
            function_filter: String::new(),
            theme: None,
            money: Default::default(),
            desktop: Default::default(),
            pin: None,
            history: vec![],
            hover: None,
            focus_editor: true,
            scroll_to_cursor: false,
            ime: false,
            ime_caret: None,
            candidates: vec![],
            selected: None,
            reveal_candidate: false,
            preview: None,
            galley: None,
            grouping: Default::default(),
            wrapped_lines: Default::default(),
            formulas: Default::default(),
            groups: Default::default(),
            search: Default::default(),
            peek: None,
            scale: 0.0,
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut settings: Settings = cc
            .storage
            .and_then(|s| eframe::get_value(s, eframe::APP_KEY))
            .unwrap_or_default();
        configure_fonts_and_style(&cc.egui_ctx, &settings.appearance.fonts);
        settings.precision = settings.precision.min(8);
        settings.opacity = settings.opacity.clamp(45, 100);
        let mut app = Self::load_files(cc.storage, settings);
        #[cfg(windows)]
        if app.settings.silent_start {
            app.desktop.request_silent_start();
        }
        if app.settings.update_on_start {
            app.updater.schedule(&cc.egui_ctx);
        }
        app
    }

    fn set_status(&mut self, message: impl Into<String>) {
        self.status = Some((message.into(), Instant::now()));
    }

    fn flush(&mut self) {
        if self.dirty.is_none() || self.ime {
            return;
        }
        match self
            .files
            .write_document(&self.document_path, &self.document)
        {
            Ok(()) => self.dirty = None,
            Err(e) => {
                self.set_status(format!("自动保存失败：{e}"));
                self.dirty = Some(Instant::now());
            }
        }
    }

    fn changed(&mut self, ctx: &egui::Context) -> bool {
        self.hover = None;
        self.sum_preview = None;
        self.preview = None;
        self.candidates.clear();
        let Some(edited) = self.book.edit_range(&self.document) else {
            self.document = self.book.original();
            self.set_status("已保护锁定行，请先解锁再删除");
            self.set_cursor(ctx, self.caret.min(self.book.chars));
            return false;
        };
        if let Some(ai) = &mut self.ai {
            ai.document_changed();
        }
        // Check only changed lines, including a pasted block. Do not replay
        // old diagnostics when a dependency further up the page changes.
        if !self.ime {
            let conflict = self.book.rows[edited.clone()]
                .iter()
                .find_map(|row| crate::engine::constant_assignment(&row.source));
            if conflict.as_ref() != self.constant_alert.as_ref().map(|(name, _)| name) {
                self.constant_alert = conflict.map(|name| (name, Instant::now()));
            }
        }
        self.search.document_changed();
        if self.groups.has_folds() {
            self.galley = None;
        }
        self.groups.sync(&self.book);
        // TextEdit already laid out the edited text. Keep that galley unless
        // the lock highlight moved to a different line in the meantime.
        if !self.book.locks.is_empty() {
            self.galley = None;
        }
        self.dirty = Some(Instant::now());
        if self.settings.live && !self.ime {
            self.book.calculate(self.settings.precision);
            // TextEdit lays out a keystroke before evaluation. If this edit
            // needs visual separators, avoid flashing the raw row for a frame.
            if self.book.rows[edited]
                .iter()
                .any(|r| !r.grouping_marks(self.settings.grouping).is_empty())
                && self
                    .galley
                    .as_ref()
                    .is_some_and(|g| g.text() == self.document)
            {
                ctx.request_discard("refresh calculated thousands separators");
            }
        }
        ctx.request_repaint();
        true
    }

    fn row(&self) -> usize {
        self.book.index(self.caret)
    }

    fn set_cursor(&mut self, ctx: &egui::Context, caret: usize) {
        if self.groups.reveal(self.book.index(caret)) {
            self.galley = None;
        }
        self.caret = caret;
        self.selection = caret..caret;
        let mut state = egui::TextEdit::load_state(ctx, editor_id()).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
        state.store(ctx, editor_id());
        self.focus_editor = true;
        self.scroll_to_cursor = true;
    }

    fn locate_match(&mut self, ctx: &egui::Context, row: usize, input: Option<Range<usize>>) {
        let line = self.book.range(row);
        if self.groups.reveal(row) {
            self.galley = None;
        }
        let selection = input.map_or(line.end..line.end, |r| {
            line.start + r.start.min(line.len())..line.start + r.end.min(line.len())
        });
        self.candidates.clear();
        self.caret = selection.end;
        let mut state = egui::TextEdit::load_state(ctx, editor_id()).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(selection.start),
            CCursor::new(selection.end),
        )));
        state.store(ctx, editor_id());
        self.selection = selection;
        self.scroll_to_cursor = true;
        self.focus_editor = false;
        ctx.request_repaint();
    }

    fn suggest(&mut self, explicit: bool) {
        let index = self.row();
        let row = &self.book.rows[index];
        self.candidates = syntax::suggestions(
            &row.source,
            self.caret - row.start,
            self.book.names(index),
            explicit,
            |source| self.book.conversion_source(index, source),
        );
        self.selected = self
            .candidates
            .first()
            .filter(|s| !s.preserve_enter)
            .map(|_| 0);
        self.reveal_candidate = true;
    }
}

fn clean_document(text: String) -> String {
    text.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

impl eframe::App for NotebookApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.show_settings && ctx.embed_viewports() {
            self.font_wheel(ctx, raw);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.flush();
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
        eframe::set_value(storage, "history", &self.history);
        self.persist_files(storage);
    }

    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(windows)]
        if let Some(action) = self.desktop.take_tray_action() {
            use crate::desktop::TrayAction;
            match action {
                TrayAction::Hide => {
                    self.show_settings = false;
                    self.settings_viewport = None;
                    crate::desktop::window_command(
                        ctx,
                        frame,
                        egui::ViewportCommand::Visible(false),
                    );
                }
                TrayAction::TogglePin => self.settings.pin = !self.settings.pin,
                TrayAction::Settings => self.open_settings(ctx),
                TrayAction::QuickEntry => self.focus_quick_entry(ctx),
                TrayAction::Quit => self.quit_requested = true,
                TrayAction::Show => {} // handled directly by the native window
            }
        }
        // Hide only on the confirmed final frame: hiding when the button
        // is pressed can prevent winit from ever delivering CloseRequested.
        // Hide before the last document write, restoring only on a save error.
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        let minimize_on_close =
            close_requested && self.settings.close_minimizes && !self.quit_requested;
        let exiting = close_requested && !minimize_on_close;
        if minimize_on_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if exiting {
            crate::desktop::window_command(ctx, frame, egui::ViewportCommand::Visible(false));
            if !ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Text(_)
                            | Event::Paste(_)
                            | Event::Cut
                            | Event::Ime(_)
                            | Event::Key { pressed: true, .. }
                    )
                })
            }) {
                self.finish_exit(ctx);
                return;
            }
        }
        self.updater.poll(ctx, self.settings.update_on_start);
        self.speech.poll_model(&mut self.settings.speech);
        self.speech.poll(ctx);
        let theme = self.settings.appearance.theme();
        if self.theme != Some(theme) {
            theme.apply(ctx);
            self.theme = Some(theme);
            self.galley = None;
        }
        if self.pin != Some(self.settings.pin) {
            let level = if self.settings.pin {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            self.pin = Some(self.settings.pin);
        }
        if self.focus_editor {
            ctx.memory_mut(|m| m.request_focus(editor_id()));
            self.focus_editor = false;
        }
        if self.show_settings && ctx.embed_viewports() {
            self.shortcut_editor
                .capture(ctx, &mut self.settings.shortcuts, &self.settings.desktop);
        }
        let body = crate::shadow::begin_window(ctx, &self.settings.appearance.shadow, theme);
        let inset =
            ((body.left() - ctx.screen_rect().left()) * ctx.pixels_per_point()).round() as u16;
        if let Err(msg) = self.desktop.update(frame, &self.settings.desktop, inset) {
            self.set_status(msg);
        }
        handle_borderless_resize(ctx, body);
        let opacity = self.settings.opacity as f32 / 100.;
        paint_window_backdrop(ctx, opacity, body);
        let (bottom, mut window_action) = show_title_bar(ctx, self);
        if !exiting && self.route_shortcuts(ctx) {
            self.quit_requested = true;
            window_action = Some(egui::ViewportCommand::Close);
        }
        if minimize_on_close
            || (!self.quit_requested
                && self.settings.close_minimizes
                && window_action == Some(egui::ViewportCommand::Close))
        {
            window_action = Some(egui::ViewportCommand::Minimized(true));
            self.show_settings = false;
            self.settings_viewport = None;
        }
        let transitioning = window_action.is_some();
        if let Some(command) = window_action {
            crate::desktop::window_command(ctx, frame, command);
        }
        let mode = (
            self.settings.angle,
            self.settings.radix,
            self.settings.precision,
        );
        self.dismiss_tool(ctx);
        self.toolbar(ctx);
        if mode
            != (
                self.settings.angle,
                self.settings.radix,
                self.settings.precision,
            )
        {
            self.search.invalidate();
            self.sum_preview = None;
        }
        self.book.configure(
            self.settings.angle,
            self.settings.radix,
            self.settings.precision,
        );
        if !(self.show_settings && ctx.embed_viewports() && self.shortcut_editor.recording()) {
            self.input(ctx);
        }
        if let Some(command) = self.pending.take() {
            self.execute(ctx, command);
        }
        if self.settings.live && !self.ime {
            let before = self.book.grouping_revision();
            self.book.calculate(self.settings.precision);
            // Enabling live mode commits pending manual rows without a text
            // edit. Existing result matches must include their new values.
            if before != self.book.grouping_revision() {
                self.search.invalidate();
            }
        }
        self.footer(ctx);
        if self.settings.history_open {
            self.history_panel(ctx);
        }
        let before = ctx.available_rect().width();
        self.files_panel(ctx);
        self.outline_panel(ctx);
        let occupied = before - ctx.available_rect().width();
        let overflow = self.sidebars.reserve(ctx, &self.desktop, occupied);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .corner_radius(bottom_window_corners(ctx))
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                egui::Frame::new()
                    .fill(theme.ink)
                    .stroke(egui::Stroke::new(1_f32, theme.border))
                    .corner_radius(7.)
                    .inner_margin(egui::Margin::same(7))
                    .show(ui, |ui| {
                        // Keep the same parent UI (and vertical scroll ID) when
                        // panels open, close, or the OS finishes resizing.
                        let width = ui.available_width() + overflow;
                        let mut scroll = egui::ScrollArea::horizontal()
                            .id_salt("notebook-width-overflow")
                            .auto_shrink([false, false]);
                        if overflow <= 1. {
                            scroll = scroll.horizontal_scroll_offset(0.).scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            );
                        }
                        scroll.show(ui, |ui| {
                            ui.set_width(width);
                            self.notebook(ui);
                        });
                    });
            });
        paint_title_bar_separator(ctx, bottom, body);
        self.windows(ctx);
        if self.ai.is_some() {
            self.ai_window(ctx);
        }
        self.speech_window(ctx);
        self.group_window(ctx);
        self.search_window(ctx);
        self.file_dialogs(ctx);
        if !self.show_settings && self.updater.notification(ctx) {
            self.open_update_settings(ctx);
        }
        self.formulas.finish_frame(ctx);
        if self.pending.is_some() || self.focus_editor {
            ctx.request_repaint();
        }
        if exiting {
            self.finish_exit(ctx);
        } else if transitioning {
            // No synchronous document writes on a window-control click.
            if self.dirty.is_some() {
                ctx.request_repaint_after(DEBOUNCE);
            }
        } else if let Some(at) = self.dirty
            && !self.ime
        {
            if at.elapsed() >= DEBOUNCE {
                self.flush();
            } else {
                ctx.request_repaint_after(DEBOUNCE.saturating_sub(at.elapsed()));
            }
        }
    }
}

#[cfg(test)]
fn configure_style(ctx: &egui::Context) {
    configure_fonts_and_style(ctx, &Default::default());
}

/// May run concurrently with native setup. No context, user settings or
/// system font catalogue is needed to prepare the default faces.
pub fn preload_fonts() {
    base_fonts();
}

fn base_fonts() -> &'static egui::FontDefinitions {
    static BASE: std::sync::OnceLock<egui::FontDefinitions> = std::sync::OnceLock::new();
    BASE.get_or_init(load_base_fonts)
}

fn load_base_fonts() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    if let Some((path, bytes)) = crate::font_list::cjk_fallback() {
        let mut cjk = egui::FontData::from_static(bytes);
        // At the same point size, Hack's digits sit about 1/16 em above
        // the ink center of Microsoft YaHei. Use a visual-only adjustment:
        // retain the Latin baseline, fixed advances and caret metrics.
        if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("msyh.ttc"))
            && let Some(latin) = defs.font_data.get_mut("Hack")
        {
            Arc::make_mut(latin).tweak.y_offset_factor = 0.0375;
            cjk.tweak.y_offset_factor = -0.025;
        }
        defs.font_data.insert("cjk".into(), cjk.into());
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            defs.families.entry(family).or_default().push("cjk".into());
        }
    }
    defs
}

fn configure_fonts_and_style(ctx: &egui::Context, choices: &crate::typefaces::Choices) {
    // FontData is Arc-backed: copy only the small maps before applying the
    // user's overrides, leaving the reusable base faces untouched.
    let mut defs = base_fonts().clone();
    choices.install(&mut defs);
    // Rasterize visible glyphs on demand, not every common character at
    // every UI text size before the first frame.
    ctx.options_mut(|options| options.preload_font_glyphs = false);
    ctx.set_fonts(defs);
    ctx.style_mut(|s| {
        s.spacing.button_padding = egui::vec2(8., 4.);
        s.text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(15.));
        for style in [egui::TextStyle::Body, egui::TextStyle::Button] {
            s.text_styles.insert(style, FontId::proportional(14.));
        }
    });
}

#[test]
fn startup_fonts_share_bytes_but_not_per_context_overrides() {
    let worker = std::thread::spawn(base_fonts);
    let base = base_fonts();
    let from_worker = worker.join().unwrap();
    assert!(std::ptr::eq(base, from_worker));
    let mut configured = base.clone();
    for (name, face) in &base.font_data {
        assert!(Arc::ptr_eq(face, &configured.font_data[name]));
    }
    if let Some(face) = base.font_data.get("cjk") {
        assert!(matches!(face.font, std::borrow::Cow::Borrowed(_)));
    }
    configured.families.clear();
    assert!(!base.families.is_empty());
}
