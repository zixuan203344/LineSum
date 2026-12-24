//! Scientific functions. Statistics and ordinary arithmetic stay rational;
//! only transcendental functions and non-exact roots use floating point.
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};

use crate::engine::{Number, Value, power};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Angle {
    #[default]
    Degrees,
    Radians,
}

// Keep evaluator aliases, autocomplete, arities and the function picker in sync.
macro_rules! functions {
    ($($name:literal, $zh:literal, $args:literal $(, $alias:literal)*;)+) => {
        pub const FUNCTIONS: &[&str] = &[$($name, $zh, $($alias,)*)+];
        pub const CATALOG: &[(&str, &str, &str)] = &[
            $(($name, $zh, concat!($name, "(", $args, ")")),)+
        ];
        fn canonical(name: &str) -> Option<&'static str> {
            match name {
                $($name | $zh $(| $alias)* => Some($name),)+
                _ => None,
            }
        }
    }
}

functions! {
    "sin", "正弦", "30";
    "cos", "余弦", "60";
    "tan", "正切", "45";
    "cot", "余切", "45";
    "sec", "正割", "60";
    "csc", "余割", "30";
    "asin", "反正弦", "0.5", "arcsin";
    "acos", "反余弦", "0.5", "arccos";
    "atan", "反正切", "1", "arctan";
    "atan2", "方位角", "1;-1";
    "sinh", "双曲正弦", "1";
    "cosh", "双曲余弦", "1";
    "tanh", "双曲正切", "1";
    "asinh", "反双曲正弦", "1";
    "acosh", "反双曲余弦", "2";
    "atanh", "反双曲正切", "0.5";
    "deg", "弧度转角度", "1", "degrees";
    "rad", "角度转弧度", "180", "radians";
    "ln", "自然对数", "2";
    "log", "对数", "8;2";
    "log10", "常用对数", "100", "lg";
    "log2", "二进制对数", "8";
    "exp", "指数", "1";
    "pow", "幂", "2;10", "power";
    "cbrt", "立方根", "-27";
    "hypot", "斜边", "3;4";
    "sign", "符号", "-3", "sgn";
    "trunc", "截断", "-3.5";
    "frac", "小数部分", "3.5";
    "fact", "阶乘", "6", "factorial";
    "mod", "取模", "17;5", "取余";
    "gcd", "最大公约数", "12;18";
    "lcm", "最小公倍数", "12;18";
    "min", "最小值", "5;2;9";
    "max", "最大值", "5;2;9";
    "sum", "求和", "5;2;9";
    "avg", "平均值", "5;2;9", "mean", "average";
}

pub fn accepts_multiple(name: &str) -> bool {
    matches!(
        canonical(name),
        Some(
            "min"
                | "max"
                | "sum"
                | "avg"
                | "pow"
                | "mod"
                | "atan2"
                | "hypot"
                | "log"
                | "gcd"
                | "lcm"
        )
    )
}

fn finite(value: Value) -> Result<BigRational, String> {
    match value.amount {
        Number::Finite(n) => Ok(n),
        _ => Err("函数需要有限数值".into()),
    }
}

fn scalar(n: BigRational) -> Value {
    Value::scalar(Number::Finite(n))
}

fn float(n: &BigRational) -> Result<f64, String> {
    n.to_f64()
        .filter(|x| x.is_finite() && (*x != 0.0 || n.is_zero()))
        .ok_or_else(|| "数值超出科学函数的计算范围".into())
}

fn approximate(result: f64) -> Result<Value, String> {
    if result.is_finite() {
        Ok(Value::scalar(result))
    } else {
        Err("函数参数超出定义域或计算结果溢出".into())
    }
}

// Compute in the first explicit unit. With bare arguments use the same
// base-unit convention as + and -, regardless of argument order.
fn aggregate(name: &str, args: Vec<Value>) -> Result<Value, String> {
    let count = args.len();
    let unit = args.iter().find_map(|v| v.unit).map(|u| {
        if args.iter().any(|v| v.unit.is_none()) {
            u.mixed_unit()
        } else {
            u
        }
    });
    if name == "sum" && unit.is_some_and(|u| u.family() == crate::engine::Family::Temperature) {
        // Use the same interval rules as ordinary addition and document totals.
        let mut values = args.into_iter();
        let first = values.next().ok_or("至少需要一个参数")?;
        return values.try_fold(first, |a, b| crate::engine::arithmetic(a, b, '+'));
    }
    let mut values = args.into_iter().map(|value| {
        finite(if let Some(target) = unit {
            value
                .convert_or_base(target)
                .map_err(|_| "统计函数的参数必须具有兼容的单位")?
        } else {
            value
        })
    });
    let mut result = values.next().ok_or("至少需要一个参数")??;
    for value in values {
        let next = value?;
        result = match name {
            "min" => result.min(next),
            "max" => result.max(next),
            _ => result + next,
        };
    }
    if name == "avg" {
        result /= BigInt::from(count);
    }
    Ok(Value {
        amount: Number::Finite(result),
        unit,
    })
}

