//! Financial views use the engine's exact amounts. Rounding happens only at display time.
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use num_rational::BigRational;
use serde::{Deserialize, Serialize};

use crate::engine::{
    LineResult, Number, Unit, Value, evaluate_document, format_rational, format_value_zh,
    normalize_char, remove_thousands_separators,
};

/// Reuse the engine's dimension checks and bare-addend rule. Ledgers
/// also normalize CNY to yuan even when no bare addends occur.
pub fn total<'a>(values: impl Iterator<Item = &'a Value>) -> Result<Value, String> {
    let mut sum: Option<Value> = None;
    for value in values {
        if !matches!(value.amount, Number::Finite(_)) {
            return Err("包含无穷大或非数值，未合计".into());
        }
        let mut next = value.clone();
        if next.unit.is_some_and(Unit::is_cny) {
            next = next.convert(Unit::Yuan)?;
        }
        sum = Some(match sum {
            None => next,
            Some(acc) => crate::engine::arithmetic(acc, next, '+')
                .map_err(|_| "单位不兼容，未合计。请先统一单位或币种")?,
        });
    }
    sum.ok_or_else(|| "没有可合计的结果".into())
}

/// Only plain numbers and CNY values may be interpreted as yuan.
fn as_yuan(value: &Value) -> Option<BigRational> {
    let amount = match value.unit {
        None => value.amount.clone(),
        Some(u) if u.is_cny() => value.clone().convert(Unit::Yuan).ok()?.amount,
        _ => return None,
    };
    match amount {
        Number::Finite(amount) => Some(amount),
        _ => None,
    }
}

fn parse_money(input: &str) -> Option<BigRational> {
    let normalized: String = input.trim().chars().map(normalize_char).collect();
    let input = normalized.strip_suffix('元').unwrap_or(&normalized).trim();
    let input = input.strip_prefix(['¥', '￥']).unwrap_or(input).trim();
    let digits = input.strip_prefix(['+', '-']).unwrap_or(input);
    if !digits
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
    {
        return None;
    }
    match evaluate_document(input).first()? {
        LineResult::Value(v) => as_yuan(v),
        _ => None,
    }
}

/// Input is the engine's canonical decimal (no separators, no exponent).
fn grouped(decimal: &str, size: usize, separator: char) -> String {
    let mut result = String::new();
    let digits = decimal.strip_prefix('-').unwrap_or(decimal);
    if digits.len() != decimal.len() {
        result.push('-');
    }
    let whole = digits.split('.').next().unwrap_or_default();
    for (i, digit) in whole.char_indices() {
        if i > 0 && (whole.len() - i).is_multiple_of(size) {
            result.push(separator);
        }
        result.push(digit);
    }
    result.push_str(&digits[whole.len()..]);
    result
}

fn fixed_amount(decimal: &str, precision: usize, thousands: bool) -> String {
    let mut result = if thousands {
        grouped(decimal, 3, ',')
    } else {
        decimal.to_owned()
    };
    let places = decimal.split_once('.').map_or(0, |(_, frac)| frac.len());
    if precision > 0 && places == 0 {
        result.push('.');
    }
    result.extend(std::iter::repeat_n('0', precision.saturating_sub(places)));
    result
}

const FRACTIONS: [char; 4] = ['角', '分', '厘', '毫'];
const GROUPS: [&str; 12] = [
    "", "万", "亿", "万亿", "京", "垓", "秭", "穰", "沟", "涧", "正", "载",
];

