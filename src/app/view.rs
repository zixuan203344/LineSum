use super::*;
use egui::{Align2, Rect, Sense, TextEdit, Ui, pos2, vec2};

#[derive(Default)]
pub(super) struct WrappedLines {
    starts: Vec<usize>,
}

impl WrappedLines {
    // One boundary per logical source line, plus a sentinel. The unwrapped
    // editor needs no index, no allocation, and no extra scan.
    fn rebuild(&mut self, galley: &egui::Galley) {
        self.starts.clear();
        if galley.job.wrap.max_width.is_finite() {
            self.starts.push(0);
            self.starts.extend(
                galley
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| row.ends_with_newline.then_some(i + 1)),
            );
            self.starts.push(galley.rows.len());
        }
    }

    pub(super) fn line(&self, visual: usize) -> usize {
        if self.starts.is_empty() {
            visual
        } else {
            self.starts
                .partition_point(|&start| start <= visual)
                .saturating_sub(1)
        }
    }

    pub(super) fn range(&self, line: usize) -> Range<usize> {
        if self.starts.is_empty() {
            line..line + 1
        } else {
            self.starts[line]..self.starts[line + 1]
        }
    }
}

const WRAP_INDENT: f32 = 20.;

// egui centers line boxes, but its explicit line_height adds leading only
// below the glyphs. Split it evenly so input, results and both gutters share
// an optical center. Only move glyph quads, not hit boxes or selection fills.
// The notebook already caches the galley; build it directly to avoid cloning
// the full text mesh out of the global font cache on every edit.
pub(super) fn notebook_layout(
    fonts: &egui::text::Fonts,
    job: egui::text::LayoutJob,
) -> egui::Galley {
    let scale = fonts.pixels_per_point();
    let mut galley = egui::epaint::text::layout(&mut fonts.lock().fonts, Arc::new(job));
    let mut continuation = false;
    for row in &mut galley.rows {
        if continuation {
            // Shift glyph metrics as well as the mesh, so mouse hit tests,
            // selections and caret motion use the same hanging indent.
            let shift = vec2(WRAP_INDENT, 0.);
            row.rect = row.rect.translate(shift);
            for glyph in &mut row.glyphs {
                glyph.pos += shift;
            }
            row.visuals.mesh.translate(shift);
            galley.rect.max.x = galley.rect.max.x.max(row.rect.right());
        }
        continuation = !row.ends_with_newline;
        let visuals = &mut row.visuals;
        let vertices = &mut visuals.mesh.vertices[visuals.glyph_vertex_range.clone()];
        let glyphs = row.glyphs.iter_mut().filter(|g| !g.uv_rect.is_nothing());
        for (g, quad) in glyphs.zip(vertices.as_chunks_mut::<4>().0) {
            let dy = (0.5 * (g.line_height - g.font_height) * scale).round() / scale;
            g.uv_rect.offset.y += dy;
            for v in quad {
                v.pos.y += dy;
            }
        }
        visuals.mesh_bounds = visuals.mesh.calc_bounds();
        galley.mesh_bounds = galley.mesh_bounds.union(visuals.mesh_bounds);
    }
    galley
}

fn highlight_rect(
    row: &egui::epaint::text::Row,
    columns: Range<usize>,
    origin: egui::Pos2,
    bounds: Rect,
    current: bool,
) -> egui::Shape {
    let left = origin.x + row.x_offset(columns.start);
    let right = (origin.x + row.x_offset(columns.end)).max(left + 2.);
    let area = Rect::from_min_max(
        pos2(left, bounds.top() + 1.),
        pos2(right, bounds.bottom() - 1.),
    )
    .intersect(bounds);
    let color = if current {
        Color32::from_rgba_unmultiplied(255, 142, 32, 163)
    } else {
        Color32::from_rgba_unmultiplied(246, 198, 43, 88)
    };
    if area.is_positive() {
        egui::Shape::rect_filled(area, 2., color)
    } else {
        egui::Shape::Noop
    }
}

