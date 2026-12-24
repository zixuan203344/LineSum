//! Presentation of calculator text. TextEdit uses character positions; the
//! lexer only uses byte offsets at known UTF-8 boundaries.
use std::{borrow::Cow, collections::BTreeSet};

use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};
use serde::{Deserialize, Serialize};

use crate::editor::byte_at;
use crate::engine::{Unit, functions, is_keyword, is_magnitude, normalize_char, split_conversion};
use crate::radix::Radix;
use crate::theme::{Palette, THEMES, Theme};

#[path = "appearance.rs"]
mod appearance;
pub(crate) use appearance::settings_group;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Number,
    Operator,
    Variable,
    Function,
    Keyword,
    Unit,
    Label,
    Comment,
    Invalid,
    GlobalVariable,
}

const CATEGORIES: [(Kind, &str); 11] = [
    (Kind::Text, "正文"),
    (Kind::Number, "数字"),
    (Kind::Operator, "运算符"),
    (Kind::Variable, "局部变量"),
    (Kind::GlobalVariable, "全局变量"),
    (Kind::Unit, "单位"),
    (Kind::Function, "函数"),
    (Kind::Keyword, "关键字"),
    (Kind::Label, "标签"),
    (Kind::Comment, "注释"),
    (Kind::Invalid, "异常字符"),
];
type SyntaxColors = [[u8; 3]; CATEGORIES.len()];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    enabled: bool,
    pub(crate) show_right_numbers: bool,
    // Legacy settings only saved the RGB palette. Infer its base when absent.
    preset: Option<usize>,
    palette: Palette,
    // Keep custom edits with their own base, never on a mismatched canvas.
    custom: [Option<Palette>; THEMES.len()],
    // Separate overrides keep both legacy palette tuples readable.
    global_colors: [Option<[u8; 3]>; THEMES.len()],
    rows: appearance::RowSettings,
    pub(crate) shadow: crate::shadow::ShadowSettings,
    pub(crate) fonts: crate::typefaces::Choices,
    font_size: u8,
    spacing: u8,
    comment_shrink: u8,
    comment_italic: bool,
    comment_proportional: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            enabled: true,
            show_right_numbers: true,
            palette: THEMES[0].syntax,
            preset: None,
            custom: [None; THEMES.len()],
            global_colors: [None; THEMES.len()],
            rows: appearance::RowSettings::default(),
            shadow: Default::default(),
            fonts: Default::default(),
            font_size: 15,
            spacing: 1,
            comment_shrink: 1,
            comment_italic: false,
            comment_proportional: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum AppearancePage {
    #[default]
    Colors,
    Fonts,
    RowsAndWindow,
}

impl Appearance {
    fn theme_index(&self) -> usize {
        self.preset
            .filter(|&i| i < THEMES.len())
            .or_else(|| THEMES.iter().position(|t| t.syntax == self.palette))
            .unwrap_or(0)
    }

    pub fn theme(&self) -> Theme {
        THEMES[self.theme_index()]
    }

    fn select_theme(&mut self, index: usize) {
        let previous = self.theme_index();
        self.custom[previous] = (self.palette != THEMES[previous].syntax).then_some(self.palette);
        self.preset = Some(index);
        self.palette = self.custom[index].take().unwrap_or(THEMES[index].syntax);
    }

    fn palette_for(&self, index: usize) -> SyntaxColors {
        let theme = THEMES[index];
        let base = if index == self.theme_index() {
            self.palette
        } else {
            self.custom[index].unwrap_or(theme.syntax)
        };
        let mut colors = [[0; 3]; CATEGORIES.len()];
        colors[..base.len()].copy_from_slice(&base);
        colors[Kind::GlobalVariable as usize] =
            self.global_colors[index].unwrap_or(theme.global_variable);
        colors
    }

