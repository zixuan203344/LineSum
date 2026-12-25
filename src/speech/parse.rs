//! Streaming conversion of *final* recognition results. Never reparse or
//! retain the accumulated expression: a long dictation costs O(new text).
use crate::engine::{Unit, normalize_char};

#[derive(Clone, Copy, Default)]
pub(crate) struct Parser {
    sum: bool,
    count: usize,
    rejected: usize,
    value: bool, // a number or closing parenthesis immediately precedes us
    depth: usize,
    percent: bool, // "百分之" may be the last word of a recognition result
    pending_item: Option<&'static str>, // an isolated, familiar expense name
}

impl Parser {
    pub(crate) fn set_sum(&mut self, enabled: bool) {
        self.sum = enabled;
        self.pending_item = None;
    }

    pub(crate) fn is_sum(&self) -> bool {
        self.sum
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    pub(crate) fn rejected(&self) -> usize {
        self.rejected
    }

    pub(crate) fn feed(&mut self, transcript: &str) -> String {
        let text = normalize(transcript);
        // Repeated item/amount pairs are evidence for a list even if the
        // recognizer transcribed every amount entirely in Chinese.
        let list = text
            .split([',', ';', '+', '-', '加', '减'])
            .filter(|s| item_parts(s.trim()).is_some_and(|(_, price)| !price.is_empty()))
            .take(2)
            .count()
            == 2;
        let mut out = String::new();
        for phrase in text.split([',', ';', '!', '?', '\n']) {
            let phrase = phrase.trim().trim_end_matches(['.', '…', '⋯']).trim_end();
            if phrase.is_empty() {
                continue;
            }
            // Reject an unrecognized clause atomically. Plucking individual
            // digits out of "我们一起去二楼" would silently change a total.
            let before = *self;
            let mark = out.len();
            if !self.phrase(phrase, list, &mut out) {
                *self = before;
                self.pending_item = None;
                self.rejected += 1;
                out.truncate(mark);
            }
        }
        out
    }

    fn command<'a>(&mut self, rest: &'a str) -> Option<&'a str> {
        if let Some(tail) = strip(
            rest,
            &[
                "结束求和模式",
                "退出求和模式",
                "退出连加模式",
                "结束求和",
                "停止求和",
                "取消求和",
                "关闭求和",
                "结束连加",
                "停止连加",
                "普通模式",
                "普通计算",
                "结束加法运算",
            ],
        ) {
            self.set_sum(false);
            return Some(tail);
        } else if let Some(tail) = strip(
            rest,
            &[
                "开始加法运算",
                "开始加法计算",
                "开始加法",
                "我报数字你求和",
                "我报数你求和",
                "我报数字",
                "我报数",
                "你求和",
                "开启自动求和",
                "自动求和",
                "开始求和模式",
                "开始求和",
                "开启求和",
                "开始连加",
                "连续加法",
                "开始累加",
                "连加模式",
                "加法模式",
                "求和模式",
            ],
        ) {
            self.set_sum(true);
            return Some(tail);
        }
        None
    }

    fn phrase(&mut self, mut rest: &str, list: bool, out: &mut String) -> bool {
        let mut item: Option<&str> = self.pending_item.take();
        rest = strip(rest, &["下面", "接下来", "现在", "请帮我", "请"])
            .unwrap_or(rest)
            .trim_start();
        if let Some(tail) = strip(rest, &["计算一下", "算一下", "计算", "报数"]) {
            rest = tail.trim_start_matches(':');
        }
        while !rest.is_empty() {
            rest = rest.trim_start();
            if rest.is_empty() || matches!(rest, "等于" | "等于多少" | "是多少" | "=" | "？")
            {
                break;
            }
            // ASR punctuation is optional: several commands and values may
            // share the same result, even without spaces between them.
            if let Some(tail) = self.command(rest) {
                item = None;
                rest = tail.trim_start_matches(':');
                continue;
            }
            // Match labels before operators so "加油" isn't parsed as "+"
            // followed by "油". Don't write anything until the price arrives.
            if let Some((label, price)) = expense(rest, list) {
                if price.is_empty() {
                    self.pending_item = familiar(label);
                    return self.pending_item.is_some();
                }
                item = Some(label);
                rest = price;
            }
            if let Some(tail) = strip(rest, &["百分之"]) {
                if self.percent {
                    return false;
                }
                self.percent = true;
                rest = tail;
                continue;
            }
            if let Some((op, tail)) = operator(rest) {
                match op {
                    '+' if !self.value => {}
                    '-' | '+' => {
                        out.push(op);
                        self.value = false;
                    }
                    '(' if !self.sum && self.depth < 30 => {
                        if self.value {
                            out.push('+');
                        }
                        self.depth += 1;
                        self.value = false;
                        out.push('(');
                    }
                    ')' if self.value && self.depth > 0 => {
                        self.depth -= 1;
                        out.push(')');
                    }
                    '*' | '/' | '^' if self.value && !self.sum => {
                        self.value = false;
                        out.push(op);
                    }
                    '%' if self.value => out.push('%'),
                    _ => return false,
                }
                rest = tail;
                continue;
            }
            if self.value
                && let Some(tail) = strip(
                    rest,
                    &["换算成", "换算为", "转换为", "转为", "转成", "转", "→"],
                )
            {
                let Some((unit, tail)) = unit(tail.trim_start()) else {
                    return false;
                };
                out.push('转');
                out.push_str(unit);
                rest = tail;
                continue;
            }

            let yuan = strip(rest, &["人民币", "¥"]);
            let Some((mut number, tail)) = number(yuan.unwrap_or(rest).trim_start()) else {
                return false;
            };
            rest = tail.trim_start();
            if self.value {
                out.push('+');
            }
            if let Some(label) = item.take() {
                out.push('[');
                out.push_str(label);
                out.push(']');
            }
            if self.percent {
                number.push('%');
                self.percent = false;
                rest = rest.strip_prefix('%').unwrap_or(rest);
            } else if yuan.is_some()
                && let Some(tail) = strip(rest, &["万元", "亿元", "千元"])
            {
                number.push_str(&rest[..rest.len() - tail.len()]);
                rest = tail;
            } else if yuan.is_some()
                || rest.starts_with(['元', '块', '圆'])
                || rest.starts_with("人民币")
            {
                rest = money(rest, &mut number);
            } else if let Some((suffix, tail)) = unit(rest) {
                number.push_str(suffix);
                rest = tail;
            }
            out.push_str(&number);
            self.count += 1;
            self.value = true;
        }
        true
    }
}