fn chinese_amount(decimal: &str, upper: bool) -> Option<String> {
    let (digits, places) = if upper {
        (
            ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'],
            ["", "拾", "佰", "仟"],
        )
    } else {
        (
            ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'],
            ["", "十", "百", "千"],
        )
    };
    let unsigned = decimal.strip_prefix('-').unwrap_or(decimal);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.len() > GROUPS.len() * 4 || fraction.len() > FRACTIONS.len() {
        return None;
    }
    let mut result = String::new();
    let mut zero = false;
    for (index, group) in whole.as_bytes().rchunks(4).enumerate().rev() {
        // Carry one pending 零 across skipped groups, never across a trailing group
        // boundary: 10001000 = 一千万一千, 1000001000 = 十亿零一千.
        let mut emitted = false;
        for (i, byte) in group.iter().enumerate() {
            let n = (byte - b'0') as usize;
            if n == 0 {
                zero = !result.is_empty();
                continue;
            }
            if zero {
                result.push('零');
                zero = false;
            }
            let place = group.len() - i - 1;
            if upper || !result.is_empty() || n != 1 || place != 1 {
                result.push(digits[n]);
            }
            result.push_str(places[place]);
            emitted = true;
        }
        if emitted {
            result.push_str(GROUPS[index]);
            zero = false;
        }
    }
    if result.is_empty() {
        result.push('零');
    }
    result.push('元');
    if fraction.is_empty() {
        result.push('整');
    }
    zero = false;
    let mut nonzero = whole != "0";
    for (digit, place) in fraction.bytes().zip(FRACTIONS) {
        if digit == b'0' {
            zero = nonzero;
            continue;
        }
        if zero {
            result.push('零');
            zero = false;
        }
        result.push(digits[(digit - b'0') as usize]);
        result.push(place);
        nonzero = true;
    }
    if decimal.starts_with('-') {
        result.insert(0, '负');
    }
    Some(result)
}

/// The main click target always copies just the reading. An optional separate
/// button copies the same text (dialog), or adds the unit (conversion card).
fn copy_row(ui: &mut egui::Ui, label: &str, text: &str, suffix: Option<&str>) {
    let id = ui.make_persistent_id(("finance-copy", label));
    let copied = ui
        .data(|d| d.get_temp::<(String, Instant)>(id))
        .is_some_and(|(last, at)| last == text && at.elapsed() < Duration::from_secs(1));
    let color = if copied {
        if ui.visuals().dark_mode {
            Color32::from_rgb(105, 225, 151)
        } else {
            Color32::from_rgb(0, 106, 60)
        }
    } else {
        ui.visuals().strong_text_color()
    };
    ui.horizontal(|ui| {
        let button_space = if suffix.is_some() { 60.0 } else { 0.0 };
        let width = ui.available_width() - button_space;
        let body = ui
            .allocate_ui_with_layout(
                egui::vec2(width, 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add_sized(
                        [66.0, 20.0],
                        egui::Label::new(RichText::new(label).weak()).selectable(false),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(text).color(color))
                            .selectable(false)
                            .wrap(),
                    );
                },
            )
            .response
            .interact(egui::Sense::CLICK)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if body.hovered() {
            ui.painter().rect_filled(
                body.rect,
                3.0,
                ui.visuals().hyperlink_color.gamma_multiply(0.09),
            );
        }
        let mut copy = body.clicked().then(|| text.to_owned());
        if let Some(unit) = suffix {
            let button = if unit.is_empty() { "复制" } else { "📋" };
            let hint = if unit.is_empty() {
                "复制这一项"
            } else {
                "连同单位一起复制"
            };
            if ui
                .add(egui::Button::new(button).sense(egui::Sense::CLICK))
                .on_hover_text(hint)
                .clicked()
            {
                copy = Some(if unit.is_empty() {
                    text.to_owned()
                } else {
                    format!("{text} {unit}")
                });
            }
        }
        if let Some(clipboard) = copy {
            ui.ctx().copy_text(clipboard);
            ui.data_mut(|d| d.insert_temp(id, (text.to_owned(), Instant::now())));
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    });
}

#[derive(Default)]
pub struct MoneyDialog {
    visible: bool,
    input: String,
    // Retain the original rational until the input changes, to avoid double rounding.
    original: Option<BigRational>,
    precision: usize,
    thousands: bool,
}

impl MoneyDialog {
    pub(crate) fn is_open(&self) -> bool {
        self.visible
    }

    pub(crate) fn close(&mut self) {
        self.visible = false;
    }