    // Keep variables and units distinguishable without overwriting the user's RGB.
    fn effective_palette(&self, index: usize) -> SyntaxColors {
        let mut colors = self.palette_for(index);
        let theme = THEMES[index];
        let local = colors[Kind::Variable as usize];
        let unit = &mut colors[Kind::Unit as usize];
        let close = |a: [u8; 3], b: [u8; 3]| {
            a.into_iter()
                .zip(b)
                .map(|(x, y)| u32::from(x.abs_diff(y)).pow(2))
                .sum::<u32>()
                < 50 * 50
        };
        if close(local, *unit) {
            let fallback = theme.syntax[Kind::Unit as usize];
            *unit = if close(local, fallback) {
                theme.syntax[Kind::Operator as usize]
            } else {
                fallback
            };
        }
        let unit = *unit;
        let global = &mut colors[Kind::GlobalVariable as usize];
        if close(local, *global) || close(unit, *global) {
            *global = std::iter::once(theme.global_variable)
                .chain(theme.syntax)
                .find(|&color| !close(local, color) && !close(unit, color))
                .unwrap_or(theme.global_variable);
        }
        colors
    }

    pub fn font_size(&self) -> f32 {
        self.font_size.clamp(12, 28) as f32
    }

    pub fn line_height(&self) -> f32 {
        self.font_size()
            + match self.spacing {
                0 => 4.0,
                2 => 12.0,
                _ => 7.0,
            }
    }