fn strip<'a>(input: &'a str, words: &[&str]) -> Option<&'a str> {
    words.iter().find_map(|&word| input.strip_prefix(word))
}

// Only these unambiguous, standalone names can span two final ASR segments.
// Keep a static reference rather than retaining a transcript or allocating a
// string every time the parser snapshots its state for clause rollback.
fn familiar(item: &str) -> Option<&'static str> {
    const ITEMS: &str = "买菜 吃饭 打车 加油 乘车 停车 转账 早餐 早饭 午饭 午餐 中饭 中餐 晚饭 晚餐 夜宵 \
        水果 苹果 香蕉 牛奶 咖啡 奶茶 零食 外卖 购物 超市 交通 公交 地铁 车票 住宿 房租 水电 水费 电费 \
        话费 网费 油费 停车费 餐费 运费 收入 工资 奖金 红包 报销 退款 支出";
    ITEMS.split_ascii_whitespace().find(|&s| s == item)
}

// Split a *prefix* only. Never search forward for scattered digits in prose.
fn item_parts(input: &str) -> Option<(&str, &str)> {
    let mut end = 0;
    for (i, c) in input.char_indices().take(9) {
        if !('\u{3400}'..='\u{9fff}').contains(&c)
            || digit(c).is_some()
            || scale(c).is_some()
            || matches!(c, '负' | '点' | '點')
            || input[i..].starts_with("人民币")
        {
            break;
        }
        end = i + c.len_utf8();
    }
    if end == 0 {
        return None;
    }
    let (name, tail) = input.split_at(end);
    let price = tail.trim_start().trim_start_matches(':').trim_start();
    if !price.is_empty() {
        let n = strip(price, &["人民币", "¥", "-", "负"])
            .unwrap_or(price)
            .trim_start();
        let c = n.chars().next()?;
        if digit(c).is_none() && scale(c).is_none() && !matches!(c, '.' | '点' | '點') {
            return None;
        }
    }
    Some((name, price))
}

