//! Document model. Editor offsets count Unicode scalar values (as egui does);
//! rows own the text and evaluation of their line, never its terminating newline.
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    ops::Range,
};

use num_bigint::BigInt;
use num_traits::{One, Zero};

use crate::{
    editor::comment_at,
    engine::{
        Angle, EvaluatedLine, GroupingMarks, LineResult, Number, Radix, Unit, Value, error_zh,
        evaluate_row_with_angle, evaluate_with_grouping, expression_only, format_rational,
        is_separator,
    },
    finance, inline_math,
};

pub struct Row {
    pub start: usize,
    pub source: String,
    pub calculated: Option<EvaluatedLine>,
    pub labels: Vec<String>,
    grouping: GroupingMarks,
}

impl Row {
    pub fn rounded_to_zero(&self) -> bool {
        self.labels.last().is_some_and(|label| {
            matches!(
                label.split_whitespace().next(),
                Some("0" | "0x0" | "0b0" | "0o0")
            )
        }) && matches!(self.value(), Some(Value{amount:Number::Finite(n),..}) if !n.is_zero())
    }

    pub fn value(&self) -> Option<&Value> {
        match &self.calculated.as_ref()?.result {
            LineResult::Value(value) => Some(value),
            _ => None,
        }
    }

    /// Insert before these source characters, or hide the existing grouping
    /// commas. Pending edits and invalid expressions always show verbatim text.
    pub(crate) fn grouping_marks(&self, show: bool) -> &[usize] {
        if self.value().is_none() {
            &[]
        } else if show {
            &self.grouping.insert
        } else {
            &self.grouping.hide
        }
    }

    fn format(&mut self, precision: usize, radix: Radix) {
        self.labels.clear();
        if let Some(calc) = &self.calculated {
            match &calc.result {
                LineResult::Blank => (),
                LineResult::Error(message) => self.labels.push(error_zh(message)),
                LineResult::Value(_) => self.labels.extend(
                    (0..calc.steps.len()).map(|index| calc.format_step(index, precision, radix)),
                ),
            }
        }
    }
}

struct ConversionSource {
    row: usize,
    scope_end: usize,
    prefix: String,
    unit: Option<Unit>,
}

#[derive(Default)]
pub struct Notebook {
    pub rows: Vec<Row>,
    pub locks: BTreeSet<usize>,
    pub chars: usize,
    // Only [0, valid) has been evaluated. Named rows are indexed separately
    // so autocomplete and replay don't scan thousands of ordinary additions.
    valid: usize,
    grouping_revision: u64,
    assignments: Vec<usize>,
    globals: Vec<usize>,
    // Unlike assignments, boundaries also apply to pending manual edits.
    separators: Vec<usize>,
    precision: usize,
    angle: Angle,
    radix: Radix,
    preview_cache: RefCell<Option<(usize, Option<String>)>>,
    conversion_cache: RefCell<Option<ConversionSource>>,
}

impl Notebook {
    /// Sorted row indices, already updated on every edit even in manual mode.
    pub(crate) fn separators(&self) -> &[usize] {
        &self.separators
    }

    /// Changes only when evaluation updates or invalidates cached display marks.
    pub(crate) fn grouping_revision(&self) -> u64 {
        self.grouping_revision
    }

    pub fn index(&self, caret: usize) -> usize {
        self.rows
            .partition_point(|row| row.start <= caret)
            .saturating_sub(1)
    }

    pub fn range(&self, row: usize) -> Range<usize> {
        let Some(start) = self.rows.get(row).map(|r| r.start) else {
            return self.chars..self.chars;
        };
        start..self.rows.get(row + 1).map_or(self.chars, |r| r.start - 1)
    }

