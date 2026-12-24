//! Number bases are presentation choices. A saved decimal expression must not
//! change value when the display switches to hexadecimal.
use crate::engine::{Number, Value, format_value};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Radix {
    Binary = 2,
    Octal = 8,
    #[default]
    Decimal = 10,
    Hex = 16,
}

pub const CATALOG: &[(&str, &str, &str)] = &[
    ("hex", "十六进制", "hex(255)"),
    ("dec", "十进制", "dec(0xFF)"),
    ("oct", "八进制", "oct(64)"),
    ("bin", "二进制", "bin(42)"),
    ("base", "进制", "base(255;16)"),
];

pub fn functions() -> impl Iterator<Item = &'static str> {
    CATALOG.iter().flat_map(|&(en, zh, _)| [en, zh])
}

impl Radix {
    pub const ALL: [Self; 4] = [Self::Decimal, Self::Hex, Self::Octal, Self::Binary];
    pub fn name(self) -> &'static str {
        match self {
            Self::Binary => "二进制",
            Self::Octal => "八进制",
            Self::Decimal => "十进制",
            Self::Hex => "十六进制",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Self::Binary => "BIN",
            Self::Octal => "OCT",
            Self::Decimal => "DEC",
            Self::Hex => "HEX",
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|r| word == r.name() || word.eq_ignore_ascii_case(r.short()))
    }
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Binary => "0b",
            Self::Octal => "0o",
            Self::Decimal => "0d",
            Self::Hex => "0x",
        }
    }

    pub fn from_prefix(c: char) -> Option<Self> {
        match c.to_ascii_lowercase() {
            'b' => Some(Self::Binary),
            'o' => Some(Self::Octal),
            'd' => Some(Self::Decimal),
            'x' => Some(Self::Hex),
            _ => None,
        }
    }

    pub fn parse_digits(self, digits: &str) -> Result<Number, String> {
        let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let mut raw = whole.to_owned();
        raw.push_str(frac);
        if raw.is_empty() || !raw.chars().all(|c| c.is_digit(self as u32)) {
            return Err(format!("无效的{}数字", self.name()));
        }
        let n = BigInt::parse_bytes(raw.as_bytes(), self as u32).unwrap();
        let d = BigInt::from(self as u32).pow(frac.len() as u32);
        Ok(Number::Finite(BigRational::new(n, d)))
    }

    pub fn format(self, value: &Value, precision: usize, unit_alias: Option<&str>) -> String {
        let mut text = match &value.amount {
            Number::Finite(number) if self != Self::Decimal => {
                self.format_digits(number, precision)
            }
            n => format_value(Value::scalar(n.clone()), precision),
        };
        if let Some(unit) = value.unit {
            text.push(' ');
            text.push_str(unit_alias.unwrap_or_else(|| unit.label_zh()));
        }
        text
    }

    // Round at the last visible digit in the requested base, not in decimal.
    fn format_digits(self, number: &BigRational, precision: usize) -> String {
        let base = self as u32;
        let scale = BigInt::from(base).pow(precision as u32);
        let rounded = (number.abs() * scale).round().to_integer();
        let mut digits = rounded.to_str_radix(base).to_ascii_uppercase();
        if precision > 0 {
            if digits.len() <= precision {
                digits.insert_str(0, &"0".repeat(precision + 1 - digits.len()));
            }
            digits.insert(digits.len() - precision, '.');
            digits.truncate(digits.trim_end_matches('0').trim_end_matches('.').len());
        }
        let sign = if number.is_negative() && !rounded.is_zero() {
            "-"
        } else {
            ""
        };
        format!("{sign}{}{digits}", self.prefix())
    }
}

pub fn apply(name: &str, mut args: Vec<Value>) -> Result<(Value, Radix), String> {
    let radix = if matches!(name, "base" | "进制") {
        if args.len() != 2 {
            return Err("用法：base(数值;进制)".into());
        }
        let target = args.pop().unwrap();
        let base = match target {
            Value {
                unit: None,
                amount: Number::Finite(n),
            } if n.is_integer() => n.to_integer().to_u32(),
            _ => None,
        };
        Radix::ALL
            .into_iter()
            .find(|r| Some(*r as u32) == base)
            .ok_or_else(|| "进制必须为 2、8、10 或 16".to_string())?
    } else {
        Radix::named(name).ok_or_else(|| "未知进制".to_owned())?
    };
    if args.len() != 1 {
        return Err(format!("{name} 需要一个参数"));
    }
    Ok((args.pop().unwrap(), radix))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_roundtrips() {
        for (base, digits) in [
            (Radix::Binary, "101.101"),
            (Radix::Octal, "17.04"),
            (Radix::Hex, "ABCDEF1234567890ABCDEF.AB"),
        ] {
            let v = Value::scalar(base.parse_digits(digits).unwrap());
            assert_eq!(
                base.format(&v, 8, None),
                format!("{}{digits}", base.prefix())
            );
        }
        assert_eq!(
            Radix::Hex.format(&Value::scalar(-15.99999), 2, None),
            "-0x10"
        );
    }
}
