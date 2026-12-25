use std::collections::HashMap;
use std::ops::{Add, Div, Mul, Neg, Sub};

use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::{inline_math, math, radix};
pub use crate::{
    math::Angle,
    radix::Radix,
    units::{Family, Unit},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Number {
    Finite(BigRational),
    PositiveInfinity,
    NegativeInfinity,
    NaN,
}

// The parser and the editor agree on which commas are grouping marks.
// Keep e.g. "1,5" and "0,125" as decimal fractions.
fn grouped_integer(source: &str) -> bool {
    let integer = source.split_once('.').map_or(source, |(i, _)| i);
    integer.split_once(',').is_some_and(|(first, rest)| {
        (1..=3).contains(&first.len())
            && !first.starts_with('0')
            && rest.split(',').all(|group| group.len() == 3)
    })
}

impl Number {
    fn parse_decimal(source: &str) -> Result<Self, String> {
        let normalized = if grouped_integer(source) {
            if source
                .split_once('.')
                .is_some_and(|(_, fraction)| fraction.contains(','))
            {
                return Err("Invalid number".into());
            }
            source.replace(',', "")
        } else {
            source.replace(',', ".")
        };
        if normalized.matches('.').count() > 1 {
            return Err("Invalid number".into());
        }
        let (whole, fractional) = normalized.split_once('.').unwrap_or((&normalized, ""));
        if whole.is_empty() && fractional.is_empty() {
            return Err("Invalid number".into());
        }
        let digits = format!("{whole}{fractional}");
        let numerator = BigInt::parse_bytes(digits.as_bytes(), 10)
            .ok_or_else(|| "Invalid number".to_owned())?;
        let denominator = BigInt::from(10_u8).pow(fractional.len() as u32);
        Ok(Self::Finite(BigRational::new(numerator, denominator)))
    }

    fn zero() -> Self {
        Self::Finite(BigRational::zero())
    }

    fn is_zero(&self) -> bool {
        matches!(self, Self::Finite(value) if value.is_zero())
    }

    fn sign(&self) -> i8 {
        match self {
            Self::Finite(value) if value.is_positive() => 1,
            Self::Finite(value) if value.is_negative() => -1,
            Self::PositiveInfinity => 1,
            Self::NegativeInfinity => -1,
            _ => 0,
        }
    }

    pub fn is_infinite(&self) -> bool {
        matches!(self, Self::PositiveInfinity | Self::NegativeInfinity)
    }

    fn scaled(self, factor: BigRational) -> Self {
        match self {
            Self::Finite(value) => Self::Finite(value * factor),
            other => other,
        }
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        if value.is_nan() {
            Self::NaN
        } else if value == f64::INFINITY {
            Self::PositiveInfinity
        } else if value == f64::NEG_INFINITY {
            Self::NegativeInfinity
        } else {
            Self::parse_decimal(&value.to_string())
                .expect("finite f64 has a decimal representation")
        }
    }
}

impl PartialEq<f64> for Number {
    fn eq(&self, other: &f64) -> bool {
        self == &Self::from(*other)
    }
}

impl Sub<f64> for Number {
    type Output = f64;

    fn sub(self, rhs: f64) -> Self::Output {
        match self {
            Self::Finite(value) => {
                value.to_f64().unwrap_or_else(|| {
                    if value.is_negative() {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    }
                }) - rhs
            }
            Self::PositiveInfinity => f64::INFINITY,
            Self::NegativeInfinity => f64::NEG_INFINITY,
            Self::NaN => f64::NAN,
        }
    }
}

impl Neg for Number {
    type Output = Self;

    fn neg(self) -> Self::Output {
        match self {
            Self::Finite(value) => Self::Finite(-value),
            Self::PositiveInfinity => Self::NegativeInfinity,
            Self::NegativeInfinity => Self::PositiveInfinity,
            Self::NaN => Self::NaN,
        }
    }
}

impl Add for Number {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::NaN, _) | (_, Self::NaN) => Self::NaN,
            (Self::Finite(a), Self::Finite(b)) => Self::Finite(a + b),
            (Self::PositiveInfinity, Self::NegativeInfinity)
            | (Self::NegativeInfinity, Self::PositiveInfinity) => Self::NaN,
            (Self::PositiveInfinity, _) | (_, Self::PositiveInfinity) => Self::PositiveInfinity,
            (Self::NegativeInfinity, _) | (_, Self::NegativeInfinity) => Self::NegativeInfinity,
        }
    }
}

impl Sub for Number {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        self + -rhs
    }
}

impl Mul for Number {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::NaN, _) | (_, Self::NaN) => Self::NaN,
            (Self::Finite(a), Self::Finite(b)) => Self::Finite(a * b),
            (a, b) if a.is_zero() || b.is_zero() => Self::NaN,
            (a, b) if a.sign() * b.sign() > 0 => Self::PositiveInfinity,
            _ => Self::NegativeInfinity,
        }
    }
}

impl Div for Number {
    type Output = Self;