    pub(crate) fn settings_ui(
        &mut self,
        ui: &mut egui::Ui,
        page: AppearancePage,
        opacity: &mut u8,
    ) {
        match page {
            AppearancePage::Colors => {
                self.preset = Some(self.theme_index());
                settings_group(ui, "主题与配色", |ui| {
                    self.theme_buttons(ui);
                    self.custom_colors_ui(ui);
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.enabled, "语法高亮");
                        ui.checkbox(&mut self.show_right_numbers, "右侧行号")
                            .on_hover_text("在结果栏右侧显示对应行号，便于核对长算式");
                        let index = self.theme_index();
                        if (self.palette != THEMES[index].syntax
                            || self.global_colors[index].is_some())
                            && ui.small_button("恢复配色").clicked()
                        {
                            self.palette = THEMES[index].syntax;
                            self.global_colors[index] = None;
                        }
                    });
                });
            }
            AppearancePage::Fonts => {
                settings_group(ui, "字号与行距", |ui| self.font_controls(ui));
                settings_group(ui, "输入区与结果区", |ui| self.fonts.settings_ui(ui));
                settings_group(ui, "程序界面", |ui| self.fonts.interface_ui(ui));
                settings_group(ui, "标签与注释样式", |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.comment_italic, "斜体");
                        ui.checkbox(&mut self.comment_proportional, "比例字体");
                    });
                    ui.add(
                        egui::Slider::new(&mut self.comment_shrink, 0..=8).text("比正文小（磅）"),
                    );
                });
            }
            AppearancePage::RowsAndWindow => {
                settings_group(ui, "行样式", |ui| {
                    self.rows.settings_ui(ui, self.theme_index());
                });
                settings_group(ui, "窗口阴影与透明度", |ui| {
                    self.shadow.settings_ui(ui, self.theme_index());
                    ui.add(
                        egui::Slider::new(opacity, 45..=100)
                            .suffix("%")
                            .text("编辑区不透明度"),
                    );
                });
            }
        }
    }

    fn custom_colors_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(self.enabled, |ui| {
            egui::CollapsingHeader::new("自定义颜色")
                .default_open(true)
                .show(ui, |ui| {
                    let index = self.theme_index();
                    let mut swatches = self.palette_for(index);
                    egui::Grid::new(("syntax_colors", index))
                        .num_columns(6)
                        .show(ui, |ui| {
                            for (i, (kind, name)) in CATEGORIES.into_iter().enumerate() {
                                crate::colors::button(ui, &mut swatches[kind as usize]);
                                ui.label(name);
                                if i % 3 == 2 {
                                    ui.end_row();
                                }
                            }
                        });
                    self.palette
                        .copy_from_slice(&swatches[..Kind::GlobalVariable as usize]);
                    let global = swatches[Kind::GlobalVariable as usize];
                    self.global_colors[index] =
                        (global != THEMES[index].global_variable).then_some(global);
                    let colors = self.effective_palette(index);
                    if colors != swatches {
                        ui.colored_label(
                            self.theme().lock,
                            "局部变量、全局变量或单位颜色相近，已自动区分显示。",
                        );
                    }
                    ui.horizontal(|ui| {
                        for (kind, label) in [
                            (Kind::Variable, "距离"),
                            (Kind::Operator, "="),
                            (Kind::Number, "25"),
                            (Kind::Unit, "海里"),
                            (Kind::Operator, "×"),
                            (Kind::GlobalVariable, "@倍率"),
                            (Kind::Comment, "// 预览"),
                        ] {
                            let [r, g, b] = colors[kind as usize];
                            ui.colored_label(Color32::from_rgb(r, g, b), label);
                        }
                    });
                });
        });
    }

    #[cfg(test)]
    pub fn highlight(
        &self,
        text: &str,
        peek: Option<usize>,
        locked: &BTreeSet<usize>,
    ) -> LayoutJob {
        self.highlight_rows(text, peek, locked, |_| false)
    }

    pub fn highlight_rows(
        &self,
        text: &str,
        peek: Option<usize>,
        locked: &BTreeSet<usize>,
        hidden: impl Fn(usize) -> bool,
    ) -> LayoutJob {
        let mut job = LayoutJob::default();
        let index = self.theme_index();
        let colors = self.effective_palette(index);
        let theme = THEMES[index];
        job.text.reserve(text.len());
        job.wrap.max_width = f32::INFINITY;
        let mut arg_lists = Vec::new();
        for (index, line) in text.split_inclusive('\n').enumerate() {
            if hidden(index) {
                job.append(
                    line,
                    0.,
                    TextFormat {
                        font_id: FontId::monospace(0.1),
                        line_height: Some(0.),
                        color: Color32::TRANSPARENT,
                        ..Default::default()
                    },
                );
                continue;
            }
            if crate::engine::is_separator(line) {
                // Draw the rule using the final galley; keep the source glyphs
                // for selection, undo and editing.
                job.append(
                    line,
                    0.,
                    TextFormat {
                        color: Color32::TRANSPARENT,
                        font_id: FontId::monospace(self.font_size()),
                        line_height: Some(self.line_height()),
                        ..Default::default()
                    },
                );
                continue;
            }
            arg_lists.clear();
            let mut delims = line
                .contains([';', '；'])
                .then(|| crate::engine::argument_delimiters(line.chars().map(normalize_char)));
            let mut multi_arg = false;
            let background = if locked.contains(&index) {
                theme.ink.lerp_to_gamma(theme.lock, 0.10)
            } else {
                Color32::TRANSPARENT
            };
            let mut rest = line;
            let mut after_value = false;
            while !rest.is_empty() {
                let (token, kind) = token_at(rest, arg_lists.last() == Some(&true), after_value);
                // A scaled unit such as 百万元 is also a valid standalone name.
                // Ignore whitespace and labels between a value and its suffix.
                after_value = match kind {
                    Kind::Text | Kind::Label => after_value,
                    Kind::Number | Kind::Variable | Kind::GlobalVariable => true,
                    Kind::Operator => matches!(token, ")" | "）"),
                    _ => false,
                };
                // A comma in min(1,2) is punctuation, but in sqrt(1,2)
                // or a plain number it remains the decimal separator.
                match kind {
                    Kind::Function => {
                        let name = normalized(token);
                        multi_arg = crate::math::accepts_multiple(&name)
                            || matches!(name.as_ref(), "base" | "进制");
                    }
                    Kind::Operator if matches!(token, "(" | "（") => {
                        let semicolon = delims.as_mut().and_then(Iterator::next).unwrap_or(false);
                        arg_lists.push(multi_arg && !semicolon);
                        multi_arg = false;
                    }
                    Kind::Operator if matches!(token, ")" | "）") => {
                        arg_lists.pop();
                        multi_arg = false;
                    }
                    Kind::Text | Kind::Label => (),
                    _ => multi_arg = false,
                }
                let note = matches!(kind, Kind::Comment | Kind::Label);
                let hidden = note && peek == Some(index);
                let [r, g, b] = colors[if self.enabled { kind } else { Kind::Text } as usize];
                let font_id = if hidden {
                    // Retain the actual characters for selection & undo. At this
                    // scale glyph advances round to zero on typical displays.
                    FontId::monospace(0.1)
                } else if note {
                    let size = (self.font_size() - self.comment_shrink as f32).max(8.0);
                    if self.comment_proportional {
                        FontId::proportional(size)
                    } else {
                        FontId::monospace(size)
                    }
                } else {
                    FontId::monospace(self.font_size())
                };
                job.append(
                    token,
                    0.0,
                    TextFormat {
                        font_id,
                        color: if hidden {
                            Color32::TRANSPARENT
                        } else {
                            Color32::from_rgb(r, g, b)
                        },
                        italics: note && self.comment_italic,
                        underline: if self.enabled && kind == Kind::GlobalVariable {
                            egui::Stroke::new(1_f32, Color32::from_rgb(r, g, b))
                        } else {
                            egui::Stroke::NONE
                        },
                        background,
                        line_height: Some(self.line_height()),
                        ..Default::default()
                    },
                );
                rest = &rest[token.len()..];
            }
        }
        job
    }
}

