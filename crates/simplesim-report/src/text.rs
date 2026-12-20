//! Number and date text for the report.

/// A number without needless decimals: `1` for 1.0, `2.5` for 2.5, `0.001` for 0.001, and
/// four significant digits for big and small values.
pub fn number(value: f64) -> String {
    if !value.is_finite() {
        return "-".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let a = value.abs();
    let text = if !(1.0e-3..1.0e6).contains(&a) {
        format!("{value:.3e}")
    } else if a >= 1000.0 {
        format!("{value:.1}")
    } else if a >= 100.0 {
        format!("{value:.2}")
    } else if a >= 1.0 {
        format!("{value:.3}")
    } else {
        format!("{value:.4}")
    };
    if let Some((mantissa, exponent)) = text.split_once('e') {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{exponent}");
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Today's date (UTC) as "2026-12-20".
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date_from_days((secs / 86_400) as i64)
}

/// The date `days` after 1970-01-01 as "YYYY-MM-DD" (the civil-from-days rule of the
/// proleptic Gregorian calendar).
pub fn date_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        assert_eq!(number(1.0), "1");
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(210_000.0), "210000");
        assert_eq!(number(0.3), "0.3");
        assert_eq!(number(123.456), "123.46");
        assert_eq!(number(f64::NAN), "-");
        assert_eq!(number(7.85e-9), "7.85e-9");
        assert_eq!(number(2.0e7), "2e7");
    }

    #[test]
    fn dates_come_out_right() {
        assert_eq!(date_from_days(0), "1970-01-01");
        assert_eq!(date_from_days(20_807), "2026-12-20");
        assert_eq!(date_from_days(19_782), "2024-02-29");
    }
}
