//! Document search uses the original source and the visible, formatted result
//! labels. Only source spans can be replaced. Offsets into strings are bytes;
//! offsets passed to the editor or the highlight painter are Unicode characters.
use super::*;
use regex::{Regex, RegexBuilder};

const MAX_PATTERN: usize = 4096;
const MAX_MATCHES: usize = 20_000;
const MAX_EXPANSION: usize = 4 * 1024 * 1024;
const SLICE: Duration = Duration::from_millis(3);

#[derive(Debug)]
struct Hit {
    row: usize,
    step: Option<usize>,
    // Byte bounds of the searched substring, for regex captures in a selection.
    subject: Range<usize>,
    bytes: Range<usize>,
    chars: Range<usize>,
}

type Anchor = (usize, Option<usize>, usize);

impl Hit {
    fn anchor(&self) -> Anchor {
        (self.row, self.step, self.chars.start)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Next,
    Previous,
    Replace,
    All,
}

pub(super) struct Search {
    open: bool,
    select_query: bool,
    query: String,
    replacement: String,
    case_sensitive: bool,
    regex: bool,
    inputs: bool,
    results: bool,
    selection: Option<Range<usize>>,
    selection_only: bool,
    compiled: Option<Regex>,
    hits: Vec<Hit>,
    current: usize,
    anchor: Anchor,
    next_row: Option<usize>,
    seek: bool,
    pending: Option<Action>,
    error: Option<String>,
    notice: Option<String>,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            open: false,
            select_query: false,
            query: String::new(),
            replacement: String::new(),
            case_sensitive: false,
            regex: false,
            inputs: true,
            results: true,
            selection: None,
            selection_only: false,
            compiled: None,
            hits: Vec::new(),
            current: 0,
            anchor: (0, None, 0),
            next_row: None,
            seek: false,
            pending: None,
            error: None,
            notice: None,
        }
    }
}

pub(super) fn editing(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.has_focus(query_id()) || m.has_focus(replacement_id()))
}

impl Search {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn document_changed(&mut self) {
        // A manual edit can move both ends of the saved selection. Do not
        // silently replace at the old offsets or widen "仅选区" to all rows.
        self.selection = None;
        self.invalidate();
    }

    pub(super) fn invalidate(&mut self) {
        if !self.open {
            return;
        }
        self.hits.clear();
        self.current = 0;
        self.next_row = Some(0);
        self.pending = None;
        self.error = None;
        self.notice = None;
        self.seek = false;
    }

    fn restart(&mut self, anchor: Anchor) {
        self.invalidate();
        self.anchor = anchor;
        self.compiled = None;
        self.seek = true;
    }