fn ident(ch: char) -> bool {
    ch.is_alphanumeric() || normalize_char(ch) == '_'
}

fn normalized(word: &str) -> Cow<'_, str> {
    if word.is_ascii() || word.chars().all(|ch| ch == normalize_char(ch)) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(word.chars().map(normalize_char).collect())
    }
}

fn word_kind(word: &str, after: &str, after_value: bool) -> Kind {
    // "min" and "sec" can be either functions or time units.
    let call = after
        .trim_start()
        .starts_with(|ch| normalize_char(ch) == '(');
    if (Unit::parse(word).is_some() && !(call && functions().any(|name| name == word)))
        || (after_value && crate::engine::split_scaled_unit(word).is_some())
    {
        Kind::Unit
    } else if is_keyword(word) {
        if functions().any(|name| name == word) {
            Kind::Function
        } else {
            Kind::Keyword
        }
    } else if Radix::named(word).is_some() {
        Kind::Keyword
    } else if is_magnitude(word) {
        Kind::Number
    } else {
        Kind::Variable
    }
}

// Split compact conversions on either side of a speed slash, as in
// "公里/小时转米/秒". Preserve byte boundaries for full-width Latin units.
fn word_head(line: &str) -> &str {
    let end = line.find(|c| !ident(c)).unwrap_or(line.len());
    let raw = &line[..end];
    if !raw.contains(['转', '换']) {
        return raw;
    }
    let word = normalized(raw);
    let after = &line[end..];
    let next = after.trim_start();
    let phrase = if next.len() < after.len() && next.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        let n = next
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(next.len());
        crate::engine::unit_phrase(&word, &next[..n])
    } else {
        None
    };
    let Some((left, op, _)) = split_conversion(phrase.as_deref().unwrap_or(&word)) else {
        return raw;
    };
    let head = if left.is_empty() { op } else { left };
    let bytes = if word.len() == raw.len() {
        head.len()
    } else {
        byte_at(raw, head.chars().count())
    };
    &raw[..bytes]
}

