//! LineSum uses the dollar sign both for currency and for inline math. Locate
//! boundaries before interpreting labels, comments or calculation tokens.
use std::ops::Range;

use crate::engine::normalize_char;

fn number(text: &str) -> bool {
    // Lookahead after a candidate dollar must stay on this line.
    text.trim_start_matches(|c: char| c != '\n' && c.is_whitespace())
        .starts_with(number_char)
}

fn number_char(c: char) -> bool {
    matches!(normalize_char(c), '0'..='9' | '.' | ',')
}

// A bare amount is not an unclosed formula. A TeX exponent, index or
// command attached to a leading number is enough evidence while editing.
fn numeric_math(text: &str) -> bool {
    text.trim_start()
        .trim_start_matches(number_char)
        .trim_start()
        .starts_with(|c| matches!(normalize_char(c), '^' | '_' | '\\' | '{'))
}

fn operator(c: char) -> bool {
    matches!(normalize_char(c), '+' | '-' | '*' | '/' | '=')
}

fn suffix_boundary(c: char) -> bool {
    matches!(normalize_char(c), ')' | ';' | ',' | '#')
}

// A currency opener must not consume a comment and the first dollar of
// a formula inside it. Escapes and braced TeX text are not comment markers.
fn crosses_comment(body: &str) -> bool {
    let mut chars = body.chars().map(normalize_char).peekable();
    let mut braces = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '{' => braces += 1,
            '}' => braces = braces.saturating_sub(1),
            '#' if braces == 0 => return true,
            '/' if braces == 0 && chars.peek() == Some(&'/') => return true,
            _ => {}
        }
    }
    false
}

// If a potential closer starts the next amount or formula, give it another
// chance as an opener. Each interval between unescaped dollars is visited
// once, even for long sequences such as "$1 + $2 + ...".
fn currency_gap(before: &str, body: &str, after: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        // Keep an empty pair editable (the caret between "$$" is inside).
        return !body.is_empty() || before.ends_with(|c| normalize_char(c).is_ascii_digit());
    }
    if (trimmed.starts_with(suffix_boundary)
        && before
            .trim_end()
            .ends_with(|c| normalize_char(c).is_ascii_digit()))
        || trimmed.starts_with(operator)
            && (before.ends_with(|c| normalize_char(c).is_ascii_digit())
                || body.starts_with(char::is_whitespace)
                    && before
                        .trim_end()
                        .ends_with(|c| normalize_char(c).is_ascii_digit()))
    {
        // 48$ + 12$, (48$) + (12$), or 48$ # explanation $x$.
        return true;
    }
    if !number(body) {
        return false;
    }
    // A ')' immediately following this amount may close an outer group,
    // e.g. ($48) + (12$). Parentheses *within* $2(x+1)$ still belong to TeX.
    if before.trim_end().ends_with(|c| normalize_char(c) == '(')
        && trimmed
            .trim_start_matches(number_char)
            .trim_start()
            .starts_with(|c| normalize_char(c) == ')')
    {
        return true;
    }
    // $48 + $12, $48 + abs($12), max($48;$12), $48 $x$, $48 // 说明$x$.
    trimmed.ends_with(operator)
        || (trimmed.ends_with(|c| matches!(normalize_char(c), '(' | ';' | ',')) && number(after))
        || crosses_comment(body)
        || (body.ends_with(char::is_whitespace)
            && !after.is_empty()
            && !after.starts_with(char::is_whitespace))
}

fn mixed_currency(body: &str) -> bool {
    // Preserve the established spaced prefix/suffix notation "$5 + 6$".
    // A compact, explicitly delimited "$5+6$" is a formula.
    let body = body.trim();
    number(body)
        && body.contains(char::is_whitespace)
        && body.contains(operator)
        && body.chars().all(|c| {
            c.is_whitespace()
                || matches!(
                    normalize_char(c),
                    '0'..='9' | '.' | ',' | '+' | '-' | '*' | '/'
                )
        })
}

/// Include an unfinished non-currency opener while editing. It never reaches
/// the evaluator or renderer as a complete formula and cannot span lines.
pub(crate) fn regions(text: &str) -> impl Iterator<Item = (Range<usize>, bool)> {
    let mut delimiters = text.match_indices(['$', '＄', '\n']);
    let mut pending: Option<Range<usize>> = None;
    let mut line_start = 0;
    std::iter::from_fn(move || {
        loop {
            let marker = delimiters.next();
            let (i, sign) = marker.unwrap_or((text.len(), "\n"));
            if sign == "\n" {
                let start = line_start;
                line_start = i + 1;
                if let Some(open) = pending.take() {
                    let tail = &text[open.end..i];
                    let suffix = text[start..open.start]
                        .trim_end()
                        .ends_with(|c| normalize_char(c).is_ascii_digit())
                        && (tail.trim().is_empty()
                            || tail.trim_start().starts_with(suffix_boundary)
                            || tail.trim_start().starts_with(operator));
                    if !suffix && (!number(tail) || numeric_math(tail)) {
                        return Some((open.start..i, false));
                    }
                }
                marker?;
                continue;
            }
            let escaped = text[..i]
                .chars()
                .rev()
                .take_while(|&c| matches!(c, '\\' | '＼'))
                .count()
                % 2
                == 1;
            if escaped {
                continue;
            }
            let close = i..i + sign.len();
            let Some(open) = pending.replace(close.clone()) else {
                continue;
            };
            let body = &text[open.end..i];
            if currency_gap(&text[line_start..open.start], body, &text[close.end..]) {
                continue;
            }
            pending = None;
            if !mixed_currency(body) {
                return Some((open.start..close.end, true));
            }
        }
    })
}

