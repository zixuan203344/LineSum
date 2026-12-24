//! Completion inspects only the current line. The notebook supplies a cached,
//! scoped evaluation of the left hand side only for a conversion request.
use super::{ident, normalized};
use crate::{
    editor::{byte_at, in_note},
    engine::{CONVERSIONS, PREVIOUS, Unit, functions, is_keyword, is_magnitude, normalize_char},
    radix::Radix,
};

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub name: String,
    pub kind: &'static str,
    pub function: bool,
    pub unit: Option<Unit>,
    // Keep Enter available for committing a valid spelling (5 min, 5k).
    pub preserve_enter: bool,
    // Relative character positions also work when applied to the full document.
    before: usize,
    after: usize,
    add_space: bool,
}

fn matches_prefix(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
}

fn last_word(line: &str) -> &str {
    &line[line.trim_end_matches(ident).len()..]
}

fn unit_char(ch: char) -> bool {
    ident(ch) || matches!(ch, '°' | '℃' | '℉')
}

// Look for the last conversion, even before its target is a valid token.
// Only consider the active operand, not earlier conversions or annotations.
fn conversion(line: &str) -> Option<(&str, &str, &str)> {
    let mut op = line
        .contains(['转', '换', '→'])
        .then(|| {
            CONVERSIONS
                .iter()
                .copied()
                .chain(["→"])
                .filter_map(|key| line.rfind(key).map(|at| (at, key)))
                .max_by_key(|(at, key)| (*at, key.len()))
        })
        .flatten();
    for word in ["as", "to"] {
        if let Some((at, _)) = line.rmatch_indices(word).find(|&(at, _)| {
            !line[..at].ends_with(ident) && !line[at + word.len()..].starts_with(ident)
        }) && op.is_none_or(|(previous, _)| at > previous)
        {
            op = Some((at, word));
        }
    }
    let (at, keyword) = op?;
    let source = line[..at].trim_end();
    let source = source.strip_suffix('=').unwrap_or(source).trim_end();
    let tail = &line[at + keyword.len()..];
    if source.is_empty()
        || !tail
            .chars()
            .all(|c| unit_char(c) || c.is_whitespace() || matches!(c, '/' | '$' | '€' | '¥'))
    {
        return None;
    }
    // "角度转弧度" is a function, not a conversion from a unit named 角度.
    let word = last_word(line);
    if word.contains('转') && functions().any(|name| name.starts_with(word)) {
        return None;
    }
    Some((source, keyword, tail))
}

// The final word can be glued to the number. A digit in an identifier such
// as price2, the exponent in m2, and 0xFF must not be mistaken for a quantity.
fn after_number(word: &str) -> &str {
    if let Some(rest) = word.strip_prefix('0')
        && let Some(ch) = rest.chars().next()
        && let Some(base) = Radix::from_prefix(ch)
        && (rest.len() == 1 || rest[1..].starts_with(|c: char| c.is_digit(base as u32)))
    {
        return rest[1..].trim_start_matches(|c: char| c.is_digit(base as u32));
    }
    word.trim_start_matches(|c: char| c.is_ascii_digit())
}

fn quantity_prefix(line: &str, explicit: bool) -> Option<&str> {
    let last = &line[line.trim_end_matches(unit_char).len()..];
    let mut prefix = after_number(last);
    let mut before = &line[..line.len() - prefix.len()];
    // Include a preceding word only if it forms a compound unit e.g. ft/s
    // or nautical mile. A spaced slash or a numeric divisor is arithmetic.
    if last == prefix && before.ends_with(['/', ' ']) {
        let head = &before[..before.len() - 1];
        let first = after_number(last_word(head));
        if !first.is_empty() {
            let compound = &line[head.len() - first.len()..];
            if Unit::ALL
                .iter()
                .any(|u| u.aliases().iter().any(|a| matches_prefix(a, compound)))
            {
                prefix = compound;
                before = &head[..head.len() - first.len()];
            }
        }
    }
    if prefix.is_empty() && !explicit && !before.ends_with(char::is_whitespace) {
        return None;
    }
    let trimmed = before.trim_end();
    if trimmed.ends_with(|c: char| c.is_ascii_digit() || c == ')')
        || (trimmed.len() != before.len()
            && trimmed.ends_with(ident)
            && Unit::parse(last_word(trimmed)).is_none()
            && !prefix.is_empty())
    {
        Some(prefix)
    } else {
        None
    }
}