fn token_at(line: &str, comma_separator: bool, after_value: bool) -> (&str, Kind) {
    let mut chars = line.chars();
    let ch = chars.next().unwrap();
    let first = &line[..ch.len_utf8()];
    match normalize_char(ch) {
        '#' => (line, Kind::Comment),
        '/' if chars.next().map(normalize_char) == Some('/') => (line, Kind::Comment),
        '[' => {
            let mut depth = 0usize;
            for (i, c) in line.char_indices() {
                match normalize_char(c) {
                    '[' => depth += 1,
                    ']' if depth == 1 => return (&line[..i + c.len_utf8()], Kind::Label),
                    ']' => depth -= 1,
                    _ => (),
                }
            }
            (line, Kind::Label)
        }
        '+' | '-' | '*' | '/' | '^' | '%' | '=' | '(' | ')' | ';' => (first, Kind::Operator),
        '℃' | '℉' => (first, Kind::Unit),
        '°' => match chars.next().map(normalize_char) {
            Some('C' | 'c' | 'F' | 'f') => (&line[..line.len() - chars.as_str().len()], Kind::Unit),
            _ => (first, Kind::Invalid),
        },
        '→' => (first, Kind::Keyword),
        '@' => {
            let name = word_head(&line[first.len()..]);
            (&line[..first.len() + name.len()], Kind::GlobalVariable)
        }
        ',' if comma_separator => (first, Kind::Operator),
        '$' | '€' | '¥' => (first, Kind::Unit),
        c if c.is_whitespace() => {
            let tail = line.trim_start_matches(|ch| normalize_char(ch).is_whitespace());
            (&line[..line.len() - tail.len()], Kind::Text)
        }
        '0'..='9' | '.' | ',' => {
            if normalize_char(ch) == '0'
                && let Some(base) = chars
                    .next()
                    .map(normalize_char)
                    .and_then(Radix::from_prefix)
                && chars
                    .clone()
                    .next()
                    .map(normalize_char)
                    .is_some_and(|n| n == '.' || n.is_ascii_digit() || n.is_digit(base as u32))
            {
                let prefix_len = line.len() - chars.as_str().len();
                let mut valid = true;
                let mut point = false;
                let mut digits = false;
                let mut end = prefix_len;
                for c in chars {
                    let n = normalize_char(c);
                    if n == '.' {
                        valid &= !point;
                        point = true;
                    } else if n.is_ascii_digit() || n.is_digit(base as u32) {
                        valid &= n.is_digit(base as u32);
                        digits = true;
                    } else {
                        break;
                    }
                    end += c.len_utf8();
                }
                return (
                    &line[..end],
                    if valid && digits {
                        Kind::Number
                    } else {
                        Kind::Invalid
                    },
                );
            }
            let end = line.find(|c| {
                let n = normalize_char(c);
                !matches!(n, '0'..='9' | '.') && (n != ',' || comma_separator)
            });
            (&line[..end.unwrap_or(line.len())], Kind::Number)
        }
        c if c.is_alphabetic() || c == '_' => {
            let raw = word_head(line);
            let after = &line[raw.len()..];
            // Keep multiword units ("nautical mile", "square meter") together.
            let next = after.trim_start_matches([' ', '\t', '　']);
            if raw.is_ascii()
                && next.len() < after.len()
                && next.starts_with(|c: char| c.is_ascii_alphabetic())
            {
                let second = word_head(next);
                let compound = &line[..line.len() - next.len() + second.len()];
                let recognized = if after.len() - next.len() == 1 && after.starts_with(' ') {
                    Unit::parse(compound)
                } else {
                    Unit::parse(&format!("{raw} {second}"))
                };
                if recognized.is_some() {
                    return (compound, Kind::Unit);
                }
            }
            if let Some(slash) = after.chars().next().filter(|c| normalize_char(*c) == '/') {
                let start = raw.len() + slash.len_utf8();
                let compound = &line[..start + word_head(&line[start..]).len()];
                if Unit::parse(&normalized(compound)).is_some() {
                    return (compound, Kind::Unit);
                }
            }
            (raw, word_kind(&normalized(raw), after, after_value))
        }
        _ => (first, Kind::Invalid),
    }
}

