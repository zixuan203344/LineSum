use super::*;

impl NotebookApp {
    /// Duplicate a logical source row, never just a wrapped fragment or the
    /// selected substring. Preserve both the caret column and selection direction.
    pub(super) fn duplicate_line(&mut self, ctx: &egui::Context) {
        // A selected newline belongs to the preceding line, even when the
        // active end of the selection is just past the newline.
        let active = if self.selection.is_empty() {
            self.caret
        } else {
            self.caret.min(self.selection.end - 1)
        };
        let row = self.book.index(active);
        let line = self.book.range(row);
        let caret = self.caret.min(line.end) - line.start;
        let anchor = if self.selection.start < line.start || self.selection.end > line.end + 1 {
            caret // For a multi-line selection duplicate only its active row.
        } else if self.caret == self.selection.start {
            self.selection.end.min(line.end) - line.start
        } else {
            self.selection.start - line.start
        };

        self.checkpoint(ctx);
        let copy = format!("\n{}", self.book.rows[row].source);
        editor::replace(&mut self.document, line.end..line.end, &copy);
        if !self.changed(ctx) {
            return;
        }

        // The notebook matches the longest unchanged prefix. If the next
        // source row was identical and locked, that slot still represents
        // the original lock. Keep it there (also for undo) and focus the copy.
        let mut next = row + 1;
        while self.book.locks.contains(&next) {
            next += 1;
        }
        let start = self.book.rows[next].start;
        self.set_cursor(ctx, start + caret);
        if anchor != caret {
            self.selection = start + anchor.min(caret)..start + anchor.max(caret);
            let mut state = egui::TextEdit::load_state(ctx, editor_id()).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start + anchor),
                CCursor::new(start + caret),
            )));
            state.store(ctx, editor_id());
        }
        self.checkpoint(ctx);
    }
}