    pub(super) fn highlights(
        &self,
        row: usize,
        step: Option<usize>,
    ) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        let key = (row, step);
        let start = self.hits.partition_point(|h| (h.row, h.step) < key);
        self.hits[start..]
            .iter()
            .take_while(move |h| (h.row, h.step) == key)
            .enumerate()
            .map(move |(i, h)| (h.chars.clone(), start + i == self.current))
    }

    fn compile(&self) -> Result<Regex, String> {
        if self.query.len() > MAX_PATTERN || self.query.contains(['\r', '\n']) {
            return Err("请使用单行查找词，长度不超过 4096 字节".into());
        }
        let pattern = if self.regex {
            self.query.clone()
        } else {
            regex::escape(&self.query)
        };
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(2 * 1024 * 1024)
            .dfa_size_limit(2 * 1024 * 1024)
            .nest_limit(64)
            .build()
            .map_err(|err| {
                let message = err.to_string();
                format!(
                    "正则无效：{}",
                    message.lines().last().unwrap_or("请检查表达式")
                )
            })
    }

    // Keep a cursor across frames, never rescan completed rows when scrolling,
    // moving between hits, or editing only the replacement.
    fn scan(&mut self, book: &Notebook) -> Result<(), String> {
        let Some(mut index) = self.next_row.take() else {
            return Ok(());
        };
        if self.query.is_empty() {
            return Ok(());
        }
        if self.compiled.is_none() {
            self.compiled = Some(self.compile()?);
        }
        let pattern = self.compiled.as_ref().unwrap();
        let restrict = self.selection.as_ref().filter(|_| self.selection_only);
        if self.selection_only && restrict.is_none() {
            return Err("原选区已变化，请重新选中后打开查找，或取消「仅选区」".into());
        }
        if let Some(range) = restrict {
            if range.is_empty() {
                return Ok(());
            }
            index = index.max(book.index(range.start));
        }
        let start = Instant::now();
        while let Some(row) = book.rows.get(index) {
            if restrict.is_some_and(|range| row.start >= range.end) {
                break;
            }
            let mut scan_field = |text: &str, step: Option<usize>| -> Result<(), String> {
                // Search *within* the selection. Filtering whole-line matches
                // afterwards misses overlapping or greedy matches at its edges.
                let (subject, mut offset) = if let (None, Some(r)) = (step, restrict) {
                    let start = r.start.saturating_sub(row.start);
                    let end = (r.end - row.start).min(book.range(index).len());
                    (
                        editor::byte_at(text, start)..editor::byte_at(text, end),
                        start,
                    )
                } else {
                    (0..text.len(), 0)
                };
                let text = &text[subject.clone()];
                if self.regex && text.len() > 64 * 1024 {
                    return Err(format!("第 {} 行过长，请关闭正则后查找", index + 1));
                }
                let mut byte = 0;
                for (match_no, m) in pattern.find_iter(text).enumerate() {
                    // A greedy alternative can repeatedly scan the same suffix.
                    // Do not let a pathological single field bypass the frame budget.
                    if self.regex
                        && match_no.is_multiple_of(32)
                        && start.elapsed() > Duration::from_millis(25)
                    {
                        return Err("正则匹配耗时过长，请简化表达式".into());
                    }
                    if m.is_empty() {
                        continue;
                    }
                    if self.hits.len() == MAX_MATCHES {
                        return Err("匹配超过 20,000 处，请缩小查找范围".into());
                    }
                    let first = offset + text[byte..m.start()].chars().count();
                    offset = first + m.as_str().chars().count();
                    byte = m.end();
                    self.hits.push(Hit {
                        row: index,
                        step,
                        subject: subject.clone(),
                        bytes: subject.start + m.start()..subject.start + m.end(),
                        chars: first..offset,
                    });
                }
                Ok(())
            };
            if self.inputs {
                scan_field(&row.source, None)?;
            }
            if self.results {
                for (step, text) in row.labels.iter().enumerate() {
                    scan_field(text, Some(step))?;
                }
            }
            index += 1;
            if index < book.rows.len() && start.elapsed() >= SLICE {
                self.next_row = Some(index);
                return Ok(());
            }
        }
        self.current = self.hits.partition_point(|h| h.anchor() < self.anchor);
        if self.current == self.hits.len() {
            self.current = 0;
        }
        Ok(())
    }

    fn navigate(&mut self, action: Action) {
        let n = self.hits.len();
        if n != 0 {
            self.current = match action {
                Action::Previous => (self.current + n - 1) % n,
                _ => (self.current + 1) % n,
            };
            self.seek = true;
            self.notice = None;
        }
    }

    fn writable(&self, book: &Notebook) -> bool {
        self.hits
            .get(self.current)
            .is_some_and(|h| h.step.is_none() && !book.locks.contains(&h.row))
    }

    // Build the whole edit first, even for Replace All. This keeps locked lines
    // intact and gives the notebook a single atomic change and undo checkpoint.
    fn replacement_edit(&self, book: &Notebook, all: bool) -> Result<Edit, String> {
        let replacement = &self.replacement;
        if replacement.len() > MAX_PATTERN || replacement.contains(['\n', '\r']) {
            return Err("请使用单行替换文本，长度不超过 4096 字节".into());
        }
        let mut targets = self
            .hits
            .iter()
            .enumerate()
            .filter_map(|(i, hit)| {
                ((all || i == self.current) && hit.step.is_none() && !book.locks.contains(&hit.row))
                    .then_some(hit)
            })
            .peekable();
        if targets.peek().is_none() {
            return Err("无可替换的输入，已跳过结果和锁定行".into());
        }
        let mut text = String::with_capacity(book.chars);
        let mut tail = None;
        let mut count = 0;
        let mut budget = MAX_EXPANSION;
        let dollar_count = if self.regex {
            replacement.matches('$').count()
        } else {
            0
        };
        let too_large = "替换文本过长，请减少替换数量或缩短替换内容";
        for (index, row) in book.rows.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            let mut last = 0;
            while let Some(hit) = targets.next_if(|hit| hit.row == index) {
                let range = hit.bytes.clone();
                let original = row
                    .source
                    .get(range.clone())
                    .ok_or("文档已更新，请重新查找")?;
                text.push_str(&row.source[last..range.start]);
                let start = text.len();
                if dollar_count > 0 {
                    // Capture spans cannot exceed this match. Bound even a single
                    // expansion before asking regex to append to the destination.
                    if original
                        .len()
                        .saturating_mul(dollar_count)
                        .saturating_add(replacement.len())
                        > budget
                    {
                        return Err(too_large.into());
                    }
                    let subject = row
                        .source
                        .get(hit.subject.clone())
                        .ok_or("选区已变化，请重新查找")?;
                    let local = range.start - hit.subject.start..range.end - hit.subject.start;
                    let caps = self
                        .compiled
                        .as_ref()
                        .and_then(|re| re.captures_at(subject, local.start))
                        .filter(|c| c.get(0).is_some_and(|m| m.range() == local))
                        .ok_or("文档已更新，请重新查找")?;
                    caps.expand(replacement, &mut text);
                } else {
                    text.push_str(replacement);
                }
                let new = &text[start..];
                budget = budget.checked_sub(new.len()).ok_or(too_large)?;
                if new != original {
                    count += 1;
                    if tail.is_none() {
                        tail = Some((index, None, hit.chars.start + new.chars().count()));
                    }
                }
                last = range.end;
            }
            text.push_str(&row.source[last..]);
        }
        Ok(Edit {
            text,
            count,
            tail: tail.ok_or("没有可替换的输入，或替换前后内容相同")?,
        })
    }
}