mod completion;
pub use completion::{Suggestion, complete, suggestions};

#[cfg(test)]
mod tests {
    use super::*;

    fn next_token(line: &str) -> (&str, Kind) {
        token_at(line, false, false)
    }

    #[test]
    fn global_tokens_and_separator_preserve_editor_offsets() {
        assert_eq!(next_token("@rate=1"), ("@rate", Kind::GlobalVariable));
        assert_eq!(next_token("＠费率转元"), ("＠费率", Kind::GlobalVariable));
        assert_eq!(next_token("$48"), ("$", Kind::Unit));
        let src = "rate = 1\n---\n@rate = 2";
        let job = Appearance::default().highlight(src, None, &BTreeSet::new());
        assert_eq!(job.text, src);
        let format = |token: &str| {
            &job.sections
                .iter()
                .find(|s| &job.text[s.byte_range.clone()] == token)
                .unwrap()
                .format
        };
        assert_eq!(format("rate").underline, egui::Stroke::NONE);
        assert!(format("@rate").underline.width > 0.);
        assert_ne!(format("rate").color, format("@rate").color);
        assert_eq!(format("---\n").color, Color32::TRANSPARENT);
    }

    #[test]
    fn global_definitions_and_references_share_a_distinct_theme_color() {
        let mut appearance = Appearance::default();
        for (index, theme) in THEMES.iter().enumerate() {
            appearance.select_theme(index);
            let job = appearance.highlight("@rate=1\nrate=@rate+2元", None, &BTreeSet::new());
            let sections = &job.sections;
            let [r, g, b] = theme.global_variable;
            let global = Color32::from_rgb(r, g, b);
            assert_eq!(sections[0].format.color, global);
            assert_eq!(sections[6].format.color, global);
            assert_ne!(sections[4].format.color, global);
            assert_ne!(sections[9].format.color, global);
            assert_eq!(
                appearance.effective_palette(index),
                appearance.palette_for(index)
            );
            for kind in [Kind::Variable, Kind::Unit] {
                let same = theme.syntax[kind as usize];
                appearance.global_colors[index] = Some(same);
                let shown = appearance.effective_palette(index);
                assert_ne!(shown[Kind::GlobalVariable as usize], same);
                assert_eq!(appearance.global_colors[index], Some(same));
            }
        }
    }

    #[test]
    fn scaled_unit_suffixes_do_not_recolor_standalone_identifiers() {
        let a = Appearance::default();
        let source = "百万元=1\n2百万元转元\n5 万美元\n(1+2)百万元\n@价格 万美元\n百万元+1";
        let job = a.highlight(source, None, &BTreeSet::new());
        let color = |kind: Kind| {
            let [r, g, b] = a.palette[kind as usize];
            Color32::from_rgb(r, g, b)
        };
        let tokens = job
            .sections
            .iter()
            .filter(|s| matches!(&source[s.byte_range.clone()], "百万元" | "万美元"))
            .map(|s| s.format.color)
            .collect::<Vec<_>>();
        let local = color(Kind::Variable);
        let unit = color(Kind::Unit);
        assert_eq!(tokens, [local, unit, unit, unit, unit, local]);
    }