fn integer(n: BigRational) -> Result<BigInt, String> {
    if n.is_integer() {
        Ok(n.to_integer())
    } else {
        Err("此函数只接受整数".into())
    }
}

fn gcd(mut a: BigInt, mut b: BigInt) -> BigInt {
    while !b.is_zero() {
        let r = a % &b;
        a = b;
        b = r;
    }
    a
}

fn common(name: &str, args: Vec<Value>) -> Result<Value, String> {
    let mut acc = if name == "gcd" {
        BigInt::zero()
    } else {
        BigInt::one()
    };
    for arg in args {
        let n = integer(finite(arg)?)?.abs();
        if n.bits() > 8192 {
            return Err("公约数与公倍数的参数过大".into());
        }
        acc = if name == "gcd" {
            gcd(acc, n)
        } else if n.is_zero() || acc.is_zero() {
            BigInt::zero()
        } else {
            let divisor = gcd(acc.clone(), n.clone());
            (acc / divisor) * n
        };
        if acc.bits() > 65_536 {
            return Err("最小公倍数过大".into());
        }
    }
    Ok(scalar(BigRational::from_integer(acc)))
}

fn from_radians(value: f64, angle: Angle) -> f64 {
    if angle == Angle::Radians {
        return value;
    }
    let degrees = value.to_degrees();
    // For example asin(1/2) should give 30, not 30.000000000000004.
    if (degrees - degrees.round()).abs() <= degrees.abs() * f64::EPSILON * 2.0 {
        degrees.round()
    } else {
        degrees
    }
}

fn circular(name: &str, input: &BigRational, angle: Angle) -> Result<Value, String> {
    let radians = match angle {
        // Reduce before converting to f64, even for large whole revolutions.
        Angle::Degrees => float(&(input % BigRational::from_integer(360.into())))?.to_radians(),
        Angle::Radians => float(input)?,
    };
    // Exact axes avoid finite-looking answers at poles such as tan(90).
    let quarters = radians / std::f64::consts::FRAC_PI_2;
    let (sin, cos) = if quarters.fract() == 0.0 && quarters.abs() < 1e12 {
        [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][(quarters as i64).rem_euclid(4) as usize]
    } else {
        radians.sin_cos()
    };
    let result = match name {
        "sin" => sin,
        "cos" => cos,
        "tan" => sin / cos,
        "cot" => cos / sin,
        "sec" => 1.0 / cos,
        "csc" => 1.0 / sin,
        _ => unreachable!(),
    };
    if !result.is_finite() {
        return Err("该角度下三角函数无定义".into());
    }
    // Remove the last-bit residual on common rational results (e.g. sin 30°).
    let half = (result * 2.0).round() / 2.0;
    approximate(
        if (result - half).abs() <= result.abs() * 3.0 * f64::EPSILON {
            half
        } else {
            result
        },
    )
}

fn binary(name: &str, x: BigRational, y: BigRational, angle: Angle) -> Result<Value, String> {
    match name {
        "mod" => {
            if y.is_zero() {
                return Err("取模的除数不能为零".into());
            }
            // Spreadsheet convention: the remainder has the divisor's sign.
            let q = (&x / &y).floor();
            Ok(scalar(x - q * y))
        }
        "pow" if y.is_integer() => {
            if x.is_zero() && y.is_negative() {
                return Err("零不能取负次幂".into());
            }
            // Don't let nested powers freeze the editor before the exponent
            // check in the ordinary power operator can run.
            let bits = x.numer().bits().max(x.denom().bits());
            if bits.saturating_mul(y.numer().abs().to_u64().unwrap_or(u64::MAX)) > 131_072 {
                return Err("幂的结果过大".into());
            }
            power(scalar(x), scalar(y))
        }
        "pow" => {
            let result = float(&x)?.powf(float(&y)?);
            if result == 0.0 && !x.is_zero() {
                return Err("幂的结果小于浮点计算范围".into());
            }
            approximate(result)
        }
        "atan2" => {
            if x.is_zero() && y.is_zero() {
                return Err("原点的方位角无定义".into());
            }
            approximate(from_radians(float(&x)?.atan2(float(&y)?), angle))
        }
        "hypot" => approximate(float(&x)?.hypot(float(&y)?)),
        "log" => {
            if !x.is_positive() || !y.is_positive() || y.is_one() {
                return Err("对数的真数和底数必须为正，底数不能为 1".into());
            }
            approximate(float(&x)?.log(float(&y)?))
        }
        _ => unreachable!(),
    }
}