struct Edit {
    text: String,
    count: usize,
    tail: Anchor,
}

fn query_id() -> egui::Id {
    egui::Id::new("find-query")
}

fn replacement_id() -> egui::Id {
    egui::Id::new("find-replacement")
}

impl Search {
    fn status(&self, book: &Notebook, keys: &super::shortcuts::Bindings) -> String {
        if let Some(err) = &self.error {
            return err.clone();
        }
        if self.query.is_empty() {
            use super::shortcuts::Action as Hot;
            return [
                (Hot::Next, "下一处"),
                (Hot::Previous, "上一处"),
                (Hot::Close, "关闭"),
            ]
            .into_iter()
            .filter_map(|(a, s)| {
                let k = keys.label(a);
                (!k.is_empty()).then(|| format!("{k} {s}"))
            })
            .collect::<Vec<_>>()
            .join(" · ");
        }
        if self.next_row.is_some() {
            return format!("查找中…  已找到 {} 处", self.hits.len());
        }
        let mut text = if let Some(hit) = self.hits.get(self.current) {
            let area = match hit.step {
                Some(step) => format!("结果 {}（只读）", step + 1),
                None if book.locks.contains(&hit.row) => "输入（已锁定）".to_owned(),
                None => "输入".to_owned(),
            };
            format!(
                "{} / {}  ·  第 {} 行  ·  {area}",
                self.current + 1,
                self.hits.len(),
                hit.row + 1
            )
        } else if self.regex {
            "未找到匹配（忽略零长度匹配）".into()
        } else {
            "未找到匹配".into()
        };
        if let Some(msg) = &self.notice {
            text.push_str("  ·  ");
            text.push_str(msg);
        }
        text
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        book: &Notebook,
        keys: &super::shortcuts::Bindings,
    ) -> (bool, Option<Action>) {
        use super::shortcuts::Action as Hot;
        let mut action = None;
        let mut changed = false;
        let ready = self.next_row.is_none() && !self.hits.is_empty();
        ui.spacing_mut().item_spacing = egui::vec2(6., 7.);
        ui.spacing_mut().button_padding = egui::vec2(5., 3.);
        let button_size = egui::vec2(74., 26.);
        let field_size = egui::vec2(ui.available_width() - 2. * button_size.x - 50., 26.);
        ui.horizontal(|ui| {
            ui.label("查找");
            let field = ui.add_sized(
                field_size,
                egui::TextEdit::singleline(&mut self.query)
                    .id(query_id())
                    .char_limit(MAX_PATTERN)
                    .hint_text(if self.regex {
                        "输入正则表达式"
                    } else {
                        "查找文字"
                    }),
            );
            changed |= field.changed();
            if self.select_query {
                self.select_query = false;
                field.request_focus();
                let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(self.query.chars().count()),
                )));
                state.store(ui.ctx(), field.id);
            }
            for (label, command, shortcut) in [
                ("上一处", Action::Previous, Hot::Previous),
                ("下一处", Action::Next, Hot::Next),
            ] {
                if ui
                    .add_enabled(ready, egui::Button::new(label).min_size(button_size))
                    .on_hover_text(keys.hint(label, shortcut))
                    .clicked()
                {
                    action = Some(command);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("替换");
            let hint = if self.regex {
                "捕获组：$1、${name}"
            } else {
                "留空即删除"
            };
            if ui
                .add_sized(
                    field_size,
                    egui::TextEdit::singleline(&mut self.replacement)
                        .id(replacement_id())
                        .char_limit(MAX_PATTERN)
                        .hint_text(hint),
                )
                .on_hover_text("留空即删除。正则模式可用 $1、${name} 引用捕获组，$$ 表示美元符号。")
                .changed()
            {
                self.notice = None;
            }
            if ui
                .add_enabled(
                    ready && self.writable(book),
                    egui::Button::new("替换当前").min_size(button_size),
                )
                .clicked()
            {
                action = Some(Action::Replace);
            }
            if ui
                .add_enabled(
                    ready && self.inputs,
                    egui::Button::new("全部替换").min_size(button_size),
                )
                .clicked()
            {
                action = Some(Action::All);
            }
        });
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .checkbox(&mut self.case_sensitive, "区分大小写")
                .changed();
            changed |= ui
                .checkbox(&mut self.regex, "正则")
                .on_hover_text("逐行匹配，忽略零长度匹配；不支持前后查找和反向引用")
                .changed();
            ui.separator();
            ui.label("范围");
            if ui.checkbox(&mut self.inputs, "输入区").changed() {
                self.results |= !self.inputs;
                changed = true;
            }
            if ui.checkbox(&mut self.results, "结果区").changed() {
                self.inputs |= !self.results;
                changed = true;
            }
            if self.selection.is_some() || self.selection_only {
                changed |= ui
                    .checkbox(&mut self.selection_only, "仅选区")
                    .on_hover_text("限制到打开查找时的选区，结果按选中行查找")
                    .changed();
            }
        });
        let status = self.status(book, keys);
        // Esc is routed by the configurable close command. A disabled or
        // remapped key must not silently defocus either text field.
        ui.memory_mut(|m| {
            if let Some(id) = m.focused()
                && (id == query_id() || id == replacement_id())
            {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        escape: true,
                        ..Default::default()
                    },
                );
            }
        });
        let color = if self.error.is_some() {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().text_color()
        };
        ui.add(egui::Label::new(RichText::new(&status).color(color)).truncate())
            .on_hover_text(status);
        ui.weak(keys.hint("结果只读。替换只修改未锁定的输入行，可撤销。", Hot::Undo));
        (changed, action)
    }
}