    pub fn original(&self) -> String {
        let mut text = String::with_capacity(self.chars);
        for (i, row) in self.rows.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&row.source);
        }
        text
    }

    /// Zero-based document section, independent of scroll, folds and evaluation.
    pub fn section_index(&self, row: usize) -> usize {
        self.separators.partition_point(|&i| i < row)
    }

    fn section_start(&self, before: usize) -> usize {
        let count = self.section_index(before);
        self.separators[..count].last().map_or(0, |&i| i + 1)
    }

    /// Exclusive end of the body below this header; the next header is never
    /// part of the fold, even when the body is empty.
    pub fn section_end(&self, separator: usize) -> usize {
        let next = self.separators.partition_point(|&i| i <= separator);
        self.separators
            .get(next)
            .copied()
            .unwrap_or(self.rows.len())
    }

    /// Headers and rows before the first header belong to no fold.
    pub fn preceding_separator(&self, row: usize) -> Option<usize> {
        if row >= self.rows.len() {
            return None;
        }
        let count = self.separators.partition_point(|&i| i <= row);
        self.separators[..count]
            .last()
            .copied()
            .filter(|&i| i < row)
    }

    // Current section first (including globals), then only globals from
    // earlier sections. The first occurrence of each name is its binding.
    fn bindings(&self, before: usize) -> impl Iterator<Item = (usize, &str)> {
        let start = self.section_start(before);
        let first = self.assignments.partition_point(|&i| i < start);
        let end = self.assignments.partition_point(|&i| i < before);
        let older = self.globals.partition_point(|&i| i < start);
        self.assignments[first..end]
            .iter()
            .rev()
            .chain(self.globals[..older].iter().rev())
            .filter_map(|&i| Some((i, self.rows[i].calculated.as_ref()?.name.as_deref()?)))
    }

    pub fn names(&self, before: usize) -> impl Iterator<Item = &str> {
        self.bindings(before).map(|(_, name)| name)
    }

    pub fn binding_row(&self, before: usize, name: &str) -> Option<usize> {
        self.bindings(before)
            .find_map(|(i, key)| (key == name).then_some(i))
    }

    fn scope(&self, before: usize) -> HashMap<String, Value> {
        let mut vars = HashMap::new();
        for (i, name) in self.bindings(before) {
            if !vars.contains_key(name)
                && let Some(value) = self.rows[i].value()
            {
                vars.insert(name.to_owned(), value.clone());
            }
        }
        // Never resurrect ans/prev from a global in an earlier section.
        if let Some(section) = self
            .rows
            .get(self.section_start(before)..before.min(self.valid))
            && let Some(row) = section.iter().rev().find(|r| r.value().is_some())
            && let Some(calc) = &row.calculated
        {
            calc.apply(&mut vars);
        }
        vars
    }

    /// A base switch is purely visual; only an angle change can affect
    /// downstream calculations. Keep pending rows pending in manual mode.
    pub fn configure(&mut self, angle: Angle, radix: Radix, precision: usize) {
        if self.angle != angle {
            self.angle = angle;
            let end = self.valid;
            self.valid = 0;
            self.assignments.clear();
            self.globals.clear();
            self.preview_cache.get_mut().take();
            self.conversion_cache.get_mut().take();
            self.precision = precision;
            self.radix = radix;
            self.evaluate_to(end);
        } else if self.precision != precision || self.radix != radix {
            self.precision = precision;
            self.radix = radix;
            for row in &mut self.rows[..self.valid] {
                row.format(precision, radix);
            }
            self.preview_cache.get_mut().take();
        }
    }

    pub fn calculate(&mut self, precision: usize) {
        self.configure(self.angle, self.radix, precision);
        self.evaluate_to(self.rows.len());
    }

    fn evaluate_to(&mut self, end: usize) {
        if self.valid == end {
            return;
        }
        let mut vars = self.scope(self.valid);
        for (i, row) in self.rows[..end].iter_mut().enumerate().skip(self.valid) {
            let calc =
                evaluate_with_grouping(&row.source, &mut vars, self.angle, Some(&mut row.grouping));
            if let Some(name) = &calc.name {
                self.assignments.push(i);
                if name.starts_with('@') {
                    self.globals.push(i);
                }
            }
            row.calculated = Some(calc);
            row.format(self.precision, self.radix);
        }
        self.valid = end;
        self.grouping_revision = self.grouping_revision.wrapping_add(1);
        self.preview_cache.get_mut().take();
    }

    pub fn preview(&self, caret: usize) -> Option<String> {
        let i = self.index(caret);
        let range = self.range(i);
        if i > self.valid || caret <= range.start || caret >= range.end {
            return None;
        }
        if let Some((pos, preview)) = &*self.preview_cache.borrow()
            && *pos == caret
        {
            return preview.clone();
        }
        let line = &self.rows[i].source;
        let byte = line.char_indices().nth(caret - range.start)?.0;
        let result = if byte <= comment_at(line) && !inline_math::active(line, byte) {
            let calc = evaluate_row_with_angle(&line[..byte], &mut self.scope(i), self.angle);
            match calc.result {
                LineResult::Value(_) => {
                    Some(calc.format_step(calc.steps.len() - 1, self.precision, self.radix))
                }
                _ => None,
            }
        } else {
            None
        };
        self.preview_cache.replace(Some((caret, result.clone())));
        result
    }

    /// Evaluate only the expression before the conversion keyword. A temporary
    /// scope lets a prefix contain assignments without changing the notebook.
    pub fn conversion_source(&self, row: usize, source: &str) -> Option<Unit> {
        if row >= self.rows.len() || source.is_empty() {
            return None;
        }
        // Pending rows in manual mode are not part of the committed scope.
        let scope_end = row.min(self.valid);
        if let Some(last) = &*self.conversion_cache.borrow()
            && last.row == row
            && last.scope_end == scope_end
            && last.prefix == source
        {
            return last.unit;
        }
        let calc = evaluate_row_with_angle(source, &mut self.scope(row), self.angle);
        let unit = match calc.result {
            LineResult::Value(v) => v.unit,
            _ => None,
        };
        // Only the last prefix matters while the user narrows a unit search.
        if source.len() <= 4096 {
            self.conversion_cache.replace(Some(ConversionSource {
                row,
                scope_end,
                prefix: source.to_owned(),
                unit,
            }));
        }
        unit
    }

    /// Compare line boundaries before changing anything, so a rejected edit
    /// leaves the original document, locks, and evaluation cache intact.
    pub fn edit(&mut self, text: &str) -> bool {
        self.edit_range(text).is_some()
    }

    /// Rows with changed source, excluding the unchanged suffix that only
    /// needs recalculation. None means the edit would have broken a lock.
    pub(crate) fn edit_range(&mut self, text: &str) -> Option<Range<usize>> {
        let mut lines = text.split('\n').peekable();
        let mut first = 0;
        while let (Some(row), Some(&line)) = (self.rows.get(first), lines.peek()) {
            if row.source != line {
                break;
            }
            lines.next();
            first += 1;
        }
        if first == self.rows.len() && lines.peek().is_none() {
            return Some(first..first);
        }
        let rest: Vec<_> = lines.collect();
        let unchanged = self.rows[first..]
            .iter()
            .rev()
            .zip(rest.iter().rev())
            .take_while(|(row, line)| row.source == **line)
            .count();
        let old_end = self.rows.len() - unchanged;
        let changed = &rest[..rest.len() - unchanged];
        let new_end = first + changed.len();

        // A lock follows a line moved by an insertion/deletion above it. Edits
        // within a protected line remain possible, but not clearing or merging it.
        if self
            .locks
            .range(first..old_end)
            .any(|&i| new_end < old_end || changed[i - first].trim().is_empty())
        {
            return None;
        }
        if !self.rows.is_empty() && old_end != new_end {
            let moved = self.locks.split_off(&old_end);
            self.locks
                .extend(moved.into_iter().map(|i| new_end + (i - old_end)));
        }
        let mut start = self.rows.get(first).map_or_else(
            || if first == 0 { 0 } else { self.chars + 1 },
            |row| row.start,
        );
        self.rows.splice(
            first..old_end,
            changed.iter().map(|line| Row {
                start: 0,
                source: (*line).to_owned(),
                calculated: None,
                labels: Vec::new(),
                grouping: GroupingMarks::default(),
            }),
        );
        // A changed assignment or ans can affect every subsequent row, even
        // if the corresponding source text was identical. Keep its allocation.
        self.separators
            .truncate(self.separators.partition_point(|&i| i < first));
        for (i, row) in self.rows.iter_mut().enumerate().skip(first) {
            if is_separator(&row.source) {
                self.separators.push(i);
            }
            row.start = start;
            start += row.source.chars().count() + 1;
            row.calculated = None;
            row.labels.clear();
        }
        self.chars = start.saturating_sub(1);
        if first < self.valid {
            self.valid = first;
            self.grouping_revision = self.grouping_revision.wrapping_add(1);
        }
        self.assignments
            .truncate(self.assignments.partition_point(|&i| i < self.valid));
        self.globals
            .truncate(self.globals.partition_point(|&i| i < self.valid));
        self.preview_cache.get_mut().take();
        // Editing the target itself leaves the prefix and its scope unchanged.
        let cache = self.conversion_cache.get_mut();
        if cache.as_ref().is_some_and(|last| first < last.row) {
            *cache = None;
        }
        Some(first..new_end)
    }

    pub fn sum(&self) -> Result<Value, String> {
        for (i, row) in self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !is_total(&r.source) && !is_separator(&r.source))
        {
            match row.calculated.as_ref().map(|calc| &calc.result) {
                Some(LineResult::Error(error)) => {
                    return Err(format!("第 {} 行：{}，未合计", i + 1, error_zh(error)));
                }
                None if !row.source.trim().is_empty() => {
                    return Err(format!("请先计算第 {} 行", i + 1));
                }
                _ => (),
            }
        }
        finance::total(
            self.rows
                .iter()
                .filter(|r| !is_total(&r.source))
                .filter_map(Row::value),
        )
    }

    /// Return a single replacement for the whole selection so the editor can
    /// undo a batch as one operation. A label is never used to infer a unit.
    pub fn convert(&self, range: Range<usize>, from: Unit, to: Unit) -> (String, usize) {
        if !from.compatible(to) || from == to {
            return (self.original(), 0);
        }
        let mut text = String::with_capacity(self.chars);
        let mut count = 0;
        // Converting an assignment changes the units seen by following lines.
        // Re-evaluate the selection in order so "x=10000\nx" never receives
        // a second currency suffix when both rows are selected.
        let mut vars = self.scope(range.start);
        for (i, row) in self.rows.iter().enumerate() {
            if i != 0 {
                text.push('\n');
            }
            let source = &row.source;
            if !range.contains(&i) || self.locks.contains(&i) {
                text.push_str(source);
                if range.contains(&i) {
                    evaluate_row_with_angle(source, &mut vars, self.angle);
                }
                continue;
            }
            let mut current = evaluate_row_with_angle(source, &mut vars, self.angle);
            if row.value().is_some()
                && let LineResult::Value(value) = &mut current.result
                && matches!(value.amount, Number::Finite(_))
                && value.unit.is_none_or(|u| u.compatible(to) && u != to)
            {
                // A bare number can be invalid in the selected source scale
                // (e.g. -300 °C). Leave the line and its binding unchanged.
                let mut quantity = value.clone();
                quantity.unit.get_or_insert(from);
                let Ok(converted) = quantity.convert(to) else {
                    text.push_str(source);
                    continue;
                };
                let (code, comment) = source.split_at(comment_at(source));
                let head = code.trim_end();
                text.push_str(head);
                if !expression_only(head).trim_end().ends_with(['=', '＝']) {
                    text.push('=');
                }
                if value.unit.is_none() {
                    text.push_str(from.label_zh());
                    text.push('=');
                }
                text.push_str(&format!("转 {} [{}]", to.label_zh(), to.label_zh()));
                if !comment.is_empty() && head == code {
                    text.push(' ');
                }
                text.push_str(&source[head.len()..]);
                // Keep the original amount (not its rounded text) in scope.
                *value = converted;
                current.apply(&mut vars);
                count += 1;
            } else {
                text.push_str(source);
            }
        }
        (text, count)
    }
}

