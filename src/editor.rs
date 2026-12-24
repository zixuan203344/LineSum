//! Text transformations work on Unicode character offsets (egui's cursor unit).
use crate::engine::{
    Family, Unit, is_keyword, is_magnitude, is_separator, normalize_char, split_conversion,
    split_scaled_unit,
};
use crate::inline_math;
use std::{collections::HashSet, ops::Range};

pub fn byte_at(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(i, _)| i)
}

pub fn replace(text: &mut String, range: Range<usize>, insert: &str) -> usize {
    let start = byte_at(text, range.start);
    let end = start + byte_at(&text[start..], range.len());
    text.replace_range(start..end, insert);
    range.start + insert.chars().count()
}

fn scan(code: &str) -> (usize, bool) {
    let mut depth = 0usize;
    let mut chars = code.char_indices().peekable();
    let mut math = inline_math::regions(code).peekable();
    let mut skip = 0;
    while let Some((i, c)) = chars.next() {
        if i < skip {
            continue;
        }
        match normalize_char(c) {
            '$' if math.peek().is_some_and(|(span, _)| span.start == i) => {
                let (span, closed) = math.next().unwrap();
                if !closed && span.end == code.len() {
                    return (code.len(), true);
                }
                skip = span.end;
            }
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '#' if depth == 0 => return (i, false),
            '/' if depth == 0 && chars.peek().is_some_and(|&(_, c)| normalize_char(c) == '/') => {
                return (i, false);
            }
            _ => (),
        }
    }
    (code.len(), depth > 0)
}

pub fn comment_at(code: &str) -> usize {
    scan(code).0
}

pub fn in_note(prefix: &str) -> bool {
    let (end, label) = scan(prefix);
    label || end < prefix.len()
}

pub fn normalize(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut comment = false;
    let mut math = inline_math::protected(text).peekable();
    let mut skip = 0;
    for (i, c) in text.char_indices() {
        if i < skip {
            continue;
        }
        if c == '\n' {
            depth = 0;
            comment = false;
        }
        let symbol = normalize_char(c);
        match symbol {
            '$' if math.peek().is_some_and(|span| span.start == i) => {
                skip = math.next().unwrap().end;
                result.push_str(&text[i..skip]);
            }
            _ if comment => result.push(c),
            '[' => {
                depth += 1;
                result.push('[');
            }
            ']' => {
                depth = depth.saturating_sub(1);
                result.push(']');
            }
            _ if depth > 0 => result.push(c),
            _ => {
                comment = symbol == '#' || (symbol == '/' && result.ends_with('/'));
                result.push(symbol);
            }
        }
    }
    result
}

fn known(word: &str, vars: &HashSet<String>) -> bool {
    Unit::parse(word).is_some()
        || is_keyword(word)
        || is_magnitude(word)
        || vars.contains(word)
        || split_conversion(word).is_some()
        || split_scaled_unit(word).is_some()
        // A misspelled target must be visible to the parser. In particular,
        // never turn "7米转xyz" into the apparently valid number 7.
        || word.find(['转', '换']).is_some_and(|at| {
            let (left, tail) = word.split_at(at);
            (Unit::parse(left).is_some() || split_scaled_unit(left).is_some())
                && crate::engine::CONVERSIONS.iter().any(|k| tail.starts_with(k))
        })
}

