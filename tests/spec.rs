use linesum::engine::{
    Family, LineResult, Number, Unit, Value, evaluate_document, format_value,
    remove_thousands_separators,
};

fn value(source: &str) -> Value {
    match evaluate_document(source).pop().unwrap() {
        LineResult::Value(value) => value,
        result => panic!("expected value, got {result:?}"),
    }
}

fn error(source: &str) -> String {
    match evaluate_document(source).pop().unwrap() {
        LineResult::Error(error) => error,
        result => panic!("expected error, got {result:?}"),
    }
}

fn close(actual: Number, expected: f64) {
    let difference = actual.clone() - expected;
    assert!(
        difference.abs() < 1e-8,
        "{actual:?} differs from {expected}"
    );
}

#[test]
fn addition() {
    assert_eq!(value("2 + 3").amount, 5.0);
}

#[test]
fn subtraction() {
    assert_eq!(value("8 - 3").amount, 5.0);
}

#[test]
fn multiplication() {
    assert_eq!(value("7 * 6").amount, 42.0);
}

#[test]
fn division() {
    assert_eq!(value("21 / 3").amount, 7.0);
}

#[test]
fn multiplication_precedes_addition() {
    assert_eq!(value("2 + 3 * 4").amount, 14.0);
}

#[test]
fn magnitude_suffixes_apply_exact_scalars() {
    for (source, expected) in [
        ("10k", "10000"),
        ("10M", "10000000"),
        ("10B", "10000000000"),
        ("10T", "10000000000000"),
    ] {
        assert_eq!(
            remove_thousands_separators(&format_value(value(source), 0)),
            expected
        );
    }
}

#[test]
fn magnitude_suffixes_work_in_expressions() {
    assert_eq!(
        remove_thousands_separators(&format_value(value("2M + 500k"), 0)),
        "2500000"
    );
}

#[test]
fn magnitude_suffixes_accept_decimal_comma() {
    assert_eq!(
        remove_thousands_separators(&format_value(value("1,5M"), 0)),
        "1500000"
    );
}

#[test]
fn magnitude_suffixes_preserve_units() {
    assert_eq!(format_value(value("2M km"), 0), "2 000 000 km");
}

#[test]
fn magnitude_suffixes_work_after_currency_prefix() {
    assert_eq!(format_value(value("$1.5M"), 0), "$1 500 000");
}

#[test]
fn magnitude_suffixes_are_case_sensitive() {
    assert_eq!(format_value(value("10m"), 0), "10 m");
    for source in ["10K", "10b", "10t"] {
        assert_eq!(error(source), "Unexpected token");
    }
}

#[test]
fn magnitude_suffixes_preserve_arbitrary_precision() {
    assert_eq!(
        remove_thousands_separators(&format_value(value("12345678901234567890T"), 0)),
        "12345678901234567890000000000000"
    );
}

#[test]
fn parentheses_override_precedence() {
    assert_eq!(value("(2 + 3) * 4").amount, 20.0);
}

#[test]
fn unary_minus() {
    assert_eq!(value("-5 + 12").amount, 7.0);
}

#[test]
fn unary_plus() {
    assert_eq!(value("+5").amount, 5.0);
}

#[test]
fn integer_power() {
    assert_eq!(value("2^31").amount, 2_147_483_648.0);
}

#[test]
fn power_is_right_associative() {
    assert_eq!(value("2^3^2").amount, 512.0);
}

#[test]
fn power_precedes_multiplication() {
    assert_eq!(value("2 * 3^2").amount, 18.0);
}

#[test]
fn power_precedes_unary_minus() {
    assert_eq!(value("-2^2").amount, -4.0);
}

#[test]
fn parentheses_allow_a_negative_power_base() {
    assert_eq!(value("(-2)^2").amount, 4.0);
}

#[test]
fn negative_power_is_exact() {
    assert_eq!(format_value(value("2^-3"), 8), "0.125");
}

#[test]
fn zero_power_is_one() {
    assert_eq!(value("123456789^0").amount, 1.0);
}

#[test]
fn fractional_power_is_rejected() {
    assert_eq!(error("2^0.5"), "Exponent must be an integer");
}

#[test]
fn excessive_power_is_rejected() {
    assert_eq!(error("2^10001"), "Exponent is too large");
}

#[test]
fn unit_bearing_power_is_rejected() {
    assert_eq!(error("(2 km)^2"), "Powers require unitless values");
}

#[test]
fn square_root_of_perfect_square_is_exact() {
    assert_eq!(value("sqrt(81)").amount, 9.0);
}