    pub fn open(&mut self, value: Option<&Value>, precision: usize) {
        self.original = value.and_then(as_yuan);
        self.input = self
            .original
            .as_ref()
            .map(|n| format_rational(n, 12))
            .unwrap_or_default();
        self.precision = precision.min(FRACTIONS.len());
        self.thousands = true;
        self.visible = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        egui::Window::new("金额转换")
            .open(&mut self.visible)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    ui.label("金额（元）");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.input)
                                .desired_width(f32::INFINITY)
                                .hint_text("请输入人民币金额，如 -1,234.56"),
                        )
                        .changed()
                    {
                        self.original = None;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("小数位");
                    ui.add(egui::DragValue::new(&mut self.precision).range(0..=FRACTIONS.len()));
                    ui.checkbox(&mut self.thousands, "千分位");
                    ui.weak("按所选位数四舍五入");
                });
                ui.separator();
                let Some(amount) = self.original.clone().or_else(|| parse_money(&self.input))
                else {
                    ui.weak("请填写有效金额，仅支持数字或人民币。");
                    return;
                };
                let decimal = format_rational(&amount, self.precision);
                let fixed = fixed_amount(&decimal, self.precision, self.thousands);
                copy_row(ui, "数字金额", &fixed, Some(""));
                for (upper, label) in [(false, "中文小写"), (true, "中文大写")] {
                    let Some(text) = chinese_amount(&decimal, upper) else {
                        ui.weak("金额超过中文读法的范围");
                        break;
                    };
                    copy_row(ui, label, &text, Some(""));
                }
            });
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HoverSettings {
    enabled: bool,
    items: [bool; 6],
}

impl Default for HoverSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            items: [true; 6],
        }
    }
}

impl HoverSettings {
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn settings_ui(&mut self, ui: &mut egui::Ui) {
        use crate::syntax::settings_group;
        settings_group(ui, "查看与复制", |ui| {
            ui.checkbox(&mut self.enabled, "启用结果悬浮卡");
            ui.weak("悬停在结果上显示详情，点击卡片中的数值即可复制。");
        });
        if !self.items.contains(&true) {
            self.items[0] = true;
        }
        for (title, start, labels) in [
            (
                "数字与中文读数",
                0,
                ["原值与四位分节", "中文小写", "中文大写"],
            ),
            ("金额换算", 3, ["千元", "万元", "亿元"]),
        ] {
            settings_group(ui, title, |ui| {
                ui.add_enabled_ui(self.enabled, |ui| {
                    ui.columns(3, |cols| {
                        for (n, label) in labels.iter().enumerate() {
                            let i = start + n;
                            let last =
                                self.items[i] && self.items.iter().filter(|&&b| b).count() == 1;
                            cols[n].add_enabled(
                                !last,
                                egui::Checkbox::new(&mut self.items[i], *label),
                            );
                        }
                    });
                });
            });
        }
    }

