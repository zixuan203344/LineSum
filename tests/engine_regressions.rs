use linesum::engine::{LineResult, Number, evaluate_document, split_conversion};

#[test]
fn compact_conversion_after_a_name_containing_a_conversion_marker() {
    for (src, expected) in [
        ("换算距离=1公里\n换算距离转米", "1000米"),
        ("@周转资金=3万元\n---\n@周转资金转元", "30000元"),
        ("转换温度=0℃\n转换温度转换为华氏度", "32℉"),
        ("换算值=1852米\n换算值换算成nautical mile", "1海里"),
    ] {
        let result = evaluate_document(src).pop().unwrap();
        assert!(matches!(result, LineResult::Value(_)), "{src}: {result:?}");
        assert_eq!(result, evaluate_document(expected)[0], "{src}");
    }
    assert_eq!(split_conversion("周转率"), None);
    assert_eq!(split_conversion("角度转弧度"), None);
    assert_eq!(split_conversion("周转率转"), Some(("周转率", "转", "")));
}

#[test]
fn repeated_division_by_zero_preserves_infinity_sign() {
    for (src, expected) in [
        ("1/0/0", Number::PositiveInfinity),
        ("-1/0/0", Number::NegativeInfinity),
        ("1公里/0/0转米", Number::PositiveInfinity),
        ("(1/0)/(-2)", Number::NegativeInfinity),
        ("0/0/0", Number::NaN),
        ("(1/0)/(1/0)", Number::NaN),
    ] {
        let LineResult::Value(v) = evaluate_document(src).pop().unwrap() else {
            panic!("{src}");
        };
        assert_eq!(v.amount, expected, "{src}");
    }
}

#[test]
fn nested_power_growth_is_bounded_for_both_sides_of_a_fraction() {
    for src in ["(2^1000)^200", "(2^-1000)^200", "(2^1000)^-200"] {
        let rows = evaluate_document(&format!("7\nx={src}\nans\nx"));
        assert!(matches!(&rows[1], LineResult::Error(e) if e.contains("过大")));
        assert_eq!(rows[2], rows[0]);
        assert!(matches!(rows[3], LineResult::Error(_)));
    }
    for (src, expected) in [
        ("(2^1000)^2/2^1999", "2"),
        ("0.5^-3", "8"),
        ("0^10000", "0"),
        ("0^-1", "1/0"),
        ("0^0", "1"),
        ("1^-10000", "1"),
        ("(-1)^9999", "-1"),
    ] {
        assert_eq!(evaluate_document(src), evaluate_document(expected), "{src}");
    }
}
