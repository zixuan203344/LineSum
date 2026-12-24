//! Thousands separators are paint, not edits. TextEdit, formulas and search
//! always see the original string, byte ranges and one cursor stop per character.
use super::{Notebook, egui, view::notebook_layout};
use egui::text::{Fonts, LayoutJob};
use std::sync::Arc;

#[derive(PartialEq)]
struct Mark {
    byte: usize,
    index: usize,
    // None inserts a visual comma; Some hides the given source punctuation.
    hidden: Option<char>,
}

#[derive(Default)]
pub(super) struct DisplayGrouping {
    key: (u64, bool),
    marks: Vec<Mark>,
}

impl DisplayGrouping {
    /// The editor can lay out new text before the notebook has evaluated it.
    /// Only reuse marks on matching rows. A later calculation (including a
    /// manual Enter with no text change) may alter the projection.
    pub(super) fn refresh(
        &mut self,
        book: &Notebook,
        show: bool,
        text: &str,
        same_text: bool,
    ) -> bool {
        let key = (book.grouping_revision(), show);
        if same_text && self.key == key {
            return false;
        }
        self.key = key;
        let mut marks = Vec::new();
        if show || text.contains([',', '，']) {
            let mut byte = 0;
            let mut index = 0;
            for (n, (line, row)) in text.split('\n').zip(&book.rows).enumerate() {
                if line == row.source {
                    let offsets = row.grouping_marks(show);
                    if !offsets.is_empty() {
                        let mut chars = line.char_indices().enumerate();
                        for &col in offsets {
                            if let Some((_, (at, c))) = chars.find(|&(i, _)| i == col) {
                                marks.push(Mark {
                                    byte: byte + at,
                                    index: index + col,
                                    hidden: (!show).then_some(c),
                                });
                            }
                        }
                    }
                    index += book.range(n).len() + 1;
                } else {
                    index += line.chars().count() + 1;
                }
                byte += line.len() + 1;
            }
        }
        if self.marks == marks {
            return false;
        }
        self.marks = marks;
        true
    }

    pub(super) fn layout(&self, fonts: &Fonts, mut job: LayoutJob) -> egui::Galley {
        if self.marks.is_empty() {
            return notebook_layout(fonts, job);
        }
        // Shape the visible numbers with their real fonts, colors and wrapping.
        // Preserve section indices so a formula can request a second layout.
        let source = std::mem::take(&mut job.text);
        job.text.reserve(source.len() + 2 * self.marks.len());
        let mut ranges = Vec::with_capacity(job.sections.len());
        let mut marks = self.marks.iter().peekable();
        for section in &mut job.sections {
            let range = &mut section.byte_range;
            ranges.push(range.clone());
            let mut start = range.start;
            range.start = job.text.len();
            while let Some(mark) = marks.next_if(|m| m.byte < range.end) {
                job.text.push_str(&source[start..mark.byte]);
                start = mark.byte;
                if let Some(c) = mark.hidden {
                    job.text.push('\u{2063}'); // epaint's zero-width invisible separator
                    start += c.len_utf8();
                } else {
                    job.text.push(',');
                }
            }
            job.text.push_str(&source[start..range.end]);
            range.end = job.text.len();
        }
        let mut galley = notebook_layout(fonts, job);
        let job = Arc::make_mut(&mut galley.job);
        job.text = source;
        for (section, range) in job.sections.iter_mut().zip(ranges) {
            section.byte_range = range;
        }

        // Keep the painted quads, but merge synthetic commas into the preceding
        // digit's hit box. A hidden source comma retains its zero-width position.
        let mut marks = self.marks.iter().peekable();
        let mut index = 0;
        for row in &mut galley.rows {
            if marks
                .peek()
                .is_some_and(|m| m.index < index + row.glyphs.len())
            {
                let mut kept = 0;
                for i in 0..row.glyphs.len() {
                    let mut glyph = row.glyphs[i];
                    if let Some(mark) = marks.next_if(|m| m.index == index + kept) {
                        if let Some(c) = mark.hidden {
                            glyph.chr = c;
                        } else {
                            debug_assert_eq!(glyph.chr, ',');
                            if kept > 0 {
                                row.glyphs[kept - 1].advance_width += glyph.advance_width;
                            }
                            continue;
                        }
                    }
                    row.glyphs[kept] = glyph;
                    kept += 1;
                }
                row.glyphs.truncate(kept);
            }
            index += row.char_count_including_newline();
        }
        debug_assert!(marks.next().is_none());
        galley
    }
}