    /// Draw the contents of the caller's interactive popup. Returns true on settings click.
    pub fn card(&self, ui: &mut egui::Ui, value: &Value, precision: usize) -> bool {
        ui.set_width(334.0);
        let settings = ui
            .horizontal(|ui| {
                ui.strong("结果详情");
                ui.weak("单击复制");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Button::new("⚙").sense(egui::Sense::CLICK))
                        .on_hover_text("悬浮卡设置")
                        .clicked()
                })
                .inner
            })
            .inner;
        ui.separator();
        let yuan = as_yuan(value);
        if self.items[0] || yuan.is_none() || !self.items.contains(&true) {
            let raw = remove_thousands_separators(&format_value_zh(value.clone(), 8));
            copy_row(ui, "原值", &raw, None);
            if let Number::Finite(n) = &value.amount {
                let number = format_rational(n, 8);
                let four = raw.replacen(&number, &grouped(&number, 4, ' '), 1);
                copy_row(ui, "四位分节", &four, None);
            }
        }
        let Some(yuan) = yuan else {
            return settings;
        };
        if self.items[1] || self.items[2] {
            let decimal = format_rational(&yuan, precision.clamp(2, FRACTIONS.len()));
            for (i, label) in [(1, "中文小写"), (2, "中文大写")] {
                if self.items[i] {
                    let Some(text) = chinese_amount(&decimal, i == 2) else {
                        ui.weak("金额超过中文读法的范围");
                        break;
                    };
                    copy_row(ui, label, &text, None);
                }
            }
        }
        for (i, (unit, shift)) in [(Unit::QianYuan, 3), (Unit::WanYuan, 4), (Unit::YiYuan, 8)]
            .into_iter()
            .enumerate()
        {
            if !self.items[i + 3] {
                continue;
            }
            let base = Value {
                amount: Number::Finite(yuan.clone()),
                unit: Some(Unit::Yuan),
            };
            if let Ok(Value {
                amount: Number::Finite(amount),
                ..
            }) = base.convert(unit)
            {
                // Retain cents even when expressing 0.01 yuan in units of 100 million.
                let decimal = format_rational(&amount, precision.max(2) + shift);
                copy_row(ui, unit.label_zh(), &decimal, Some(unit.label_zh()));
            }
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(expr: &str) -> Value {
        match evaluate_document(expr).pop().unwrap() {
            LineResult::Value(v) => v,
            result => panic!("{expr}: {result:?}"),
        }
    }

    #[test]
    fn uppercase_preserves_currency_positions() {
        for (decimal, expected) in [
            ("0", "零元整"),
            ("10", "壹拾元整"),
            ("0.03", "零元叁分"),
            ("-1001.05", "负壹仟零壹元零伍分"),
            ("1000000.1", "壹佰万元壹角"),
            ("100000001", "壹亿零壹元整"),
            ("10001000", "壹仟万壹仟元整"),
            ("1000001000", "壹拾亿零壹仟元整"),
            ("100010001.0204", "壹亿零壹万零壹元零贰分零肆毫"),
            ("1234567.89", "壹佰贰拾叁万肆仟伍佰陆拾柒元捌角玖分"),
        ] {
            assert_eq!(chinese_amount(decimal, true).as_deref(), Some(expected));
        }
        assert_eq!(chinese_amount("10", false).unwrap(), "十元整");
        assert_eq!(chinese_amount("1010.8", false).unwrap(), "一千零一十元八角");
        assert!(chinese_amount(&"1".repeat(49), true).is_none());
    }

    #[test]
    fn fixed_amounts_are_exact_and_grouped() {
        assert_eq!(fixed_amount("-12345.6", 2, true), "-12,345.60");
        assert_eq!(fixed_amount("0", 2, false), "0.00");
        assert_eq!(fixed_amount("1234", 0, true), "1,234");
        assert_eq!(grouped("-123456789.98", 4, ' '), "-1 2345 6789.98");
        let big = parse_money("￥9007199254740993.995元").unwrap();
        assert_eq!(format_rational(&big, 2), "9007199254740994");
        assert_eq!(
            format_rational(&parse_money("-1,234.565").unwrap(), 2),
            "-1234.57"
        );
        for invalid in ["", "1+2", "1e3", "3米", "2\n3", "1.2.3"] {
            assert!(parse_money(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn dialog_prefills_yuan_without_double_rounding() {
        let mut dialog = MoneyDialog::default();
        dialog.open(Some(&value("2.5万元")), 2);
        assert_eq!(dialog.input, "25000");
        dialog.open(Some(&value("0.00499999999999999")), 2);
        assert_eq!(format_rational(dialog.original.as_ref().unwrap(), 2), "0");
        dialog.open(Some(&value("3 kg")), 2);
        assert!(dialog.input.is_empty());
        assert!(as_yuan(&value("$5")).is_none());
    }

    #[test]
    fn sums_use_exact_base_units() {
        let money = [value("1.5万元"), value("123.45元"), value("0.05")];
        assert_eq!(total(money.iter()).unwrap(), value("15123.50元"));
        let numbers = [value("1/3"), value("2/3")];
        assert_eq!(total(numbers.iter()).unwrap(), value("1"));
        let lengths = [value("100 cm"), value("1 m")];
        assert_eq!(total(lengths.iter()).unwrap(), value("200 cm"));
        for rows in [["1公里", "500"], ["500", "1公里"]] {
            assert_eq!(total(rows.map(value).iter()).unwrap(), value("1.5公里"));
        }
    }

    #[test]
    fn totals_reject_incompatible_or_undefined_rows() {
        assert!(total(std::iter::empty()).is_err());
        for (a, b) in [
            ("$1", "1元"),
            ("1 m", "1 kg"),
            ("1美元", "2欧元"),
            ("1", "1/0"),
            ("1", "0/0"),
        ] {
            assert!(total([&value(a), &value(b)].into_iter()).is_err());
        }
    }
}
