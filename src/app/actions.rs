use super::*;
use Command::*;
use egui::ImeEvent;

// A busy frame may deliver several minus keystrokes before TextEdit has
// applied any of them. Only join a pure run of dashes, never navigation,
// IME, paste, or arithmetic with other input.
fn join_marker_events(events: &mut Vec<Event>) {
    let mut count = 0;
    for event in events.iter() {
        match event {
            Event::Text(s) if matches!(s.as_str(), "-" | "－") => count += 1,
            Event::Key {
                key: Key::Minus, ..
            }
            | Event::Key { pressed: false, .. } => (),
            _ => return,
        }
    }
    if (2..=3).contains(&count) {
        events.retain_mut(|event| {
            if let Event::Text(s) = event {
                if count == 0 {
                    return false;
                }
                *s = "-".repeat(count);
                count = 0;
            }
            true
        });
    }
}

// Transform only an insertion, never the whole notebook. In particular,
// opening a file, clearing a title or undoing a rename keeps an unnamed
// separator unnamed. The date is part of the same undo step as the marker.
fn name_new_groups(text: &mut String, book: &Notebook, selection: Range<usize>) {
    if !text.contains(['-', '－']) {
        return;
    }
    let first = &book.rows[book.index(selection.start)];
    let last = &book.rows[book.index(selection.end)];
    let left = &first.source[..editor::byte_at(&first.source, selection.start - first.start)];
    let right = &last.source[editor::byte_at(&last.source, selection.end - last.start)..];
    let mut named = String::new();
    let mut date = None;
    let mut copied = 0;
    let mut pos = 0;
    for piece in text.split_inclusive('\n') {
        let prefix = if pos == 0 { left.trim_start() } else { "" };
        pos += piece.len();
        let body = piece.trim_end();
        if body.is_empty() || (!piece.ends_with('\n') && !right.trim().is_empty()) {
            continue;
        }
        let rest = if prefix.is_empty() {
            body.trim_start()
        } else {
            body
        };
        if ["---", "－－－"]
            .iter()
            .any(|marker| marker.strip_prefix(prefix) == Some(rest))
        {
            let date = date.get_or_insert_with(datetime::default_name);
            if date.is_empty() {
                return;
            }
            let at = pos - piece.len() + body.len();
            named.push_str(&text[copied..at]);
            named.push_str(" [");
            named.push_str(date);
            named.push(']');
            copied = at;
        }
    }
    if copied > 0 {
        named.push_str(&text[copied..]);
        *text = named;
    }
}

