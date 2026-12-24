use linesum::engine::{Family, LineResult, Unit, Value, evaluate_document};

fn value(source: &str) -> Value {
    match evaluate_document(source).pop().unwrap() {
        LineResult::Value(v) => v,
        other => panic!("{source:?}: {other:?}"),
    }
}

/// Compare exact rational amounts and destination units, not rounded strings.
fn check(cases: &[(&str, &str)]) {
    for &(expr, expected) in cases {
        assert_eq!(value(expr), value(expected), "{expr}");
    }
}

#[test]
fn compact_conversions_round_trip_all_unit_symbols_and_chinese_names() {
    for &unit in Unit::ALL {
        for &target in Unit::ALL.iter().filter(|u| unit.compatible(**u)) {
            let expression = format!(
                "7{}转{}=转{}",
                unit.symbol(),
                target.label_zh(),
                unit.symbol()
            );
            let result = value(&expression);
            assert_eq!(result.unit, Some(unit), "{expression}");
            assert_eq!(result.amount, 7., "{expression}");
        }
    }
}

#[test]
fn mixed_aggregates_share_the_addition_rules() {
    check(&[
        ("sum(11,000; 60,000; 200万元)", "2071000元"),
        ("sum(2万元; 0.75; 3角)", "20001.05元"),
        ("avg(1公里; 500)", "0.75公里"),
        ("min(500; 1公里; 600米)", "0.5公里"),
        ("max(1小时; 7200)", "2小时"),
        ("sum(3千克; 200; 1斤)", "3.7千克"),
        ("sum(3万; 1角; 1分)", "30000.11元"),
        ("sum(1万元; 1元)", "1.0001万元"),
        ("sum(1升; 0.001)", "2升"),
        ("@路程=1公里+500\n---\n@路程/30分钟 转 km/h", "3 km/h"),
    ]);
    for bad in [
        "max(1元; 2米)",
        "sum(15; 30欧元; 10美元)",
        "3美元 / 4欧元",
        "1万元 × 1元",
        "1吨+20+4时",
    ] {
        assert!(
            matches!(evaluate_document(bad)[0], LineResult::Error(_)),
            "{bad}"
        );
    }
}

#[test]
fn both_display_labels_round_trip_for_every_unit() {
    for &unit in Unit::ALL {
        for label in [unit.label(), unit.label_zh()] {
            assert_eq!(Unit::parse(label), Some(unit), "{label}");
            let expr = format!("1 {label}");
            assert_eq!(value(&expr).unit, Some(unit), "{expr}");
        }
    }
}

#[test]
fn mixed_language_length_conversions() {
    check(&[
        ("1海里转km", "1.852 km"),
        ("2 nmi 转 米", "3704 m"),
        ("1 nautical mile as 公里", "1.852 km"),
        ("1852米转nautical miles", "1海里"),
        ("航距=1852m\n航距转nautical mile", "1海里"),
        ("1m²转square feet=转平方米", "1平方米"),
        ("1升转us gallon=转mL", "1000毫升"),
        ("9260米 to Nautical Miles", "5 nmi"),
        ("1英里 as metres", "1609.344 米"),
        ("1 mile 转 码", "1760 yd"),
        ("1英寻 转 feet", "6 英尺"),
        ("1 yard to 英寸", "36 in"),
        ("1 ft + 6英寸", "1.5 ft"),
        ("1 inch as 厘米", "2.54 cm"),
        ("3 市丈 转 m", "10 米"),
        ("1 市尺 转 寸", "10 市寸"),
        ("2 里 as km", "1 km"),
        ("1 um 转 纳米", "1000 nm"),
        ("1毫米 as μm", "1000 微米"),
        ("1 光年 as m", "9460730472580800 米"),
    ]);
}

#[test]
fn case_sensitive_scientific_symbols() {
    assert_eq!(Unit::parse("NM"), Some(Unit::NauticalMile));
    assert_eq!(Unit::parse("nm"), Some(Unit::Nanometer));
    assert_eq!(Unit::parse("M"), None);
    check(&[("1 NM 转 米", "1852 m"), ("1 nm 转 pm", "1000 皮米")]);
}

#[test]
fn derived_units_and_exact_measurement_standards() {
    check(&[
        ("1节 转 km/h", "1.852 公里/小时"),
        ("36 公里/h 转 m/秒", "10 米/秒"),
        ("20 knots × 3 小时 转 海里", "60 nmi"),
        ("1 mph 转 米/秒", "0.44704 m/s"),
        ("1英亩 转 sqft", "43560 ft2"),
        ("1 square mile 转 英亩", "640 acre"),
        ("1平方英尺 转 in²", "144 平方英寸"),
        ("1 立方米 转 L", "1000 升"),
        ("3 cubic feet 转 立方英寸", "5184 in3"),
        ("1 mL 转 立方厘米", "1 cm3"),
        ("1 加仑 as litres", "3.785411784 升"),
        ("1 imperial gallon 转 mL", "4546.09 mL"),
        ("1 gallon 转 液盎司", "128 floz"),
        ("1 lb 转 盎司", "16 oz"),
        ("1 千克 转 mg", "1000000 mg"),
        ("1 s 转 毫秒", "1000 ms"),
    ]);
    assert_eq!(Unit::Liter.family(), Family::Volume);
    assert!(!Unit::CubicMeter.compatible(Unit::Meter));
    assert!(!Unit::NauticalMile.compatible(Unit::Knot));
}

#[test]
fn reserved_unit_names_do_not_shadow_measurements() {
    for name in ["海里", "kg", "nmi", "m", "升"] {
        let result = evaluate_document(&format!("{name}=42\n5{name}"));
        assert!(matches!(result[0], LineResult::Error(_)), "{name}");
        assert!(matches!(&result[1],LineResult::Value(v) if v.unit == Unit::parse(name)));
    }
    assert_eq!(value("海里数=4\n海里数+2").amount, 6.);
}