#[test]
fn square_root_of_rational_square_is_exact() {
    assert_eq!(format_value(value("sqrt(9 / 16)"), 8), "0.75");
}

#[test]
fn irrational_square_root_is_high_precision() {
    assert_eq!(format_value(value("sqrt(2)"), 8), "1.41421356");
}

#[test]
fn square_root_accepts_expressions() {
    assert_eq!(value("sqrt(2^10)").amount, 32.0);
}

#[test]
fn square_root_accepts_decimal_comma() {
    assert_eq!(format_value(value("sqrt(2,25)"), 8), "1.5");
}

#[test]
fn negative_square_root_is_rejected() {
    assert_eq!(
        error("sqrt(-1)"),
        "Square root is undefined for negative values"
    );
}

#[test]
fn unit_bearing_square_root_is_rejected() {
    assert_eq!(error("sqrt(4 km)"), "Square root requires a unitless value");
}

#[test]
fn square_root_requires_parentheses_and_a_value() {
    assert_eq!(error("sqrt 9"), "Expected '(' after sqrt");
    assert_eq!(error("sqrt()"), "Missing value inside sqrt");
}

#[test]
fn nested_parentheses() {
    assert_eq!(value("((2 + 3) * (8 - 6))").amount, 10.0);
}

#[test]
fn division_by_zero_is_infinity() {
    assert!(value("1 / 0").amount.is_infinite());
}

#[test]
fn variables_flow_downward() {
    assert_eq!(
        value("work_hours = 10\nrate = 50\nwork_hours * rate").amount,
        500.0
    );
}

#[test]
fn variables_reevaluate_from_source() {
    assert_eq!(
        value("work_hours = 12\nrate = 50\nwork_hours * rate").amount,
        600.0
    );
}

#[test]
fn variables_may_be_reassigned() {
    assert_eq!(value("x = 2\nx = 7\nx").amount, 7.0);
}

#[test]
fn variable_names_allow_digits_and_underscores() {
    assert_eq!(value("rate_2 = 9\nrate_2").amount, 9.0);
}

#[test]
fn forward_references_are_rejected() {
    assert!(matches!(
        &evaluate_document("future + 1\nfuture = 2")[0],
        LineResult::Error(message) if message.contains("Unknown variable")
    ));
}

#[test]
fn failed_assignments_do_not_enter_scope() {
    assert!(error("x = missing\nx").contains("Unknown variable"));
}

#[test]
fn ans_refers_to_previous_result() {
    assert_eq!(value("40 + 2\nans * 2").amount, 84.0);
}

#[test]
fn prev_refers_to_previous_result() {
    assert_eq!(value("40 + 2\nprev + 8").amount, 50.0);
}

#[test]
fn ans_and_prev_are_synonyms() {
    assert_eq!(value("7\nans + prev").amount, 14.0);
}

#[test]
fn ans_tracks_each_new_result() {
    assert_eq!(value("2\nans * 3\nans + 4").amount, 10.0);
}

#[test]
fn prev_preserves_units() {
    assert_eq!(
        value("5 km\nprev * 2"),
        Value {
            amount: 10.0.into(),
            unit: Some(Unit::Kilometer)
        }
    );
}

#[test]
fn blank_lines_do_not_clear_ans() {
    assert_eq!(value("5\n\nans + 1").amount, 6.0);
}

#[test]
fn comments_do_not_clear_prev() {
    assert_eq!(value("5\n# note\nprev + 1").amount, 6.0);
}

#[test]
fn errors_do_not_clear_ans() {
    assert_eq!(value("5\nmissing\nans + 1").amount, 6.0);
}

#[test]
fn ans_on_first_result_line_is_unknown() {
    assert!(error("ans + 1").contains("Unknown variable"));
}

#[test]
fn blank_lines_preserve_result_rows() {
    assert_eq!(evaluate_document("1\n\n2").len(), 3);
    assert!(matches!(evaluate_document("1\n\n2")[1], LineResult::Blank));
}

#[test]
fn comment_lines_are_blank_results() {
    assert!(matches!(evaluate_document("# hello")[0], LineResult::Blank));
}

#[test]
fn trailing_comments_are_ignored() {
    assert_eq!(value("2 + 3 # five").amount, 5.0);
}

#[test]
fn time_aliases_are_recognized() {
    for alias in [
        "month", "months", "week", "weeks", "day", "days", "h", "hr", "hrs", "hour", "hours",
        "min", "mins", "minute", "minutes", "sec", "secs", "second", "seconds",
    ] {
        assert_eq!(
            Unit::parse(alias).unwrap().family(),
            Family::Time,
            "{alias}"
        );
    }
}