// Paste and format both consume a label or formula verbatim. Use the same
// forward-only formula cursor inside labels so TeX brackets stay opaque.
fn literal_len(
    rest: &str,
    offset: usize,
    math: &mut std::iter::Peekable<impl Iterator<Item = Range<usize>>>,
) -> Option<usize> {
    if rest.starts_with(['$', '＄']) {
        return math
            .next_if(|span| span.start == offset)
            .map(|span| span.len());
    }
    if !rest.starts_with('[') {
        return None;
    }
    let mut depth = 0usize;
    let mut skip = 0;
    for (i, c) in rest.char_indices() {
        if i < skip {
            continue;
        }
        if matches!(c, '$' | '＄')
            && let Some(span) = math.next_if(|span| span.start == offset + i)
        {
            skip = span.end - offset;
            continue;
        }
        if c == '[' {
            depth += 1;
        }
        if c == ']' {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    Some(rest.len())
}

pub fn paste<'a>(text: &str, variables: impl Iterator<Item = &'a str>) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = normalize(&text);
    let mut vars: HashSet<String> = variables.map(str::to_owned).collect();
    let mut result = String::with_capacity(text.len());
    for (index, (source, line)) in text.split('\n').zip(normalized.split('\n')).enumerate() {
        if index != 0 {
            result.push('\n');
        }
        if is_separator(source) {
            // Preserve the user's title and punctuation, including full-width
            // delimiters, without smart-labeling or formatting its contents.
            result.push_str(source);
            continue;
        }
        let (code, note) = line.split_at(comment_at(line));
        // Preserve definitions, including forward references and unknown names:
        // wrapping an identifier as a label can turn an error into a wrong total.
        // An equation in a leading TeX annotation isn't an assignment and
        // must not hide a real one later on the line.
        let expression = code
            .contains(['$', '＄'])
            .then(|| crate::engine::expression_only(code));
        if let Some((name, _)) = expression.as_deref().unwrap_or(code).split_once('=')
            && let name = name.trim()
            && let ident = name.strip_prefix('@').unwrap_or(name)
            && ident.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && ident.chars().all(|c| c.is_alphanumeric() || c == '_')
        {
            vars.insert(name.to_owned());
            result.push_str(line);
            continue;
        }
        let body = code.trim();
        if !body.is_empty()
            && body.chars().all(|c| c.is_alphabetic() || c.is_whitespace())
            && !known(body, &vars)
            && !body
                .split_whitespace()
                .any(|word| is_keyword(word) || vars.contains(word))
        {
            result.push_str(&code.replace(body, &format!("[{body}]")));
            result.push_str(note);
            continue;
        }
        let mut rest = code;
        let mut math = inline_math::protected(code).peekable();
        while let Some(ch) = rest.chars().next() {
            // Never turn the "xFF" in 0xFF (even a malformed literal) into
            // a comment, which would silently change the value to zero.
            if ch == '0'
                && rest
                    .as_bytes()
                    .get(1)
                    .is_some_and(|b| crate::engine::Radix::from_prefix(*b as char).is_some())
            {
                let n = rest[2..]
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                    .unwrap_or(rest.len() - 2)
                    + 2;
                result.push_str(&rest[..n]);
                rest = &rest[n..];
                continue;
            }
            if let Some(end) = literal_len(rest, code.len() - rest.len(), &mut math) {
                result.push_str(&rest[..end]);
                rest = &rest[end..];
                continue;
            }
            // The @ sigil is explicit syntax, never smart-label an identifier
            // after it, even for an unresolved or pasted global reference.
            if ch == '@' {
                let end = rest[1..]
                    .find(|c: char| !c.is_alphanumeric() && c != '_')
                    .map_or(rest.len(), |at| at + 1);
                result.push_str(&rest[..end]);
                rest = &rest[end..];
                continue;
            }
            if ch == '°' && rest[ch.len_utf8()..].starts_with(['c', 'C', 'f', 'F']) {
                let end = ch.len_utf8() + 1;
                result.push_str(&rest[..end]);
                rest = &rest[end..];
                continue;
            }
            if ch.is_alphabetic() || ch == '_' {
                let end = rest
                    .find(|c: char| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(rest.len());
                let word = &rest[..end];
                let left = code[..code.len() - rest.len()].trim_end();
                let right = rest[end..].trim_start();
                if right.len() < rest.len() - end
                    && right.starts_with(|c: char| c.is_ascii_alphabetic())
                {
                    let n = right
                        .find(|c: char| !c.is_ascii_alphabetic())
                        .unwrap_or(right.len());
                    if crate::engine::unit_phrase(word, &right[..n]).is_some() {
                        let consumed = rest.len() - right.len() + n;
                        result.push_str(&rest[..consumed]);
                        rest = &rest[consumed..];
                        continue;
                    }
                }
                if let Some(tail) = rest[end..].strip_prefix('/') {
                    let n = tail
                        .find(|c: char| !c.is_alphabetic())
                        .unwrap_or(tail.len());
                    let unit = &rest[..end + 1 + n];
                    if Unit::parse(unit).is_some() {
                        result.push_str(unit);
                        rest = &tail[n..];
                        continue;
                    }
                }
                let beside_number = left.ends_with(|c: char| c.is_ascii_digit() || c == ')')
                    || right.starts_with(|c: char| {
                        c.is_ascii_digit() || matches!(c, '¥' | '￥' | '$' | '€')
                    });
                let exponent = matches!(ch, 'e' | 'E')
                    && left.ends_with(|c: char| c.is_ascii_digit())
                    && (word.len() > 1 || right.starts_with(['+', '-']));
                if !known(word, &vars)
                    && !exponent
                    && (beside_number || (left.is_empty() && right.is_empty()))
                {
                    result.push('[');
                    result.push_str(word);
                    result.push(']');
                } else {
                    result.push_str(word);
                }
                rest = &rest[end..];
            } else {
                result.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
        result.push_str(note);
    }
    result
}

fn binary(c: char) -> bool {
    matches!(c, '+' | '-' | '/' | '*' | '×' | '÷' | '^' | '=')
}

pub fn operator_input(prefix: &str, c: char, spaces: bool) -> String {
    let prev = prefix.trim_end().chars().next_back();
    let unary = matches!(c, '+' | '-') && prev.is_none_or(|p| binary(p) || p == '(');
    if !spaces || !binary(c) || unary {
        return c.to_string();
    }
    // Leave the slash attached while a compound speed unit is being typed.
    if c == '/' {
        let word = prefix
            .rsplit(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or("");
        let unit = split_conversion(word).map_or(word, |(_, _, target)| target);
        let unit = split_scaled_unit(unit).map_or(unit, |(_, suffix)| suffix);
        if !prefix[..prefix.len() - word.len()].ends_with('@')
            && Unit::parse(unit).is_some_and(|u| u.family() == Family::Distance)
        {
            return c.to_string();
        }
    }
    let left = if prefix.is_empty() || prefix.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    format!("{left}{c} ")
}

/// Apply formatting only when committing a line, never while an IME is composing.
pub fn formatted(line: &str, spaces: bool, grouping: bool) -> String {
    if is_separator(line) {
        return line.to_owned();
    }
    let code = normalize(line);
    let (mut rest, note) = code.split_at(comment_at(&code));
    let code_len = rest.len();
    let mut math = inline_math::protected(rest).peekable();
    let mut out = String::with_capacity(code.len());
    let mut depth = 0usize;
    while let Some(c) = rest.chars().next() {
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth = depth.saturating_sub(1);
        }
        let mut n = c.len_utf8();
        if let Some(end) = literal_len(rest, code_len - rest.len(), &mut math) {
            n = end;
            out.push_str(&rest[..n]);
        } else if grouping && depth == 0 && (c.is_ascii_digit() || matches!(c, '.' | ',')) {
            n = rest
                .find(|d: char| !d.is_ascii_digit() && d != '.' && d != ',')
                .unwrap_or(rest.len());
            let s = &rest[..n];
            let digits = s.split('.').next().unwrap();
            if digits.len() > 3
                && !s.contains(',')
                && !digits.starts_with('0')
                && !out.ends_with(|x: char| x.is_alphabetic() || x == '_')
            {
                for (i, c) in digits.chars().enumerate() {
                    if i > 0 && (digits.len() - i).is_multiple_of(3) {
                        out.push(',');
                    }
                    out.push(c);
                }
                out.push_str(&s[digits.len()..]);
            } else {
                out.push_str(s);
            }
        } else if spaces && binary(c) {
            let insert = operator_input(&out, c, true);
            if insert.ends_with(' ') {
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(c);
                out.push(' ');
                rest = rest[n..].trim_start();
                continue;
            }
            out.push(c);
        } else {
            out.push(c);
        }
        rest = &rest[n..];
    }
    if !note.is_empty() && !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    if note.is_empty() {
        out.truncate(out.trim_end().len());
    } else {
        out.push_str(note);
    }
    out
}

pub fn compact(line: &str) -> String {
    if is_separator(line) {
        return line.to_owned();
    }
    // Preserve whitespace between operands/keywords: "a as m" must not become "aasm".
    let code = crate::engine::expression_only(line);
    let mut out = String::new();
    let mut gap = false;
    for c in code.chars() {
        if c.is_whitespace() {
            gap = true;
            continue;
        }
        if gap
            && !out.is_empty()
            && !binary(c)
            && c != ')'
            && !out.ends_with(|p: char| binary(p) || p == '(')
        {
            out.push(' ');
        }
        out.push(c);
        gap = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_and_format_keep_every_unit_alias() {
        use crate::engine::{LineResult, evaluate_document};
        for &unit in Unit::ALL {
            for alias in unit.aliases() {
                let source = format!("1 {alias}");
                let pasted = paste(&source, std::iter::empty());
                let committed = formatted(&pasted, true, true);
                for text in [&source, &pasted, &committed] {
                    let result = evaluate_document(text);
                    assert!(
                        matches!(result.as_slice(), [LineResult::Value(v)] if v.unit == Some(unit) && v.amount == 1.),
                        "{source:?} -> {text:?}: expected 1 {unit:?}, got {result:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn compact_unit_conversions_survive_smart_paste() {
        use crate::engine::{LineResult, evaluate_document};
        for bad in ["7米转xyz", "1万公里换算为xyz", "10万元转错别字"] {
            assert_eq!(paste(bad, std::iter::empty()), bad);
            assert!(matches!(evaluate_document(bad)[0], LineResult::Error(_)));
        }
        for &unit in Unit::ALL {
            let base = unit.base_unit().symbol();
            for alias in unit.aliases() {
                let source = format!("7{base}转{alias}=转{base}");
                let pasted = paste(&source, std::iter::empty());
                let result = evaluate_document(&pasted);
                assert_eq!(normalize(&source), pasted);
                assert!(
                    matches!(result.as_slice(), [LineResult::Value(v)] if v.unit == Some(unit.base_unit()) && v.amount == 7.),
                    "{source} -> {pasted}: {result:?}"
                );
            }
        }
    }

    #[test]
    fn mixed_text() {
        for src in [
            "2百万元",
            "2百万元转元",
            "1万公里/小时",
            "3.8万美元",
            "0xFF + 0b101",
            "dec(0o17)",
            "1 nautical mile as km",
            "海程 to nautical miles",
            "2 cubic feet 转 升",
        ] {
            assert_eq!(paste(src, ["海程"].into_iter()), src);
        }
        assert_eq!(paste("总价 转 元", ["总价"].into_iter()), "总价 转 元");
        assert_eq!(
            paste(
                "苹果 5 元×4 // 单价。 \r\n【备注。】\n水电费",
                std::iter::empty()
            ),
            "[苹果] 5 元*4 // 单价。 \n[备注。]\n[水电费]"
        );
        assert_eq!(
            paste("1,234.5万元\n1.23E+08\n5 km/h", std::iter::empty()),
            "1,234.5万元\n1.23E+08\n5 km/h"
        );
        assert_eq!(
            paste("工资=20\n工资×4\nsqrt(4)", std::iter::empty()),
            "工资=20\n工资*4\nsqrt(4)"
        );
        assert_eq!(normalize("３。２【元。】＋５//。"), "3.2[元。]+5//。");
    }
    #[test]
    fn edits_count_characters() {
        let mut text = "甲乙 = 20".to_owned();
        assert_eq!(replace(&mut text, 1..2, "总计"), 3);
        assert_eq!(text, "甲总计 = 20");
        assert_eq!(compact("3[米] × 4[//] // 说明"), "3×4");
    }
    #[test]
    fn math_is_opaque_to_text_transforms() {
        let formula = r"$\text{\$5#+//[} + １２３４ × b^2$";
        let code = format!("1234+2 {formula}");
        let line = format!("{code} // 后面");
        assert_eq!(comment_at(&line), code.len() + 1);
        assert_eq!(compact(&line), "1234+2");
        assert_eq!(paste(&line, std::iter::empty()), line);
        assert_eq!(
            formatted(&line, true, true),
            format!("1,234 + 2 {formula} // 后面")
        );
        assert_eq!(normalize("３＋＄x＋２＄４"), "3+＄x＋２＄4");
        let label = "[费率 $]//x + 1234$] 1000+1";
        assert_eq!(
            formatted(label, true, true),
            "[费率 $]//x + 1234$] 1,000 + 1"
        );
        assert_eq!(
            paste("苹果 3元 $x=5$", std::iter::empty()),
            "[苹果] 3元 $x=5$"
        );
        assert!(!in_note(&code));
        assert!(in_note("1+2 $x"));
        assert!(!in_note("$48 + $12"));
        assert!(!in_note("1 $x[#//]$"));
        assert_eq!(paste("$x\n５＋７", std::iter::empty()), "$x\n5+7");
        let assignment = "$E=mc^2$ 成本=10\n成本\n成本 $x^2$";
        assert_eq!(paste(assignment, std::iter::empty()), assignment);
    }
    #[test]
    fn whitespace_and_grouping() {
        assert_eq!(formatted("---", true, true), "---");
        assert_eq!(formatted("@rate=0.13", true, true), "@rate = 0.13");
        assert_eq!(formatted("@m/2", true, true), "@m / 2");
        let pasted = "@rate = 0.13\n金额 = $48\n---\n@rate * 200";
        assert_eq!(paste(pasted, std::iter::empty()), pasted);
        assert_eq!(
            formatted("pow(1234;2)+0xFFFF", true, true),
            "pow(1234;2) + 0xFFFF"
        );
        assert_eq!(
            formatted(".123456[小[数]1+2]//说明  ", true, true),
            ".123456[小[数]1+2] //说明  "
        );
        assert_eq!(
            formatted("开支=-10000.5×2[12+3]//备注。", true, true),
            "开支 = -10,000.5 * 2[12+3] //备注。"
        );
        assert_eq!(formatted("50km/h + 1", true, true), "50km/h + 1");
        for line in [
            "12 nmi/h + 1",
            "1万公里/小时",
            "2海里/小时",
            "1 kn 转 ft/s",
            "1节转英里/小时",
        ] {
            assert_eq!(formatted(line, true, true), line);
        }
        assert_eq!(formatted("a1234=2345", true, true), "a1234 = 2,345");
    }

    #[test]
    fn named_headers_survive_paste_and_formatting_verbatim() {
        let header = "--- [项目1 // 单价=12345×2]";
        let wide = "　－－－ 【 预算 #2 】 ";
        for line in [header, wide] {
            assert_eq!(formatted(line, true, true), line);
            assert_eq!(compact(line), line);
        }
        assert_eq!(
            paste(
                &format!("{header}\r\n２＋１\r\n{wide}\r\n４"),
                std::iter::empty()
            ),
            format!("{header}\n2+1\n{wide}\n4")
        );
    }
}