impl NotebookApp {
    fn search_anchor(&self) -> Anchor {
        let row = self.book.index(self.selection.start);
        (
            row,
            None,
            self.selection
                .start
                .saturating_sub(self.book.rows[row].start),
        )
    }

    pub(super) fn open_search(&mut self, ctx: &egui::Context) {
        let anchor = self.search_anchor();
        let line = &self.book.rows[anchor.0];
        if !self.search.open || ctx.memory(|m| m.has_focus(editor_id())) {
            self.search.selection = (!self.selection.is_empty()).then(|| self.selection.clone());
            self.search.selection_only = false;
        }
        if !self.selection.is_empty()
            && self.selection.end <= self.book.range(anchor.0).end
            && (!self.search.open || ctx.memory(|m| m.has_focus(editor_id())))
        {
            let start = editor::byte_at(&line.source, anchor.2);
            let end = editor::byte_at(&line.source, self.selection.end - line.start);
            self.search.query = line.source[start..end].to_owned();
            self.search.regex = false;
            self.search.inputs = true;
        }
        self.search.open = true;
        self.search.select_query = true;
        self.search.restart(anchor);
        self.candidates.clear();
        self.focus_editor = false;
        ctx.memory_mut(|m| m.request_focus(query_id()));
        ctx.move_to_top(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("find-window"),
        ));
        ctx.request_repaint();
    }

    fn replace_hits(&mut self, ctx: &egui::Context, all: bool) {
        let edit = match self.search.replacement_edit(&self.book, all) {
            Ok(edit) => edit,
            Err(msg) => {
                self.search.notice = Some(msg);
                ctx.request_repaint();
                return;
            }
        };
        self.checkpoint(ctx);
        let old_len = self.book.chars;
        let selection = self.search.selection.clone();
        self.document = edit.text;
        if !self.changed(ctx) {
            self.search.notice = Some("文档已更新，未能替换".into());
            return;
        }
        if self.search.selection_only
            && let Some(mut range) = selection
        {
            // All replacements are contained in the saved selection.
            range.end = range
                .end
                .saturating_add(self.book.chars)
                .saturating_sub(old_len);
            self.search.selection = Some(range);
        }
        self.search.invalidate();
        self.search.anchor = edit.tail;
        self.search.seek = !all;
        self.search.notice = Some(format!("已替换 {} 处", edit.count));
        let (row, _, end) = edit.tail;
        self.locate_match(ctx, row, Some(end..end));
    }

    pub(super) fn search_window(&mut self, ctx: &egui::Context) {
        if !self.search.is_open() {
            return;
        }
        let mut open = true;
        let mut key = None;
        let editing = editing(ctx);
        ctx.input_mut(|i| {
            if !i.events.iter().any(|e| matches!(e, Event::Ime(_))) {
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    open = false;
                } else if editing && i.consume_key(Modifiers::SHIFT, Key::Enter) {
                    key = Some(Action::Previous);
                } else if editing && i.consume_key(Modifiers::NONE, Key::Enter) {
                    key = Some(Action::Next);
                }
            }
        });
        let screen = ctx.screen_rect();
        let width = (screen.width() - 44.).clamp(324., 424.);
        let mut changed = false;
        let mut click = None;
        egui::Window::new("查找与替换")
            .id(egui::Id::new("find-window"))
            .pivot(egui::Align2::RIGHT_TOP)
            .default_size(egui::vec2(width, 190.))
            .default_pos(egui::pos2(screen.right() - 16., screen.top() + 80.))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(width);
                (changed, click) = self
                    .search
                    .controls(ui, &self.book, &self.settings.shortcuts);
            });
        if !open {
            self.search.invalidate();
            self.search.open = false;
            self.search.compiled = None;
            self.focus_editor = true;
            ctx.request_repaint();
            return;
        }
        if changed {
            self.search.restart(self.search_anchor());
        }
        if let Some(action) = click.or(key) {
            self.search.pending = Some(action);
            if click.is_some() {
                let field = match action {
                    Action::Replace | Action::All => replacement_id(),
                    _ => query_id(),
                };
                ctx.memory_mut(|m| m.request_focus(field));
            }
        }
        if self.search.next_row.is_some() {
            ctx.request_repaint();
            if let Err(err) = self.search.scan(&self.book) {
                self.search.hits.clear();
                self.search.error = Some(err);
                self.search.pending = None;
                self.search.seek = false;
                return;
            }
            if self.search.next_row.is_some() {
                return;
            }
        }
        if let Some(action) = self.search.pending.take() {
            match action {
                Action::Replace | Action::All => {
                    self.replace_hits(ctx, action == Action::All);
                    return;
                }
                _ => self.search.navigate(action),
            }
        }
        if self.search.seek {
            self.search.seek = false;
            if let Some(hit) = self.search.hits.get(self.search.current) {
                let anchor = hit.anchor();
                let range = hit.step.is_none().then(|| hit.chars.clone());
                self.search.anchor = anchor;
                self.locate_match(ctx, anchor.0, range);
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(source: &str, query: &str) -> (Notebook, Search) {
        let mut book = Notebook::default();
        assert!(book.edit(source));
        let search = Search {
            open: true,
            query: query.into(),
            ..Default::default()
        };
        (book, search)
    }

    fn scan(search: &mut Search, book: &Notebook) -> Result<(), String> {
        search.restart((0, None, 0));
        while search.next_row.is_some() {
            search.scan(book)?;
        }
        Ok(())
    }

    #[test]
    fn unicode_offsets_scope_and_step_navigation() {
        let (mut book, mut search) = setup("😀甲中文中\n1+2", "中");
        book.rows[0].labels = vec!["甲中".to_owned(), "中中".to_owned()];
        scan(&mut search, &book).unwrap();
        assert_eq!(search.hits.len(), 5);
        assert_eq!(
            search.highlights(0, None).collect::<Vec<_>>(),
            [(2..3, true), (4..5, false)]
        );
        search.navigate(Action::Previous);
        assert_eq!(search.highlights(0, Some(1)).last(), Some((1..2, true)));
        search.navigate(Action::Next);
        assert_eq!(search.current, 0);
        search.inputs = false;
        scan(&mut search, &book).unwrap();
        assert_eq!(search.hits.len(), 3);
        assert_eq!(search.highlights(0, Some(0)).next(), Some((1..2, true)));
        search.replacement = "x".into();
        assert!(search.replacement_edit(&book, true).is_err());
        search.invalidate();
        assert_eq!(search.highlights(0, Some(0)).count(), 0);
    }

    #[test]
    fn selected_matches_start_at_the_boundary_and_keep_unicode_capture_offsets() {
        let (book, mut search) = setup("😀甲甲甲末", "甲甲");
        search.selection = Some(2..4);
        search.selection_only = true;
        search.replacement = "乙".into();
        scan(&mut search, &book).unwrap();
        assert_eq!(search.hits[0].chars, 2..4);
        assert_eq!(
            search.replacement_edit(&book, true).unwrap().text,
            "😀甲乙末"
        );
        search.regex = true;
        search.query = "^(.+)$".into();
        search.replacement = "【$1】".into();
        scan(&mut search, &book).unwrap();
        assert_eq!(
            search.replacement_edit(&book, true).unwrap().text,
            "😀甲【甲甲】末"
        );
    }

    #[test]
    fn selection_tracks_replacements_but_never_expands_to_all_after_manual_edit() {
        let ctx = egui::Context::default();
        let mut app = NotebookApp::from_document("甲甲甲".into(), Settings::default());
        app.search.open = true;
        app.search.results = false;
        app.search.selection_only = true;
        app.search.selection = Some(1..2);
        app.search.query = "甲".into();
        app.search.replacement = "甲乙".into();
        scan(&mut app.search, &app.book).unwrap();
        app.replace_hits(&ctx, true);
        assert_eq!(app.document, "甲甲乙甲");
        assert_eq!(app.search.selection, Some(1..3));
        scan(&mut app.search, &app.book).unwrap();
        assert_eq!(app.search.hits.len(), 1);
        app.replace(&ctx, 0..0, "甲");
        assert!(scan(&mut app.search, &app.book).is_err());
        assert!(app.search.replacement_edit(&app.book, true).is_err());
        app.search.selection_only = false;
        scan(&mut app.search, &app.book).unwrap();
        assert_eq!(app.search.hits.len(), 4);
    }

    #[test]
    fn switching_back_to_live_calculation_refreshes_result_matches() {
        let ctx = egui::Context::default();
        let mut app = NotebookApp::from_document("2".into(), Settings::default());
        app.document_path = PathBuf::new();
        app.settings.live = false;
        app.replace(&ctx, 0..1, "30+12");
        app.search.open = true;
        app.search.inputs = false;
        app.search.results = true;
        app.search.query = "42".into();
        scan(&mut app.search, &app.book).unwrap();
        assert!(app.search.hits.is_empty());
        app.settings.live = true;
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        assert_eq!(app.search.hits.len(), 1);
        assert_eq!(app.search.hits[0].step, Some(0));
    }

    #[test]
    fn replace_only_selected_text() {
        let (book, mut search) = setup("甲甲\n甲甲", "甲");
        search.selection = Some(1..4);
        search.selection_only = true;
        search.replacement = "乙".into();
        scan(&mut search, &book).unwrap();
        assert_eq!(
            search.replacement_edit(&book, true).unwrap().text,
            "甲乙\n乙甲"
        );
    }

    #[test]
    fn current_and_all_replacements_keep_locked_source_and_results() {
        let (mut book, mut search) = setup("价12、价34\n价56\n价78", r"价(\d+)");
        book.locks.insert(1);
        book.rows[2].labels.push("价99".into());
        search.regex = true;
        search.replacement = "金额$1".into();
        scan(&mut search, &book).unwrap();
        search.navigate(Action::Next);
        let current = search.replacement_edit(&book, false).unwrap();
        assert_eq!(current.text, "价12、金额34\n价56\n价78");
        assert_eq!(current.tail, (0, None, 8));
        search.navigate(Action::Next);
        assert!(!search.writable(&book));
        let all = search.replacement_edit(&book, true).unwrap();
        assert_eq!(all.text, "金额12、金额34\n价56\n金额78");
        assert_eq!(all.count, 3);
    }

    #[test]
    fn literal_case_and_invalid_or_unbounded_patterns() {
        let (book, mut search) = setup("a.+ A.+\na", "a.+");
        search.replacement = "$1".into();
        scan(&mut search, &book).unwrap();
        assert_eq!(
            search.replacement_edit(&book, true).unwrap().text,
            "$1 $1\na"
        );
        search.case_sensitive = true;
        scan(&mut search, &book).unwrap();
        assert_eq!(search.hits.len(), 1);
        search.regex = true;
        for pattern in ["", "^", "$", "a\\na"] {
            search.query = pattern.into();
            scan(&mut search, &book).unwrap();
            assert!(search.hits.is_empty());
        }
        search.query = "(".into();
        assert!(scan(&mut search, &book).is_err());
        let (book, mut many) = setup(&"a".repeat(MAX_MATCHES + 1), "a");
        assert!(scan(&mut many, &book).is_err());
    }

    #[test]
    fn selection_seeds_search_and_next_hit_wraps_to_start() {
        let ctx = egui::Context::default();
        let mut app = NotebookApp::from_document("数量\n单价 × 数量".into(), Settings::default());
        app.search.results = false;
        app.selection = 8..10;
        let _ = ctx.run(Default::default(), |ctx| {
            app.open_search(ctx);
            app.search_window(ctx);
        });
        assert_eq!(app.search.query, "数量");
        assert_eq!(app.search.current, 1);
        app.search.navigate(Action::Next);
        assert_eq!(app.search.current, 0);
    }
}