#[test]
fn distance_aliases_are_recognized() {
    for alias in [
        "km",
        "kilometer",
        "kilometers",
        "m",
        "meter",
        "meters",
        "cm",
        "centimeter",
        "centimeters",
        "mm",
        "millimeter",
        "millimeters",
    ] {
        assert_eq!(
            Unit::parse(alias).unwrap().family(),
            Family::Distance,
            "{alias}"
        );
    }
}

#[test]
fn weight_aliases_are_recognized() {
    for alias in [
        "kg",
        "kilogram",
        "kilograms",
        "g",
        "gram",
        "grams",
        "mg",
        "milligram",
        "milligrams",
        "lb",
        "lbs",
        "pound",
        "pounds",
    ] {
        assert_eq!(
            Unit::parse(alias).unwrap().family(),
            Family::Weight,
            "{alias}"
        );
    }
}

#[test]
fn speed_aliases_are_recognized() {
    for alias in ["km/h", "km/hr", "m/s", "mph"] {
        assert_eq!(
            Unit::parse(alias).unwrap().family(),
            Family::Speed,
            "{alias}"
        );
    }
}

#[test]
fn currency_aliases_are_recognized() {
    for alias in ["$", "USD", "€", "EUR", "SEK", "kr", "GBP"] {
        assert_eq!(
            Unit::parse(alias).unwrap().family(),
            Family::Currency,
            "{alias}"
        );
    }
}

#[test]
fn hours_convert_to_seconds() {
    assert_eq!(value("2 hours as seconds").amount, 7200.0);
}

#[test]
fn weeks_convert_to_days() {
    assert_eq!(value("2 weeks as days").amount, 14.0);
}

#[test]
fn months_use_thirty_days() {
    assert_eq!(value("1 month as days").amount, 30.0);
}

#[test]
fn kilometers_convert_to_meters() {
    assert_eq!(value("5 km as m").amount, 5000.0);
}

#[test]
fn meters_convert_to_millimeters() {
    assert_eq!(value("2 m as mm").amount, 2000.0);
}

#[test]
fn kilograms_convert_to_grams() {
    assert_eq!(value("2.5 kg as g").amount, 2500.0);
}

#[test]
fn kilograms_convert_to_pounds() {
    close(value("2.5 kg as lbs").amount, 5.511556554621939);
}

#[test]
fn pounds_convert_to_grams() {
    close(value("1 lb as g").amount, 453.59237);
}

#[test]
fn kilometers_per_hour_convert_to_meters_per_second() {
    close(value("90 km/h as m/s").amount, 25.0);
}

#[test]
fn miles_per_hour_convert_to_meters_per_second() {
    close(value("1 mph as m/s").amount, 0.44704);
}

#[test]
fn cross_unit_time_addition_preserves_left_unit() {
    let result = value("2 hours + 15 minutes");
    close(result.amount, 2.25);
    assert_eq!(result.unit, Some(Unit::Hour));
}

#[test]
fn cross_unit_distance_subtraction_preserves_left_unit() {
    let result = value("5 km - 300 m");
    close(result.amount, 4.7);
    assert_eq!(result.unit, Some(Unit::Kilometer));
}

#[test]
fn quantity_times_scalar_preserves_unit() {
    assert_eq!(value("5 km * 3").unit, Some(Unit::Kilometer));
}

#[test]
fn scalar_times_quantity_preserves_unit() {
    assert_eq!(value("3 * 5 km").unit, Some(Unit::Kilometer));
}

#[test]
fn quantity_divided_by_scalar_preserves_unit() {
    let result = value("5 km / 2");
    assert_eq!(result.unit, Some(Unit::Kilometer));
    close(result.amount, 2.5);
}

#[test]
fn same_family_division_cancels_units() {
    assert_eq!(
        value("5 km / 500 m"),
        Value {
            amount: 10.0.into(),
            unit: None
        }
    );
}

#[test]
fn distance_divided_by_time_derives_kmh() {
    let result = value("500 km / 2 h");
    close(result.amount, 250.0);
    assert_eq!(result.unit, Some(Unit::Kmh));
}

#[test]
fn meters_divided_by_seconds_derives_mps() {
    assert_eq!(
        value("100 m / 10 seconds"),
        Value {
            amount: 10.0.into(),
            unit: Some(Unit::Mps)
        }
    );
}

#[test]
fn speed_times_time_derives_distance() {
    let result = value("90 km/h * 2 h");
    close(result.amount, 180.0);
    assert_eq!(result.unit, Some(Unit::Kilometer));
}

