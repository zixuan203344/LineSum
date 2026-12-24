use linesum::engine::{
    FUNCTIONS, LineResult, PREVIOUS, Unit, Value, error_zh, evaluate_document, evaluate_row,
    expression_only, format_value_zh, remove_thousands_separators,
};
use std::collections::HashMap;

fn value(src: &str) -> Value {
    match evaluate_document(src).pop().unwrap() {
        LineResult::Value(v) => v,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn check(src: &str, expected: &str) {
    let result = format_value_zh(value(src), 8);
    assert_eq!(remove_thousands_separators(&result), expected, "{src}");
}

fn err(src: &str) -> String {
    match evaluate_document(src).pop().unwrap() {
        LineResult::Error(s) => error_zh(&s),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn readme_quote_recalculates_both_sections_with_the_shared_rate() {
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let (_, sample) = readme.split_once("```text\n").unwrap();
    let (quote, _) = sample.split_once("\n```").unwrap();
    for (rate, material, labor) in [
        ("0.13", "1130 元", "271.2 元"),
        ("0.09", "1090 元", "261.6 元"),
    ] {
        let input = quote.replace("0.13", rate);
        let (first, _) = input.split_once("\n--- [加工]").unwrap();
        check(first, material);
        check(&input, labor);
    }
}

#[test]
fn chinese_variables_and_full_width_operators() {
    check(
        "单价２＝１２。５元\n数量＝（１＋２）\n单价2×数量÷３",
        "12.5 元",
    );
    check("周转率=0.5\n周转率＋２", "2.5");
    check("合计 = 1万 + 20千 + 0.5亿\n合计", "50030000");
    check("工资 = 1.5万元\n工资转元", "15000 元");
}

#[test]
fn chinese_units_and_compact_conversions() {
    for (src, expected) in [
        ("2小时 + 30分钟", "2.5 小时"),
        ("1天转为分钟", "1440 分钟"),
        ("2秒 换算成 毫秒", "2000 毫秒"),
        ("1公里转米", "1000 米"),
        ("1公里 转 厘米", "100000 厘米"),
        ("1里转换为米", "500 米"),
        ("500克换算为公斤", "0.5 千克"),
        ("2斤 as kg", "1 千克"),
        ("0.5吨转成斤", "1000 斤"),
        ("72公里/小时转米/秒", "20 米/秒"),
        ("100米÷10秒", "10 米/秒"),
        ("3米×40厘米", "1.2 平方米"),
        ("1公顷转亩", "15 亩"),
        ("1km² 转 平米", "1000000 平方米"),
    ] {
        check(src, expected);
    }
}

#[test]
fn cny_scales_are_exact_and_foreign_exchange_is_not_implied() {
    check("￥1,234.5万元转元", "12345000 元");
    check("¥2.5万 + 3千元", "28000 元");
    check("1亿元 转 千元", "100000 千元");
    check("2角+1分 转 元", "0.21 元");
    check("1元 / 1万元", "0.0001");
    check("(1/3) 元 =转 万元 =转 元 =×3", "1 元");
    assert!(err("1 元 转 美元").contains("不能换算"));
    assert!(err("1 万元 + 2 美元").contains("人民币"));
    assert!(err("5 公斤 - 1 元").contains("人民币"));
    assert!(!Unit::Yuan.compatible(Unit::Usd));
}

#[test]
fn mixed_cny_and_plain_numbers_are_added_and_subtracted_in_yuan() {
    for (src, expected) in [
        (
            "[本月收入]11,000+[捡钱]60,000+[中彩票]200万元",
            "2071000 元",
        ),
        ("11,000+60,000+200万元", "2071000 元"),
        ("200万元+11,000+60,000", "2071000 元"),
        ("1亿元-1", "99999999 元"),
        ("1-2千元", "-1999 元"),
        ("3角+1-2分", "1.28 元"),
        ("1+2万元转万元", "2.0001 万元"),
        ("奖金=200万元\n奖金-100=转千元", "1999.9 千元"),
        ("200万元", "200 万元"),
        ("200万元+100元", "200.01 万元"),
        ("1万+2千", "12000"),
        ("(1+2)*3万元-10", "89990 元"),
        ("1+2 CNY10k", "20001 元"),
        ("2.01-1分", "2 元"),
        ("0.10+0.2元", "0.3 元"),
    ] {
        check(src, expected);
    }
    assert!(err("1+2万元-3美元").contains("人民币"));
}

#[test]
fn plain_addends_use_base_units_and_keep_the_other_measurement_unit() {
    for (src, expected) in [
        ("1+2米", "3 米"),
        ("1公里+500", "1.5 公里"),
        ("1公里+200+300米", "1.5 公里"),
        ("3600+2小时-30分钟", "2.5 小时"),
        ("长度=1.5公里\n(长度-1)转米", "1499 米"),
        ("2000-3公斤转克", "-1000 克"),
        ("1千克-500", "0.5 千克"),
        ("36km/h+5", "54 公里/小时"),
        ("1公顷-2000", "0.8 公顷"),
        ("1升+0.001", "2 升"),
        ("10-2美元", "8 美元"),
        ("€25+5", "30 欧元"),
    ] {
        check(src, expected);
    }
    assert!(err("1转公里").contains("缺少原始单位"));
}

#[test]
fn compact_chinese_multipliers_bind_to_units_without_shadowing_names() {
    for (src, expected) in [
        ("2百万元", "2000000 元"),
        ("￥2百万元转万元", "200 万元"),
        ("1十万元+5千元", "105000 元"),
        ("3万亿元转亿元", "30000 亿元"),
        ("2万美元", "20000 美元"),
        ("$2万美元", "20000 美元"),
        ("€1.5万欧元", "15000 欧元"),
        ("(1+2)万USD", "30000 美元"),
        ("价=2\n价 万美元", "20000 美元"),
        ("1.2万吨转公斤", "12000000 千克"),
        ("2万公里转米", "20000000 米"),
        ("1千米", "1 公里"),
        ("1千克", "1 千克"),
        ("百万元=2\n百万元+1", "3"),
        ("@万美元=2\n@万美元", "2"),
    ] {
        check(src, expected);
    }
    for invalid in ["￥2万美元", "€1万元", "$2万欧元"] {
        err(invalid);
    }
}

#[test]
fn labels_are_opaque_but_cannot_join_numeric_tokens() {
    check("5[含//斜杠#试算]×4 // 12月", "20");
    check("【电费】３[米]×４[米] ＃核对", "12");
    assert_eq!(expression_only("3[米]×4[米]//备注"), "3×4");
    assert_eq!(expression_only("3 [说明] + 1 # note"), "3  + 1 ");
    assert_eq!(
        evaluate_document("[11月水电]\n// 12元"),
        vec![LineResult::Blank; 2]
    );
    assert!(err("1[备注]2").contains("多余"));
    assert!(err("1+2[未完成").contains("括号"));
    assert!(err("3]").contains("括号"));
}

#[test]
fn grouped_numbers_and_decimal_commas() {
    for (src, expected) in [
        ("1,234.50 + 0,5", "1235"),
        ("１，２３４，５６７．８９", "1234567.89"),
        ("1,234", "1234"),
        ("0,125", "0.125"),
        ("123,45", "123.45"),
    ] {
        check(src, expected);
    }
    for src in ["1,23.4", "1,2,3", "1,000.2,3", "1,000.2.3"] {
        assert!(err(src).contains("数字"), "{src}");
    }
    for src in ["1.23E+08", "3e-6", "２ｅ３"] {
        assert!(err(src).contains("科学计数法"), "{src}");
    }
}

#[test]
fn localized_functions_round_exactly_and_preserve_units() {
    check("开方(16) + 平方根（9）", "7");
    check("绝对值(-1.5元)", "1.5 元");
    check("四舍五入(-1.5)", "-2");
    check("向下取整(-0.1)", "-1");
    check("向上取整(1/3)", "1");
    check("round(12345678901234567890.5)", "12345678901234567891");
    for name in FUNCTIONS {
        value(&format!("{name}(4)"));
    }
}

#[test]
fn chain_steps_keep_precision_and_assign_only_final_value() {
    let mut vars = HashMap::new();
    let row = evaluate_row("收入=2+3=×4=+2=", &mut vars);
    assert_eq!(row.name.as_deref(), Some("收入"));
    assert_eq!(row.steps, vec![value("5"), value("20"), value("22")]);
    let mut replayed = HashMap::new();
    row.apply(&mut replayed);
    assert_eq!(vars, replayed);
    for &previous in PREVIOUS {
        assert_eq!(vars[previous].amount, 22.);
    }
    check("1/3=×3", "1");
    check(
        "收入=12345.67\n收入=元=转 万元 [万元] // 记账",
        "1.234567 万元",
    );
    check("2+3=+2×4", "13");
    check("x=5\nx=-2\nx", "-2");
    check("a=2\n[说明]\n上次结果+前值+上行结果", "6");
}

#[test]
fn incomplete_chain_does_not_corrupt_previous_bindings() {
    let mut vars = HashMap::new();
    evaluate_row("x=5", &mut vars);
    let previous = vars.clone();
    for bad in ["x=1+2=＋", "x=3=4", "x=2=转 亿", "x=2=未知", "x=1=)"] {
        let row = evaluate_row(bad, &mut vars);
        assert!(matches!(row.result, LineResult::Error(_)), "{bad}");
        assert!(row.name.is_none());
        assert_eq!(vars, previous);
    }
}

#[test]
fn deeply_nested_input_is_bounded() {
    assert!(err(&"(".repeat(10000)).contains("嵌套"));
    check(&format!("{}1", "-".repeat(10000)), "1");
}