fn expense(input: &str, list: bool) -> Option<(&str, &str)> {
    // Some recognizers already return the requested bracketed notation.
    if let Some(body) = input.strip_prefix('[') {
        let (end, _) = body.char_indices().take(17).find(|&(_, c)| c == ']')?;
        let name = body[..end].trim();
        let tail = body[end + 1..].trim_start();
        return (!name.is_empty() && name.chars().all(char::is_alphanumeric) && !tail.is_empty())
            .then_some((name, tail));
    }
    let (name, price) = item_parts(input)?;
    if familiar(name).is_some() {
        return Some((name, price));
    }
    if price.is_empty()
        || operator(name).is_some()
        || Unit::parse(name).is_some()
        || name.contains([
            '我', '你', '他', '她', '的', '是', '有', '了', '在', '第', '个', '说', '到', '请',
            '这', '那', '吗', '呢', '号',
        ])
        || [
            "测试", "噪音", "噪声", "干扰", "语音", "识别", "数字", "电话", "密码", "日期", "时间",
            "天气", "气温", "今天", "明天", "昨天", "星期", "周几", "人数", "观众", "结果",
        ]
        .iter()
        .any(|&word| name.contains(word))
    {
        return None;
    }
    let direct = price.starts_with(|c: char| c.is_ascii_digit() || c == '¥')
        || price.starts_with("人民币")
        || name.starts_with(['买', '付', '交', '缴'])
        || name.ends_with(['费', '款', '票', '钱', '税', '租', '金']);
    (direct
        || list
        || number(price).is_some_and(|(_, s)| s.trim_start().starts_with(['元', '块', '圆'])))
    .then_some((name, price))
}

fn operator(input: &str) -> Option<(char, &str)> {
    let input = input.strip_prefix('再').unwrap_or(input).trim_start();
    let op = match input.chars().next()? {
        '加' | '+' => ('+', &["加上", "加号", "加", "+"][..]),
        '减' | '负' | '-' => (
            '-',
            &["减去", "减掉", "减号", "负数", "负号", "减", "负", "-"][..],
        ),
        '乘' | '*' => ('*', &["乘以", "乘上", "乘号", "乘", "*"][..]),
        '除' | '/' => ('/', &["除以", "除号", "除", "/"][..]),
        '左' | '开' | '(' => ('(', &["左小括号", "左括号", "开括号", "("][..]),
        '右' | '闭' | ')' => (')', &["右小括号", "右括号", "闭括号", ")"][..]),
        '^' => return Some(('^', &input[1..])),
        '%' => return Some(('%', &input[1..])),
        _ => return None,
    };
    Some((op.0, strip(input, op.1)?))
}

// Chinese commas always delimit reported numbers. ASCII commas are grouping
// marks only when the *whole* run is grouped, never just the tail of 52,26,856.
fn normalize(input: &str) -> String {
    let normalized: String = input
        .chars()
        .map(|c| match c {
            '，' | '、' | '。' | '；' | '\r' => ';',
            _ => normalize_char(c),
        })
        .collect();
    if !normalized.contains(',') {
        return normalized;
    }
    let mut rest = normalized.as_str();
    let mut result = String::with_capacity(rest.len());
    while let Some(c) = rest.chars().next() {
        if !c.is_ascii_digit() {
            result.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let size = rest
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b',')
            .count();
        let run = rest[..size].trim_end_matches(',');
        let mut groups = run.split(',');
        if groups.next().unwrap().len() <= 3 && groups.all(|group| group.len() == 3) {
            result.extend(run.chars().filter(|&c| c != ','));
        } else {
            result.push_str(run);
        }
        rest = &rest[run.len()..];
    }
    result
}

fn digit(c: char) -> Option<char> {
    Some(match c {
        '0'..='9' => c,
        '零' | '〇' | '○' | '洞' => '0',
        '一' | '壹' | '幺' => '1',
        '二' | '两' | '兩' | '贰' | '貳' => '2',
        '三' | '叁' | '參' => '3',
        '四' | '肆' => '4',
        '五' | '伍' => '5',
        '六' | '陆' | '陸' => '6',
        '七' | '柒' => '7',
        '八' | '捌' => '8',
        '九' | '玖' => '9',
        _ => return None,
    })
}

fn scale(c: char) -> Option<u128> {
    Some(match c {
        '十' | '拾' => 10,
        '百' | '佰' => 100,
        '千' | '仟' => 1000,
        '万' | '萬' => 10_000,
        '亿' | '億' => 100_000_000,
        _ => return None,
    })
}