impl NotebookApp {
    pub(super) fn notebook(&mut self, ui: &mut Ui) {
        let theme = self.settings.appearance.theme();
        let ctx = ui.ctx().clone();
        let peek = ctx.input(|i| i.modifiers.alt).then(|| self.row());
        if self.peek != peek || self.scale != ctx.pixels_per_point() {
            self.peek = peek;
            self.galley = None;
            self.scale = ctx.pixels_per_point();
        }
        let height = ui.available_height().max(42.);
        let mut anchor = None;
        let mut hit = None;
        let mut menu = false;
        egui::ScrollArea::vertical()
            .id_salt("notebook_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                let origin = ui.next_widget_position();
                let right = origin.x + width - 8.;
                let gutter = if self.book.rows.len() > 999 { 54. } else { 38. };
                // Both number columns are independent of expression scrolling.
                let right_numbers = self.settings.appearance.show_right_numbers;
                let result_right = if right_numbers { right - gutter } else { right };
                let divider =
                    result_right - ((result_right - origin.x - gutter) * 0.32).clamp(146., 490.);
                let editor_width = (divider - origin.x - gutter - 6.).max(110.);
                // Reserve a layer below TextEdit. We only know the exact row
                // bounds once egui has laid out this frame's edited text.
                let background = ui.painter().add(egui::Shape::Noop);
                let rect =
                    Rect::from_min_size(origin + vec2(gutter, 0.), vec2(editor_width, height));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                let appearance = &self.settings.appearance;
                let font_size = appearance.font_size();
                let wrap = self.settings.wrap_expressions;
                let text_width = (editor_width - 9.).floor();
                let wrap_width = if wrap {
                    text_width - WRAP_INDENT
                } else {
                    f32::INFINITY
                };
                let cache = &mut self.galley;
                let grouping = &mut self.grouping;
                let show_grouping = self.settings.grouping;
                let book = &self.book;
                let wrapped = &mut self.wrapped_lines;
                let overflow = !wrap && cache.as_ref().is_some_and(|g| g.size().x > text_width);
                let groups = &self.groups;
                let formulas = &mut self.formulas;
                let focused = |ctx: &egui::Context| {
                    ctx.memory(|m| m.has_focus(editor_id())) && ctx.input(|i| i.focused)
                };
                let edit_position = (focused(&ctx)
                    || self.search.is_open() && !self.selection.is_empty())
                .then_some(self.caret);
                let locks = &self.book.locks;
                let mut layout = |ui: &Ui, text: &str, _width: f32| {
                    let same_text = cache.as_ref().is_some_and(|g| g.text() == text);
                    let regroup = grouping.refresh(book, show_grouping, text, same_text);
                    if same_text
                        && !regroup
                        && let Some(old) = cache.as_ref()
                        && old.job.wrap.max_width == wrap_width
                    {
                        return old.clone();
                    }
                    let mut job =
                        appearance.highlight_rows(text, peek, locks, |n| groups.hidden(n));
                    job.wrap.max_width = wrap_width;
                    formulas.prepare(ui, &mut job, appearance, edit_position, peek);
                    appearance.fonts.style_job(&mut job);
                    appearance.fonts.style_sizes(
                        &mut job,
                        appearance.font_size(),
                        appearance.text_size(),
                    );
                    let mut galley = ui.fonts(|f| grouping.layout(f, job));
                    if let Some(adjusted) = formulas.wrap_slots(&galley, true) {
                        galley = ui.fonts(|f| grouping.layout(f, adjusted));
                        formulas.wrap_slots(&galley, false);
                    }
                    wrapped.rebuild(&galley);
                    let galley = Arc::new(galley);
                    *cache = Some(galley.clone());
                    galley
                };
                // Never show a bar for rounding differences between the outer
                // frame and the text margin, or let it swallow vertical wheel input.
                let mut scroll = egui::ScrollArea::horizontal()
                    .id_salt("editor_horizontal")
                    .auto_shrink([false, false]);
                if !overflow {
                    scroll = scroll.horizontal_scroll_offset(0.).scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                    );
                }
                let mut target = None;
                let output = scroll
                    .show(&mut child, |ui| {
                        let output = TextEdit::multiline(&mut self.document)
                            .id(editor_id())
                            .code_editor()
                            .return_key(None)
                            .font(FontId::monospace(font_size))
                            .margin(egui::Margin::same(4))
                            .desired_width(text_width)
                            .min_size(vec2(text_width + 8., height - 2.))
                            .frame(false)
                            .layouter(&mut layout)
                            .show(ui);
                        // egui normally drops focus on Esc before the app can
                        // dismiss completion or honor a rebound Close command.
                        if output.response.has_focus() {
                            ctx.memory_mut(|m| {
                                m.set_focus_lock_filter(
                                    editor_id(),
                                    egui::EventFilter {
                                        tab: true,
                                        horizontal_arrows: true,
                                        vertical_arrows: true,
                                        escape: true,
                                    },
                                )
                            });
                        }
                        if std::mem::take(&mut self.scroll_to_cursor) {
                            let caret = output
                                .galley
                                .pos_from_ccursor(CCursor::new(self.caret))
                                .translate(output.galley_pos.to_vec2())
                                .expand(6.);
                            ui.scroll_to_rect_animation(
                                caret,
                                None,
                                egui::style::ScrollAnimation::none(),
                            );
                            target = Some(caret);
                        }
                        output
                    })
                    .inner;
                // The horizontal ScrollArea consumes both axes in egui, even
                // though only its parent can scroll to the requested row.
                if let Some(caret) = target {
                    ui.scroll_to_rect_animation(caret, None, egui::style::ScrollAnimation::none());
                }
                let galley = &output.galley;
                if !wrap && overflow != (galley.size().x > text_width) {
                    ctx.request_repaint();
                }
                let h = output.response.rect.height().max(height);
                ui.allocate_space(vec2(width, h));
                let changed = output.response.changed();
                let ime_caret = self.ime_caret.take();
                if changed && !self.changed(&ctx) {
                    return;
                }
                if let Some(caret) = ime_caret {
                    self.set_cursor(&ctx, caret.min(self.book.chars));
                } else if let Some(cursor) = output.cursor_range {
                    let old = self.caret;
                    self.caret = cursor.primary.ccursor.index.min(self.book.chars);
                    self.selection = cursor.as_sorted_char_range();
                    if self.groups.hidden(self.row()) {
                        let target = self.row();
                        // Arrow keys traverse the *visible* document; editing,
                        // selecting or jumping into a hidden row reveals it.
                        if !changed
                            && self.selection.is_empty()
                            && let Some(header) = self.book.preceding_separator(target)
                            && ctx.input(|i| {
                                [
                                    egui::Key::ArrowUp,
                                    egui::Key::ArrowDown,
                                    egui::Key::ArrowLeft,
                                    egui::Key::ArrowRight,
                                ]
                                .iter()
                                .any(|&k| i.key_pressed(k))
                            })
                        {
                            let after = self.book.section_end(header);
                            let go_back = self.caret < old || after >= self.book.rows.len();
                            let next = if go_back {
                                self.book.range(header).end
                            } else {
                                self.book.range(after).start
                            };
                            self.set_cursor(&ctx, next);
                        } else if self.groups.reveal(target) {
                            self.galley = None;
                            ctx.request_repaint();
                        }
                    }
                    if changed
                        && !self.ime
                        && self.settings.autocomplete
                        && self.selection.is_empty()
                    {
                        self.suggest(false);
                    } else if self.caret != old || !self.selection.is_empty() {
                        self.candidates.clear();
                    }
                }
                // TextEdit temporarily loses focus on pointer-down in the list.
                // Keep its anchor during that frame so the row can receive release.
                if !self.candidates.is_empty() {
                    let rect = galley
                        .pos_from_ccursor(CCursor::new(self.caret))
                        .translate(output.galley_pos.to_vec2());
                    if output
                        .text_clip_rect
                        .intersect(ui.clip_rect())
                        .intersects(rect)
                    {
                        anchor = Some(rect);
                    }
                }
                if self.settings.live && !self.ime {
                    self.preview = self.book.preview(self.caret);
                } else {
                    self.preview = None;
                }
                if output.response.secondary_clicked()
                    && self.selection.is_empty()
                    && let Some(pointer) = output.response.interact_pointer_pos()
                {
                    let at = galley
                        .cursor_from_pos(pointer - output.galley_pos)
                        .ccursor
                        .index;
                    self.set_cursor(&ctx, at.min(self.book.chars));
                }
                output.response.context_menu(|ui| {
                    use shortcuts::Action as Hot;
                    for (label, action, key) in [
                        ("复制当前行", Command::Duplicate, Some(Hot::Duplicate)),
                        (
                            "复制表达式",
                            Command::CopyExpression,
                            Some(Hot::CopyExpression),
                        ),
                        ("添加注释", Command::Comment, Some(Hot::Comment)),
                        ("锁定 / 解锁", Command::Lock, Some(Hot::Lock)),
                        ("合计", Command::Total, Some(Hot::Total)),
                        ("单位换算", Command::Units, Some(Hot::Units)),
                        ("金额转换", Command::Money, None),
                    ] {
                        let shortcut = key
                            .map(|k| self.settings.shortcuts.label(k))
                            .unwrap_or_default();
                        if ui
                            .add(egui::Button::new(label).shortcut_text(shortcut))
                            .clicked()
                        {
                            self.pending = Some(action);
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if self.settings.ai.enabled && ui.button("AI 助手…").clicked() {
                        self.open_ai();
                        ui.close_menu();
                    }
                    if ui.button("设置").clicked() {
                        self.open_settings(&ctx);
                        ui.close_menu();
                    }
                    if ui.button("清空未锁定行").clicked() {
                        self.pending = Some(Command::Clear);
                        ui.close_menu();
                    }
                });
                menu = output.response.context_menu_opened();

                let painter = ui.painter().clone();
                painter.vline(
                    divider,
                    origin.y..=origin.y + h,
                    egui::Stroke::new(1_f32, theme.border),
                );
                if right_numbers {
                    painter.vline(
                        result_right + 3.,
                        origin.y..=origin.y + h,
                        egui::Stroke::new(1_f32, theme.border.gamma_multiply(0.65)),
                    );
                }
                let dy = output.galley_pos.y;
                let clip = ui.clip_rect();
                let first = galley
                    .rows
                    .partition_point(|r| r.rect.bottom() + dy < clip.top());
                let last = galley
                    .rows
                    .partition_point(|r| r.rect.top() + dy <= clip.bottom());
                let first_line = self.wrapped_lines.line(first);
                let end_line = if last > first {
                    self.wrapped_lines.line(last - 1) + 1
                } else {
                    first_line
                };
                if self.formulas.paint(
                    &ui.painter_at(output.text_clip_rect),
                    galley,
                    output.galley_pos,
                    first_line..end_line,
                    (focused(&ctx) || self.search.is_open() && !self.selection.is_empty())
                        .then_some(self.caret),
                ) {
                    self.galley = None;
                    ctx.request_repaint();
                }
                let current = self.row();
                let mut copied = false;
                let mut activate = None;
                let mut shapes = Vec::new();
                // Only allocate result widgets for visible rows. Use the actual
                // text galley for alignment even on a fractional DPI monitor.
                for n in first_line..end_line {
                    let visual = self.wrapped_lines.range(n);
                    let r = &galley.rows[visual.start];
                    if self.groups.hidden(n) || r.rect.height() <= 0. {
                        continue;
                    }
                    let Some(row) = self.book.rows.get(n) else {
                        break;
                    };
                    let y = r.rect.center().y + dy;
                    let x = origin.x + gutter - 8.;
                    let full = Rect::from_min_max(
                        pos2(origin.x.max(clip.left()), r.rect.top() + dy),
                        pos2(
                            right.min(clip.right()),
                            galley.rows[visual.end - 1].rect.bottom() + dy,
                        ),
                    );
                    self.settings.appearance.paint_rows(&mut shapes, full, n);
                    let header = crate::engine::is_separator(&row.source);
                    if !header {
                        let input = Rect::from_min_max(
                            pos2(origin.x + gutter, full.top()),
                            pos2(divider, full.bottom()),
                        );
                        self.settings.appearance.paint_group(
                            &mut shapes,
                            input,
                            self.book.section_index(n),
                        );
                    }
                    if n == current {
                        shapes.push(egui::Shape::rect_filled(
                            full,
                            3.,
                            theme.accent.gamma_multiply(0.12),
                        ));
                    }
                    if self.search.is_open() {
                        for (range, active) in self.search.highlights(n, None) {
                            if header {
                                shapes.push(egui::Shape::rect_filled(
                                    full,
                                    3.,
                                    Color32::from_rgba_unmultiplied(
                                        246,
                                        175,
                                        33,
                                        if active { 125 } else { 66 },
                                    ),
                                ));
                                break;
                            }
                            let mut start = 0;
                            for part in &galley.rows[visual.clone()] {
                                let end = start + part.glyphs.len();
                                if range.start < end && range.end > start {
                                    let mut bounds = full.intersect(output.text_clip_rect);
                                    bounds.min.y = part.rect.top() + dy;
                                    bounds.max.y = part.rect.bottom() + dy;
                                    shapes.push(highlight_rect(
                                        part,
                                        range.start.saturating_sub(start)
                                            ..range.end.min(end) - start,
                                        output.galley_pos,
                                        bounds,
                                        active,
                                    ));
                                }
                                if end >= range.end {
                                    break;
                                }
                                start = end;
                            }
                        }
                    }
                    let locked = self.book.locks.contains(&n);
                    let color = if locked {
                        theme.lock
                    } else if current == n {
                        theme.accent
                    } else {
                        theme.muted
                    };
                    let gutter_rect = Rect::from_center_size(
                        pos2(x - gutter / 2. + 4., y),
                        vec2(gutter - 4., r.rect.height()),
                    );
                    let number = ui
                        .interact(gutter_rect, ui.id().with(("line", n)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("单击行号锁定或解锁");
                    if number.clicked() {
                        self.set_cursor(&ctx, row.start);
                        self.pending = Some(Command::Lock);
                        break;
                    }
                    for column in std::iter::once(x).chain(right_numbers.then_some(right - 4.)) {
                        painter.text(
                            pos2(column, y),
                            Align2::RIGHT_CENTER,
                            (n + 1).to_string(),
                            FontId::monospace(12.),
                            color,
                        );
                    }
                    if header {
                        let rect = Rect::from_min_max(
                            pos2(origin.x + gutter, full.top()),
                            pos2(result_right, full.bottom()),
                        );
                        self.group_header(ui, n, rect);
                        continue;
                    }
                    let answer_row = Rect::from_min_max(pos2(divider, full.top()), full.max);
                    let answer = ui
                        .interact(answer_row, ui.id().with(("answer-row", n)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let on_number =
                        right_numbers && answer.hover_pos().is_some_and(|p| p.x >= result_right);
                    if answer.clicked() {
                        activate = Some((n, on_number));
                    }
                    if on_number {
                        answer.on_hover_text("单击选中算式，按 Delete 删除整行");
                    }
                    let result_rect = Rect::from_min_max(
                        pos2(divider + 6., r.rect.top() + dy),
                        pos2(result_right, r.rect.bottom() + dy),
                    );
                    let result_painter = ui.painter_at(result_rect);
                    let Some(calc) = &row.calculated else {
                        continue;
                    };
                    if row.value().is_none() {
                        if let Some(error) = row.labels.first() {
                            let glyphs = painter.layout_no_wrap(
                                error.clone(),
                                FontId::proportional(13.),
                                theme.error,
                            );
                            let at = pos2(divider + 9., y - glyphs.size().y * 0.5);
                            if self.search.is_open()
                                && let Some(text_row) = glyphs.rows.first()
                            {
                                for (range, active) in self.search.highlights(n, Some(0)) {
                                    shapes.push(highlight_rect(
                                        text_row,
                                        range,
                                        at,
                                        result_rect,
                                        active,
                                    ));
                                }
                            }
                            result_painter.galley(at, glyphs, theme.error);
                            ui.interact(result_rect, ui.id().with(("error", n)), Sense::hover())
                                .on_hover_text(error);
                        }
                        continue;
                    }
                    let mut end = result_right - 4.;
                    for (step, label) in row.labels.iter().enumerate().rev() {
                        let last = step + 1 == row.labels.len();
                        let color = if last { theme.accent } else { theme.muted };
                        let font = FontId::monospace(if last {
                            font_size
                        } else {
                            (font_size - 1.).max(12.)
                        });
                        let display = if last && row.rounded_to_zero() {
                            format!("≈ {label}")
                        } else {
                            label.clone()
                        };
                        let glyphs = self.settings.appearance.fonts.label(
                            &painter,
                            display,
                            font,
                            color,
                            self.settings.appearance.text_size() - if last { 0. } else { 1. },
                        );
                        let width = glyphs.size().x;
                        let start = end - width;
                        if end <= result_rect.left() {
                            break;
                        }
                        let area = Rect::from_min_max(
                            pos2(start - 3., result_rect.top()),
                            pos2(end + 3., result_rect.bottom()),
                        )
                        .intersect(result_rect);
                        if self.search.is_open()
                            && let Some(text_row) = glyphs.rows.first()
                        {
                            let extra = if last && row.rounded_to_zero() { 2 } else { 0 };
                            for (range, active) in self.search.highlights(n, Some(step)) {
                                shapes.push(highlight_rect(
                                    text_row,
                                    range.start + extra..range.end + extra,
                                    pos2(start, y),
                                    area,
                                    active,
                                ));
                            }
                        }
                        let click = ui
                            .interact(area, ui.id().with(("result", n, step)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if click.hovered() {
                            result_painter.rect_filled(area, 3., theme.accent.gamma_multiply(0.12));
                            hit = Some(((n, step), area));
                        }
                        if click.clicked() || click.double_clicked() {
                            ctx.copy_text(remove_thousands_separators(label));
                            copied = true;
                            activate = Some((n, false));
                        }
                        click.context_menu(|ui| {
                            ui.weak("单击复制任一步");
                            for (index, text) in row.labels.iter().enumerate() {
                                if ui.button(format!("{}   =   {text}", index + 1)).clicked() {
                                    ctx.copy_text(remove_thousands_separators(text));
                                    copied = true;
                                    ui.close_menu();
                                }
                            }
                        });
                        menu |= click.context_menu_opened();
                        result_painter.galley(pos2(start, y - glyphs.size().y / 2.), glyphs, color);
                        if step > 0 {
                            result_painter.text(
                                pos2(start - 11., y),
                                Align2::CENTER_CENTER,
                                "→",
                                FontId::proportional(13.),
                                theme.muted,
                            );
                        }
                        end = start - 22.;
                    }
                    debug_assert_eq!(calc.steps.len(), row.labels.len());
                }
                ui.painter().set(background, egui::Shape::Vec(shapes));
                if let Some((n, whole_line)) = activate {
                    self.candidates.clear();
                    self.preview = None;
                    let line = self.book.range(n);
                    if whole_line {
                        self.locate_match(&ctx, n, Some(0..line.len()));
                        self.focus_editor = true;
                    } else {
                        self.set_cursor(&ctx, line.end);
                    }
                    ctx.request_repaint();
                }
                if copied {
                    self.set_status("已复制结果");
                }
            });
        if !menu
            && !self.candidates.is_empty()
            && let Some(anchor) = anchor
        {
            self.completion_popup(&ctx, anchor);
        }
        if menu
            || self.show_settings && ctx.embed_viewports()
            || self.show_units
            || self.show_functions
            || self.sum_preview.is_some()
            || self.money.is_open()
            || !self.candidates.is_empty()
        {
            self.hover = None;
        } else {
            self.hover_popup(&ctx, hit);
        }
    }

    fn completion_popup(&mut self, ctx: &egui::Context, anchor: Rect) {
        let theme = self.settings.appearance.theme();
        const HEIGHT: f32 = 26.;
        const GAP: f32 = 3.;
        let bounds = ctx.screen_rect().shrink(6.);
        let frame = egui::Frame::popup(&ctx.style());
        let margin = frame.total_margin().sum();
        let bottom = bounds.bottom() - anchor.bottom() - GAP;
        let top = anchor.top() - bounds.top() - GAP;
        let count = self.candidates.len();
        let visible = count
            .min(10)
            .min(((bottom.max(top) - margin.y) / HEIGHT).floor().max(1.) as usize);
        let height = visible as f32 * HEIGHT;
        let width = (bounds.width() - margin.x).clamp(1., 256.);
        let size = vec2(width, height) + margin;
        let y = if bottom >= size.y || bottom >= top {
            anchor.bottom() + GAP
        } else {
            anchor.top() - GAP - size.y
        };
        // Area remembers the last list's size. Position and size this frame
        // explicitly: a short prefix match must not cap the next list at
        // ScrollArea's 64-point minimum or shift an upward popup over the caret.
        let pos = pos2(
            anchor
                .left()
                .min(bounds.right() - size.x)
                .max(bounds.left()),
            y.min(bounds.bottom() - size.y).max(bounds.top()),
        );
        let id = egui::Id::new("completions");
        let resized = ctx.memory(|m| {
            m.area_rect(id)
                .is_some_and(|r| (r.height() - size.y).abs() > 1.)
        });
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .default_size(size)
            .fixed_pos(pos)
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.;
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("suggestions")
                        .min_scrolled_height(height)
                        .max_height(height)
                        .auto_shrink([false, false]);
                    // Keep keyboard selection visible on resize without stealing wheel scroll.
                    if std::mem::take(&mut self.reveal_candidate)
                        || resized && self.selected.is_some()
                    {
                        let first = self
                            .selected
                            .unwrap_or(0)
                            .saturating_sub(visible / 2)
                            .min(count - visible);
                        scroll = scroll.vertical_scroll_offset(first as f32 * HEIGHT);
                    }
                    scroll.show_rows(ui, HEIGHT, count, |ui, range| {
                        for i in range {
                            let item = &self.candidates[i];
                            let (rect, click) = ui.allocate_exact_size(
                                vec2(ui.available_width(), HEIGHT),
                                Sense::CLICK,
                            );
                            if click.hovered() || Some(i) == self.selected {
                                ui.painter()
                                    .rect_filled(rect, 4., ui.visuals().selection.bg_fill);
                            }
                            let left = rect.left_center() + vec2(8., 0.);
                            if let Some(unit) = item.unit {
                                ui.painter().text(
                                    left,
                                    Align2::LEFT_CENTER,
                                    unit.label_zh(),
                                    FontId::proportional(14.),
                                    ui.visuals().text_color(),
                                );
                                ui.painter().text(
                                    left + vec2(122., 0.),
                                    Align2::LEFT_CENTER,
                                    unit.symbol(),
                                    FontId::monospace(14.),
                                    theme.accent,
                                );
                            } else {
                                let label = format!(
                                    "{}{}",
                                    item.name,
                                    if item.function { "()" } else { "" }
                                );
                                let mut clip = rect;
                                clip.max.x -= 66.;
                                ui.painter_at(clip).text(
                                    left,
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::monospace(14.),
                                    theme.accent,
                                );
                            }
                            ui.painter().text(
                                rect.right_center() - vec2(14., 0.),
                                Align2::RIGHT_CENTER,
                                item.kind,
                                FontId::proportional(12.),
                                theme.muted,
                            );
                            if click.clicked() {
                                self.pending = Some(Command::Complete(item.clone()));
                            }
                        }
                    });
                });
            });
        if area.response.contains_pointer() && ctx.input(|i| i.pointer.any_down()) {
            ctx.memory_mut(|m| m.request_focus(editor_id()));
        } else if area.response.clicked_elsewhere() {
            self.candidates.clear();
        }
    }

    fn hover_popup(&mut self, ctx: &egui::Context, hit: Option<((usize, usize), Rect)>) {
        let cursor = ctx.input(|i| i.pointer.hover_pos());
        if !self.settings.hover.enabled()
            || ctx.input(|i| {
                !i.focused
                    || i.raw_scroll_delta != egui::Vec2::ZERO
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            Event::Key { pressed: true, .. }
                                | Event::Text(_)
                                | Event::Paste(_)
                                | Event::Ime(_)
                        )
                    })
            })
        {
            self.hover = None;
            return;
        }
        if let Some((step, anchor)) = hit {
            if self.hover.as_ref().is_none_or(|h| h.step != step) {
                self.hover = Some(Hover {
                    step,
                    anchor,
                    since: Instant::now(),
                    card: None,
                });
            }
        } else if !self.hover.as_ref().is_some_and(|h| {
            cursor.is_some_and(|p| h.card.is_some_and(|c| c.expand(7.).contains(p)))
        }) {
            self.hover = None;
        }
        let Some(h) = &mut self.hover else {
            return;
        };
        let delay = Duration::from_millis(350);
        if h.since.elapsed() < delay {
            ctx.request_repaint_after(delay.saturating_sub(h.since.elapsed()));
            return;
        }
        let (i, step) = h.step;
        let Some(value) = self
            .book
            .rows
            .get(i)
            .and_then(|r| r.calculated.as_ref())
            .and_then(|l| l.steps.get(step))
        else {
            self.hover = None;
            return;
        };
        let (pivot, pos) = if h.anchor.bottom() + 270. < ctx.screen_rect().bottom() {
            (Align2::RIGHT_TOP, h.anchor.right_bottom())
        } else {
            (Align2::RIGHT_BOTTOM, h.anchor.right_top())
        };
        let area = egui::Area::new(egui::Id::new("result-details"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        self.settings.hover.card(ui, value, self.settings.precision)
                    })
                    .inner
            });
        h.card = Some(area.response.rect);
        if area.inner {
            self.open_hover_settings(ctx);
            self.hover = None;
        }
    }
}