#[test]
fn time_times_speed_derives_distance() {
    let result = value("2 h * 90 km/h");
    close(result.amount, 180.0);
    assert_eq!(result.unit, Some(Unit::Kilometer));
}

#[test]
fn distance_divided_by_speed_derives_time() {
    let result = value("180 km / 90 km/h");
    close(result.amount, 2.0);
    assert_eq!(result.unit, Some(Unit::Hour));
}

#[test]
fn mixed_unit_addition_falls_back_to_scalar() {
    assert_eq!(
        value("2 hours + 3 kg"),
        Value {
            amount: 5.0.into(),
            unit: None
        }
    );
}

#[test]
fn mixed_unit_subtraction_falls_back_to_scalar() {
    assert_eq!(
        value("7 hours - 3 kg"),
        Value {
            amount: 4.0.into(),
            unit: None
        }
    );
}

#[test]
fn mixed_unit_multiplication_falls_back_to_scalar() {
    assert_eq!(
        value("4 m * 2 kg"),
        Value {
            amount: 8.0.into(),
            unit: None
        }
    );
}

#[test]
fn mixed_unit_division_falls_back_to_scalar() {
    assert_eq!(
        value("10 kg / 2 hours"),
        Value {
            amount: 5.0.into(),
            unit: None
        }
    );
}

#[test]
fn different_currencies_fall_back_to_scalar() {
    assert_eq!(
        value("5 USD + 3 EUR"),
        Value {
            amount: 8.0.into(),
            unit: None
        }
    );
}

#[test]
fn dollar_prefix_is_supported() {
    assert_eq!(
        value("$48"),
        Value {
            amount: 48.0.into(),
            unit: Some(Unit::Usd)
        }
    );
}

#[test]
fn euro_prefix_is_supported() {
    assert_eq!(
        value("€120"),
        Value {
            amount: 120.0.into(),
            unit: Some(Unit::Eur)
        }
    );
}

#[test]
fn same_currency_division_is_unitless() {
    assert_eq!(
        value("100 USD / 25 USD"),
        Value {
            amount: 4.0.into(),
            unit: None
        }
    );
}

#[test]
fn unknown_variable_error() {
    assert!(error("nope").contains("Unknown variable"));
}

#[test]
fn invalid_number_error() {
    assert_eq!(error("1.2.3"), "Invalid number");
}

#[test]
fn repeated_comma_decimal_point_is_invalid() {
    assert_eq!(error("1,2,3"), "Invalid number");
}

#[test]
fn mixed_decimal_points_in_one_number_are_invalid() {
    assert_eq!(error("1,2.3"), "Invalid number");
}

#[test]
fn incomplete_expression_error() {
    assert_eq!(error("2 +"), "Incomplete expression");
}

#[test]
fn unexpected_token_error() {
    assert!(error("2 @ 3").contains("Unexpected token"));
}

#[test]
fn missing_closing_parenthesis_error() {
    assert_eq!(error("(2 + 3"), "Missing closing parenthesis");
}

#[test]
fn missing_currency_value_error() {
    assert_eq!(error("$"), "Missing value after currency symbol");
}

#[test]
fn missing_conversion_target_error() {
    assert_eq!(error("2 hours as"), "Missing target unit after 'as'");
}

#[test]
fn unknown_conversion_target_error() {
    assert_eq!(
        error("2 hours as parsecs"),
        "Unknown target unit after 'as'"
    );
}

#[test]
fn incompatible_conversion_error() {
    assert!(error("2 hours as kg").contains("Cannot convert"));
}

#[test]
fn unitless_conversion_error() {
    assert_eq!(error("2 as kg"), "Cannot convert a unitless value");
}

#[test]
fn unitless_divided_by_unit_error() {
    assert_eq!(
        error("10 / 2 hours"),
        "Division by a unit-bearing value is unsupported"
    );
}

#[test]
fn fixed_precision_formatting() {
    assert_eq!(
        format_value(
            Value {
                amount: 4.0.into(),
                unit: None
            },
            2
        ),
        "4"
    );
}

#[test]
fn fractional_trailing_zeroes_are_hidden() {
    assert_eq!(
        format_value(
            Value {
                amount: 100.5.into(),
                unit: None
            },
            2
        ),
        "100.5"
    );
}

#[test]
fn values_are_rounded_to_precision() {
    assert_eq!(
        format_value(
            Value {
                amount: 100.666666.into(),
                unit: None
            },
            2
        ),
        "100.67"
    );
}