    #[test]
    fn scientific_tokens_and_units() {
        for literal in ["0b10.1", "0o71", "0d123", "0xFf", "０ｘＦＡ"] {
            assert_eq!(next_token(literal), (literal, Kind::Number));
        }
        assert_eq!(next_token("0xFFkm"), ("0xFF", Kind::Number));
        assert_eq!(next_token("0b102"), ("0b102", Kind::Invalid));
        for word in ["to", "as", "转", "π", "pi", "e", "τ", "→"] {
            assert_eq!(next_token(word), (word, Kind::Keyword));
        }
        assert_eq!(next_token("；"), ("；", Kind::Operator));
        for word in ["海里", "nmi", "nautical mile", "square meter", "min", "sec"] {
            assert_eq!(next_token(word), (word, Kind::Unit));
        }
        assert_eq!(next_token("min （2;3）"), ("min", Kind::Function));
        assert_eq!(next_token("sec(30)"), ("sec", Kind::Function));
        assert!(
            choices("5 min")
                .iter()
                .all(|c| c.unit.is_some() && c.preserve_enter)
        );
        assert!(choices("e").is_empty());
        assert_eq!(choices("si")[0].name, "sin");
        assert_eq!(choices("he")[0].name, "hex");
        let job = Appearance::default().highlight("min(2,3)+sqrt(1,2)", None, &BTreeSet::new());
        let tokens = job
            .sections
            .iter()
            .map(|s| &job.text[s.byte_range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(
            tokens,
            ["min", "(", "2", ",", "3", ")", "+", "sqrt", "(", "1,2", ")"]
        );
    }

    #[test]
    fn switching_modes_keeps_edits_local_to_each_theme() {
        let mut a = Appearance::default();
        let number = Kind::Number as usize;
        a.palette[number] = [222, 222, 122];
        a.select_theme(3);
        assert_eq!(a.palette, THEMES[3].syntax);
        a.palette[number] = [10, 70, 80];
        a.select_theme(0);
        assert_eq!(a.palette[number], [222, 222, 122]);
        a.select_theme(3);
        assert_eq!(a.palette[number], [10, 70, 80]);
    }

    #[test]
    fn units_stand_out_in_every_preset_and_custom_palette() {
        for theme in THEMES {
            let mut appearance = Appearance {
                palette: theme.syntax,
                ..Default::default()
            };
            assert_eq!(appearance.theme(), theme);
            assert_ne!(
                theme.syntax[Kind::Unit as usize],
                theme.syntax[Kind::Variable as usize]
            );
            appearance.palette[Kind::Unit as usize] = appearance.palette[Kind::Variable as usize];
            let job = appearance.highlight("航程=5海里", None, &BTreeSet::new());
            assert_ne!(job.sections[0].format.color, job.sections[3].format.color);
        }
    }

    #[test]
    fn tokens_follow_the_calculator_grammar() {
        let mut rest = "路程＝１２。５公里转米×sqrt(４)【# // 数字3】//说明";
        for (token, kind) in [
            ("路程", Kind::Variable),
            ("＝", Kind::Operator),
            ("１２。５", Kind::Number),
            ("公里", Kind::Unit),
            ("转", Kind::Keyword),
            ("米", Kind::Unit),
            ("×", Kind::Operator),
            ("sqrt", Kind::Function),
            ("(", Kind::Operator),
            ("４", Kind::Number),
            (")", Kind::Operator),
            ("【# // 数字3】", Kind::Label),
            ("//说明", Kind::Comment),
        ] {
            assert_eq!(next_token(rest), (token, kind));
            rest = &rest[token.len()..];
        }
        assert!(rest.is_empty());
        assert_eq!(next_token("km/h / 2"), ("km/h", Kind::Unit));
        assert_eq!(next_token("公里/小时转米/秒"), ("公里/小时", Kind::Unit));
        assert_eq!(next_token("m转nautical mile"), ("m", Kind::Unit));
        assert_eq!(next_token("转nautical mile"), ("转", Kind::Keyword));
        assert_eq!(next_token("[备注【例】]1"), ("[备注【例】]", Kind::Label));
        assert_eq!(next_token("￥123"), ("￥", Kind::Unit));
        assert_eq!(next_token("万 + 1"), ("万", Kind::Number));
    }

    #[test]
    fn peek_and_lock_are_presentation_only() {
        let source = "3[标签] × 4 // 备注\n# 标题\n";
        let appearance = Appearance::default();
        let job = appearance.highlight(source, Some(0), &BTreeSet::from([0]));
        assert_eq!(job.text, source);
        for section in &job.sections {
            let token = &source[section.byte_range.clone()];
            assert_eq!(
                section.format.background == Color32::TRANSPARENT,
                token.starts_with('#')
            );
            assert_eq!(
                section.format.color == Color32::TRANSPARENT,
                token.starts_with('[') || token.starts_with("//")
            );
            assert_eq!(section.format.line_height, Some(appearance.line_height()));
        }
        // Exercise the same layout path as TextEdit, including tiny peek glyphs.
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let galley = ctx.fonts(|fonts| fonts.layout_job(job.clone()));
            assert_eq!(galley.rows.len(), 3);
            assert_eq!(galley.text(), source);
        });
    }