// Do not consume the following operator in "1海|里转米", nor leave
// the denominator of a speed unit behind when editing its numerator.
fn suffix_chars(prefix: &str, right: &str, unit: bool) -> usize {
    let end = right
        .find(|ch| {
            if unit {
                !unit_char(ch) || matches!(ch, '转' | '换')
            } else {
                !ident(ch)
            }
        })
        .unwrap_or(right.len());
    let mut suffix = &right[..end];
    if unit && right[end..].starts_with(['/', ' ']) {
        let rest = &right[end + 1..];
        let word = rest
            .find(|ch| !ident(ch) || matches!(ch, '转' | '换'))
            .unwrap_or(rest.len());
        let candidate = &right[..end + 1 + word];
        if Unit::parse(&format!("{prefix}{candidate}")).is_some() {
            suffix = candidate;
        }
    }
    suffix.chars().count()
}

// Primary match rank, then whether to insert the Chinese name. English
// abbreviations take precedence over ambiguous initials like "m" and "h".
fn unit_match(unit: Unit, prefix: &str) -> Option<(u8, bool)> {
    if unit.label_zh().starts_with(prefix) {
        return Some((1, true));
    }
    // A few local units already use pinyin as their symbol (jin, chi, …).
    // A complete spelling is handled as an exact match by unit_choices.
    if unit.symbol() == unit.pinyin()[0].0 && matches_prefix(unit.symbol(), prefix) {
        return Some((1, true));
    }
    if unit.symbol().starts_with(prefix) {
        return Some((1, false));
    }
    let mut folded = false;
    for name in unit.aliases() {
        if name.starts_with(prefix) {
            return Some((2, false));
        }
        folded |= matches_prefix(name, prefix);
    }
    if folded {
        return Some((3, false));
    }
    if !prefix.is_ascii() {
        return None;
    }
    let mut partial = false;
    for &(full, initials) in unit.pinyin() {
        for key in [full, initials] {
            if key.eq_ignore_ascii_case(prefix) {
                return Some((4, true));
            }
            partial |= matches_prefix(key, prefix);
        }
    }
    partial.then_some((5, true))
}

const COMMON_UNITS: &[Unit] = &[
    Unit::Meter,
    Unit::Kilometer,
    Unit::Kilogram,
    Unit::Hour,
    Unit::Yuan,
    Unit::Liter,
    Unit::Centimeter,
    Unit::Millimeter,
    Unit::Milliliter,
    Unit::Second,
];

fn unit_choices(
    prefix: &str,
    right: &str,
    target: Option<(Unit, &str)>,
    explicit: bool,
) -> Vec<Suggestion> {
    let source = target.map(|(unit, _)| unit);
    let preferred = source.and_then(Unit::default_target);
    let common = source.map_or(COMMON_UNITS, Unit::common_targets);
    let marker = target.map_or("", |(_, keyword)| keyword);
    let english = matches!(marker, "as" | "to");
    let add_space = english && prefix.is_empty();
    let prefix = prefix.trim_start();
    let before = prefix.chars().count();
    let after = suffix_chars(prefix, right, true);
    let symbol = if prefix.is_empty() {
        english
    } else {
        !prefix
            .chars()
            .any(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch))
    };
    // Editing in the middle of "na|utical miles" should prefer the existing
    // unit over other matches such as nanometres.
    let existing = if after > 0 && !prefix.is_empty() {
        Unit::parse(&format!("{prefix}{}", &right[..byte_at(right, after)]))
    } else {
        None
    };
    let exact = existing
        .or_else(|| Unit::parse(prefix))
        .filter(|&u| source.is_none_or(|from| from.compatible(u)));
    let preserve_enter = !explicit
        && (exact.is_some() || (source.is_none() && (prefix.is_empty() || is_magnitude(prefix))));
    let mut matches = Vec::new();
    for &unit in Unit::ALL {
        if source.is_some_and(|from| unit == from || !from.compatible(unit)) {
            continue;
        }
        let (score, chinese) = if Some(unit) == exact {
            (0, false)
        } else if prefix.is_empty() {
            (1, false)
        } else if let Some(rank) = unit_match(unit, prefix) {
            rank
        } else {
            continue;
        };
        let order = common
            .iter()
            .position(|&u| u == unit)
            .unwrap_or(common.len());
        matches.push(((score, preferred != Some(unit), order), unit, chinese));
    }
    matches.sort_by_key(|&(key, _, _)| key);
    matches
        .into_iter()
        .map(|(_, unit, chinese)| Suggestion {
            name: if symbol && !chinese {
                unit.symbol()
            } else {
                unit.label_zh()
            }
            .into(),
            unit: Some(unit),
            kind: if source.is_some() { "换算" } else { "单位" },
            function: false,
            before,
            after,
            add_space,
            preserve_enter,
        })
        .collect()
}