impl NotebookApp {
    /// Start typing at the end without submitting, formatting or carrying the
    /// expression that happened to be active when the window was hidden.
    #[cfg(any(windows, test))]
    pub(super) fn focus_quick_entry(&mut self, ctx: &egui::Context) {
        // An IME preedit lives in the current selection. Moving that selection
        // before the commit would leave unfinished text in the document.
        if self.ime || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if self.search.is_open() {
            self.search = Default::default();
        }
        ctx.memory_mut(|m| m.close_popup());
        self.candidates.clear();
        self.selected = None;
        self.reveal_candidate = false;
        self.hover = None;
        self.preview = None;
        self.ime_caret = None;

        let last = self.book.rows.len() - 1;
        let row = &self.book.rows[last];
        if row.source.trim().is_empty() && !self.book.locks.contains(&last) {
            self.set_cursor(ctx, row.start);
        } else {
            self.checkpoint(ctx);
            self.document.push('\n');
            self.finish(ctx, self.book.chars + 1);
            self.checkpoint(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn checkpoint(&self, ctx: &egui::Context) {
        // Isolate a paste, conversion or other bulk command from nearby typing.
        let mut state = egui::TextEdit::load_state(ctx, editor_id()).unwrap_or_default();
        let mut undo = state.undoer();
        let range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(self.caret)));
        undo.add_undo(&(range, self.document.clone()));
        state.set_undoer(undo);
        state.store(ctx, editor_id());
    }

    fn finish(&mut self, ctx: &egui::Context, caret: usize) {
        if self.changed(ctx) {
            self.set_cursor(ctx, caret.min(self.book.chars));
        }
    }

    pub(super) fn replace(&mut self, ctx: &egui::Context, range: Range<usize>, insert: &str) {
        let caret = editor::replace(&mut self.document, range, insert);
        self.finish(ctx, caret);
    }

    pub(super) fn whole_lines_selected(&self) -> bool {
        let Range { start, end } = self.selection;
        start < end
            && start == self.book.range(self.book.index(start)).start
            && end >= self.book.range(self.book.index(end - 1)).end
    }

    pub(super) fn delete_selected_lines(&mut self, ctx: &egui::Context) {
        let Range { start, end } = self.selection;
        let first = self.book.index(start);
        let last = self.book.index(end - 1); // A selected newline belongs to the row above.
        if self.book.locks.range(first..=last).next().is_some() {
            self.set_status("已保护锁定行，请先解锁再删除");
            return;
        }
        let range = match self.book.rows.get(last + 1) {
            Some(next) => start..next.start,
            None => start.saturating_sub(1)..end,
        };
        self.checkpoint(ctx);
        self.replace(ctx, range, "");
    }

    pub(super) fn input(&mut self, ctx: &egui::Context) {
        if !ctx.memory(|m| m.has_focus(editor_id())) {
            self.candidates.clear();
            self.ime = false;
            return;
        }
        if !ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Ime(_)
                        | Event::Paste(_)
                        | Event::Copy
                        | Event::Cut
                        | Event::Key { pressed: true, .. }
                )
            })
        }) {
            return;
        }
        // Keep the pre-edit sequence entirely with TextEdit. In particular,
        // do not steal Enter/arrow keys from the IME candidate popup.
        let mut composing = self.ime;
        ctx.input_mut(|i| {
            for event in &mut i.events {
                if let Event::Ime(ime) = event {
                    composing = true;
                    self.ime = matches!(ime,ImeEvent::Preedit(s) if !s.is_empty());
                    if let ImeEvent::Commit(s) = ime {
                        let row = &self.book.rows[self.row()];
                        let byte = editor::byte_at(
                            &row.source,
                            self.selection.start.saturating_sub(row.start),
                        );
                        let (left, right) = row.source.split_at(byte);
                        if crate::inline_math::active(&row.source, byte) {
                            continue;
                        }
                        if !editor::in_note(left) {
                            *s = editor::normalize(s);
                            name_new_groups(s, &self.book, self.selection.clone());
                            if s == "[" {
                                s.push(']');
                                self.ime_caret = Some(self.selection.start + 1);
                            } else if s == "]" && self.selection.is_empty() {
                                s.clear();
                            }
                        } else if self.selection.is_empty()
                            && matches!(s.as_str(), "]" | "】" | "］")
                            && editor::comment_at(left) == left.len()
                            && right.starts_with([']', '】', '］'])
                        {
                            s.clear();
                            self.ime_caret = Some(self.caret + 1);
                        }
                    }
                }
            }
        });
        if composing {
            self.candidates.clear();
            return;
        }
        let key = |mods, k| ctx.input_mut(|i| i.consume_key(mods, k));
        if !self.candidates.is_empty() {
            let count = self.candidates.len();
            if key(Modifiers::NONE, Key::Escape) {
                self.candidates.clear();
                return;
            }
            if key(Modifiers::NONE, Key::ArrowUp) {
                self.selected = Some((self.selected.unwrap_or(0) + count - 1) % count);
                self.reveal_candidate = true;
                return;
            }
            if key(Modifiers::NONE, Key::ArrowDown) {
                self.selected = Some(self.selected.map_or(0, |i| (i + 1) % count));
                self.reveal_candidate = true;
                return;
            }
            if key(Modifiers::NONE, Key::Tab)
                || (self.selected.is_some()
                    && ctx.input(|i| i.modifiers.is_none())
                    && key(Modifiers::NONE, Key::Enter))
            {
                self.pending = Some(Complete(
                    self.candidates[self.selected.unwrap_or(0)].clone(),
                ));
                return;
            }
        }
        let mods = ctx.input(|i| i.modifiers);
        if mods.is_none() && key(Modifiers::NONE, Key::Enter) {
            self.pending = Some(Commit {
                shift: false,
                split: false,
            });
            return;
        }

        let index = self.row();
        let row = &self.book.rows[index];
        let byte = editor::byte_at(&row.source, self.caret - row.start);
        let (left, right) = row.source.split_at(byte);
        // A boundary deletion would silently merge text from a folded group
        // into the header. Reveal the affected line before allowing the edit.
        if self.selection.is_empty() {
            let hidden =
                if right.is_empty() && self.groups.hidden(index + 1) && key(mods, Key::Delete) {
                    Some(index + 1)
                } else if left.is_empty()
                    && index > 0
                    && self.groups.hidden(index - 1)
                    && key(mods, Key::Backspace)
                {
                    Some(index - 1)
                } else {
                    None
                };
            if let Some(n) = hidden {
                self.groups.reveal(n);
                self.galley = None;
                ctx.request_repaint();
                return;
            }
        }
        let formula = crate::inline_math::active(&row.source, byte);
        let note = formula || editor::in_note(left);
        let mut skip = false;
        let mut pair = false;
        let mut paste = false;
        let mut copy_line = false;
        let mut second_slash = false;
        let mut remove_pair = false;
        let mut remove_marker = false;
        ctx.input_mut(|i| {
            if !note && i.events.len() > 1 && matches!(left.trim_start(), "" | "-") {
                join_marker_events(&mut i.events);
            }
            i.events.retain_mut(|event| {
                match event {
                    Event::Copy if self.selection.is_empty() => {
                        copy_line = true;
                        return false;
                    }
                    Event::Paste(s) => {
                        paste = true;
                        if self.settings.smart_paste && !note {
                            *s = editor::paste(s, self.book.names(index));
                        }
                        name_new_groups(s, &self.book, self.selection.clone());
                    }
                    Event::Key {
                        key: Key::Backspace,
                        pressed: true,
                        ..
                    } if self.selection.is_empty() && left.trim() == "//" => {
                        remove_marker = true;
                        return false;
                    }
                    Event::Key {
                        key: Key::Backspace | Key::Delete,
                        pressed: true,
                        ..
                    } if !formula
                        && self.selection.is_empty()
                        && left.ends_with('[')
                        && right.starts_with(']') =>
                    {
                        remove_pair = true;
                        return false;
                    }
                    Event::Text(s) if !s.is_empty() => {
                        let single = s.chars().count() == 1;
                        if single
                            && !formula
                            && matches!(s.as_str(), "]" | "】" | "］")
                            && editor::comment_at(left) == left.len()
                        {
                            skip = right.starts_with([']', '】', '］']);
                            if skip || !note {
                                return false;
                            }
                            *s = "]".into();
                        }
                        if !note {
                            *s = editor::normalize(s);
                            if single && self.selection.is_empty() {
                                let c = s.chars().next().unwrap();
                                if c == '[' {
                                    pair = true;
                                    return false;
                                }
                                if c == '/' && left.trim_end().ends_with('/') {
                                    second_slash = true;
                                    return false;
                                }
                                *s = editor::operator_input(left, c, self.settings.spacing);
                            }
                            name_new_groups(s, &self.book, self.selection.clone());
                        }
                    }
                    _ => (),
                }
                true
            });
        });
        if paste {
            self.checkpoint(ctx);
        }
        if copy_line {
            ctx.copy_text(row.source.clone());
            self.set_status("已复制整行");
        } else if skip {
            self.set_cursor(ctx, self.caret + 1);
        } else if pair {
            editor::replace(&mut self.document, self.selection.clone(), "[]");
            self.finish(ctx, self.caret + 1);
        } else if remove_pair {
            self.replace(ctx, self.caret - 1..self.caret + 1, "");
        } else if remove_marker {
            self.replace(ctx, row.start..self.caret, "");
        } else if second_slash {
            let n = left.chars().rev().take_while(|c| c.is_whitespace()).count();
            self.replace(ctx, self.caret - n..self.caret, "/ ");
        }
    }

    pub(super) fn execute(&mut self, ctx: &egui::Context, action: Command) {
        if self.ime {
            return;
        }
        self.candidates.clear();
        self.search.invalidate();
        self.hover = None;
        let i = self.row();
        let range = self.book.range(i);
        let p = self.settings.precision;
        match action {
            Duplicate => self.duplicate_line(ctx),
            Import => {
                if !self.book.locks.is_empty() {
                    self.set_status("导入将替换文档，请先解锁受保护的行");
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("计算文档", &["txt", "calc", "numi", "md"])
                    .pick_file()
                {
                    match std::fs::read_to_string(path) {
                        Ok(text) => {
                            self.checkpoint(ctx);
                            self.document = clean_document(text);
                            self.finish(ctx, 0);
                            self.book.calculate(p);
                            self.set_status(
                                self.settings
                                    .shortcuts
                                    .hint("已导入，可撤销", shortcuts::Action::Undo),
                            );
                        }
                        Err(e) => self.set_status(format!("导入失败：{e}")),
                    }
                }
            }
            Export => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("计算记录.txt")
                    .add_filter("纯文本", &["txt"])
                    .save_file()
                {
                    match std::fs::write(path, &self.document) {
                        Ok(()) => self.set_status("已导出文档"),
                        Err(e) => self.set_status(format!("导出失败：{e}")),
                    }
                }
            }
            PreviewTotal => {
                self.book.calculate(p);
                self.sum_preview = Some(
                    self.book
                        .sum()
                        .map(|value| self.settings.radix.format(&value, p, None)),
                );
            }
            Total => {
                self.sum_preview = None;
                self.book.calculate(p);
                match self.book.sum() {
                    Ok(v) => {
                        if let Some(value) = literal(&v) {
                            self.checkpoint(ctx);
                            let sep = if self.document.ends_with('\n') {
                                ""
                            } else {
                                "\n"
                            };
                            let last = self.book.chars;
                            self.replace(ctx, last..last, &format!("{sep}[合计] {value}"));
                            self.book.calculate(p);
                            ctx.copy_text(remove_thousands_separators(
                                &self.settings.radix.format(&v, p, None),
                            ));
                            self.set_status("已插入并复制合计，未重复计入旧合计");
                        }
                    }
                    Err(e) => self.set_status(e),
                }
            }
            Money => {
                self.book.calculate(p);
                self.money.open(self.book.rows[i].value(), p);
            }
            Units => {
                self.book.calculate(p);
                let source = self.book.rows[i]
                    .value()
                    .and_then(|v| v.unit)
                    .unwrap_or(Unit::Yuan);
                let Some(target) = source.default_target() else {
                    self.set_status("该币种没有本地换算单位，不提供汇率换算");
                    return;
                };
                self.conversion = (source, target);
                self.show_units = true;
            }
            Convert(from, to) => {
                let first = self.book.index(self.selection.start);
                let last = self.book.index(
                    self.selection
                        .end
                        .saturating_sub(1)
                        .max(self.selection.start),
                );
                self.book.calculate(p);
                let (doc, count) = self.book.convert(first..last + 1, from, to);
                if count == 0 {
                    self.set_status(format!(
                        "已是{}、已锁定或无可换算结果，已跳过",
                        to.label_zh()
                    ));
                } else {
                    self.checkpoint(ctx);
                    self.document = doc;
                    if self.changed(ctx) {
                        self.book.calculate(p);
                        self.set_cursor(ctx, self.book.range(last).end);
                        self.set_status(self.settings.shortcuts.hint(
                            &format!("已换算 {count} 行，可撤销"),
                            shortcuts::Action::Undo,
                        ));
                    }
                }
                self.show_units = false;
            }
            Complete(item) => {
                let caret = syntax::complete(&mut self.document, self.caret, &item);
                self.finish(ctx, caret);
            }
            Insert(text) => self.replace(ctx, self.selection.clone(), &text),
            Function(name) => {
                let range = self.selection.clone();
                let selected = &self.document[editor::byte_at(&self.document, range.start)
                    ..editor::byte_at(&self.document, range.end)];
                if selected.contains('\n') {
                    self.set_status("请选择同一行中的表达式");
                    return;
                }
                let insert = format!("{name}({selected})");
                let empty = range.is_empty();
                self.checkpoint(ctx);
                let end = editor::replace(&mut self.document, range, &insert);
                self.finish(ctx, end - usize::from(empty));
                self.show_functions = false;
            }
            Assign(name) => {
                self.book.calculate(p);
                let row = &self.book.rows[i];
                if row.value().is_none() {
                    self.set_status("请先选择有结果的行");
                    return;
                }
                let existing = row.calculated.as_ref().and_then(|l| l.name.clone());
                self.checkpoint(ctx);
                if let Some(var) = existing {
                    if var != name.to_string() {
                        self.replace(ctx, range.end..range.end, &format!("\n{name} = {var}"));
                    }
                } else {
                    let n = editor::replace(
                        &mut self.document,
                        range.start..range.start,
                        &format!("{name} = "),
                    );
                    self.finish(ctx, n + range.len());
                }
                self.book.calculate(p);
            }
            CopyExpression => {
                let text = if self.selection.is_empty() {
                    &self.book.rows[i].source
                } else {
                    &self.document[editor::byte_at(&self.document, self.selection.start)
                        ..editor::byte_at(&self.document, self.selection.end)]
                };
                ctx.copy_text(
                    text.split('\n')
                        .map(editor::compact)
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                self.set_status("已复制算式，不含标签与注释");
            }
            Comment => {
                let line = &self.book.rows[i].source;
                let pos = editor::comment_at(line);
                if pos < line.len() {
                    self.set_cursor(ctx, range.end);
                } else {
                    self.replace(
                        ctx,
                        range.end..range.end,
                        if line.is_empty() { "// " } else { " // " },
                    );
                }
            }
            Lock => {
                if !self.book.locks.remove(&i) && !self.book.rows[i].source.trim().is_empty() {
                    self.book.locks.insert(i);
                }
                self.galley = None;
                self.focus_editor = true;
            }
            Clear => {
                self.checkpoint(ctx);
                // Retain line numbers if any locks exist, including non-adjacent ones.
                self.document = if self.book.locks.is_empty() {
                    String::new()
                } else {
                    self.book
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(i, row)| {
                            if self.book.locks.contains(&i) {
                                row.source.as_str()
                            } else {
                                ""
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.finish(ctx, 0);
            }
            Commit { shift, split } => self.commit(ctx, shift, split),
        }
    }

    fn commit(&mut self, ctx: &egui::Context, shift: bool, split: bool) {
        let i = self.row();
        let range = self.book.range(i);
        let p = self.settings.precision;
        // Plain Enter inside an expression splits the source verbatim, before
        // formatting or carrying a value. At the end it still submits the row.
        let insert_line = self.selection.is_empty()
            && ((!shift && self.caret < range.end) || self.book.rows[i].source.trim().is_empty());
        if split || insert_line {
            self.checkpoint(ctx);
            self.replace(ctx, self.selection.clone(), "\n");
            self.checkpoint(ctx);
            self.book.calculate(p);
            return;
        }
        if self.settings.spacing {
            let line = editor::formatted(&self.book.rows[i].source);
            if line != self.book.rows[i].source {
                self.replace(ctx, range, &line);
            }
        }
        self.book.calculate(p);
        let row = &self.book.rows[i];
        let carry = row.value().and_then(literal);
        if carry.is_some()
            && let Some(result) = row.labels.last()
            && !self
                .history
                .first()
                .is_some_and(|h| h.expression == row.source && h.result == *result)
        {
            if self.history.len() >= 200
                && let Some(at) = self.history.iter().rposition(|r| !r.locked)
            {
                self.history.remove(at);
            }
            if self.history.len() < 200 {
                self.history.insert(
                    0,
                    Record {
                        expression: row.source.clone(),
                        result: result.clone(),
                        locked: false,
                    },
                );
            }
        }
        let next = self.book.rows.get(i + 1);
        // Reuse blank lines (including indentation), never jump into the
        // following expression. Only Shift+Enter forces carry before content.
        let blank = next.filter(|r| r.source.trim().is_empty());
        let insert = self.settings.carry && (shift || next.is_none() || blank.is_some());
        let value = if insert {
            carry.unwrap_or_default()
        } else {
            String::new()
        };
        if let Some(row) = blank {
            if !value.is_empty() {
                self.replace(ctx, row.start..row.start, &value);
            } else {
                self.set_cursor(ctx, row.start);
            }
        } else {
            let end = self.book.range(i).end;
            self.checkpoint(ctx);
            self.replace(ctx, end..end, &format!("\n{value}"));
            self.checkpoint(ctx);
        }
        // A new empty row should not hide the expression just submitted.
        if !self.settings.live {
            self.book.calculate(p);
        }
    }
}