/// Closed formulas, with both delimiters. These are UTF-8 byte offsets.
pub fn spans(line: &str) -> impl Iterator<Item = Range<usize>> {
    regions(line).filter_map(|(range, closed)| closed.then_some(range))
}

pub(crate) fn protected(line: &str) -> impl Iterator<Item = Range<usize>> {
    regions(line).map(|(range, _)| range)
}

pub fn active(line: &str, byte: usize) -> bool {
    line.is_char_boundary(byte)
        && regions(line).any(|(range, closed)| {
            range.start < byte && (byte < range.end || !closed && byte == range.end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(line: &str) -> Vec<&str> {
        spans(line).map(|range| &line[range]).collect()
    }

    #[test]
    fn offsets_cover_delimiters_and_respect_escapes() {
        let text = r"甲[$x^{2}$] # $\text{\$12}$ 和 ＄α+β＄";
        assert_eq!(bodies(text), ["$x^{2}$", r"$\text{\$12}$", "＄α+β＄"]);
        assert_eq!(bodies(r"\$x\$ $y\\$"), [r"$y\\$"]);
        assert_eq!(bodies("$x\n2+3\n$y$"), ["$y$"]);
        assert_eq!(bodies("$x$$y$"), ["$x$", "$y$"]);
        assert_eq!(
            bodies("1+2 $2^3$ $1+2=3$ $5+6$"),
            ["$2^3$", "$1+2=3$", "$5+6$"]
        );
    }

    #[test]
    fn currency_prefixes_keep_the_following_formula_opener() {
        for code in [
            "$48",
            "$ 48 + $ 12",
            "$48 + $12",
            "$48 + 12 USD",
            "$1.5M",
            "$48 / 2",
            "$5 + 6$",
            "48$ + 12$",
        ] {
            assert!(bodies(code).is_empty(), "{code}");
            assert!(!active(code, code.len()), "{code}");
            assert_eq!(bodies(&format!("{code} $x^2$")), ["$x^2$"], "{code}");
        }
        let many = "$48 + ".repeat(3000) + "$12 $y$";
        assert_eq!(bodies(&many), ["$y$"]);
    }

    #[test]
    fn grouped_dollar_operands_are_not_an_annotation() {
        use crate::engine::evaluate_document;
        for expression in [
            "($48) + ($12)",
            "（＄４８）＋（＄１２）",
            "(48$) + (12$)",
            "($48) + (12$)",
            "$48 + abs($12)",
            "sum($48; $12)",
            "sum($48,$12)",
        ] {
            assert!(bodies(expression).is_empty(), "{expression}");
            assert!(!active(expression, expression.len()), "{expression}");
            assert_eq!(
                evaluate_document(expression),
                evaluate_document("$60"),
                "{expression}"
            );
        }
    }

    #[test]
    fn formula_in_comment_cannot_replace_the_amount() {
        use crate::engine::evaluate_document;
        for line in [
            "$48 // 说明$12$",
            "$48 # 说明$12$",
            "48$ # 说明$12$",
            "＄４８ ／／ 说明$12$",
            "($48) // 说明$12$",
        ] {
            assert_eq!(bodies(line), ["$12$"], "{line}");
            assert_eq!(evaluate_document(line), evaluate_document("$48"), "{line}");
        }
        for formula in [
            "$2(x+1)$",
            "$2_{i,j}(x)$",
            r"$2\left(x+1\right)^2$",
            r"$2\text{折扣\#1 // 备注}$",
            r"$2\#3$",
        ] {
            let line = format!("($48) + ($12) {formula}");
            assert_eq!(bodies(&line), [formula], "{line}");
            assert_eq!(evaluate_document(&line), evaluate_document("$60"), "{line}");
        }
    }

    #[test]
    fn caret_uses_bytes_and_does_not_escape_the_current_line() {
        assert!(!active("$x$", 0));
        assert!(active("$$", 1));
        assert!(!active("$$", 2));
        assert!(active("$x$", 1));
        assert!(active("$x$", 2));
        assert!(!active("$x$", 3));
        assert!(active("＄甲＄", "＄甲".len()));
        assert!(!active("＄甲＄", "＄甲＄".len()));
        for code in ["$x", r"$\", "1+2 $α", r"$x+\$", "$2^", "$2_"] {
            assert!(active(code, code.len()), "{code}");
        }
        assert!(!active("$48", 1));
        assert!(!active("$x\n2+3", 6));
    }
}
