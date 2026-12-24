use linesum::engine::{LineResult, Value, evaluate_document, evaluate_row};

fn value(source: &str) -> Value {
    match evaluate_document(source).pop().unwrap() {
        LineResult::Value(v) => v,
        result => panic!("{source}: {result:?}"),
    }
}

// Compare the rational values, not rounded labels or floating point output.
fn check(cases: &[(&str, &str)]) {
    for &(expr, expected) in cases {
        assert_eq!(value(expr), value(expected), "{expr}");
    }
}

#[test]
fn signed_rates_and_relative_adjustments() {
    check(&[
        ("13%", "0.13"),
        ("－０．１２５％", "-0.00125"),
        ("100+10%", "110"),
        ("100-10%", "90"),
        ("100+(-10%)", "90"),
        ("100--10%", "110"),
        ("100+10%+5%", "115.5"),
        ("100+10%-10%", "99"),
        ("100+((10%))", "110"),
        ("100+(10+5)%", "115"),
        ("10%+5%", "0.15"),
        ("100+(10%-5%)", "105"),
        ("100+(1/3)%", "100+1/3"),
        ("1,234,567,890,123,456,789×0.01%", "123456789012345.6789"),
        ("[收入]100 + [增长] 10％ // 年度", "110"),
    ]);
}

#[test]
fn percentage_products_and_quotients_obey_precedence() {
    check(&[
        ("100元×13%", "13元"),
        ("100元+13%", "113元"),
        ("100万元+13%", "113万元"),
        ("2.5万元-7%转元", "23250元"),
        ("$200+10%", "220美元"),
        ("1公里-50%转米", "500米"),
        ("50% × 2小时", "1小时"),
        ("100÷10%", "1000"),
        ("113元/(1+13%)", "100元"),
        ("100+2*10%", "100.2"),
        ("100+10%*2", "100.2"),
        ("(100+10%)*2", "220"),
        ("10%^2", "0.01"),
        ("(2^3)%", "0.08"),
        ("100+abs(-8)%", "108"),
        ("sum(5%;8%)", "0.13"),
    ]);
}

#[test]
fn stored_rates_are_exact_ratios_and_steps_keep_percentage_intent() {
    check(&[
        ("@税率=13%\n---\n100元×@税率", "13元"),
        ("税率=13%\n100元×(1+税率)", "113元"),
        ("税率=13\n100元+税率%", "113元"),
        ("税率=13\n税率=%", "0.13"),
        ("10% = +5%", "0.15"),
        ("(1/3)% * 300", "1"),
    ]);
    let mut vars = Default::default();
    let row = evaluate_row("总额=100元=+10%=-5%", &mut vars);
    assert_eq!(
        row.steps,
        [value("100元"), value("110元"), value("104.5元")]
    );
    assert_eq!(vars["总额"], value("104.5元"));
}

#[test]
fn malformed_rates_do_not_change_previous_result() {
    for bad in ["%", "%10", "10%%", "10%2", "10元%", "10%元", "100+%"] {
        let rows = evaluate_document(&format!("7\n税率={bad}\nans\n税率"));
        assert!(matches!(rows[1], LineResult::Error(_)), "{bad}");
        assert_eq!(rows[2], rows[0]);
        assert!(matches!(rows[3], LineResult::Error(_)), "{bad}");
    }
}
