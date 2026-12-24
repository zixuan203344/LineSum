use linesum::engine::{Family, LineResult, Unit, Value, evaluate_document, evaluate_row};

fn value(source: &str) -> Value {
    match evaluate_document(source).pop().unwrap() {
        LineResult::Value(v) => v,
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn absolute_temperature_conversions_are_exact_including_the_origin() {
    for (source, expected) in [
        ("0℃转℉", "32°F"),
        ("32 华氏度 转 摄氏度", "0 °C"),
        ("-40 °C to Fahrenheit", "-40 ℉"),
        ("100摄氏度转开尔文", "373.15K"),
        ("100℃转°F", "212℉"),
        ("98.6℉转K", "310.15开尔文"),
        ("273.15K转摄氏", "0℃"),
        ("0K转华氏", "-459.67℉"),
        ("-273.15℃转K", "0开尔文"),
        ("-459.67℉转摄氏度", "-273.15℃"),
        ("1°F = 转 °C = 转 K = 转 °F", "1℉"),
        ("０°Ｃ转°Ｆ", "32℉"),
        ("0 celsius as degF", "32华氏度"),
        ("0 摄氏度转degrees Fahrenheit", "32 ℉"),
        ("1 kelvin to degrees celsius", "-272.15 °C"),
        ("@室温=68℉\n---\n@室温转°C", "20摄氏度"),
        ("沸点=100摄氏度 转 ℉\n沸点转K", "373.15 K"),
    ] {
        assert_eq!(value(source), value(expected), "{source}");
    }
    assert_eq!(Unit::Celsius.family(), Family::Temperature);
    assert_eq!(Unit::Fahrenheit.base_unit(), Unit::Kelvin);
    assert_eq!(Unit::Kelvin.default_target(), Some(Unit::Celsius));
    assert_eq!(Unit::Celsius.default_target(), Some(Unit::Fahrenheit));
    assert_eq!(Unit::Fahrenheit.default_target(), Some(Unit::Celsius));
    assert!(!Unit::Kelvin.compatible(Unit::Meter));
    assert_eq!(value("10k"), value("10000"));
    assert_eq!(value("C=7\nF=4\nC-F"), value("3"));
}

#[test]
fn temperatures_and_signed_intervals_have_distinct_arithmetic() {
    for (source, expected) in [
        ("0℃+5", "5℃"),
        ("5+32℉", "41℉"),
        ("32°F-5", "23℉"),
        ("32°F-100℃", "-100"),
        ("10°C - 32°F", "10"),
        ("0℃/32℉", "1"),
        ("avg(0℃;212℉)", "50℃"),
        ("平均值(273.15K;32℉;0℃)", "273.15K"),
        ("max(273.15K;32℉;100℃)", "373.15K"),
        ("min(100℃;273.15K;14℉)", "-10℃"),
        ("sum(32℉;10)", "50℉"),
        ("avg(273.15;32℉)", "32℉"),
    ] {
        assert_eq!(value(source), value(expected), "{source}");
    }
    for source in [
        "1℃+2℉",
        "sum(1℃;2℃)",
        "2℃×3",
        "20℃/2",
        "1℃转米",
        "100米转K",
        "1°",
        "5°X",
    ] {
        assert!(
            matches!(evaluate_document(source)[0], LineResult::Error(_)),
            "{source}"
        );
    }
}

#[test]
fn readings_below_absolute_zero_never_enter_scope() {
    for source in [
        "-0.01K",
        "-273.15000001℃",
        "-459.6700000001℉ 转 K",
        "0K-1",
        "(-300)摄氏度",
        "-300℃+100",
    ] {
        let mut vars = Default::default();
        let row = evaluate_row(&format!("室温={source}"), &mut vars);
        assert!(
            matches!(row.result, LineResult::Error(ref e) if e.contains("绝对零度")),
            "{source}: {row:?}"
        );
        assert!(vars.is_empty(), "{source}");
    }
}