fn is_total(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("[合计]") || line.starts_with("【合计】")
}

/// A continuation must not silently replace the true previous value with its
/// display-rounded form. 10^32 is divisible by precisely the denominators of
/// decimal expansions terminating within 32 places (for a reduced rational).
pub fn literal(value: &Value) -> Option<String> {
    let Number::Finite(n) = &value.amount else {
        return None;
    };
    let mut text = if n.denom().is_one() {
        n.numer().to_string()
    } else if (BigInt::from(10u8).pow(32) % n.denom()).is_zero() {
        format_rational(n, 32)
    } else {
        format!("({}/{})", n.numer(), n.denom())
    };
    if let Some(unit) = value.unit {
        text.push(' ');
        text.push_str(unit.label_zh());
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_bare_temperature_is_not_appended_or_applied() {
        let notes = book("-300\n0\n-273.15");
        let (converted, changed) = notes.convert(0..3, Unit::Celsius, Unit::Kelvin);
        assert_eq!(changed, 2);
        let result = book(&converted);
        assert_eq!(result.rows[0].source, "-300");
        assert_eq!(result.rows[1].value(), Some(&value("273.15 K")));
        assert_eq!(result.rows[2].value(), Some(&value("0 K")));
    }

    #[test]
    fn batch_conversion_follows_variable_units() {
        let mut b = Notebook::default();
        b.edit("购入=10000\n购入\n购入*3");
        b.calculate(2);
        let (text, count) = b.convert(0..3, Unit::Yuan, Unit::WanYuan);
        assert_eq!(count, 1);
        b.edit(&text);
        b.calculate(2);
        assert_eq!(b.rows[2].labels, ["3 万元"]);
    }
    use crate::engine::evaluate_document;

    fn book(source: &str) -> Notebook {
        let mut book = Notebook::default();
        assert!(book.edit(source));
        book.calculate(2);
        book
    }

    fn value(source: &str) -> Value {
        match evaluate_document(source).pop().unwrap() {
            LineResult::Value(v) => v,
            other => panic!("{source}: {other:?}"),
        }
    }

    #[test]
    fn grouping_uses_decimal_tokens_and_original_unicode_offsets() {
        let line =
            "  [🙂1,234] @金额1234 = -１２３４５６７。８９元 $x=2,345$ + ３，０００元 // 4,000";
        let b = book(line);
        let row = &b.rows[0];
        let at = |s: &str| line.split_once(s).unwrap().0.chars().count();
        assert_eq!(row.value(), Some(&value("-1234567.89元+3000元")));
        assert_eq!(row.grouping_marks(true), [at("２３４"), at("５６７")]);
        assert_eq!(row.grouping_marks(false), [at("，０００")]);
        assert_eq!(b.original(), line);

        let line = "max(1,234)+max(2,345;9000)+sqrt(1,024)";
        let b = book(line);
        let row = &b.rows[0];
        assert_eq!(row.value(), Some(&value("9266")));
        assert_eq!(row.grouping_marks(true), [line.find("000").unwrap()]);
        assert_eq!(
            row.grouping_marks(false),
            [line.find(",345").unwrap(), line.find(",024").unwrap()]
        );

        let b = book("0x1234 + 0o1234 + 0b1111 + 0,125 + 1234,56 + .123456 + 0001");
        assert!(b.rows[0].value().is_some());
        assert!(b.rows[0].grouping_marks(true).is_empty());
        assert!(b.rows[0].grouping_marks(false).is_empty());
    }

    #[test]
    fn grouping_tracks_calculation_not_edits_or_repaints() {
        let src = "a=1\na+1234+5,678\n9000+2,000+\n--- [1234]\n# 1,234";
        let mut b = book(src);
        let rev = b.grouping_revision();
        let marks = |b: &Notebook| {
            assert_eq!(b.rows[1].grouping_marks(true), [3]);
            assert_eq!(b.rows[1].grouping_marks(false), [8]);
        };
        marks(&b);
        assert!(b.edit(src));
        b.calculate(5);
        assert_eq!(b.grouping_revision(), rev);
        for row in &b.rows[2..] {
            assert!(row.grouping_marks(true).is_empty());
            assert!(row.grouping_marks(false).is_empty());
        }
        assert!(b.edit(&src.replace("a=1", "a=2")));
        let pending = b.grouping_revision();
        assert_ne!(pending, rev);
        assert!(b.rows[1].grouping_marks(true).is_empty());
        assert!(b.rows[1].grouping_marks(false).is_empty());
        assert!(b.edit(&src.replace("a=1", "a=3")));
        assert_eq!(b.grouping_revision(), pending);
        b.calculate(5);
        assert_ne!(b.grouping_revision(), pending);
        marks(&b);
    }

    #[test]
    fn unicode_offsets_and_trailing_empty_lines() {
        let mut b = book("[🙂]\n合计数=3\n\n");
        assert_eq!(b.range(0), 0..3);
        assert_eq!(b.index(3), 0);
        assert_eq!(b.index(4), 1);
        assert_eq!(b.range(1), 4..9);
        assert_eq!(b.index(b.chars), 3);
        assert_eq!(b.range(3), 11..11);
        assert!(b.edit("[🙂]\n合计数=3"));
        assert_eq!(b.chars, 9);
        assert_eq!(b.original(), "[🙂]\n合计数=3");
        assert!(b.edit(""));
        assert_eq!(b.range(0), 0..0);
        assert_eq!(b.chars, 0);
        assert!(b.edit("\n1"));
        assert_eq!(b.range(1), 1..2);
    }

    #[test]
    fn only_changed_suffix_is_invalidated_and_replayed() {
        let mut b = book("甲=2\n乙=甲+2\n3\n# 备注\nans+乙\nprev/3");
        assert_eq!(b.names(4).collect::<Vec<_>>(), ["乙", "甲"]);
        assert_eq!(b.names(1).collect::<Vec<_>>(), ["甲"]);
        assert_eq!(b.rows[5].labels, ["2.33"]);
        b.calculate(4);
        assert_eq!(b.rows[5].labels, ["2.3333"]);
        assert!(b.edit("甲=2\n乙=甲+2\n3\n# 备注\nans+乙*2\nprev/3"));
        assert!(b.rows[3].calculated.is_some());
        assert!(b.rows[4].calculated.is_none());
        assert!(b.rows[5].labels.is_empty());
        b.calculate(2);
        assert_eq!(b.rows[4].value(), Some(&value("11")));
        assert_eq!(b.rows[5].labels, ["3.67"]);
        assert!(b.edit("甲=2\n乙=甲+4\n3\n# 备注\nans+乙*2\nprev/3"));
        assert_eq!(b.names(6).collect::<Vec<_>>(), ["甲"]);
        b.calculate(2);
        assert_eq!(b.rows[5].labels, ["5"]);
    }

    #[test]
    fn prefix_uses_the_previous_scope_and_caches_only_until_edit() {
        let mut b = book("税=5\n税+2+8 // 说明");
        let caret = b.range(1).start + 3;
        assert_eq!(b.preview(caret).as_deref(), Some("7"));
        assert_eq!(b.preview(caret + 1), None);
        assert_eq!(b.preview(b.chars), None);
        assert_eq!(b.preview(b.chars - 1), None);
        assert!(b.edit("税=8\n税+2+8 // 说明"));
        b.calculate(2);
        assert_eq!(b.preview(caret).as_deref(), Some("10"));
    }

    #[test]
    fn visible_names_and_values_follow_inserts_and_removed_boundaries() {
        let mut b = book("@X=5\nX=2\n---\n[乙]\n@X+X");
        assert_eq!(b.binding_row(2, "X"), Some(1));
        assert_eq!(b.binding_row(4, "X"), None);
        assert_eq!(b.binding_row(4, "@X"), Some(0));
        assert_eq!(b.names(4).collect::<Vec<_>>(), ["@X"]);
        assert!(b.rows[4].value().is_none());
        assert!(b.edit("@X=5\nX=2\n---\n[乙]\nans"));
        b.calculate(2);
        assert!(b.rows[4].value().is_none());
        assert!(b.edit("@X=5\nX=2\n[乙]\n@X+X"));
        b.calculate(2);
        assert_eq!(b.rows[3].labels, ["7"]);
        let text = "@X=5\nX=2\n---\n[乙] X=1\n@X=@X+X\n---\n@X";
        assert!(b.edit(text));
        b.calculate(2);
        assert_eq!(b.original(), text);
        assert_eq!(b.binding_row(4, "X"), Some(3));
        assert_eq!(b.binding_row(6, "X"), None);
        assert_eq!(b.binding_row(6, "@X"), Some(4));
        assert_eq!(b.rows[6].labels, ["6"]);
        assert!(b.edit(&text.replace("@X=5", "@X=8")));
        b.calculate(2);
        assert_eq!(b.rows[6].labels, ["9"]);
        b.configure(Angle::Radians, Radix::Decimal, 2);
        assert_eq!(b.binding_row(6, "@X"), Some(4));
        assert_eq!(b.rows[6].labels, ["9"]);
    }

    #[test]
    fn section_boundaries_include_empty_groups_and_pending_renames() {
        let mut b = book("@初值=5\n--- [甲]\n小计=2\n---\n--- [丙]\n@初值\n－－－");
        assert_eq!(b.section_index(0), 0);
        assert_eq!(b.section_index(2), 1);
        assert_eq!(b.section_index(5), 3);
        assert_eq!(b.section_end(1), 3);
        assert_eq!(b.section_end(3), 4);
        assert_eq!(b.section_end(4), 6);
        assert_eq!(b.section_end(6), b.rows.len());
        for header in [0, 1, 3, 4, 6] {
            assert_eq!(b.preceding_separator(header), None);
        }
        assert_eq!(b.preceding_separator(2), Some(1));
        assert_eq!(b.preceding_separator(5), Some(4));
        assert_eq!(b.binding_row(5, "小计"), None);
        assert_eq!(b.binding_row(5, "@初值"), Some(0));
        assert_eq!(b.sum().unwrap(), value("12"));

        let renamed = "@初值=5\n--- [甲]\n小计=2\n--- [改名]\n@初值\n";
        assert!(b.edit(renamed));
        assert_eq!(b.section_index(4), 2);
        assert_eq!(b.section_index(5), 2);
        assert_eq!(b.section_end(1), 3);
        assert_eq!(b.section_end(3), 6);
        assert_eq!(b.preceding_separator(3), None);
        assert_eq!(b.preceding_separator(4), Some(3));
        assert_eq!(b.preceding_separator(5), Some(3));
        assert_eq!(b.original(), renamed);
        b.calculate(2);
        assert_eq!(b.sum().unwrap(), value("12"));
    }

    #[test]
    fn section_aware_preview_and_conversion_use_only_committed_bindings() {
        let mut b = book("@长度=2米\n长度=3海里\n长度转");
        assert_eq!(b.conversion_source(2, "长度"), Some(Unit::NauticalMile));
        assert!(b.edit("@长度=2米\n长度=3海里\n---\n@长度+1米"));
        assert_eq!(b.conversion_source(3, "长度"), None);
        assert_eq!(b.conversion_source(3, "ans"), None);
        assert_eq!(b.conversion_source(3, "@长度"), Some(Unit::Meter));
        assert_eq!(b.names(3).collect::<Vec<_>>(), ["@长度"]);
        assert!(b.rows[3].calculated.is_none());
        b.calculate(2);
        assert_eq!(b.preview(b.range(3).start + 3).as_deref(), Some("2 米"));
        assert_eq!(b.rows[3].labels, ["3 米"]);
        assert!(b.edit("@长度=2米\n长度=3海里\n---\n长度+1米"));
        b.calculate(2);
        assert_eq!(b.preview(b.range(3).start + 2), None);
        assert!(b.rows[3].value().is_none());
    }

    #[test]
    fn batch_conversion_and_total_respect_sections() {
        let mut b = book("@购入=10000\n购入=5000\n---\n@购入\n购入=20000\n购入");
        assert!(b.rows[2].labels.is_empty());
        assert_eq!(b.sum().unwrap(), value("65000"));
        let (converted, count) = b.convert(0..6, Unit::Yuan, Unit::WanYuan);
        assert_eq!(count, 3);
        assert_eq!(converted.lines().nth(2), Some("---"));
        assert_eq!(converted.lines().nth(3), Some("@购入"));
        assert!(b.edit(&converted));
        b.calculate(2);
        assert_eq!(b.rows[3].labels, ["1 万元"]);
        assert_eq!(b.rows[5].labels, ["2 万元"]);
        assert_eq!(b.sum().unwrap(), value("65000元"));
    }

    #[test]
    fn conversion_prefix_uses_evaluated_units_without_committing() {
        let prefix = "航速 = 航程 / 2小时";
        let mut b = book("航程=6海里\n3米\n# 注释\n航速 = 航程 / 2小时 转");
        assert_eq!(b.conversion_source(3, prefix), Some(Unit::Knot));
        assert!(b.edit("航程=6海里\n3米\n# 注释\n航速 = 航程 / 2小时 转 k"));
        b.calculate(2);
        assert!(b.conversion_cache.borrow().is_some());
        assert_eq!(b.conversion_source(3, prefix), Some(Unit::Knot));
        assert_eq!(b.names(4).collect::<Vec<_>>(), ["航程"]);
        assert_eq!(b.conversion_source(3, "ans"), Some(Unit::Meter));
        assert_eq!(
            b.conversion_source(3, "航程 = × 2 = 转 km"),
            Some(Unit::Kilometer)
        );
        for source in ["3[米]", "航程 /", "未知量", "1米 转 kg"] {
            assert_eq!(b.conversion_source(3, source), None);
        }
    }

    #[test]
    fn conversion_prefix_follows_edits_commit_and_angle_changes() {
        let mut b = book("原值=1米\n原值转");
        assert_eq!(b.conversion_source(1, "原值"), Some(Unit::Meter));
        assert!(b.edit("原值=1小时\n原值转"));
        b.calculate(2);
        assert_eq!(b.conversion_source(1, "原值"), Some(Unit::Hour));

        // A manual edit must not expose the old value or commit a pending row.
        assert!(b.edit("原值=2海里\n原值转"));
        assert_eq!(b.conversion_source(1, "3米"), Some(Unit::Meter));
        assert_eq!(b.conversion_source(1, "原值"), None);
        assert!(b.rows[0].calculated.is_none());
        b.calculate(2);
        assert_eq!(b.conversion_source(1, "原值"), Some(Unit::NauticalMile));

        assert_eq!(b.conversion_source(1, "tan(90) * 1米"), None);
        b.configure(Angle::Radians, Radix::Decimal, 2);
        assert_eq!(b.conversion_source(1, "tan(90) * 1米"), Some(Unit::Meter));
    }

    #[test]
    fn locked_row_moves_with_surrounding_edits_but_survives_deletion() {
        let mut b = book("1\n2\n3");
        b.locks.insert(1);
        assert!(b.edit("0\n1\n2\n3"));
        assert_eq!(b.locks, BTreeSet::from([2]));
        assert!(b.edit("0\n1\n2+4\n3"));
        assert!(!b.edit("0\n1\n3"));
        assert!(!b.edit("0\n1\n  \n3"));
        assert!(!b.edit(""));
        assert_eq!(b.original(), "0\n1\n2+4\n3");
        assert!(b.edit("2+4\n3"));
        assert_eq!(b.locks, BTreeSet::from([0]));
        assert!(!b.edit("2+43"));
    }

    #[test]
    fn total_uses_only_final_steps_and_never_reuses_a_total() {
        let mut b = book("1+2=×3\n# 备注\n2元\n [合计] 1234\n");
        assert_eq!(b.sum().unwrap(), value("11元"));
        assert!(b.edit("1\n2+"));
        assert!(b.sum().is_err());
        b.calculate(2);
        assert!(b.sum().unwrap_err().contains("第 2 行"));
    }

    #[test]
    fn conversion_preserves_source_and_comments_and_skips_locked_rows() {
        let mut b = book("10000= // 备注\n5[元]\n3万元\n2美元\n4米\n2\n9000元#金额\n1");
        b.locks.insert(5);
        let (text, count) = b.convert(0..7, Unit::Yuan, Unit::WanYuan);
        assert_eq!(count, 3);
        assert_eq!(
            text,
            "10000=元=转 万元 [万元] // 备注\n5[元]=元=转 万元 [万元]\n3万元\n2美元\n4米\n2\n9000元=转 万元 [万元] #金额\n1"
        );
        assert!(b.edit(&text));
        b.calculate(2);
        assert_eq!(b.rows[0].value(), Some(&value("1万元")));
        assert_eq!(b.rows[6].value(), Some(&value("0.9万元")));
        assert_eq!(b.convert(0..7, Unit::Yuan, Unit::WanYuan), (text, 0));
        let (converted, count) = b.convert(1..2, Unit::WanYuan, Unit::Yuan);
        assert_eq!(count, 1);
        assert_eq!(book(&converted).rows[1].value(), Some(&value("5元")));
    }

    #[test]
    fn continuations_round_trip_exactly_without_scientific_notation() {
        for expr in [
            "1/3",
            "-5000元 / 3",
            "-1/8",
            "2^80",
            "1/10^33",
            "2美元",
            "1米/2秒",
        ] {
            let v = value(expr);
            let text = literal(&v).unwrap();
            assert_eq!(v, value(&text), "{expr} => {text}");
        }
        assert_eq!(literal(&value("1/3")).unwrap(), "(1/3)");
        assert_eq!(literal(&value("-1/8")).unwrap(), "-0.125");
        assert_eq!(literal(&value("1/0")), None);
    }
}
