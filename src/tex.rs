//! Keep the editor's UTF-8 source intact. Inactive math occupies transparent
//! glyphs of the right width and height; only visible equations get painted.
//! The cursor, undo history, clipboard and save file always use source offsets.
mod layout;
mod parser;

use crate::{inline_math, syntax::Appearance};
use eframe::egui::{
    self, Color32, FontFamily, FontId, Galley, Pos2, Ui,
    epaint::text::{
        FontInsert, FontPriority, InsertFontFamily, LayoutJob, LayoutSection, TextFormat,
    },
    pos2,
};
use layout::{MathBox, Typesetter};
use std::{collections::HashMap, ops::Range, sync::Arc};

struct Slot {
    row: usize,
    visual: usize,
    col: usize,
    chars: Range<usize>,
    layout: Option<Arc<MathBox>>,
    deferred: bool,
}

// Keep cheap measurements even after a formula scrolls offscreen. Dropping
// its glyphs must not change the document height or move the scroll thumb.
#[derive(Default)]
struct Cached {
    size: Option<egui::Vec2>,
    glyphs: Option<Arc<MathBox>>,
    used: bool,
    in_window: bool,
}

#[derive(Default)]
pub(crate) struct Formulas {
    slots: Vec<Slot>,
    cache: HashMap<String, Cached>,
    // Key includes DPI because cached glyph meshes use the current font atlas.
    key: Option<(f32, f32, Color32, bool)>,
    editing: Option<usize>,
    window: Range<usize>,
    tried_font: bool,
    pending_font: bool,
    refresh_font: bool,
}

const FAMILY: &str = "LineSum Math";

// Optional local math glyphs, loaded once on the first actual formula, never
// for a currency sign. Without them egui's standard font families still work.
fn add_math_font(ctx: &egui::Context) -> bool {
    let Some(dir) = std::env::var_os("WINDIR") else {
        return false;
    };
    let path = std::path::PathBuf::from(dir)
        .join("Fonts")
        .join("cambria.ttc");
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    if !bytes.starts_with(b"ttcf")
        || bytes.len() < 16
        || u32::from_be_bytes(bytes[8..12].try_into().unwrap()) < 2
    {
        return false;
    }
    let mut data = egui::FontData::from_owned(bytes);
    data.index = 1;
    ctx.add_font(FontInsert {
        name: FAMILY.into(),
        data,
        families: vec![InsertFontFamily {
            family: FontFamily::Name(FAMILY.into()),
            priority: FontPriority::Highest,
        }],
    });
    true
}

fn inside(span: &Range<usize>, caret: Option<usize>) -> bool {
    caret.is_some_and(|c| span.start < c && c < span.end)
}

// Transfer ordinary syntax sections before the math span and cut out only
// the part overlapped by it (a label or comment may straddle both edges).
fn take_span(
    old: &mut std::iter::Peekable<std::vec::IntoIter<LayoutSection>>,
    out: &mut Vec<LayoutSection>,
    span: Range<usize>,
) {
    while let Some(section) = old.peek_mut() {
        if section.byte_range.start >= span.end {
            break;
        }
        if section.byte_range.end <= span.start {
            out.push(old.next().unwrap());
            continue;
        }
        if section.byte_range.start < span.start {
            let mut head = section.clone();
            head.byte_range.end = span.start;
            out.push(head);
        }
        if section.byte_range.end > span.end {
            section.byte_range.start = span.end;
            break;
        }
        old.next();
    }
}