pub fn suggestions<'a>(
    text: &str,
    caret: usize,
    variables: impl Iterator<Item = &'a str>,
    explicit: bool,
    resolve: impl FnOnce(&str) -> Option<Unit>,
) -> Vec<Suggestion> {
    let byte = byte_at(text, caret);
    let raw = text[..byte].rsplit('\n').next().unwrap_or_default();
    if in_note(raw) || crate::inline_math::active(text, byte) {
        return Vec::new();
    }
    let line = normalized(raw);
    let right = text[byte..].split('\n').next().unwrap_or_default();
    if let Some((source, keyword, tail)) = conversion(&line) {
        return match resolve(source) {
            Some(from) => unit_choices(tail, right, Some((from, keyword)), explicit),
            None => Vec::new(),
        };
    }
    if let Some(prefix) = quantity_prefix(&line, explicit) {
        return unit_choices(prefix, right, None, explicit);
    }
    let word = last_word(&line);
    let start = line.len() - word.len();
    let prefix = if line[..start].ends_with('@') {
        &line[start - 1..]
    } else {
        word
    };
    if (!explicit && prefix.is_empty()) || prefix.starts_with(|c: char| c.is_ascii_digit()) {
        return Vec::new();
    }
    let mut choices: Vec<Suggestion> = Vec::new();
    if !explicit && is_keyword(prefix) && !functions().any(|name| name == prefix) {
        return choices;
    }
    let before = prefix.chars().count();
    let after = if prefix.is_empty() || right.starts_with(['转', '换']) {
        0
    } else {
        suffix_chars(prefix, right, false)
    };
    let variables = variables.map(|name| {
        let scope = if name.starts_with('@') {
            "全局变量"
        } else {
            "局部变量"
        };
        (name, scope, false)
    });
    let functions = functions().map(|name| (name, "函数", true));
    let constants = crate::engine::CONSTANTS
        .iter()
        .flat_map(|item| item.names.iter().copied())
        .map(|name| (name, "常量", false));
    let previous = PREVIOUS.iter().map(|&name| (name, "上次结果", false));
    for (name, kind, function) in variables.chain(functions).chain(constants).chain(previous) {
        if !explicit && !function && prefix == name {
            // An exact binding takes precedence over longer variable names
            // and over pinyin initials when pressing Enter.
            return Vec::new();
        }
        if !matches_prefix(name, prefix) || choices.iter().any(|other| other.name == name) {
            continue;
        }
        choices.push(Suggestion {
            name: name.into(),
            kind,
            function,
            unit: None,
            before,
            after,
            add_space: false,
            preserve_enter: false,
        });
        if choices.len() == 8 {
            break;
        }
    }
    // Also support looking up a unit by typing e.g. "hl" on a fresh line.
    // An in-scope variable or ordinary expression always takes priority.
    if choices.is_empty()
        && prefix.len() >= 2
        && prefix == line.trim_start()
        && prefix.bytes().all(|c| c.is_ascii_alphabetic())
        && Unit::ALL.iter().any(|u| {
            u.pinyin().iter().any(|(full, initials)| {
                full.eq_ignore_ascii_case(prefix) || initials.eq_ignore_ascii_case(prefix)
            })
        })
    {
        return unit_choices(prefix, right, None, explicit);
    }
    choices
}

