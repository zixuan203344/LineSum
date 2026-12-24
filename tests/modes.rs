use linesum::engine::{Angle, LineResult, Radix, catalog, evaluate_row_with_angle, functions};
use std::collections::HashMap;

fn show(source: &str, angle: Angle, base: Radix) -> Vec<String> {
    let row = evaluate_row_with_angle(source, &mut HashMap::new(), angle);
    assert!(
        matches!(row.result, LineResult::Value(_)),
        "{source}: {:?}",
        row.result
    );
    (0..row.steps.len())
        .map(|i| row.format_step(i, 8, base))
        .collect()
}
fn decimal(source: &str) -> String {
    show(source, Angle::Degrees, Radix::Decimal).pop().unwrap()
}

#[test]
fn catalog_and_chinese_names_are_executable() {
    for &(en, zh, example) in catalog() {
        assert!(functions().any(|s| s == en));
        assert!(functions().any(|s| s == zh));
        let translated = example.replacen(en, zh, 1);
        for mode in [Angle::Degrees, Angle::Radians] {
            assert_eq!(
                show(example, mode, Radix::Decimal),
                show(&translated, mode, Radix::Decimal),
                "{example}"
            );
        }
    }
}
#[test]
fn angle_sensitive_and_context_sensitive_functions() {
    assert_eq!(decimal("正弦(30) + cos(60)"), "1");
    assert_eq!(decimal("atan2(1,1)"), "45");
    assert_eq!(show("sin(π / 2)", Angle::Radians, Radix::Decimal), ["1"]);
    assert_eq!(
        show("acos(0)", Angle::Radians, Radix::Decimal),
        ["1.57079633"]
    );
    assert_eq!(decimal("sec(60)"), "2");
    assert_eq!(decimal("1min+30sec"), "1.5 分钟");
    assert_eq!(decimal("最小值（２海里；３ km）转米"), "3 000 米");
    assert_eq!(decimal("min(15, 3, 9)"), "3");
    assert_eq!(decimal("max(sqrt(2,25),pow(2,3))"), "8");
    assert_eq!(decimal("sum(1,234.5; 20,5; pow(2,3))"), "1 263");
    assert_eq!(decimal("log(8,2)"), "3");
    assert_eq!(decimal("ln(e)"), "1");
}
#[test]
fn base_choice_does_not_change_stored_numbers() {
    assert_eq!(show("10+10", Angle::Degrees, Radix::Hex), ["0x14"]);
    assert_eq!(decimal("0xFF + 0b101 + 0o10 + 0d10"), "278");
    assert_eq!(decimal("hex(255)"), "0xFF");
    assert_eq!(decimal("0xff转二进制"), "0b11111111");
    assert_eq!(decimal("十进制(0xA.F)"), "10.9375");
    assert_eq!(decimal("base(255,8)"), "0o377");
    assert_eq!(decimal("二进制(-3.25)"), "-0b11.01");
    assert_eq!(decimal("hex(2^96-1)"), "0xFFFFFFFFFFFFFFFFFFFFFFFF");
    assert_eq!(
        show("dec(0xF) = + 1 = as oct", Angle::Degrees, Radix::Hex),
        ["15", "0x10", "0o20"]
    );
    let mut vars = HashMap::new();
    evaluate_row_with_angle("码值=hex(255)", &mut vars, Angle::Degrees);
    let next = evaluate_row_with_angle("码值+1", &mut vars, Angle::Degrees);
    assert_eq!(next.format_step(0, 2, Radix::Decimal), "256");
}
#[test]
fn mixed_target_spelling_and_nautical_derivations() {
    assert_eq!(decimal("1海里转km"), "1.852 km");
    assert_eq!(decimal("1852 米 to nautical miles"), "1 nautical miles");
    assert_eq!(decimal("1 nmi as 公里"), "1.852 公里");
    assert_eq!(decimal("6海里 / 2 h"), "3 节");
    assert_eq!(decimal("5 kn × 2小时"), "10 海里");
    assert_eq!(decimal("10 海里 / 5 节"), "2 小时");
    assert_eq!(decimal("3米×4米×2米 → L"), "24 000 L");
    assert_eq!(decimal("500 L / 1 平方米 转 cm"), "50 cm");
}
#[test]
fn invalid_requests_do_not_create_bindings() {
    for s in [
        "km=5",
        "海里=3",
        "hours=10",
        "min=2",
        "π=4",
        "base(3;5)",
        "0b201",
        "0o99",
        "a=sin(1m)",
        "a=tan(90)",
        "a=acos(2)",
        "a=log(2;1)",
    ] {
        let mut vars = HashMap::new();
        let row = evaluate_row_with_angle(s, &mut vars, Angle::Degrees);
        assert!(matches!(row.result, LineResult::Error(_)), "{s}");
        assert!(vars.is_empty());
    }
}