impl Formulas {
    // A child viewport may run another egui pass during the same parent
    // frame. Delay atlas changes until after all windows have been drawn.
    pub fn finish_frame(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.pending_font) && add_math_font(ctx) {
            ctx.request_repaint();
        }
    }

    pub fn prepare(
        &mut self,
        ui: &Ui,
        job: &mut LayoutJob,
        appearance: &Appearance,
        caret: Option<usize>,
        peek: Option<usize>,
    ) {
        self.slots.clear();
        self.editing = None;
        if !job.text.contains(['$', '＄']) {
            self.cache.clear();
            return;
        }
        let family = FontFamily::Name(FAMILY.into());
        let math_font = self.tried_font && ui.fonts(|f| f.families().contains(&family));
        let size = appearance.font_size();
        let scale = ui.ctx().pixels_per_point();
        let [r, g, b] = appearance.theme().syntax[0];
        let color = Color32::from_rgb(r, g, b);
        let key = (size, scale, color, math_font);
        if self.key != Some(key) {
            self.key = Some(key);
            self.cache.clear();
        }
        if self.window.is_empty() {
            self.window = 0..64;
        }
        let mut old = std::mem::take(&mut job.sections).into_iter().peekable();
        job.sections.reserve(old.len());
        let mut line_byte = 0;
        let mut line_char = 0;
        let mut budget = 48;
        for (row, line) in job.text.split_inclusive('\n').enumerate() {
            let mut col = 0;
            let mut last = 0;
            if line.contains(['$', '＄']) && peek != Some(row) && !crate::engine::is_separator(line)
            {
                for relative in inline_math::spans(line).take(512) {
                    let bytes = line_byte + relative.start..line_byte + relative.end;
                    // Folded rows have zero-height source sections.
                    while old.peek().is_some_and(|s| s.byte_range.end <= bytes.start) {
                        job.sections.push(old.next().unwrap());
                    }
                    if old.peek().is_some_and(|s| s.format.line_height == Some(0.)) {
                        continue;
                    }
                    let source = &line[relative.clone()];
                    col += line[last..relative.start].chars().count();
                    let count = source.chars().count();
                    let from = line_char + col;
                    let chars = from..from + count;
                    let mut content = source.chars();
                    content.next();
                    let closing = content.next_back().unwrap();
                    let body = content.as_str();
                    let editing = inside(&chars, caret);
                    let visible = self.window.contains(&row);
                    // A missing size on an existing entry means that this
                    // expression did not parse. Don't retry it every frame.
                    let needs_layout = self
                        .cache
                        .get(body)
                        .is_none_or(|c| c.size.is_some() && c.glyphs.is_none());
                    if editing {
                        self.editing = Some(from);
                    } else if visible && needs_layout && budget > 0 && body.len() <= 4096 {
                        budget -= 1;
                        let layout = parser::parse(body).and_then(|tree| {
                            if !self.tried_font {
                                self.tried_font = true;
                                self.pending_font = !ui.fonts(|f| f.families().contains(&family));
                                self.refresh_font = true;
                            }
                            let result = ui.fonts(|fonts| {
                                Typesetter {
                                    fonts,
                                    family: if math_font {
                                        family.clone()
                                    } else {
                                        FontFamily::Proportional
                                    },
                                    color,
                                }
                                .layout(&tree, size * 1.12)
                            });
                            (!result.shapes.is_empty() && result.width > 0.)
                                .then(|| Arc::new(result))
                        });
                        self.cache.insert(
                            body.to_owned(),
                            Cached {
                                size: layout.as_ref().map(|m| egui::vec2(m.width, m.height())),
                                glyphs: layout,
                                ..Default::default()
                            },
                        );
                    }
                    let mut layout = None;
                    let mut measured = None;
                    let mut deferred = !editing && body.len() <= 4096;
                    if let Some(entry) = self.cache.get_mut(body) {
                        entry.used = true;
                        entry.in_window |= visible;
                        if !editing {
                            measured = entry.size;
                            if visible {
                                layout = entry.glyphs.clone();
                            }
                            deferred = measured.is_some() && layout.is_none();
                        }
                    }
                    take_span(&mut old, &mut job.sections, bytes.clone());
                    let mut format = TextFormat {
                        color,
                        font_id: FontId::monospace(size),
                        line_height: Some(appearance.line_height()),
                        ..Default::default()
                    };
                    if measured.is_some_and(|m| m.x + 6. > job.wrap.max_width) {
                        // An oversized formula must remain readable and editable
                        // rather than being cropped by the result column.
                        measured = None;
                        layout = None;
                        deferred = false;
                    }
                    if let Some(m) = measured {
                        let width = m.x + 6.;
                        let step = (width * scale / (count - 1) as f32).floor() / scale;
                        format.font_id = FontId::monospace(0.1);
                        format.color = Color32::TRANSPARENT;
                        format.line_height = Some(appearance.line_height().max(m.y + 6.));
                        format.extra_letter_spacing = step;
                        let end = bytes.end - closing.len_utf8();
                        job.sections.push(LayoutSection {
                            leading_space: 0.,
                            byte_range: bytes.start..end,
                            format: format.clone(),
                        });
                        // Place the final delimiter at the far edge. Distributing
                        // the advance lets a click inside enter the editable span.
                        job.sections.push(LayoutSection {
                            leading_space: width - step * (count - 2) as f32,
                            byte_range: end..bytes.end,
                            format,
                        });
                    } else {
                        job.sections.push(LayoutSection {
                            leading_space: 0.,
                            byte_range: bytes,
                            format,
                        });
                    }
                    self.slots.push(Slot {
                        row,
                        visual: row,
                        col,
                        chars,
                        layout,
                        deferred,
                    });
                    col += count;
                    last = relative.end;
                }
            }
            line_byte += line.len();
            line_char += col + line[last..].chars().count();
        }
        job.sections.extend(old);
        self.cache.retain(|_, entry| {
            if !std::mem::take(&mut entry.in_window) {
                entry.glyphs = None;
            }
            std::mem::take(&mut entry.used)
        });
    }

    /// Locate visual rows once per layout, never by rescanning the galley
    /// for each formula in every frame. A rendered formula is a single box:
    /// force a break before it if the line would split its placeholder.
    pub fn wrap_slots(&mut self, galley: &Galley, allow_retry: bool) -> Option<LayoutJob> {
        if self.slots.is_empty() || !galley.job.wrap.max_width.is_finite() {
            return None;
        }
        let mut retry = None;
        let mut visual = 0;
        let mut start = 0;
        for slot in &mut self.slots {
            if slot.layout.is_none() {
                continue;
            }
            while visual + 1 < galley.rows.len() {
                let next = start + galley.rows[visual].char_count_including_newline();
                if slot.chars.start < next {
                    break;
                }
                start = next;
                visual += 1;
            }
            slot.visual = visual;
            slot.col = slot.chars.start - start;
            let row = &galley.rows[visual];
            if allow_retry && slot.col > 0 && slot.chars.end > start + row.glyphs.len() {
                let job = retry.get_or_insert_with(|| (*galley.job).clone());
                let section = row.glyphs[slot.col].section_index as usize;
                // epaint resets the leading offset at a soft line break.
                job.sections[section].leading_space = job.wrap.max_width + 1.;
                job.wrap.break_anywhere = true;
            }
        }
        retry
    }

    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        galley: &Galley,
        origin: Pos2,
        visible: Range<usize>,
        caret: Option<usize>,
    ) -> bool {
        self.window = visible.start.saturating_sub(10)..visible.end + 10;
        let mut relayout = std::mem::take(&mut self.refresh_font);
        let editing = caret.and_then(|pos| {
            let idx = self.slots.partition_point(|slot| slot.chars.end <= pos);
            self.slots
                .get(idx)
                .filter(|s| inside(&s.chars, caret))
                .map(|s| s.chars.start)
        });
        relayout |= editing != self.editing;
        let first = self.slots.partition_point(|slot| slot.row < visible.start);
        for slot in self.slots[first..]
            .iter()
            .take_while(|s| s.row < visible.end)
        {
            relayout |= slot.deferred;
            if let Some(m) = &slot.layout {
                let row = &galley.rows[slot.visual];
                let x = origin.x + row.x_offset(slot.col) + 3.;
                if x < painter.clip_rect().right() && x + m.width > painter.clip_rect().left() {
                    let y = origin.y + row.rect.center().y + (m.up - m.down) * 0.5;
                    m.paint(painter, pos2(x, y));
                }
            }
        }
        relayout
    }

    #[cfg(test)]
    pub fn rendered(&self) -> usize {
        self.slots.iter().filter(|s| s.layout.is_some()).count()
    }
}