// Consecutive digits ("五二" or "5二") are literal strings, not a sum.
// Only a spoken scale word requires arithmetic. Never round via floating point.
fn number(mut rest: &str) -> Option<(String, &str)> {
    let mut digits = String::new();
    let mut total = 0u128;
    let mut section = 0u128;
    let mut previous = 10_000;
    let mut scaled = false;
    while let Some(c) = rest.chars().next() {
        if let Some(d) = digit(c) {
            digits.push(d);
        } else if let Some(factor) = scale(c) {
            if rest.starts_with("百分之")
                || (total == 0
                    && !digits.is_empty()
                    && strip(rest, &["千米", "千克", "千升", "万元", "亿元"]).is_some())
            {
                break;
            }
            let n = if digits.is_empty() {
                if factor == 10 {
                    1
                } else if section != 0 || total != 0 {
                    0
                } else {
                    return None;
                }
            } else {
                digits.parse::<u128>().ok()?
            };
            if factor < 10_000 {
                if factor >= previous {
                    return None;
                }
                section = section.checked_add(n.checked_mul(factor)?)?;
                previous = factor;
            } else {
                section = section.checked_add(n)?;
                total = if factor == 10_000 {
                    total.checked_add(section.checked_mul(factor)?)?
                } else {
                    total.checked_add(section)?.checked_mul(factor)?
                };
                section = 0;
                previous = 10_000;
            }
            scaled = true;
            digits.clear();
        } else {
            break;
        }
        rest = &rest[c.len_utf8()..];
    }
    if scaled {
        let units = if digits.is_empty() {
            0
        } else {
            digits.parse::<u128>().ok()?
        };
        digits = total.checked_add(section)?.checked_add(units)?.to_string();
    }
    if let Some(tail) = strip(rest, &["点", ".", "點"]) {
        let mut fraction = String::new();
        rest = tail;
        while let Some(c) = rest.chars().next()
            && let Some(d) = digit(c)
        {
            fraction.push(d);
            rest = &rest[c.len_utf8()..];
        }
        if !fraction.is_empty() {
            if digits.is_empty() {
                digits.push('0');
            }
            digits.push('.');
            digits.push_str(&fraction);
        }
    }
    (!digits.is_empty()).then_some((digits, rest))
}

// Keep the same spellings as the expression engine, including compound units.
// A bounded prefix avoids rescanning the remaining dictation for each number.
fn unit(input: &str) -> Option<(&str, &str)> {
    let first = input.chars().next()?;
    if first.is_ascii_digit()
        || matches!(
            first,
            '+' | '-'
                | '*'
                | '/'
                | '('
                | ')'
                | '%'
                | '加'
                | '减'
                | '乘'
                | '除'
                | '负'
                | '再'
                | '左'
                | '右'
        )
    {
        return None;
    }
    let mut found = None;
    for (i, c) in input.char_indices().take(24) {
        let end = i + c.len_utf8();
        if Unit::parse(&input[..end]).is_some() {
            found = Some(input.split_at(end));
        }
    }
    found
}