    #[test]
    fn disabled_highlighting_and_line_spacing() {
        let plain = Appearance {
            enabled: false,
            spacing: 2,
            ..Default::default()
        };
        let job = plain.highlight("@a=5元 #demo", None, &BTreeSet::new());
        assert_eq!(job.sections[0].format.underline, egui::Stroke::NONE);
        assert!(
            job.sections
                .iter()
                .all(|s| s.format.color == job.sections[0].format.color)
        );
        assert!(plain.line_height() > Appearance::default().line_height());
    }

    fn choices(text: &str) -> Vec<Suggestion> {
        suggestions(
            text,
            text.chars().count(),
            std::iter::empty(),
            false,
            |_| None,
        )
    }

    #[test]
    fn completion_ignores_annotations_and_quantities() {
        assert_eq!(
            crate::editor::normalize("２【。【＃】１】／／。\n３＋４"),
            "2[。[＃]１]//。\n3+4"
        );
        assert!(choices("2【例【备注】sq").is_empty());
        assert!(choices("2／／sq").is_empty());
        for fragment in ["[sq", "【sq", "1 // sq", "5#sq", "25", "0xFF", ""] {
            assert!(choices(fragment).is_empty(), "{fragment}");
        }
        for fragment in ["25s", "12千"] {
            assert!(choices(fragment)[0].preserve_enter);
        }
        assert_eq!(choices("[//] Ｓｑ")[0].name, "sqrt");
        assert_eq!(choices("an")[0].name, "ans");
        assert_eq!(choices("#sq\npre")[0].name, "prev");
        assert!(!suggestions("", 0, std::iter::empty(), true, |_| None).is_empty());
    }

    #[test]
    fn complete_uses_character_indices_and_replaces_the_whole_word() {
        let mut text = "税率 = 1\n税额 + 税旧 + 2".to_owned();
        let caret = "税率 = 1\n税额 + 税".chars().count();
        let found = suggestions(
            &text,
            caret,
            ["税率", "税率", "其它"].into_iter(),
            false,
            |_| None,
        );
        assert_eq!(found.len(), 1);
        assert!(!found[0].function);
        assert_eq!(complete(&mut text, caret, &found[0]), caret + 1);
        assert_eq!(text, "税率 = 1\n税额 + 税率 + 2");
    }

    #[test]
    fn functions_insert_or_reuse_parentheses() {
        let sqrt = &choices("sq")[0];
        assert!(sqrt.function);
        let mut text = "金额 + sq（25）".to_owned();
        let caret = "金额 + sq".chars().count();
        assert_eq!(complete(&mut text, caret, sqrt), caret + 3);
        assert_eq!(text, "金额 + sqrt（25）");

        let name = functions().find(|name| !name.is_ascii()).unwrap();
        let mut text = name.chars().next().unwrap().to_string();
        let item = choices(&text).into_iter().find(|s| s.name == name).unwrap();
        assert_eq!(complete(&mut text, 1, &item), name.chars().count() + 1);
        assert_eq!(text, format!("{name}()"));
    }
}