/// Apply a suggestion selected by the keyboard or mouse. The stored span
/// excludes numeric prefixes and conversion words even without whitespace.
pub fn complete(text: &mut String, caret: usize, suggestion: &Suggestion) -> usize {
    let start_pos = caret.saturating_sub(suggestion.before);
    let start = byte_at(text, start_pos);
    let end = start + byte_at(&text[start..], suggestion.before + suggestion.after);
    let mut inserted = suggestion.name.clone();
    if suggestion.add_space {
        inserted.insert(0, ' ');
    }
    let mut pos = start_pos + inserted.chars().count();
    if suggestion.function {
        let after = text[end..].trim_start_matches([' ', '\t', '　']);
        if after.starts_with(|ch| normalize_char(ch) == '(') {
            pos += text[end..text.len() - after.len()].chars().count();
        } else {
            inserted.push_str("()");
        }
        pos += 1;
    }
    text.replace_range(start..end, &inserted);
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(line: &str) -> Vec<Suggestion> {
        suggestions(
            line,
            line.chars().count(),
            ["思路", "size"].into_iter(),
            false,
            options_source,
        )
    }

    #[test]
    fn every_unit_accepts_full_pinyin_and_initials_for_search_only() {
        for &unit in Unit::ALL {
            let (full, initials) = unit.pinyin()[0];
            assert_eq!(
                unit.label_zh().chars().filter(|&ch| ch != '/').count(),
                initials.len(),
                "{full}"
            );
            for &(full, initials) in unit.pinyin() {
                for key in [full, initials] {
                    let line = format!("2{}", key.to_ascii_uppercase());
                    let choices = options(&line);
                    assert_eq!(
                        choices.iter().filter(|s| s.unit == Some(unit)).count(),
                        1,
                        "{unit:?} {line}"
                    );
                }
            }
        }
        for key in ["hl", "haili", "gongli", "qianmi", "haosheng", "pfm"] {
            assert_eq!(Unit::parse(key), None, "{key}");
        }
    }

    #[test]
    fn pinyin_inserts_chinese_respects_families_and_keeps_ambiguous_matches() {
        for (before, after) in [
            ("2hl", "2海里"),
            ("2HaiL", "2海里"),
            ("1米 转 HAILI", "1米 转 海里"),
            ("3 nmi to qm", "3 nmi to 公里"),
            ("5米转gongl", "5米转公里"),
            ("2公尺转qianmi", "2公尺转公里"),
            ("20glmxs", "20公里/小时"),
            ("1pfm", "1平方米"),
            ("10kg转hao", "10kg转毫克"),
            ("1升转hs", "1升转毫升"),
        ] {
            let mut line = before.to_owned();
            let item = &options(before)[0];
            complete(&mut line, before.chars().count(), item);
            assert_eq!(line, after);
        }
        assert!(options("1千克转hl").is_empty());
        for (prefix, units) in [
            ("2ha", [Unit::Milliliter, Unit::NauticalMile]),
            ("2yc", [Unit::Foot, Unit::Inch]),
            ("1hm", [Unit::Millimeter, Unit::Millisecond]),
        ] {
            let choices = options(prefix);
            for unit in units {
                assert!(choices.iter().any(|s| s.unit == Some(unit)), "{prefix}");
            }
        }
        for exact in ["h", "m", "s", "mi", "hm", "nm", "NM", "min"] {
            let choices = options(&format!("1{exact}"));
            assert_eq!(choices[0].unit, Unit::parse(exact));
            assert!(choices[0].preserve_enter);
        }
    }

    #[test]
    fn common_targets_come_first_without_dropping_rare_units() {
        use Unit::*;
        for (line, top_three) in [
            ("1米转", [Kilometer, Centimeter, Millimeter]),
            ("1小时转", [Minute, Second, Day]),
            ("1斤转", [Kilogram, Gram, Pound]),
            ("1升转", [Milliliter, CubicMeter, UsGallon]),
            ("1节转", [Kmh, Mps, Mph]),
            ("1元转", [WanYuan, YiYuan, QianYuan]),
            ("1平方米转", [Hectare, SquareKilometer, Mu]),
        ] {
            let choices = options(line);
            for (i, unit) in top_three.into_iter().enumerate() {
                assert_eq!(choices[i].unit, Some(unit), "{line}: {i}");
            }
        }
        assert!(options("1米转").iter().any(|s| s.unit == Some(Angstrom)));
    }

    #[test]
    fn temperature_targets_and_spelling_preserve_the_numeric_prefix() {
        use Unit::*;
        for (line, expected) in [
            ("0℃转", [Fahrenheit, Kelvin]),
            ("32°F转", [Celsius, Kelvin]),
            ("273.15K转", [Celsius, Fahrenheit]),
        ] {
            let choices = options(line);
            assert_eq!(choices.len(), 2, "{line}");
            for (item, unit) in choices.iter().zip(expected) {
                assert_eq!(item.unit, Some(unit), "{line}");
            }
        }
        for (input, expected) in [
            ("0°", "0°C"),
            ("0°c转°", "0°c转°F"),
            ("-40℉ 转 ssd", "-40℉ 转 摄氏度"),
            ("0℃转huashidu", "0℃转华氏度"),
            ("0摄氏度转kew", "0摄氏度转开尔文"),
        ] {
            let mut text = input.to_string();
            complete(&mut text, input.chars().count(), &options(input)[0]);
            assert_eq!(text, expected);
        }
        assert!(options("10k")[0].preserve_enter, "k still means thousand");
        assert!(options("1米转°").is_empty());
    }

    #[test]
    fn alias_prefixes_are_bilingual_and_deduplicated() {
        for &unit in Unit::ALL {
            for spelling in [unit.symbol(), unit.label_zh()] {
                let line = format!("2{spelling}");
                let choices = options(&line);
                assert_eq!(choices.first().and_then(|s| s.unit), Some(unit), "{line}");
                assert!(choices[0].preserve_enter, "{line}");
                assert_eq!(choices.iter().filter(|s| s.unit == Some(unit)).count(), 1);
            }
        }
        for (line, expected) in [
            ("2海", Unit::NauticalMile),
            ("1.25 NAUTICAL M", Unit::NauticalMile),
            ("5 NM", Unit::NauticalMile),
            ("5 nm", Unit::Nanometer),
            ("７．５ＫＩＬＯＭ", Unit::Kilometer),
            ("(1+2) 千米", Unit::Kilometer),
            ("1米/秒", Unit::Mps),
            ("1 ft/", Unit::FeetPerSecond),
        ] {
            assert_eq!(
                options(line).first().and_then(|s| s.unit),
                Some(expected),
                "{line}"
            );
        }
    }

    #[test]
    fn conversion_limits_to_distinct_targets_and_never_falls_back_to_names() {
        for &from in Unit::ALL {
            let prefix = format!("2{}转", from.symbol());
            let choices = options(&prefix);
            let expected = Unit::ALL
                .iter()
                .filter(|&&u| u != from && from.compatible(u))
                .count();
            assert_eq!(choices.len(), expected, "{prefix}");
            for item in choices {
                let unit = item.unit.expect("only unit targets");
                assert!(
                    unit != from && from.compatible(unit),
                    "{prefix} => {unit:?}"
                );
            }
        }
        for line in [
            "1转",
            "5 USD 转",
            "3米转kg",
            "1米 转 si",
            "1米 转 角",
            "1秒 转 思",
            "3m 转 sqrt",
            "5 # 1米转",
            "5[1米转",
            "1m // 转",
            "1元转美元",
            "5 m to tons",
            "6 wt 转",
        ] {
            assert!(options(line).is_empty(), "{line}");
        }
        assert_eq!(options("2 m * 3 m 转")[0].unit, Some(Unit::Hectare));
        assert_eq!(options("5米 = 转")[0].unit, Some(Unit::Kilometer));
        assert_eq!(options("5米 = 转 km = 转")[0].unit, Some(Unit::Meter));
        assert_eq!(options("2 km/h 转 m/")[0].unit, Some(Unit::Mps));
        assert_eq!(options("1 h 转 m")[0].unit, Some(Unit::Minute));
        assert_eq!(options("1米转为海")[0].unit, Some(Unit::NauticalMile));
        assert_eq!(options("1米转换为海")[0].unit, Some(Unit::NauticalMile));
        assert_eq!(options("1米 换算成 海")[0].unit, Some(Unit::NauticalMile));
        assert_eq!(options("1米 → 海")[0].unit, Some(Unit::NauticalMile));
        assert_eq!(options("角度转")[0].name, "角度转弧度");
    }

    #[test]
    fn replaces_only_the_active_unit_in_the_editor() {
        for (before, after, expected) in [
            ("2海", "里转米", "2海里转米"),
            ("2 nautical m", "iles", "2 nmi"),
            ("2m转nau", " [标签]", "2m转nmi [标签]"),
            ("1.2公里/小", "时 转 m/s", "1.2公里/小时 转 m/s"),
            ("5 km as", "", "5 km as m"),
            ("5 km as na", "utical miles", "5 km as nmi"),
            ("1海里 转 公", "厘 // note", "1海里 转 公里 // note"),
            ("1海里转", "英尺", "1海里转公里"),
        ] {
            let mut line = format!("{before}{after}");
            let caret = before.chars().count();
            let choices = suggestions(&line, caret, std::iter::empty(), false, options_source);
            complete(&mut line, caret, &choices[0]);
            assert_eq!(line, expected);
        }
    }

    fn options_source(source: &str) -> Option<Unit> {
        let row = crate::engine::evaluate_row(source, &mut Default::default());
        match row.result {
            crate::engine::LineResult::Value(value) => value.unit,
            _ => None,
        }
    }
}