fn unary(name: &str, x: BigRational, angle: Angle) -> Result<Value, String> {
    match name {
        "fact" => {
            let n = integer(x)?
                .to_u32()
                .filter(|&n| n <= 5000)
                .ok_or("阶乘只支持 0 到 5000 的整数")?;
            let product = (2..=n).fold(BigInt::one(), |a, b| a * b);
            return Ok(scalar(BigRational::from_integer(product)));
        }
        "sign" => return Ok(scalar(x.signum())),
        "trunc" => return Ok(scalar(x.trunc())),
        "frac" => return Ok(scalar(x.fract())),
        "cbrt" => {
            let top = x.numer().cbrt();
            let bottom = x.denom().cbrt();
            if top.pow(3) == *x.numer() && bottom.pow(3) == *x.denom() {
                return Ok(scalar(BigRational::new(top, bottom)));
            }
        }
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" => return circular(name, &x, angle),
        "acos" | "asin" if x.abs() > BigRational::one() => {
            return Err("反正弦、反余弦的参数须在 -1 到 1 之间".into());
        }
        "acosh" if x < BigRational::one() => return Err("反双曲余弦的参数不能小于 1".into()),
        "atanh" if x.abs() >= BigRational::one() => {
            return Err("反双曲正切的参数须大于 -1 且小于 1".into());
        }
        "ln" | "log" | "log10" | "log2" if !x.is_positive() => {
            return Err("对数的真数必须为正".into());
        }
        _ => (),
    }
    let x = float(&x)?;
    approximate(match name {
        "asin" => from_radians(x.asin(), angle),
        "acos" => from_radians(x.acos(), angle),
        "atan" => from_radians(x.atan(), angle),
        "deg" => from_radians(x, Angle::Degrees),
        "rad" => x.to_radians(),
        "sinh" => x.sinh(),
        "cosh" => x.cosh(),
        "tanh" => x.tanh(),
        "asinh" => x.asinh(),
        "acosh" => x.acosh(),
        "atanh" => x.atanh(),
        "ln" => x.ln(),
        "log" | "log10" => x.log10(),
        "log2" => x.log2(),
        "exp" => {
            let result = x.exp();
            if result == 0.0 {
                return Err("指数函数的结果小于浮点计算范围".into());
            }
            result
        }
        "cbrt" => x.cbrt(),
        _ => unreachable!(),
    })
}