    fn div(self, rhs: Self) -> Self::Output {
        match (self, rhs) {
            (Self::NaN, _) | (_, Self::NaN) => Self::NaN,
            (Self::Finite(a), Self::Finite(b)) if !b.is_zero() => Self::Finite(a / b),
            (Self::Finite(a), Self::Finite(_)) if a.is_zero() => Self::NaN,
            (Self::Finite(a), Self::Finite(_)) => {
                if a.is_positive() {
                    Self::PositiveInfinity
                } else {
                    Self::NegativeInfinity
                }
            }
            (Self::Finite(_), Self::PositiveInfinity | Self::NegativeInfinity) => Self::zero(),
            (
                Self::PositiveInfinity | Self::NegativeInfinity,
                Self::PositiveInfinity | Self::NegativeInfinity,
            ) => Self::NaN,
            // Only an infinite dividend remains here. Rational zero has no
            // negative sign, so dividing by it must preserve that infinity.
            (a, b) if b.is_zero() => a,
            (a, b) if a.sign() * b.sign() > 0 => Self::PositiveInfinity,
            _ => Self::NegativeInfinity,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub amount: Number,
    pub unit: Option<Unit>,
}

impl Value {
    pub(crate) fn scalar(amount: impl Into<Number>) -> Self {
        let amount = amount.into();
        Self { amount, unit: None }
    }
    fn base(&self) -> Number {
        debug_assert!(!self.unit.is_some_and(|u| u.family() == Family::Temperature));
        self.amount
            .clone()
            .scaled(self.unit.map_or_else(BigRational::one, Unit::factor))
    }

    fn check_temperature(&self) -> Result<(), String> {
        if let Some(unit) = self.unit
            && unit.family() == Family::Temperature
        {
            let Number::Finite(reading) = &self.amount else {
                return Err("温度必须是有限数值".into());
            };
            if reading.is_negative() && reading < &unit.absolute_zero() {
                return Err("温度不能低于绝对零度（0 K）".into());
            }
        }
        Ok(())
    }

    /// Bare addends stand for the corresponding base unit. Keep explicit
    /// conversions strict: e.g. `1 转 公里` still needs a source unit.
    pub(crate) fn convert_or_base(mut self, target: Unit) -> Result<Self, String> {
        self.unit.get_or_insert_with(|| target.base_unit());
        self.convert(target)
    }

    pub fn convert(self, target: Unit) -> Result<Self, String> {
        let source = self
            .unit
            .ok_or_else(|| "Cannot convert a unitless value".to_owned())?;
        self.check_temperature()?;
        if source == target {
            return Ok(self);
        }
        if !source.compatible(target) {
            return Err(format!(
                "Cannot convert {} to {}",
                source.label(),
                target.label()
            ));
        }
        let scale = source.factor() / target.factor();
        let amount = if source.family() == Family::Temperature {
            // First measure the distance from absolute zero, then rescale it
            // and restore the new origin. All three terms are exact rationals.
            let delta = self.amount - Number::Finite(source.absolute_zero());
            delta.scaled(scale) + Number::Finite(target.absolute_zero())
        } else {
            self.amount.scaled(scale)
        };
        Ok(Self {
            amount,
            unit: Some(target),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LineResult {
    Blank,
    Value(Value),
    Error(String),
}

/// The complete outcome of one line. A failed assignment never changes scope.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedLine {
    pub result: LineResult,
    pub name: Option<String>,
    pub steps: Vec<Value>,
    // A section boundary renders as a blank line but resets local bindings
    // when replayed, unlike an ordinary empty line or comment.
    separator: bool,
    // Formatting does not follow a value into ans or a variable.
    displays: Vec<StepFormat>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct StepFormat {
    radix: Option<Radix>,
    target: Option<String>,
}

impl EvaluatedLine {
    pub fn format_step(&self, index: usize, precision: usize, default: Radix) -> String {
        let style = self.displays.get(index);
        let radix = style.and_then(|s| s.radix).unwrap_or(default);
        let unit = style.and_then(|s| s.target.as_deref());
        radix.format(&self.steps[index], precision, unit)
    }
    /// Replay a cached row when rebuilding the environment before an edit.
    pub fn apply(&self, vars: &mut HashMap<String, Value>) {
        if self.separator {
            vars.retain(|name, _| name.starts_with('@'));
            return;
        }
        if let LineResult::Value(value) = &self.result {
            if let Some(name) = &self.name {
                vars.insert(name.clone(), value.clone());
            }
            for &name in PREVIOUS {
                if let Some(slot) = vars.get_mut(name) {
                    slot.clone_from(value);
                } else {
                    vars.insert(name.to_owned(), value.clone());
                }
            }
        }
    }
}

/// An isolated marker optionally followed by one title label. Check the
/// original source rather than stripping labels/comments: "--- [a] 5 [b]"
/// is an expression, not a section header.
pub fn separator_title(line: &str) -> Option<&str> {
    let line = line.trim();
    let suffix = line
        .strip_prefix("---")
        .or_else(|| line.strip_prefix("－－－"))?;
    if suffix.is_empty() {
        return Some("");
    }
    if suffix.contains(['\r', '\n']) {
        return None;
    }
    let mut label = suffix.trim_start().chars();
    if normalize_char(label.next()?) != '[' || normalize_char(label.next_back()?) != ']' {
        return None;
    }
    let title = label.as_str();
    let mut depth = 0usize;
    let mut math = inline_math::spans(title).peekable();
    let mut skip = 0;
    for (i, c) in title.char_indices() {
        if i < skip {
            continue;
        }
        match normalize_char(c) {
            '$' if math.peek().is_some_and(|span| span.start == i) => {
                skip = math.next().unwrap().end;
            }
            '[' => depth += 1,
            ']' => depth = depth.checked_sub(1)?,
            _ => (),
        }
    }
    (depth == 0).then(|| title.trim())
}

pub fn is_separator(line: &str) -> bool {
    separator_title(line).is_some()
}

pub fn evaluate_document(source: &str) -> Vec<LineResult> {
    let mut vars = HashMap::new();
    source
        .split('\n')
        .map(|line| evaluate_row(line, &mut vars).result)
        .collect()
}

pub fn evaluate_row(line: &str, vars: &mut HashMap<String, Value>) -> EvaluatedLine {
    evaluate_row_with_angle(line, vars, Angle::default())
}

pub fn evaluate_row_with_angle(
    line: &str,
    vars: &mut HashMap<String, Value>,
    angle: Angle,
) -> EvaluatedLine {
    evaluate_with_grouping(line, vars, angle, None)
}

/// Character offsets relative to the original row, never the saved text itself.
#[derive(Default)]
pub(crate) struct GroupingMarks {
    pub(crate) insert: Vec<usize>,
    pub(crate) hide: Vec<usize>,
}

impl GroupingMarks {
    // Decimal tokens are normalized to ASCII, so byte and character indices
    // agree even when the user typed full-width digits or punctuation.
    fn decimal(&mut self, start: usize, token: &str) {
        if token.contains(',') {
            if grouped_integer(token) {
                self.hide
                    .extend(token.match_indices(',').map(|(i, _)| start + i));
            }
        } else if !token.starts_with('0') {
            let digits = token.find('.').unwrap_or(token.len());
            if digits > 3 {
                let first = (digits - 1) % 3 + 1;
                self.insert
                    .extend((start + first..start + digits).step_by(3));
            }
        }
    }
}

pub(crate) fn evaluate_with_grouping(
    line: &str,
    vars: &mut HashMap<String, Value>,
    angle: Angle,
    mut grouping: Option<&mut GroupingMarks>,
) -> EvaluatedLine {
    if let Some(marks) = &mut grouping {
        marks.insert.clear();
        marks.hide.clear();
    }
    let mut row = EvaluatedLine {
        result: LineResult::Blank,
        name: None,
        steps: Vec::new(),
        separator: is_separator(line),
        displays: Vec::new(),
    };
    let mut evaluate = || -> Result<(), String> {
        if row.separator {
            return Ok(());
        }
        let mut gaps = Vec::new();
        let (code, labels_ok) = strip_annotations(line, grouping.as_ref().map(|_| &mut gaps));
        if !labels_ok {
            return Err("Unmatched label bracket".into());
        }
        if code.trim().is_empty() {
            return Ok(());
        }
        let mut parser = Parser {
            tokens: lex(&code, grouping.as_deref_mut(), &gaps)?,
            pos: 0,
            vars,
            depth: 0,
            angle,
            display: StepFormat::default(),
        };
        let (name, value) = parser.parse_line(&mut row)?;
        row.name = name;
        row.result = LineResult::Value(value);
        Ok(())
    };
    if let Err(message) = evaluate() {
        row.result = LineResult::Error(message);
    }
    row.apply(vars);
    row
}

/// Extract only the user's expression. Never concatenate adjacent numeric
/// fragments when removing a label: 1[note]2 is not the number 12.
pub fn expression_only(line: &str) -> String {
    strip_annotations(line, None).0
}

/// Each gap records (code character offset, cumulative omitted characters).
/// Rows without labels or formulas need no offset table allocation.
fn strip_annotations(line: &str, mut gaps: Option<&mut Vec<(usize, usize)>>) -> (String, bool) {
    let mut code = String::with_capacity(line.len());
    let mut chars = line.char_indices().enumerate().peekable();
    let mut math = inline_math::spans(line).peekable();
    let mut written = 0;
    let mut skip = 0;
    let mut depth = 0usize;
    let mut valid = true;
    let mut separated = false;
    while let Some((pos, (i, c))) = chars.next() {
        if i < skip {
            continue;
        }
        match normalize_char(c) {
            '$' if math.peek().is_some_and(|span| span.start == i) => {
                skip = math.next().unwrap().end;
                separated = true;
            }
            '[' => {
                separated = true;
                depth += 1;
            }
            ']' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            ']' => valid = false,
            '#' => break,
            '/' if chars
                .peek()
                .is_some_and(|&(_, (_, next))| normalize_char(next) == '/') =>
            {
                break;
            }
            _ => {
                let joins_token = |c: char| {
                    c.is_alphanumeric() || matches!(normalize_char(c), '_' | '@' | '.' | ',' | '/')
                };
                if separated {
                    if joins_token(c) && code.ends_with(joins_token) {
                        code.push(' ');
                        written += 1;
                    }
                    if let Some(gaps) = &mut gaps {
                        gaps.push((written, pos - written));
                    }
                }
                separated = false;
                code.push(c);
                written += 1;
            }
        }
    }
    (code, valid && depth == 0)
}

/// Keep the library's English diagnostics available to existing callers.
pub fn error_zh(message: &str) -> String {
    if let Some(name) = message.strip_prefix("Unknown variable: ") {
        return format!("未定义变量：{name}");
    }
    if let Some(name) = message.strip_prefix("Expected '(' after ") {
        return format!("{name} 后需要左括号");
    }
    if let Some(name) = message.strip_prefix("Missing value inside ") {
        return format!("{name} 缺少参数");
    }
    if let Some(token) = message.strip_prefix("Unexpected token ") {
        return format!("无法识别符号：{token}");
    }
    if let Some((from, to)) = message
        .strip_prefix("Cannot convert ")
        .and_then(|s| s.split_once(" to "))
    {
        let label = |unit| Unit::parse(unit).map_or("未知单位", Unit::label_zh);
        return format!("{} 不能换算为 {}", label(from), label(to));
    }
    match message {
        "Invalid number" => "数字格式错误",
        "Incompatible currency addition" => "人民币只能与人民币单位相加减",
        "Cannot convert a unitless value" => "缺少原始单位",
        "Unexpected token" => "算式中有多余内容",
        "Unmatched label bracket" => "标签括号不匹配",
        "Scientific notation is not supported" => "不支持科学计数法，请输入完整数字",
        "Expected an operator after '='" => "等号后请用运算符继续计算",
        "Expression nested too deeply" => "表达式嵌套过深",
        "Unknown target unit after 'as'" => "未知的目标单位",
        "Missing target unit after 'as'" => "缺少目标单位",
        "Missing value after currency symbol" => "货币符号后缺少金额",
        "Missing closing parenthesis" => "缺少右括号",
        "Expected a value" => "这里需要一个数值",
        "Incomplete expression" => "表达式不完整",
        "Powers require unitless values" => "乘方不支持带单位的数值",
        "Exponent is too large" => "指数过大",
        "Exponent must be an integer" | "Exponent must be a finite integer" => "指数必须是有限整数",
        "Square root requires a unitless value" => "开方不支持带单位的数值",
        "Square root is undefined for negative values" => "负数无法开平方",
        "Division by a unit-bearing value is unsupported" => "不支持无单位数除以带单位的数",
        "Unsupported operation" => "不支持该运算",
        _ => message,
    }
    .to_owned()
}

pub fn format_value_zh(value: Value, precision: usize) -> String {
    let unit = value.unit;
    let mut text = format_value(Value::scalar(value.amount), precision);
    if let Some(unit) = unit {
        text.push(' ');
        text.push_str(unit.label_zh());
    }
    text
}

pub fn format_value(value: Value, precision: usize) -> String {
    let number = match &value.amount {
        Number::NaN => "NaN".to_owned(),
        Number::PositiveInfinity => "Infinity".to_owned(),
        Number::NegativeInfinity => "-Infinity".to_owned(),
        Number::Finite(number) => group_thousands(&format_rational(number, precision)),
    };
    match value.unit {
        Some(Unit::Usd) => format!("${number}"),
        Some(Unit::Eur) => format!("€{number}"),
        Some(unit) => format!("{number} {}", unit.label()),
        None => number,
    }
}

pub(crate) fn format_rational(value: &BigRational, precision: usize) -> String {
    let scale = BigInt::from(10_u8).pow(precision as u32);
    let scaled_numerator = value.numer() * &scale;
    let denominator = value.denom();
    let mut rounded = &scaled_numerator / denominator;
    let remainder = &scaled_numerator % denominator;
    if !remainder.is_zero() && remainder.abs() * 2 >= *denominator {
        rounded += if scaled_numerator.is_negative() {
            -1
        } else {
            1
        };
    }

    let negative = rounded.is_negative();
    let mut digits = rounded.abs().to_string();
    if precision > 0 {
        if digits.len() <= precision {
            digits.insert_str(0, &"0".repeat(precision + 1 - digits.len()));
        }
        let decimal_position = digits.len() - precision;
        digits.insert(decimal_position, '.');
        while digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') {
            digits.pop();
        }
    }
    if negative && digits != "0" {
        digits.insert(0, '-');
    }
    digits
}

pub fn remove_thousands_separators(formatted: &str) -> String {
    let characters: Vec<char> = formatted.chars().collect();
    characters
        .iter()
        .enumerate()
        .filter_map(|(index, &character)| {
            let is_grouping_space = character == ' '
                && index > 0
                && index + 1 < characters.len()
                && characters[index - 1].is_ascii_digit()
                && characters[index + 1].is_ascii_digit();
            (!is_grouping_space).then_some(character)
        })
        .collect()
}

fn group_thousands(number: &str) -> String {
    let (sign, unsigned) = number
        .strip_prefix('-')
        .map_or(("", number), |unsigned| ("-", unsigned));
    let (integer, fraction) = unsigned
        .split_once('.')
        .map_or((unsigned, None), |(integer, fraction)| {
            (integer, Some(fraction))
        });
    let mut grouped = String::with_capacity(number.len() + integer.len() / 3);
    grouped.push_str(sign);
    for (index, digit) in integer.chars().enumerate() {
        if index > 0 && (integer.len() - index).is_multiple_of(3) {
            // The UI renders this boundary as a custom narrow gap instead of
            // drawing the space glyph. Keeping an ordinary space here makes
            // clipboard and exported text universally compatible.
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    if let Some(fraction) = fraction {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    grouped
}

pub const FUNCTIONS: &[&str] = &[
    "sqrt",
    "开方",
    "平方根",
    "abs",
    "绝对值",
    "round",
    "四舍五入",
    "floor",
    "向下取整",
    "ceil",
    "向上取整",
];
pub fn functions() -> impl Iterator<Item = &'static str> {
    FUNCTIONS
        .iter()
        .chain(math::FUNCTIONS)
        .copied()
        .chain(radix::functions())
}

pub const BASIC_CATALOG: &[(&str, &str, &str)] = &[
    ("sqrt", "开方", "sqrt(144)"),
    ("abs", "绝对值", "abs(-8)"),
    ("round", "四舍五入", "round(3.65)"),
    ("floor", "向下取整", "floor(3.65)"),
    ("ceil", "向上取整", "ceil(3.65)"),
];
pub fn catalog() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    BASIC_CATALOG
        .iter()
        .chain(math::CATALOG)
        .chain(radix::CATALOG)
}

pub(crate) struct MathConstant {
    pub label: &'static str,
    pub names: &'static [&'static str],
    pub description: &'static str,
    pub value: f64,
}

// The first spelling is inserted by the picker. The same catalogue drives
// parsing, completion, reserved names and the values shown by tooltips.
pub(crate) const CONSTANTS: &[MathConstant] = &[
    MathConstant {
        label: "π",
        names: &["π", "圆周率"],
        description: "圆周率 · 圆的周长与直径之比",
        value: std::f64::consts::PI,
    },
    MathConstant {
        label: "pi",
        names: &["pi", "PI"],
        description: "圆周率 · π 的英文输入方式",
        value: std::f64::consts::PI,
    },
    MathConstant {
        label: "e",
        names: &["e", "自然常数"],
        description: "自然常数 · 自然对数的底数",
        value: std::f64::consts::E,
    },
    MathConstant {
        label: "τ",
        names: &["τ", "tau"],
        description: "圆周常数 · 一整圈的弧度数（2π）",
        value: std::f64::consts::TAU,
    },
    MathConstant {
        label: "φ",
        names: &["φ", "phi", "黄金比"],
        description: "黄金比 · 黄金分割中长段与短段之比",
        value: std::f64::consts::GOLDEN_RATIO,
    },
    MathConstant {
        label: "√2",
        names: &["sqrt2", "根号二"],
        description: "2 的平方根 · 单位正方形的对角线长度",
        value: std::f64::consts::SQRT_2,
    },
    MathConstant {
        label: "ln2",
        names: &["ln2"],
        description: "2 的自然对数 · 用于对数换底",
        value: std::f64::consts::LN_2,
    },
    MathConstant {
        label: "ln10",
        names: &["ln10"],
        description: "10 的自然对数 · 用于对数换底",
        value: std::f64::consts::LN_10,
    },
];

fn constant(word: &str) -> Option<f64> {
    CONSTANTS
        .iter()
        .find(|item| item.names.contains(&word))
        .map(|item| item.value)
}

/// Also warn in manual mode, without evaluating the expression or mutating
/// variables. Ignore apparent assignments inside labels, formulas and comments.
pub(crate) fn constant_assignment(line: &str) -> Option<String> {
    let (lhs, _) = line.split_once(['=', '＝'])?;
    let code;
    let name = if lhs.contains(['[', '【', '［', '$', '＄']) {
        code = expression_only(line);
        code.split_once(['=', '＝'])?.0.trim()
    } else {
        lhs.trim()
    };
    if constant(name).is_some() {
        return Some(name.to_owned());
    }
    if !name.contains(|c: char| ('！'..='～').contains(&c)) {
        return None;
    }
    let normalized: String = name.chars().map(normalize_char).collect();
    constant(&normalized).map(|_| normalized)
}

pub const PREVIOUS: &[&str] = &["ans", "prev", "上次结果", "上行结果", "前值"];
pub(crate) const CONVERSIONS: &[&str] = &["转换为", "转为", "换算为", "换算成", "转成", "转"];

pub fn is_keyword(word: &str) -> bool {
    matches!(word, "as" | "to")
        || CONVERSIONS.contains(&word)
        || PREVIOUS.contains(&word)
        || constant(word).is_some()
        || functions().any(|f| f == word)
}

pub fn is_magnitude(word: &str) -> bool {
    magnitude_factor(word).is_some()
}

/// Compact quantities like 百万元 and 万美元 use the longest Chinese
/// multiplier. An exact unit (千米, 千克, 万元…) always takes precedence.
pub(crate) fn split_scaled_unit(word: &str) -> Option<(&str, &str)> {
    if !word.starts_with(['十', '百', '千', '万', '亿']) || Unit::parse(word).is_some() {
        return None;
    }
    // Every supported Chinese multiplier has one or two characters.
    let mut chars = word.char_indices().skip(1);
    let first = chars.next()?;
    chars.next().into_iter().chain([first]).find_map(|(i, _)| {
        let (scale, unit) = word.split_at(i);
        (is_magnitude(scale) && Unit::parse(unit).is_some()).then_some((scale, unit))
    })
}

pub fn normalize_char(c: char) -> char {
    match c {
        '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
        '　' => ' ',
        '×' | '·' => '*',
        '÷' => '/',
        '−' => '-',
        '。' => '.',
        '￥' => '¥',
        '【' => '[',
        '】' => ']',
        _ => c,
    }
}

/// Split compact Chinese conversions only at a plausible unit boundary,
/// leaving ordinary identifiers like 周转率 intact.
pub fn split_conversion(word: &str) -> Option<(&str, &str, &str)> {
    // A variable can itself contain a marker: 周转资金转元, 换算距离转米.
    // Unit/radix names contain neither marker. Only “转换为” needs the
    // penultimate one. Avoid reparsing every suffix of a long identifier.
    for (index, _) in word.rmatch_indices(['转', '换']).take(2) {
        let (left, tail) = word.split_at(index);
        for &keyword in CONVERSIONS {
            if let Some(right) = tail.strip_prefix(keyword)
                && (right.is_empty()
                    || Unit::parse(right).is_some()
                    || Radix::named(right).is_some())
            {
                return (!math::FUNCTIONS.contains(&word)).then_some((left, keyword, right));
            }
        }
    }
    None
}

/// The two English words can follow a compact conversion marker, e.g.
/// "m转nautical mile". Consume the second word only for a complete unit.
pub(crate) fn unit_phrase(first: &str, second: &str) -> Option<String> {
    if second.is_empty() || !(first.is_ascii() || first.contains(['转', '换'])) {
        return None;
    }
    let phrase = format!("{first} {second}");
    (Unit::parse(&phrase).is_some() || split_conversion(&phrase).is_some()).then_some(phrase)
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(Number),
    Magnitude(u64),
    Ident(String),
    Unit(Unit, String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    LParen,
    RParen,
    Eq,
    As,
    Separator,
    Function(&'static str),
    // Keep a rate's syntax (10% = +5%) within this exact calculation.
    Carry(Value, bool),
}

/// One flag per opening parenthesis. In a semicolon-delimited call, decimal
/// commas and grouped amounts keep their usual meaning, even in nested calls.
pub(crate) fn argument_delimiters(chars: impl Iterator<Item = char>) -> impl Iterator<Item = bool> {
    let mut flags = Vec::new();
    let mut stack = Vec::new();
    let mut depth = 0usize;
    for c in chars {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth != 0 => (),
            '(' => {
                stack.push(flags.len());
                flags.push(false);
            }
            ')' => {
                stack.pop();
            }
            ';' => {
                if let Some(&i) = stack.last() {
                    flags[i] = true;
                }
            }
            _ => (),
        }
    }
    flags.into_iter()
}

fn lex(
    input: &str,
    mut grouping: Option<&mut GroupingMarks>,
    gaps: &[(usize, usize)],
) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().map(normalize_char).collect();
    let mut gaps = gaps.iter().copied().peekable();
    let mut omitted = 0;
    let starts_name = |c: char| c.is_alphabetic() || c == '_';
    let mut out = Vec::new();
    // A comma is a separator only at the direct argument level of a
    // multi-argument function. sqrt(2,25) and 1,234.56 remain numbers.
    let mut separators = Vec::new();
    let mut delims = chars
        .contains(&';')
        .then(|| argument_delimiters(chars.iter().copied()));
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        let c = chars[i];
        i += 1;
        let token = match c {
            c if c.is_whitespace() => continue,
            '+' => Token::Plus,
            '-' => Token::Minus,
            '*' => Token::Star,
            '/' => Token::Slash,
            '^' => Token::Caret,
            '%' => Token::Percent,
            '(' => {
                let multi = matches!(out.last(), Some(Token::Function(name))
                    if math::accepts_multiple(name)||matches!(*name,"base"|"进制"));
                let semicolon = delims.as_mut().and_then(Iterator::next).unwrap_or(false);
                separators.push(multi && !semicolon);
                Token::LParen
            }
            ')' => {
                separators.pop();
                Token::RParen
            }
            ';' => Token::Separator,
            ',' if separators.last() == Some(&true) => Token::Separator,
            '→' => Token::As,
            '=' => Token::Eq,
            '°' => {
                let Some(letter @ ('c' | 'C' | 'f' | 'F')) = chars.get(i).copied() else {
                    return Err("温度单位请写 °C 或 °F".into());
                };
                i += 1;
                let s = format!("°{letter}");
                Token::Unit(Unit::parse(&s).unwrap(), s)
            }
            '$' | '€' | '¥' | '℃' | '℉' => {
                let s = c.to_string();
                Token::Unit(Unit::parse(&s).unwrap(), s)
            }
            c if c.is_ascii_digit() || matches!(c, '.' | ',') => {
                if c == '0'
                    && let Some(base) = chars.get(i).and_then(|c| Radix::from_prefix(*c))
                    && chars
                        .get(i + 1)
                        .is_some_and(|c| c.is_ascii_digit() || c.is_digit(base as u32) || *c == '.')
                {
                    i += 1;
                    let digits = i;
                    while i < chars.len()
                        && (chars[i].is_ascii_digit()
                            || chars[i].is_digit(base as u32)
                            || chars[i] == '.')
                    {
                        i += 1;
                    }
                    let s: String = chars[digits..i].iter().collect();
                    out.push(Token::Number(base.parse_digits(&s)?));
                    continue;
                }
                while i < chars.len()
                    && (chars[i].is_ascii_digit()
                        || chars[i] == '.'
                        || (chars[i] == ',' && separators.last() != Some(&true)))
                {
                    i += 1;
                }
                if matches!(chars.get(i), Some('e' | 'E')) {
                    let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                    if chars.get(i + 1 + sign).is_some_and(char::is_ascii_digit) {
                        return Err("Scientific notation is not supported".into());
                    }
                }
                let s: String = chars[start..i].iter().collect();
                let number = Number::parse_decimal(&s)?;
                if let Some(marks) = grouping.as_mut()
                    && s.len() >= 4
                {
                    while let Some((_, count)) = gaps.next_if(|&(at, _)| at <= start) {
                        omitted = count;
                    }
                    marks.decimal(start + omitted, &s);
                }
                Token::Number(number)
            }
            // The sigil belongs to the name, so @rate and rate never alias.
            c if starts_name(c) || c == '@' && chars.get(i).copied().is_some_and(starts_name) => {
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let mut word: String = chars[start..i].iter().collect();
                let mut next = i;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                // min and sec are units, but min(...) and sec(...) are calls.
                if chars.get(next) == Some(&'(')
                    && let Some(name) = functions().find(|f| *f == word)
                {
                    out.push(Token::Function(name));
                    continue;
                }
                if next != i && chars.get(next).is_some_and(char::is_ascii_alphabetic) {
                    let mut end = next;
                    while end < chars.len() && chars[end].is_ascii_alphabetic() {
                        end += 1;
                    }
                    if let Some(pair) =
                        unit_phrase(&word, &chars[next..end].iter().collect::<String>())
                    {
                        word = pair;
                        i = end;
                    }
                }
                let adjacent_slash =
                    start >= 2 && chars[start - 1] == '/' && chars[start - 2].is_alphabetic();
                if let Some((left, _, right)) = split_conversion(&word) {
                    push_word(&mut out, left, adjacent_slash);
                    out.push(Token::As);
                    push_word(&mut out, right, false);
                } else {
                    push_word(&mut out, &word, adjacent_slash);
                }
                continue;
            }
            c => return Err(format!("Unexpected token '{c}'")),
        };
        out.push(token);
    }
    Ok(out)
}

fn push_word(out: &mut Vec<Token>, word: &str, adjacent_slash: bool) {
    if word.is_empty() {
        return;
    }
    // Recognize both parts of 72公里/小时转米/秒, without treating arbitrary
    // A/B (or a spaced division m / s) as one identifier.
    if adjacent_slash
        && let [.., Token::Unit(_, left) | Token::Ident(left), Token::Slash] = out.as_slice()
    {
        let pair = format!("{left}/{word}");
        if let Some(unit) = Unit::parse(&pair) {
            out.truncate(out.len() - 2);
            out.push(Token::Unit(unit, pair));
            return;
        }
    }
    if matches!(word, "as" | "to") {
        out.push(Token::As);
    } else if let Some(unit) = Unit::parse(word) {
        out.push(Token::Unit(unit, word.to_owned()));
    } else if let Some(name) = functions().find(|f| *f == word) {
        out.push(Token::Function(name));
    } else if let Some(factor) = magnitude_factor(word) {
        out.push(Token::Magnitude(factor));
    } else if matches!(
        out.last(),
        Some(Token::Number(_) | Token::RParen | Token::Ident(_))
    ) && let Some((scale, suffix)) = split_scaled_unit(word)
    {
        out.push(Token::Magnitude(magnitude_factor(scale).unwrap()));
        out.push(Token::Unit(Unit::parse(suffix).unwrap(), suffix.to_owned()));
    } else {
        out.push(Token::Ident(word.to_owned()));
    }
}

fn magnitude_factor(suffix: &str) -> Option<u64> {
    Some(match suffix {
        "十" => 10,
        "百" => 100,
        "k" | "千" => 1_000,
        "万" => 10_000,
        "十万" => 100_000,
        "M" | "百万" => 1_000_000,
        "千万" => 10_000_000,
        "亿" => 100_000_000,
        "B" | "十亿" => 1_000_000_000,
        "百亿" => 10_000_000_000,
        "千亿" => 100_000_000_000,
        "T" | "万亿" => 1_000_000_000_000,
        _ => return None,
    })
}

/// The percent sign is syntax, not a stored unit. Keep it only while
/// parsing an operand: a saved rate of 13% is the exact ratio 13/100.
struct Operand {
    value: Value,
    percent: bool,
}

impl Operand {
    fn plain(value: Value) -> Self {
        Self {
            value,
            percent: false,
        }
    }

    fn add_or_subtract(self, rhs: Self, op: char) -> Result<Self, String> {
        // 100 + 10% adds 10% of 100, whereas 10% + 5% adds rates.
        // Reuse ordinary unit-aware arithmetic for the adjustment itself.
        let delta = if rhs.percent && !self.percent {
            arithmetic(self.value.clone(), rhs.value, '*')?
        } else {
            rhs.value
        };
        Ok(Self {
            value: arithmetic(self.value, delta, op)?,
            percent: self.percent && rhs.percent,
        })
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    vars: &'a HashMap<String, Value>,
    depth: u8,
    angle: Angle,
    display: StepFormat,
}

impl Parser<'_> {
    fn parse_line(&mut self, row: &mut EvaluatedLine) -> Result<(Option<String>, Value), String> {
        let assignment = match self.tokens.as_slice() {
            [Token::Unit(_, name), Token::Eq, ..] => {
                return Err(format!("「{name}」是单位，请更换变量名"));
            }
            [Token::Ident(name), Token::Eq, ..] if constant(name).is_some() => {
                return Err(format!("「{name}」是常量，请更换变量名"));
            }
            [Token::Ident(name), Token::Eq, rest @ ..] if !self.is_continuation(name, rest) => {
                self.pos = 2;
                Some(name.clone())
            }
            _ => None,
        };
        loop {
            let operand = self.expr()?;
            let mut value = operand.value;
            if self.take(|t| matches!(t, Token::As)) {
                match self.next() {
                    Some(Token::Unit(u, name)) => {
                        value = value.convert(u)?;
                        self.display.target = Some(name);
                    }
                    Some(Token::Function(name)) if Radix::named(name).is_some() => {
                        self.display.radix = Radix::named(name)
                    }
                    Some(Token::Ident(name)) if Radix::named(&name).is_some() => {
                        self.display.radix = Radix::named(&name)
                    }
                    Some(_) => return Err("Unknown target unit after 'as'".into()),
                    None => return Err("Missing target unit after 'as'".into()),
                }
            }
            if self.display != StepFormat::default() {
                row.displays
                    .resize_with(row.steps.len(), StepFormat::default);
                row.displays.push(std::mem::take(&mut self.display));
            }
            row.steps.push(value.clone());
            if self.pos == self.tokens.len() {
                return Ok((assignment, value));
            }
            if !self.take(|t| matches!(t, Token::Eq)) {
                return Err("Unexpected token".into());
            }
            if self.pos == self.tokens.len() {
                return Ok((assignment, value));
            }
            if !matches!(
                self.peek(),
                Some(
                    Token::Plus
                        | Token::Minus
                        | Token::Star
                        | Token::Slash
                        | Token::Caret
                        | Token::Percent
                        | Token::As
                        | Token::Unit(..)
                )
            ) {
                return Err("Expected an operator after '='".into());
            }
            // Reuse the consumed '=' slot so the next expression has the
            // previous result as its left operand, with normal precedence.
            self.pos -= 1;
            self.tokens[self.pos] = Token::Carry(value, operand.percent);
        }
    }

    fn is_continuation(&self, name: &str, rest: &[Token]) -> bool {
        self.vars.contains_key(name)
            && match rest {
                []
                | [
                    Token::Star | Token::Slash | Token::Caret | Token::Percent | Token::As,
                    ..,
                ] => true,
                [Token::Unit(_, target), ..] => {
                    !self.vars.contains_key(target)
                        && !matches!(rest.get(1), Some(Token::Number(_)))
                }
                _ => false,
            }
    }

    fn expr(&mut self) -> Result<Operand, String> {
        let mut left = self.term()?;
        loop {
            if self.take(|t| matches!(t, Token::Plus)) {
                left = left.add_or_subtract(self.term()?, '+')?;
            } else if self.take(|t| matches!(t, Token::Minus)) {
                left = left.add_or_subtract(self.term()?, '-')?;
            } else {
                return Ok(left);
            }
        }
    }

    fn term(&mut self) -> Result<Operand, String> {
        let mut left = self.unary()?;
        loop {
            if self.take(|t| matches!(t, Token::Star)) {
                left = Operand::plain(arithmetic(left.value, self.unary()?.value, '*')?);
            } else if self.take(|t| matches!(t, Token::Slash)) {
                left = Operand::plain(arithmetic(left.value, self.unary()?.value, '/')?);
            } else {
                return Ok(left);
            }
        }
    }

    fn unary(&mut self) -> Result<Operand, String> {
        let mut negative = false;
        while matches!(self.peek(), Some(Token::Plus | Token::Minus)) {
            negative ^= matches!(self.peek(), Some(Token::Minus));
            self.pos += 1;
        }
        // Bound recursive parentheses, functions and right-associative powers
        // without restricting the number of ordinary arithmetic operations.
        if self.depth >= 32 {
            return Err("Expression nested too deeply".into());
        }
        self.depth += 1;
        let result = self.power();
        self.depth -= 1;
        let mut operand = result?;
        if negative {
            operand.value.amount = -operand.value.amount;
        }
        operand.value.check_temperature()?;
        Ok(operand)
    }

    fn power(&mut self) -> Result<Operand, String> {
        let base = self.primary()?;
        if self.take(|t| matches!(t, Token::Caret)) {
            // Parsing the exponent as a unary expression makes powers
            // right-associative and permits a signed exponent: 2^-3.
            power(base.value, self.unary()?.value).map(Operand::plain)
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<Operand, String> {
        let prefix = match self.peek() {
            Some(Token::Unit(unit, name))
                if matches!(name.as_str(), "$" | "€" | "¥")
                    || (unit.family() == Family::Currency
                        && matches!(self.tokens.get(self.pos + 1), Some(Token::Number(_)))) =>
            {
                self.next()
            }
            _ => None,
        };
        let currency_prefix = prefix.is_some();
        let mut percent = false;
        let mut value = match (prefix, self.next()) {
            (Some(Token::Unit(unit, _)), Some(Token::Number(n))) => Value {
                amount: n,
                unit: Some(unit),
            },
            (Some(_), _) => return Err("Missing value after currency symbol".into()),
            (None, Some(Token::Number(n))) => Value::scalar(n),
            (None, Some(Token::Carry(v, is_rate))) => {
                percent = is_rate;
                v
            }
            (None, Some(Token::Function(name))) => {
                if !self.take(|t| matches!(t, Token::LParen)) {
                    return Err(format!("Expected '(' after {name}"));
                }
                if matches!(self.peek(), Some(Token::RParen)) {
                    return Err(format!("Missing value inside {name}"));
                }
                let first = self.expr()?.value;
                let mut args = vec![first];
                while self.take(|t| matches!(t, Token::Separator)) {
                    args.push(self.expr()?.value);
                }
                if !self.take(|t| matches!(t, Token::RParen)) {
                    return Err("Missing closing parenthesis".into());
                }
                if FUNCTIONS.contains(&name) {
                    if args.len() != 1 {
                        return Err(format!("{name} 需要一个参数"));
                    }
                    apply_function(name, args.pop().unwrap())?
                } else if math::FUNCTIONS.contains(&name) {
                    math::apply(name, args, self.angle)?
                } else {
                    let (result, base) = radix::apply(name, args)?;
                    if self.depth == 1 {
                        self.display.radix = Some(base);
                    }
                    result
                }
            }
            (None, Some(Token::Unit(_, name))) => return Err(format!("单位「{name}」前缺少数值")),
            (None, Some(Token::Ident(name))) => self
                .vars
                .get(&name)
                .cloned()
                .or_else(|| constant(&name).map(Value::scalar))
                .ok_or_else(|| format!("Unknown variable: {name}"))?,
            (None, Some(Token::LParen)) => {
                let nested = self.expr()?;
                if !self.take(|t| matches!(t, Token::RParen)) {
                    return Err("Missing closing parenthesis".into());
                }
                percent = nested.percent;
                nested.value
            }
            (None, Some(_)) => return Err("Expected a value".into()),
            (None, None) => return Err("Incomplete expression".into()),
        };
        if let Some(Token::Magnitude(factor)) = self.peek().cloned() {
            self.pos += 1;
            percent = false;
            value.amount = value
                .amount
                .scaled(BigRational::from_integer(BigInt::from(factor)));
        }
        if let Some(Token::Unit(unit, _)) = self.peek().cloned()
            && (value.unit.is_none()
                || (currency_prefix
                    && (value.unit == Some(unit)
                        || (value.unit == Some(Unit::Yuan) && unit.is_cny()))))
        {
            self.pos += 1;
            value.unit = Some(unit);
            percent = false;
        }
        if self.take(|t| matches!(t, Token::Percent)) {
            if value.unit.is_some() {
                return Err("百分号前应为无单位数值".into());
            }
            value.amount = value.amount.scaled(BigRational::new(1.into(), 100.into()));
            percent = true;
        }
        Ok(Operand { value, percent })
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }
    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        self.pos += usize::from(t.is_some());
        t
    }
    fn take(&mut self, test: impl FnOnce(&Token) -> bool) -> bool {
        if self.peek().is_some_and(test) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
}

fn apply_function(name: &str, mut value: Value) -> Result<Value, String> {
    if matches!(name, "sqrt" | "开方" | "平方根") {
        return square_root(value);
    }
    if let Number::Finite(number) = &value.amount {
        value.amount = Number::Finite(match name {
            "abs" | "绝对值" => number.abs(),
            "round" | "四舍五入" => number.round(),
            "floor" | "向下取整" => number.floor(),
            "ceil" | "向上取整" => number.ceil(),
            _ => unreachable!("function names must be present in FUNCTIONS"),
        });
    } else if matches!(name, "abs" | "绝对值") && value.amount == Number::NegativeInfinity {
        value.amount = Number::PositiveInfinity;
    }
    Ok(value)
}

const MAX_EXPONENT: i32 = 10_000;
const MAX_POWER_BITS: u64 = 131_072;
const SQRT_DECIMAL_PLACES: u32 = 32;

pub(crate) fn power(base: Value, exponent: Value) -> Result<Value, String> {
    if base.unit.is_some() || exponent.unit.is_some() {
        return Err("Powers require unitless values".into());
    }
    let exponent = match exponent.amount {
        Number::Finite(value) if value.denom().is_one() => value
            .numer()
            .to_i32()
            .filter(|value| (-MAX_EXPONENT..=MAX_EXPONENT).contains(value))
            .ok_or_else(|| "Exponent is too large".to_owned())?,
        Number::Finite(_) => return Err("Exponent must be an integer".into()),
        _ => return Err("Exponent must be a finite integer".into()),
    };

    let amount = match base.amount {
        Number::Finite(value) if value.is_zero() && exponent < 0 => Number::PositiveInfinity,
        Number::Finite(value) => {
            // Like pow(...), bound growth before allocating an exact power.
            // A legal exponent can still explode a previous step's result.
            let n = u64::from(exponent.unsigned_abs());
            let bits = value.numer().bits().max(value.denom().bits());
            if n > 1 && bits.saturating_mul(n) > MAX_POWER_BITS {
                return Err("幂的结果过大".into());
            }
            Number::Finite(value.pow(exponent))
        }
        Number::PositiveInfinity if exponent == 0 => Number::Finite(BigRational::one()),
        Number::PositiveInfinity if exponent > 0 => Number::PositiveInfinity,
        Number::PositiveInfinity => Number::zero(),
        Number::NegativeInfinity if exponent == 0 => Number::Finite(BigRational::one()),
        Number::NegativeInfinity if exponent < 0 => Number::zero(),
        Number::NegativeInfinity if exponent % 2 == 0 => Number::PositiveInfinity,
        Number::NegativeInfinity => Number::NegativeInfinity,
        Number::NaN => Number::NaN,
    };
    Ok(Value::scalar(amount))
}

fn square_root(value: Value) -> Result<Value, String> {
    if value.unit.is_some() {
        return Err("Square root requires a unitless value".into());
    }
    let amount = match value.amount {
        Number::Finite(value) if value.is_negative() => {
            return Err("Square root is undefined for negative values".into());
        }
        Number::Finite(value) => {
            let numerator = value.numer().clone();
            let denominator = value.denom().clone();
            let numerator_root = numerator.sqrt();
            let denominator_root = denominator.sqrt();
            if &numerator_root * &numerator_root == numerator
                && &denominator_root * &denominator_root == denominator
            {
                Number::Finite(BigRational::new(numerator_root, denominator_root))
            } else {
                // Irrational results are retained as a high-precision decimal
                // rational, leaving ample headroom above the UI's 8 dp limit.
                let scale = BigInt::from(10_u8).pow(SQRT_DECIMAL_PLACES);
                let scaled = numerator * &scale * &scale / denominator;
                Number::Finite(BigRational::new(scaled.sqrt(), scale))
            }
        }
        Number::PositiveInfinity => Number::PositiveInfinity,
        Number::NegativeInfinity => {
            return Err("Square root is undefined for negative values".into());
        }
        Number::NaN => Number::NaN,
    };
    Ok(Value::scalar(amount))
}

fn add_or_subtract(a: Value, b: Value, op: char, unit: Unit) -> Result<Value, String> {
    let left = a.convert_or_base(unit)?.amount;
    let right = b.convert_or_base(unit)?.amount;
    Ok(Value {
        amount: if op == '+' {
            left + right
        } else {
            left - right
        },
        unit: Some(unit),
    })
}

// A bare addend is a temperature interval (K), not an absolute reading.
// Unlike a conversion it needs only a scale change, never an offset.
fn shift_temperature(mut reading: Value, delta: Number, unit: Unit) -> Result<Value, String> {
    reading.amount = reading.amount + delta.scaled(BigRational::one() / unit.factor());
    reading.check_temperature()?;
    Ok(reading)
}

pub(crate) fn arithmetic(a: Value, b: Value, op: char) -> Result<Value, String> {
    match (a.unit, b.unit, op) {
        (None, None, '+') => Ok(Value::scalar(a.amount + b.amount)),
        (None, None, '-') => Ok(Value::scalar(a.amount - b.amount)),
        (None, None, '*') => Ok(Value::scalar(a.amount * b.amount)),
        (None, None, '/') => Ok(Value::scalar(a.amount / b.amount)),
        (Some(u), Some(v), _) if u.family() == Family::Temperature && u.compatible(v) => {
            match op {
                // A difference is a signed scalar interval, so e.g. a negative
                // difference can never be mistaken for a negative absolute K.
                '-' => Ok(Value::scalar(
                    a.convert(Unit::Kelvin)?.amount - b.convert(Unit::Kelvin)?.amount,
                )),
                '/' => Ok(Value::scalar(
                    a.convert(Unit::Kelvin)?.amount / b.convert(Unit::Kelvin)?.amount,
                )),
                '+' => Err("两个绝对温度不能相加，求平均温度请用 avg".into()),
                _ => Err("不支持绝对温度相乘".into()),
            }
        }
        (Some(u), None, _) if u.family() == Family::Temperature => match op {
            '+' => shift_temperature(a, b.amount, u),
            '-' => shift_temperature(a, -b.amount, u),
            _ => Err("绝对温度不支持直接乘除纯数字".into()),
        },
        (None, Some(u), _) if u.family() == Family::Temperature => match op {
            '+' => shift_temperature(b, a.amount, u),
            _ => Err("纯数字只能作为温差与绝对温度相加".into()),
        },
        (Some(u), None, '*') => Ok(Value {
            amount: a.amount * b.amount,
            unit: Some(u),
        }),
        (None, Some(u), '*') => Ok(Value {
            amount: a.amount * b.amount,
            unit: Some(u),
        }),
        (Some(u), None, '/') => Ok(Value {
            amount: a.amount / b.amount,
            unit: Some(u),
        }),
        (None, Some(_), '/') => Err("Division by a unit-bearing value is unsupported".into()),
        (Some(ua), Some(ub), '+' | '-') if ua.compatible(ub) => add_or_subtract(a, b, op, ua),
        (Some(u), None, '+' | '-') | (None, Some(u), '+' | '-') => {
            add_or_subtract(a, b, op, u.mixed_unit())
        }
        (Some(ua), Some(ub), '/') if ua.compatible(ub) => Ok(Value::scalar(a.base() / b.base())),
        (Some(ua), Some(ub), '/')
            if ua.family() == Family::Distance && ub.family() == Family::Time =>
        {
            let unit = match (ua, ub) {
                (Unit::Kilometer, Unit::Hour) => Unit::Kmh,
                (Unit::NauticalMile, Unit::Hour) => Unit::Knot,
                (Unit::Mile, Unit::Hour) => Unit::Mph,
                _ => Unit::Mps,
            };
            Ok(Value {
                amount: (a.base() / b.base()).scaled(BigRational::one() / unit.factor()),
                unit: Some(unit),
            })
        }
        (Some(ua), Some(ub), '*')
            if ua.family() == Family::Speed && ub.family() == Family::Time =>
        {
            speed_times_time(a, b)
        }
        (Some(ua), Some(ub), '*')
            if ua.family() == Family::Time && ub.family() == Family::Speed =>
        {
            speed_times_time(b, a)
        }
        (Some(ua), Some(ub), '/')
            if ua.family() == Family::Distance && ub.family() == Family::Speed =>
        {
            let unit = if matches!(
                (ua, ub),
                (Unit::Kilometer, Unit::Kmh)
                    | (Unit::NauticalMile, Unit::Knot)
                    | (Unit::Mile, Unit::Mph)
            ) {
                Unit::Hour
            } else {
                Unit::Second
            };
            Ok(Value {
                amount: (a.base() / b.base()).scaled(BigRational::one() / unit.factor()),
                unit: Some(unit),
            })
        }
        (Some(ua), Some(ub), '*')
            if ua.family() == Family::Distance && ub.family() == Family::Distance =>
        {
            Ok(Value {
                amount: a.base() * b.base(),
                unit: Some(Unit::SquareMeter),
            })
        }
        (Some(ua), Some(ub), '*')
            if matches!(
                (ua.family(), ub.family()),
                (Family::Distance, Family::Area) | (Family::Area, Family::Distance)
            ) =>
        {
            Ok(Value {
                amount: a.base() * b.base(),
                unit: Some(Unit::CubicMeter),
            })
        }
        (Some(ua), Some(ub), '/')
            if matches!(
                (ua.family(), ub.family()),
                (Family::Area, Family::Distance)
                    | (Family::Volume, Family::Distance | Family::Area)
            ) =>
        {
            let unit = if ua.family() == Family::Volume && ub.family() == Family::Distance {
                Unit::SquareMeter
            } else {
                Unit::Meter
            };
            Ok(Value {
                amount: a.base() / b.base(),
                unit: Some(unit),
            })
        }
        // Never discard the scale of a CNY quantity (e.g. 万元) when adding
        // an unrelated quantity. Same-currency conversions are handled above.
        (Some(ua), Some(ub), '+' | '-') if ua.is_cny() || ub.is_cny() => {
            Err("Incompatible currency addition".into())
        }
        // A plain result is only meaningful when like dimensions cancel.
        // Never silently compute on the displayed numbers of unrelated units.
        (Some(ua), Some(ub), _) => {
            let (left, right) = (ua.label_zh(), ub.label_zh());
            if ua.family() == Family::Currency
                && ub.family() == Family::Currency
                && !ua.compatible(ub)
            {
                Err(format!("{left}与{right}不能直接运算，请先统一币种"))
            } else if matches!(op, '+' | '-') {
                Err(format!("{left}与{right}的单位不兼容，不能相加减"))
            } else {
                let sign = if op == '*' { '×' } else { '÷' };
                Err(format!("暂不支持复合单位：{left} {sign} {right}"))
            }
        }
        _ => Err("Unsupported operation".into()),
    }
}

fn speed_times_time(speed: Value, time: Value) -> Result<Value, String> {
    let (su, tu) = (speed.unit.unwrap(), time.unit.unwrap());
    let unit = match (su, tu) {
        (Unit::Kmh, Unit::Hour) => Unit::Kilometer,
        (Unit::Knot, Unit::Hour) => Unit::NauticalMile,
        (Unit::Mph, Unit::Hour) => Unit::Mile,
        _ => Unit::Meter,
    };
    Ok(Value {
        amount: (speed.base() * time.base()).scaled(BigRational::one() / unit.factor()),
        unit: Some(unit),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last(src: &str) -> Value {
        match evaluate_document(src).pop().unwrap() {
            LineResult::Value(v) => v,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn precedence_and_variables() {
        assert_eq!(last("x = 2 + 3 * 4\nx * 2").amount, 28.0);
    }

    #[test]
    fn inline_math_is_an_annotation_not_an_assignment_or_amount() {
        for formula in [
            "$x$",
            "$2^3$",
            "$1+2=3$",
            "$5+6$",
            r"$\frac{1}{2}$ $E=mc^2$",
            "[公式 $x]y#$] // $a$",
            r"$\text{\$48}$",
        ] {
            assert_eq!(evaluate_document(formula), [LineResult::Blank], "{formula}");
        }
        assert_eq!(last("1+2 $E=mc^2$"), last("3"));
        assert_eq!(last("1 $x]//[#$ + 2"), last("3"));
        assert_eq!(last("@x=4\n$@x=1$\n@x+ans"), last("8"));
        assert_eq!(last("1 $x\n3+4"), last("7"));
        assert!(matches!(
            evaluate_document("1$x$2")[0],
            LineResult::Error(_)
        ));
        for code in [
            "$48 + $12",
            "$ 48 + $ 12",
            "$48 + 12 USD",
            "$48 + $12 $x^2$",
            "$48 $x$ + $12 $y$",
        ] {
            assert_eq!(last(code), last("$60"), "{code}");
        }
        assert_eq!(last("$5 + 6$"), last("$11"));
        assert_eq!(last("$48 / 2"), last("$24"));
    }
    #[test]
    fn global_names_are_distinct_from_locals_and_dollar_amounts() {
        assert_eq!(
            last("[工程甲] @税率 = 0.13\n税率=0.01\n(@税率-税率)*100").amount,
            12.0
        );
        assert_eq!(last("@rate=10000元\n---\n@rate转万元"), last("1万元"));
        assert_eq!(last("＠单价＝＄４８\n－－－\n@单价 + 48 USD"), last("$96"));
        assert_eq!(last("@_v2 = $1.5M\n---\n@_v2"), last("1500000 USD"));
        assert_eq!(last("@rate=2\n---\n@rate=@rate+1\n---\n@rate").amount, 3.);
        let lines = evaluate_document("@rate\n@rate=1\nrate\n---\n@rate=缺失\n@rate");
        for i in [0, 2, 4] {
            assert!(matches!(lines[i], LineResult::Error(_)));
        }
        assert_eq!(lines[5], LineResult::Value(last("1")));
        for invalid in ["$rate=2", "@=2", "@123=2", "@ 变量=2"] {
            assert!(matches!(
                evaluate_document(invalid)[0],
                LineResult::Error(_)
            ));
        }
    }

    #[test]
    fn only_isolated_separators_reset_locals_and_previous_aliases() {
        for text in ["---", " \t---　", "－－－"] {
            assert!(is_separator(text));
            assert_eq!(separator_title(text), Some(""));
        }
        for text in [
            "----",
            "---5",
            "[---]",
            "--- // 说明",
            "--- [项目一] // 说明",
            "--- [项目]5[米]",
            "--- [甲] [乙]",
            "--- [未闭合",
            "--- [多余]]",
            "---\n[项目]",
            "# ---",
            "6---2",
            "[章节]---",
        ] {
            assert!(!is_separator(text));
        }
        let mut vars = HashMap::new();
        evaluate_row("@甲 = 3", &mut vars);
        evaluate_row("甲 = 4", &mut vars);
        evaluate_row("[---]", &mut vars);
        assert_eq!(vars["甲"], last("4"));
        let mut replay = vars.clone();
        let boundary = evaluate_row(" --- ", &mut vars);
        assert_eq!(boundary.result, LineResult::Blank);
        assert!(boundary.steps.is_empty());
        boundary.apply(&mut replay);
        assert_eq!(replay, vars);
        assert_eq!(vars.len(), 1);
        assert_eq!(vars["@甲"], last("3"));
        for &name in PREVIOUS {
            assert!(matches!(
                evaluate_row(name, &mut vars).result,
                LineResult::Error(_)
            ));
        }
        assert_eq!(last("甲=2\n[---]\n# ---\n甲+ans").amount, 4.);
    }

    #[test]
    fn named_separator_has_one_title_and_the_same_scope_as_a_plain_marker() {
        for (line, title) in [
            ("--- [材料费]", "材料费"),
            (" \t－－－　【 乙组 2026 】 ", "乙组 2026"),
            ("--- [设备[一] #2 // 调整]", "设备[一] #2 // 调整"),
            ("--- [区间 $[0,1)$]", "区间 $[0,1)$"),
            ("--- [  ]", ""),
        ] {
            assert_eq!(separator_title(line), Some(title));
            assert!(is_separator(line));
        }
        let rows = evaluate_document("@常数=3\n局部值=4\n--- [另一项目]\n局部值\nans\n@常数");
        assert_eq!(rows[2], LineResult::Blank);
        assert!(matches!(rows[3], LineResult::Error(_)));
        assert!(matches!(rows[4], LineResult::Error(_)));
        assert_eq!(rows[5], LineResult::Value(last("3")));
        assert_eq!(last("--- [说明]5[备注]"), last("-5"));
    }
    #[test]
    fn cross_unit_addition() {
        let v = last("distance = 5 km\ndistance + 300 m");
        assert_eq!(
            v,
            Value {
                amount: 5.3.into(),
                unit: Some(Unit::Kilometer)
            }
        );
    }
    #[test]
    fn converts_weight() {
        let v = last("package = 2.5 kg\npackage as lbs");
        assert!((v.amount - 5.51156).abs() < 0.0001);
    }
    #[test]
    fn derives_speed() {
        let v = last("500 km / 2 h");
        assert_eq!(v.unit, Some(Unit::Kmh));
        assert!((v.amount - 250.0).abs() < 1e-10);
    }
    #[test]
    fn speed_conversion() {
        let v = last("speed = 500 km / 2 h\nspeed as m/s");
        assert!((v.amount - 69.4444).abs() < 0.001);
    }
    #[test]
    fn speed_times_time_is_distance() {
        assert_eq!(
            last("90 km/h * 2 h"),
            Value {
                amount: 180.0.into(),
                unit: Some(Unit::Kilometer)
            }
        );
    }
    #[test]
    fn compatible_division_is_scalar() {
        assert_eq!(last("2 hours / 30 minutes").amount, 4.0);
    }
    #[test]
    fn incompatible_addition_does_not_change_the_last_result() {
        let rows = evaluate_document("5米\n错误值 = 2 hours + 3 kg\nans\n错误值");
        assert!(matches!(rows[1], LineResult::Error(_)));
        assert_eq!(rows[2], rows[0]);
        assert!(matches!(rows[3], LineResult::Error(_)));
    }
    #[test]
    fn currency_prefix_and_cancellation() {
        assert!(
            (last("income = $5000\ntax = income * 0.3\nincome / tax").amount - (10.0 / 3.0)).abs()
                < 1e-12
        );
    }
    #[test]
    fn errors_do_not_define_variables() {
        assert!(matches!(
            evaluate_document("x = nope\nx + 1")[1],
            LineResult::Error(_)
        ));
    }
}