// "十二块三毛五" is one amount, not three independently reported numbers.
fn money<'a>(input: &'a str, number: &mut String) -> &'a str {
    let mut tail = strip(input, &["块钱", "元钱", "人民币", "块", "元", "圆"]).unwrap_or(input);
    if !number.contains('.')
        && let Some(c) = tail.chars().next()
        && let Some(d) = digit(c)
    {
        let after = &tail[c.len_utf8()..];
        if d == '0'
            && let Some(c) = after.chars().next()
            && let Some(fen) = digit(c)
            && let Some(next) = strip(&after[c.len_utf8()..], &["分钱", "分"])
        {
            number.push_str(".0");
            number.push(fen);
            tail = next;
        } else if let Some(next) = strip(after, &["毛钱", "角钱", "角", "毛"]) {
            number.push('.');
            number.push(d);
            tail = next;
            if let Some(c) = tail.chars().next()
                && let Some(fen) = digit(c)
            {
                number.push(fen);
                tail =
                    strip(&tail[c.len_utf8()..], &["分钱", "分"]).unwrap_or(&tail[c.len_utf8()..]);
            }
        } else if let Some(next) = strip(after, &["分钱", "分"]) {
            number.push_str(".0");
            number.push(d);
            tail = next;
        } else if after.chars().next().and_then(digit).is_none() {
            number.push('.');
            number.push(d);
            tail = after;
        }
    }
    number.push('元');
    tail
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{LineResult, evaluate_document};

    fn check(expr: &str, expected: f64) {
        let rows = evaluate_document(expr);
        let [LineResult::Value(value)] = rows.as_slice() else {
            panic!("{expr}: {rows:?}");
        };
        assert_eq!(value.amount, expected, "{expr}");
    }

    #[test]
    fn reads_digit_strings_and_spoken_place_values_without_rounding() {
        for spoken in [
            "五二，二六，八五六。",
            "五十二、二十六、八百五十六！",
            "52,26,856",
            "５二 2十六 8百五十6",
        ] {
            let mut p = Parser::default();
            let expr = p.feed(spoken);
            assert_eq!(expr, "52+26+856", "{spoken}");
            assert_eq!(p.count(), 3);
            check(&expr, 934.);
        }
        let mut p = Parser::default();
        assert_eq!(p.feed("一亿二千三百四十五万六千七百八十九"), "123456789");
        assert_eq!(p.feed("十，十五，一千零五，壹佰贰拾叁"), "+10+15+1005+123");
        assert_eq!(p.feed("零点零五，负三点一四一五九"), "+0.05-3.14159");
        assert_eq!(p.feed("1,234,567.890，52，856"), "+1234567.890+52+856");
        assert_eq!(
            p.feed("123456789012345678901234567890"),
            "+123456789012345678901234567890"
        );
    }

    #[test]
    fn final_results_are_deltas_and_can_stop_at_operators() {
        let mut p = Parser::default();
        assert!(!p.is_sum());
        assert_eq!(p.feed("加上五十二加号。"), "52+");
        assert_eq!(p.feed("二六"), "26");
        assert_eq!(p.feed("加，八五六"), "+856");
        assert_eq!(p.feed("100"), "+100");
        assert_eq!(p.feed("－。"), "-");
        assert_eq!(p.feed("三"), "3");
        assert_eq!(p.count(), 5);
        let mut p = Parser::default();
        let mut expr = p.feed("左括号八加二");
        expr.push_str(&p.feed("右括号乘以"));
        expr.push_str(&p.feed("负三除以2，等于多少？"));
        assert_eq!(expr, "(8+2)*-3/2");
        check(&expr, -15.);
    }

    #[test]
    fn only_intentional_commands_switch_modes_noise_is_atomic() {
        let mut p = Parser::default();
        assert_eq!(p.feed("下面开始加法运算，我报数字你求和。"), "");
        assert!(p.is_sum());
        assert_eq!(p.count(), 0);
        assert_eq!(p.feed("一百，减去六，加上三"), "100-6+3");
        assert_eq!(p.feed("我们一起去二楼。三个人买了五块糖。"), "");
        assert_eq!(p.feed("八乘以三"), "");
        assert_eq!(p.rejected(), 3);
        assert_eq!(p.count(), 3);
        assert_eq!(p.feed("结束求和，乘以二"), "*2");
        assert!(!p.is_sum());
        p.set_sum(true);
        assert_eq!(p.feed("二十"), "+20");
        assert_eq!(p.feed("普通模式"), "");
        assert!(!p.is_sum());
        assert_eq!(p.count(), 5);
    }

    #[test]
    fn commands_need_no_punctuation_and_rejected_phrases_leave_no_partial_edits() {
        let mut p = Parser::default();
        assert_eq!(p.feed("下面开始加法运算我报数字你求和五二"), "52");
        assert!(p.is_sum());
        assert_eq!(p.feed("二六结束求和乘以三"), "+26*3");
        assert!(!p.is_sum());
        assert_eq!(p.feed("开始求和五百名观众，四十，干扰一下！"), "+40");
        assert!(!p.is_sum());
        assert_eq!(p.rejected(), 2);
        assert_eq!(p.count(), 4);
        assert_eq!(p.feed("加三"), "+3");
        assert_eq!(p.rejected(), 2);
    }

    #[test]
    fn percentages_amounts_units_and_conversions_use_engine_syntax() {
        for (phrase, expected, result) in [
            ("一百加百分之十", "100+10%", 110.),
            ("一百元乘以百分之十三", "100元*13%", 13.),
            ("１００元×１３％", "100元*13%", 13.),
            ("人民币十二块三毛五分加五块钱", "12.35元+5元", 17.35),
            ("一元零五分加三元五角", "1.05元+3.5元", 4.55),
            ("两公里加五百米", "2公里+500米", 2.5),
            ("一海里转米", "1海里转米", 1852.),
            ("二千克加500克", "2千克+500克", 2.5),
            ("三点五万元加5000元", "3.5万元+5000元", 4.),
        ] {
            let expr = Parser::default().feed(phrase);
            assert_eq!(expr, expected, "{phrase}");
            check(&expr, result);
        }
        let mut p = Parser::default();
        assert_eq!(p.feed("100乘以百分之"), "100*");
        assert_eq!(p.feed("十二点五"), "12.5%");
    }

    #[test]
    fn labelled_expenses_work_in_both_modes_and_sum_to_223() {
        for sum in [true, false] {
            for spoken in [
                "买菜52+吃饭108+打车63……",
                "买菜52,吃饭108,打车63...",
                "买菜５２＋吃饭１０８＋打车６３．．．",
                "买菜五十二加吃饭一百零八加打车六十三",
                "买菜 五十二，吃饭 108、打车六三。",
                "买菜：52，吃饭：108，打车：63……",
                "[买菜]52+【吃饭】108+[打车]63",
            ] {
                let mut p = Parser::default();
                p.set_sum(sum);
                let expr = p.feed(spoken);
                assert_eq!(expr, "[买菜]52+[吃饭]108+[打车]63", "{spoken}");
                assert_eq!((p.count(), p.rejected(), p.is_sum()), (3, 0, sum));
                check(&expr, 223.);
            }
        }
    }

    #[test]
    fn open_ended_labels_keep_prices_units_and_arithmetic() {
        for (spoken, expected, sum) in [
            (
                "苹果52，香蕉108，牛奶63",
                "[苹果]52+[香蕉]108+[牛奶]63",
                223.,
            ),
            (
                "西瓜五十二加牛油果一百零八加蓝莓六十三",
                "[西瓜]52+[牛油果]108+[蓝莓]63",
                223.,
            ),
            ("青柠12.30", "[青柠]12.30", 12.3),
            ("纸巾三块五加毛巾十二元", "[纸巾]3.5元+[毛巾]12元", 15.5),
            (
                "买菜52元，吃饭108块钱，打车￥63",
                "[买菜]52元+[吃饭]108元+[打车]63元",
                223.,
            ),
            (
                "房租1,200.50元，水电32块5毛，退款负三元",
                "[房租]1200.50元+[水电]32.5元-[退款]3元",
                1230.,
            ),
            (
                "加油50加转账20减停车费10",
                "[加油]50+[转账]20-[停车费]10",
                60.,
            ),
            (
                "左括号早餐五元加午餐十二元右括号乘以三",
                "([早餐]5元+[午餐]12元)*3",
                51.,
            ),
        ] {
            let mut p = Parser::default();
            let expr = p.feed(spoken);
            assert_eq!(expr, expected, "{spoken}");
            assert_eq!(p.rejected(), 0);
            check(&expr, sum);
        }
    }

    #[test]
    fn isolated_labels_wait_for_the_next_price_without_emitting_bare_notes() {
        let mut p = Parser::default();
        assert_eq!(p.feed("开始求和，买菜"), "");
        assert_eq!(p.count(), 0);
        assert_eq!(p.feed("五十二加吃饭"), "[买菜]52+");
        assert_eq!(p.feed("一百零八"), "[吃饭]108");
        assert_eq!(p.feed("打车"), "");
        assert_eq!(p.feed("63……"), "+[打车]63");
        assert_eq!((p.count(), p.rejected()), (3, 0));
        assert_eq!(p.feed("买菜，普通模式，7"), "+7");
        assert_eq!(p.feed("打车，听不清楚，12"), "+12");
        assert_eq!((p.count(), p.rejected()), (5, 1));
    }

    #[test]
    fn labelled_reporting_still_rejects_unrelated_speech_atomically() {
        let mut p = Parser::default();
        for noise in [
            "今天星期五，明天上午九点开会",
            "我有52元，房间号108",
            "这是测试123，噪声456",
            "买菜52加明天下午3点出门，订单号1234",
        ] {
            assert_eq!(p.feed(noise), "", "{noise}");
        }
        assert_eq!((p.count(), p.rejected()), (0, 8));
        assert_eq!(p.feed("买菜52，背景噪音123，打车63"), "[买菜]52+[打车]63");
        assert_eq!((p.count(), p.rejected()), (2, 9));
    }

    #[test]
    fn one_thousand_reports_across_mixed_result_boundaries() {
        let mut p = Parser::default();
        p.set_sum(true);
        let mut expr = String::new();
        for _ in 0..200 {
            expr.push_str(&p.feed("五二，二十六，加"));
            expr.push_str(&p.feed("856，负四点五"));
            expr.push_str(&p.feed("1,001"));
        }
        assert_eq!(p.count(), 1000);
        assert_eq!(
            expr,
            "52+26+856-4.5+1001+".repeat(200).trim_end_matches('+')
        );
        check(&expr, 386_100.);
    }
}