pub fn apply(name: &str, args: Vec<Value>, angle: Angle) -> Result<Value, String> {
    let name = canonical(name).ok_or_else(|| format!("未知函数：{name}"))?;
    if args.len() > 1024 {
        return Err("单次调用最多支持 1024 个参数".into());
    }
    if matches!(name, "min" | "max" | "sum" | "avg") {
        return aggregate(name, args);
    }
    if args.iter().any(|v| v.unit.is_some()) {
        return Err(format!("{name} 需要无单位数值"));
    }
    if matches!(name, "gcd" | "lcm") {
        if args.len() < 2 {
            return Err(format!("{name} 至少需要两个整数，用分号分隔"));
        }
        return common(name, args);
    }
    let count = args.len();
    let two = matches!(name, "pow" | "mod" | "atan2" | "hypot") || (name == "log" && count == 2);
    if two && count != 2 {
        return Err(format!("{name} 需要两个参数，用分号分隔"));
    }
    if !two && count != 1 {
        return Err(format!("{name} 需要一个参数"));
    }
    let mut values = args.into_iter();
    let x = finite(values.next().unwrap())?;
    if let Some(y) = values.next() {
        binary(name, x, finite(y)?, angle)
    } else {
        unary(name, x, angle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{LineResult, Unit, evaluate_row_with_angle};
    use std::f64::consts::FRAC_PI_2;

    fn run(name: &str, values: &[f64], angle: Angle) -> Result<Value, String> {
        apply(
            name,
            values.iter().copied().map(Value::scalar).collect(),
            angle,
        )
    }

    #[test]
    fn aliases_and_examples_are_valid_in_both_modes() {
        for &(name, zh, example) in CATALOG {
            assert_eq!(canonical(zh), Some(name));
            assert!(FUNCTIONS.contains(&zh));
            assert_eq!(accepts_multiple(zh), example.contains(';'));
            for angle in [Angle::Degrees, Angle::Radians] {
                let eval = |line: &str| {
                    evaluate_row_with_angle(line, &mut Default::default(), angle).result
                };
                let expected = eval(example);
                assert!(
                    matches!(expected, LineResult::Value(_)),
                    "{example}: {expected:?}"
                );
                let localized = example.replacen(name, zh, 1).replace(';', "，");
                assert_eq!(eval(&localized), expected, "{localized}");
            }
        }
    }

    #[test]
    fn degrees_radians_and_axes() {
        assert_eq!(run("sin", &[30.], Angle::Degrees).unwrap().amount, 0.5);
        assert_eq!(run("余弦", &[270.], Angle::Degrees).unwrap().amount, 0.);
        assert_eq!(run("tan", &[-45.], Angle::Degrees).unwrap().amount, -1.);
        assert_eq!(
            run("atan2", &[1., -1.], Angle::Degrees).unwrap().amount,
            135.
        );
        assert_eq!(
            run("asin", &[1.], Angle::Radians).unwrap().amount,
            FRAC_PI_2
        );
        assert_eq!(run("sin", &[FRAC_PI_2], Angle::Radians).unwrap().amount, 1.);
        assert_eq!(
            run("rad", &[90.], Angle::Radians).unwrap().amount,
            FRAC_PI_2
        );
        assert_eq!(
            run("deg", &[FRAC_PI_2], Angle::Degrees).unwrap().amount,
            90.
        );
        assert!(run("tan", &[FRAC_PI_2], Angle::Radians).is_err());
    }

    #[test]
    fn rational_results_are_not_rounded() {
        let ratio = BigRational::new((-2).into(), 3.into());
        let cube = scalar(ratio.pow(3));
        assert_eq!(
            apply("立方根", vec![cube], Angle::Degrees).unwrap(),
            scalar(ratio)
        );
        assert_eq!(run("阶乘", &[0.], Angle::Degrees).unwrap().amount, 1.);
        let exact = BigInt::from(3).pow(70);
        assert_eq!(
            run("幂", &[3., 70.], Angle::Degrees).unwrap(),
            scalar(BigRational::from_integer(exact))
        );
        assert_eq!(run("mod", &[-1.5, 1.], Angle::Degrees).unwrap().amount, 0.5);
        assert_eq!(
            run("gcd", &[-12., 18., 81.], Angle::Degrees)
                .unwrap()
                .amount,
            3.
        );
        assert_eq!(
            run("lcm", &[9., 6., 10.], Angle::Degrees).unwrap().amount,
            90.
        );
        assert_eq!(run("lcm", &[0., 0.], Angle::Degrees).unwrap().amount, 0.);
    }

    #[test]
    fn aggregate_converts_to_first_unit() {
        let km = Value {
            amount: 1.0.into(),
            unit: Some(Unit::Kilometer),
        };
        let m = Value {
            amount: 200.0.into(),
            unit: Some(Unit::Meter),
        };
        let args = vec![km.clone(), m];
        let mean = apply("平均值", args.clone(), Angle::Degrees).unwrap();
        assert_eq!(mean.unit, Some(Unit::Kilometer));
        assert_eq!(mean.amount, 0.6);
        assert_eq!(apply("min", args, Angle::Degrees).unwrap().amount, 0.2);
        let sum = apply("sum", vec![km.clone(), Value::scalar(3.)], Angle::Degrees).unwrap();
        assert_eq!(sum.unit, Some(Unit::Kilometer));
        assert_eq!(sum.amount, 1.003);
        assert!(apply("cos", vec![km], Angle::Degrees).is_err());
    }

    #[test]
    fn domain_errors_and_limits() {
        for (name, params) in [
            ("asin", &[1.1] as &[f64]),
            ("acos", &[-1.1]),
            ("atan2", &[0., 0.]),
            ("tan", &[90.]),
            ("cot", &[180.]),
            ("sec", &[270.]),
            ("ln", &[0.]),
            ("atanh", &[1.]),
            ("acosh", &[0.]),
            ("log", &[8., 1.]),
            ("mod", &[1., 0.]),
            ("fact", &[-1.]),
            ("fact", &[2.5]),
            ("fact", &[5001.]),
            ("gcd", &[0.2, 2.]),
            ("pow", &[2.]),
            ("sin", &[]),
            ("cos", &[0., 1.]),
            ("exp", &[2000.]),
        ] {
            assert!(
                run(name, params, Angle::Degrees).is_err(),
                "{name} {params:?}"
            );
        }
    }
}
