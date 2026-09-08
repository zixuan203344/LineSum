use std::collections::HashMap;
use std::ops::{Add, Div, Mul, Neg, Sub};

use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Currency,
    Time,
    Distance,
    Weight,
    Speed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Usd,
    Eur,
    Sek,
    Gbp,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Kilometer,
    Meter,
    Centimeter,
    Millimeter,
    Kilogram,
    Gram,
    Milligram,
    Pound,
    Kmh,
    Mps,
    Mph,
}

impl Unit {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "$" | "USD" => Self::Usd,
            "€" | "EUR" => Self::Eur,
            "SEK" | "kr" => Self::Sek,
            "GBP" => Self::Gbp,
            "month" | "months" => Self::Month,
            "week" | "weeks" => Self::Week,
            "day" | "days" => Self::Day,
            "h" | "hr" | "hrs" | "hour" | "hours" => Self::Hour,
            "min" | "mins" | "minute" | "minutes" => Self::Minute,
            "sec" | "secs" | "second" | "seconds" => Self::Second,
            "km" | "kilometer" | "kilometers" => Self::Kilometer,
            "m" | "meter" | "meters" => Self::Meter,
            "cm" | "centimeter" | "centimeters" => Self::Centimeter,
            "mm" | "millimeter" | "millimeters" => Self::Millimeter,
            "kg" | "kilogram" | "kilograms" => Self::Kilogram,
            "g" | "gram" | "grams" => Self::Gram,
            "mg" | "milligram" | "milligrams" => Self::Milligram,
            "lb" | "lbs" | "pound" | "pounds" => Self::Pound,
            "km/h" | "km/hr" => Self::Kmh,
            "m/s" => Self::Mps,
            "mph" => Self::Mph,
            _ => return None,
        })
    }

    pub fn family(self) -> Family {
        match self {
            Self::Usd | Self::Eur | Self::Sek | Self::Gbp => Family::Currency,
            Self::Month | Self::Week | Self::Day | Self::Hour | Self::Minute | Self::Second => {
                Family::Time
            }
            Self::Kilometer | Self::Meter | Self::Centimeter | Self::Millimeter => Family::Distance,
            Self::Kilogram | Self::Gram | Self::Milligram | Self::Pound => Family::Weight,
            Self::Kmh | Self::Mps | Self::Mph => Family::Speed,
        }
    }

    fn factor(self) -> BigRational {
        let ratio = |numerator, denominator| {
            BigRational::new(BigInt::from(numerator), BigInt::from(denominator))
        };
        match self {
            Self::Usd | Self::Eur | Self::Sek | Self::Gbp => ratio(1, 1),
            Self::Month => ratio(2_592_000, 1),
            Self::Week => ratio(604_800, 1),
            Self::Day => ratio(86_400, 1),
            Self::Hour => ratio(3_600, 1),
            Self::Minute => ratio(60, 1),
            Self::Second => ratio(1, 1),
            Self::Kilometer => ratio(1_000, 1),
            Self::Meter => ratio(1, 1),
            Self::Centimeter => ratio(1, 100),
            Self::Millimeter => ratio(1, 1_000),
            Self::Kilogram => ratio(1_000, 1),
            Self::Gram => ratio(1, 1),
            Self::Milligram => ratio(1, 1_000),
            Self::Pound => ratio(45_359_237, 100_000),
            Self::Kmh => ratio(5, 18),
            Self::Mps => ratio(1, 1),
            Self::Mph => ratio(1_397, 3_125),
        }
    }

    fn compatible(self, other: Self) -> bool {
        self.family() == other.family() && (self.family() != Family::Currency || self == other)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Eur => "€",
            Self::Sek => "SEK",
            Self::Gbp => "GBP",
            Self::Month => "months",
            Self::Week => "weeks",
            Self::Day => "days",
            Self::Hour => "hours",
            Self::Minute => "minutes",
            Self::Second => "seconds",
            Self::Kilometer => "km",
            Self::Meter => "m",
            Self::Centimeter => "cm",
            Self::Millimeter => "mm",
            Self::Kilogram => "kg",
            Self::Gram => "g",
            Self::Milligram => "mg",
            Self::Pound => "lbs",
            Self::Kmh => "km/h",
            Self::Mps => "m/s",
            Self::Mph => "mph",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Number {
    Finite(BigRational),
    PositiveInfinity,
    NegativeInfinity,
    NaN,
}

impl Number {
    fn parse_decimal(source: &str) -> Result<Self, String> {
        let normalized = source.replace(',', ".");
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
    fn scalar(amount: impl Into<Number>) -> Self {
        let amount = amount.into();
        Self { amount, unit: None }
    }
    fn base(&self) -> Number {
        self.amount
            .clone()
            .scaled(self.unit.map_or_else(BigRational::one, Unit::factor))
    }

    fn convert(self, target: Unit) -> Result<Self, String> {
        let source = self
            .unit
            .ok_or_else(|| "Cannot convert a unitless value".to_owned())?;
        if !source.compatible(target) {
            return Err(format!(
                "Cannot convert {} to {}",
                source.label(),
                target.label()
            ));
        }
        Ok(Self {
            amount: self.base().scaled(BigRational::one() / target.factor()),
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

pub fn evaluate_document(source: &str) -> Vec<LineResult> {
    let mut vars = HashMap::new();
    source
        .split('\n')
        .map(|line| {
            let result = evaluate_line(line, &mut vars);
            if let LineResult::Value(value) = &result {
                // `ans` and `prev` always mean the nearest successful result
                // above the current line. Blank, comment, and error rows do not
                // produce a result, so they leave these aliases unchanged.
                vars.insert("ans".to_owned(), value.clone());
                vars.insert("prev".to_owned(), value.clone());
            }
            result
        })
        .collect()
}

fn evaluate_line(line: &str, vars: &mut HashMap<String, Value>) -> LineResult {
    let code = line.split('#').next().unwrap_or("").trim();
    if code.is_empty() {
        return LineResult::Blank;
    }
    let tokens = match lex(code) {
        Ok(t) => t,
        Err(e) => return LineResult::Error(e),
    };
    let mut parser = Parser {
        tokens,
        pos: 0,
        vars,
    };
    match parser.parse_line() {
        Ok((name, value)) => {
            if let Some(name) = name {
                vars.insert(name, value.clone());
            }
            LineResult::Value(value)
        }
        Err(e) => LineResult::Error(e),
    }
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

fn format_rational(value: &BigRational, precision: usize) -> String {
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
    LParen,
    RParen,
    Eq,
    As,
    Sqrt,
}

fn lex(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let token = match chars[i] {
            '+' => {
                i += 1;
                Token::Plus
            }
            '-' => {
                i += 1;
                Token::Minus
            }
            '*' => {
                i += 1;
                Token::Star
            }
            '/' => {
                i += 1;
                Token::Slash
            }
            '^' => {
                i += 1;
                Token::Caret
            }
            '(' => {
                i += 1;
                Token::LParen
            }
            ')' => {
                i += 1;
                Token::RParen
            }
            '=' => {
                i += 1;
                Token::Eq
            }
            '$' | '€' => {
                let s = chars[i].to_string();
                i += 1;
                Token::Unit(Unit::parse(&s).unwrap(), s)
            }
            c if c.is_ascii_digit() || matches!(c, '.' | ',') => {
                let start = i;
                let mut decimal_points = 0;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | ','))
                {
                    if matches!(chars[i], '.' | ',') {
                        decimal_points += 1;
                    }
                    i += 1;
                }
                if decimal_points > 1 {
                    return Err("Invalid number".into());
                }
                let s: String = chars[start..i].iter().collect();
                Token::Number(Number::parse_decimal(&s)?)
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                // Speed units include a slash inside the token.
                if i < chars.len() && chars[i] == '/' {
                    let slash = i;
                    i += 1;
                    while i < chars.len() && chars[i].is_alphabetic() {
                        i += 1;
                    }
                    let whole: String = chars[start..i].iter().collect();
                    if let Some(unit) = Unit::parse(&whole) {
                        out.push(Token::Unit(unit, whole));
                        continue;
                    }
                    i = slash;
                }
                let s: String = chars[start..i].iter().collect();
                if s == "as" {
                    Token::As
                } else if s == "sqrt" {
                    Token::Sqrt
                } else if let Some(factor) = magnitude_factor(&s) {
                    Token::Magnitude(factor)
                } else if let Some(unit) = Unit::parse(&s) {
                    Token::Unit(unit, s)
                } else {
                    Token::Ident(s)
                }
            }
            c => return Err(format!("Unexpected token '{c}'")),
        };
        out.push(token);
    }
    Ok(out)
}

fn magnitude_factor(suffix: &str) -> Option<u64> {
    Some(match suffix {
        "k" => 1_000,
        "M" => 1_000_000,
        "B" => 1_000_000_000,
        "T" => 1_000_000_000_000,
        _ => return None,
    })
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    vars: &'a HashMap<String, Value>,
}

impl Parser<'_> {
    fn parse_line(&mut self) -> Result<(Option<String>, Value), String> {
        let assignment = match (self.tokens.first(), self.tokens.get(1)) {
            (Some(Token::Ident(name)), Some(Token::Eq)) => {
                let n = name.clone();
                self.pos = 2;
                Some(n)
            }
            (Some(Token::Unit(_, name)), Some(Token::Eq)) => {
                let n = name.clone();
                self.pos = 2;
                Some(n)
            }
            _ => None,
        };
        let mut value = self.expr()?;
        if self.take(|t| matches!(t, Token::As)) {
            let target = match self.next() {
                Some(Token::Unit(u, _)) => u,
                Some(_) => return Err("Unknown target unit after 'as'".into()),
                None => return Err("Missing target unit after 'as'".into()),
            };
            value = value.convert(target)?;
        }
        if self.pos != self.tokens.len() {
            return Err("Unexpected token".into());
        }
        Ok((assignment, value))
    }

    fn expr(&mut self) -> Result<Value, String> {
        let mut left = self.term()?;
        loop {
            if self.take(|t| matches!(t, Token::Plus)) {
                left = arithmetic(left, self.term()?, '+')?;
            } else if self.take(|t| matches!(t, Token::Minus)) {
                left = arithmetic(left, self.term()?, '-')?;
            } else {
                return Ok(left);
            }
        }
    }

    fn term(&mut self) -> Result<Value, String> {
        let mut left = self.unary()?;
        loop {
            if self.take(|t| matches!(t, Token::Star)) {
                left = arithmetic(left, self.unary()?, '*')?;
            } else if self.take(|t| matches!(t, Token::Slash)) {
                left = arithmetic(left, self.unary()?, '/')?;
            } else {
                return Ok(left);
            }
        }
    }

    fn unary(&mut self) -> Result<Value, String> {
        if self.take(|t| matches!(t, Token::Plus)) {
            return self.unary();
        }
        if self.take(|t| matches!(t, Token::Minus)) {
            let mut v = self.unary()?;
            v.amount = -v.amount;
            return Ok(v);
        }
        self.power()
    }

    fn power(&mut self) -> Result<Value, String> {
        let base = self.primary()?;
        if self.take(|t| matches!(t, Token::Caret)) {
            // Parsing the exponent as a unary expression makes powers
            // right-associative and permits a signed exponent: 2^-3.
            power(base, self.unary()?)
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<Value, String> {
        let prefix = if matches!(self.peek(), Some(Token::Unit(Unit::Usd | Unit::Eur, _))) {
            self.next()
        } else {
            None
        };
        let mut value = match (prefix, self.next()) {
            (Some(Token::Unit(unit, _)), Some(Token::Number(n))) => Value {
                amount: n,
                unit: Some(unit),
            },
            (Some(_), _) => return Err("Missing value after currency symbol".into()),
            (None, Some(Token::Number(n))) => Value::scalar(n),
            (None, Some(Token::Sqrt)) => {
                if !self.take(|t| matches!(t, Token::LParen)) {
                    return Err("Expected '(' after sqrt".into());
                }
                if matches!(self.peek(), Some(Token::RParen)) {
                    return Err("Missing value inside sqrt".into());
                }
                let v = self.expr()?;
                if !self.take(|t| matches!(t, Token::RParen)) {
                    return Err("Missing closing parenthesis".into());
                }
                square_root(v)?
            }
            (None, Some(Token::Ident(name))) => self
                .vars
                .get(&name)
                .cloned()
                .ok_or_else(|| format!("Unknown variable: {name}"))?,
            (None, Some(Token::Unit(_, name))) => self
                .vars
                .get(&name)
                .cloned()
                .ok_or_else(|| format!("Unknown variable: {name}"))?,
            (None, Some(Token::LParen)) => {
                let v = self.expr()?;
                if !self.take(|t| matches!(t, Token::RParen)) {
                    return Err("Missing closing parenthesis".into());
                }
                v
            }
            (None, Some(_)) => return Err("Expected a value".into()),
            (None, None) => return Err("Incomplete expression".into()),
        };
        if let Some(Token::Magnitude(factor)) = self.peek().cloned() {
            self.pos += 1;
            value.amount = value
                .amount
                .scaled(BigRational::from_integer(BigInt::from(factor)));
        }
        if value.unit.is_none()
            && let Some(Token::Unit(unit, _)) = self.peek().cloned()
        {
            self.pos += 1;
            value.unit = Some(unit);
        }
        Ok(value)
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

const MAX_EXPONENT: i32 = 10_000;
const SQRT_DECIMAL_PLACES: u32 = 32;

fn power(base: Value, exponent: Value) -> Result<Value, String> {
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
        Number::Finite(value) => Number::Finite(value.pow(exponent)),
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

fn arithmetic(a: Value, b: Value, op: char) -> Result<Value, String> {
    match (a.unit, b.unit, op) {
        (None, None, '+') => Ok(Value::scalar(a.amount + b.amount)),
        (None, None, '-') => Ok(Value::scalar(a.amount - b.amount)),
        (None, None, '*') => Ok(Value::scalar(a.amount * b.amount)),
        (None, None, '/') => Ok(Value::scalar(a.amount / b.amount)),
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
        (Some(ua), Some(ub), '+' | '-') if ua.compatible(ub) => {
            let converted = b.base().scaled(BigRational::one() / ua.factor());
            Ok(Value {
                amount: if op == '+' {
                    a.amount + converted
                } else {
                    a.amount - converted
                },
                unit: Some(ua),
            })
        }
        (Some(ua), Some(ub), '/') if ua.compatible(ub) => Ok(Value::scalar(a.base() / b.base())),
        (Some(ua), Some(ub), '/')
            if ua.family() == Family::Distance && ub.family() == Family::Time =>
        {
            let unit = if ua == Unit::Kilometer && ub == Unit::Hour {
                Unit::Kmh
            } else {
                Unit::Mps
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
            let unit = if ua == Unit::Kilometer && ub == Unit::Kmh {
                Unit::Hour
            } else {
                Unit::Second
            };
            Ok(Value {
                amount: (a.base() / b.base()).scaled(BigRational::one() / unit.factor()),
                unit: Some(unit),
            })
        }
        (Some(_), Some(_), '+') => Ok(Value::scalar(a.amount + b.amount)),
        (Some(_), Some(_), '-') => Ok(Value::scalar(a.amount - b.amount)),
        (Some(_), Some(_), '*') => Ok(Value::scalar(a.amount * b.amount)),
        (Some(_), Some(_), '/') => Ok(Value::scalar(a.amount / b.amount)),
        (Some(_), None, '+') => Ok(Value::scalar(a.amount + b.amount)),
        (Some(_), None, '-') => Ok(Value::scalar(a.amount - b.amount)),
        (None, Some(_), '+') => Ok(Value::scalar(a.amount + b.amount)),
        (None, Some(_), '-') => Ok(Value::scalar(a.amount - b.amount)),
        _ => Err("Unsupported operation".into()),
    }
}

fn speed_times_time(speed: Value, time: Value) -> Result<Value, String> {
    let (su, tu) = (speed.unit.unwrap(), time.unit.unwrap());
    let unit = if su == Unit::Kmh && tu == Unit::Hour {
        Unit::Kilometer
    } else {
        Unit::Meter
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
    fn mixed_units_fall_back() {
        assert_eq!(last("2 hours + 3 kg"), Value::scalar(5.0));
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