#[test]
fn zero_decimal_precision_keeps_integer_zeroes() {
    assert_eq!(
        format_value(
            Value {
                amount: 100.0.into(),
                unit: None
            },
            0
        ),
        "100"
    );
}

#[test]
fn thirty_digit_integer_is_preserved_exactly() {
    assert_eq!(
        format_value(value("452345234523452345235634564353"), 2),
        "452 345 234 523 452 345 235 634 564 353"
    );
}

#[test]
fn huge_integer_addition_is_exact() {
    assert_eq!(
        format_value(value("999999999999999999999999999999 + 1"), 2),
        "1 000 000 000 000 000 000 000 000 000 000"
    );
}

#[test]
fn huge_integer_multiplication_is_exact() {
    assert_eq!(
        remove_thousands_separators(&format_value(
            value("12345678901234567890 * 98765432109876543210"),
            0
        )),
        "1219326311370217952237463801111263526900"
    );
}

#[test]
fn decimal_addition_has_no_binary_float_error() {
    assert_eq!(format_value(value("0.1 + 0.2"), 8), "0.3");
}

#[test]
fn comma_decimal_addition_is_exact() {
    assert_eq!(format_value(value("0,1 + 0,2"), 8), "0.3");
}

#[test]
fn comma_and_period_decimals_can_be_mixed() {
    assert_eq!(format_value(value("1,5 + 2.25"), 8), "3.75");
}

#[test]
fn comma_decimals_work_with_units() {
    assert_eq!(format_value(value("1,5 km as m"), 2), "1 500 m");
}

#[test]
fn rational_cancellation_is_exact() {
    assert_eq!(format_value(value("1 / 3 * 3"), 8), "1");
}

#[test]
fn repeating_fraction_rounds_only_for_display() {
    assert_eq!(format_value(value("1 / 3"), 8), "0.33333333");
}

#[test]
fn display_rounding_can_carry_into_integer_part() {
    assert_eq!(format_value(value("999.999"), 2), "1 000");
}

#[test]
fn negative_half_rounds_away_from_zero() {
    assert_eq!(format_value(value("-1.235"), 2), "-1.24");
}

#[test]
fn tiny_decimal_remains_exact_until_display() {
    assert_eq!(format_value(value("0.000000019"), 8), "0.00000002");
}

#[test]
fn huge_unit_conversion_is_exact() {
    assert_eq!(
        remove_thousands_separators(&format_value(
            value("123456789012345678901234567890 km as m"),
            0
        )),
        "123456789012345678901234567890000 m"
    );
}

#[test]
fn ans_preserves_arbitrary_precision() {
    assert_eq!(
        remove_thousands_separators(&format_value(
            value("999999999999999999999999999999\nans + 1"),
            0
        )),
        "1000000000000000000000000000000"
    );
}

#[test]
fn formatting_uses_narrow_thousands_separator() {
    assert_eq!(
        format_value(
            Value {
                amount: 5000.0.into(),
                unit: None
            },
            0
        ),
        "5 000"
    );
}

#[test]
fn thousands_separator_preserves_fraction() {
    assert_eq!(
        format_value(
            Value {
                amount: 1234567.89.into(),
                unit: None
            },
            2
        ),
        "1 234 567.89"
    );
}

#[test]
fn thousands_separator_preserves_negative_sign() {
    assert_eq!(
        format_value(
            Value {
                amount: (-12345.5).into(),
                unit: None
            },
            2
        ),
        "-12 345.5"
    );
}

#[test]
fn clipboard_removes_thousands_separators() {
    assert_eq!(remove_thousands_separators("1 234 567.89"), "1234567.89");
}

#[test]
fn clipboard_keeps_space_before_unit() {
    assert_eq!(remove_thousands_separators("1 234 km"), "1234 km");
}

#[test]
fn clipboard_keeps_currency_prefix() {
    assert_eq!(remove_thousands_separators("$1 234.5"), "$1234.5");
}

#[test]
fn dollar_format_is_prefixed() {
    assert_eq!(
        format_value(
            Value {
                amount: 48.0.into(),
                unit: Some(Unit::Usd)
            },
            2
        ),
        "$48"
    );
}

#[test]
fn alphabetic_unit_format_is_suffixed() {
    assert_eq!(
        format_value(
            Value {
                amount: 2.0.into(),
                unit: Some(Unit::Hour)
            },
            2
        ),
        "2 hours"
    );
}

#[test]
fn infinity_formatting() {
    assert_eq!(
        format_value(
            Value {
                amount: f64::INFINITY.into(),
                unit: None
            },
            2
        ),
        "Infinity"
    );
}
