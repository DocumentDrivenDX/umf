// SPDX-License-Identifier: MIT OR Apache-2.0
//! Values as people write them: `number`, `duration-hours` and `parse-date` (CONTRACT-091).
use crate::dates::{Date, Instant};
use crate::decimal::Decimal;

pub fn number(text: &str) -> Option<Decimal> {
    let stripped: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '$' | '€' | '£' | '¥' | '%'))
        .collect();
    let (negative, body) = match stripped
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) => (true, inner.to_string()),
        None => (false, stripped),
    };
    let (sign, body) = match body.strip_prefix('-') {
        Some(rest) => (true, rest.to_string()),
        None => (false, body.strip_prefix('+').unwrap_or(&body).to_string()),
    };
    let last_dot = body.rfind('.');
    let last_comma = body.rfind(',');
    let normal = match (last_dot, last_comma) {
        (Some(dot), Some(comma)) if comma > dot => body.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => body.replace(',', ""),
        (None, Some(comma)) => {
            let commas = body.matches(',').count();
            let after = body.len() - comma - 1;
            if commas == 1 && after != 3 {
                body.replace(',', ".")
            } else {
                body.replace(',', "")
            }
        }
        (Some(_), None) if body.matches('.').count() > 1 => return None,
        _ => body,
    };
    let magnitude = Decimal::parse(&normal).filter(|_| !normal.contains(['e', 'E', '+', '-']))?;
    let value = if negative != sign {
        magnitude.neg()
    } else {
        magnitude
    };
    value.within_limit().then_some(value)
}

fn clock_part(part: &str, width: std::ops::RangeInclusive<usize>) -> Option<i64> {
    (width.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| part.parse().ok())?
}

pub fn duration_hours(text: &str) -> Option<Decimal> {
    let lowered = text.trim().to_lowercase();
    if lowered.is_empty() {
        return None;
    }
    if lowered.contains(':') {
        let parts: Vec<&str> = lowered.split(':').collect();
        let seconds = match parts.as_slice() {
            [hours, minutes] => clock_part(hours, 1..=6)? * 3600 + minute_or_second(minutes)? * 60,
            [hours, minutes, seconds] => {
                clock_part(hours, 1..=6)? * 3600
                    + minute_or_second(minutes)? * 60
                    + minute_or_second(seconds)?
            }
            _ => return None,
        };
        return duration_from_seconds(Decimal::from_i64(seconds));
    }
    match unit_form(&lowered) {
        Some(hours) => Some(hours),
        None => number(&lowered).map(|hours| hours.round(4)),
    }
}

fn minute_or_second(part: &str) -> Option<i64> {
    clock_part(part, 2..=2).filter(|value| *value < 60)
}

fn duration_from_seconds(seconds: Decimal) -> Option<Decimal> {
    seconds
        .div(&Decimal::from_i64(3600))
        .map(|hours| hours.round(4))
}

fn unit_form(text: &str) -> Option<Decimal> {
    let mut total = Decimal::from_i64(0);
    let mut rest = text.trim_start();
    let mut seen = false;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let amount = Decimal::parse(&rest[..digits]).filter(|_| digits > 0)?;
        rest = rest[digits..].trim_start();
        let unit_end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let factor: i64 = match &rest[..unit_end] {
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            _ => return None,
        };
        total = total.add(&amount.mul(&Decimal::from_i64(factor)));
        rest = rest[unit_end..].trim_start();
        seen = true;
    }
    if !seen {
        return None;
    }
    duration_from_seconds(total)
}

pub fn parse_date(text: &str, order: &str) -> Option<Date> {
    let text = text.trim();
    if let Some(date) = Date::parse(text) {
        return Some(date);
    }
    if let Some(instant) = Instant::parse(text) {
        return Some(instant.date());
    }
    let separator = ['/', '.', '-']
        .into_iter()
        .find(|separator| text.contains(*separator))?;
    let parts: Vec<&str> = text.split(separator).collect();
    let [first, second, third] = parts.as_slice() else {
        return None;
    };
    if text
        .chars()
        .any(|c| !(c.is_ascii_digit() || c == separator))
    {
        return None;
    }
    let (year, month, day) = if first.len() == 4 {
        (*first, *second, *third)
    } else {
        match order {
            "DMY" => (*third, *second, *first),
            "YMD" => (*first, *second, *third),
            _ => (*third, *first, *second),
        }
    };
    let month = clock_part(month, 1..=2)?;
    let day = clock_part(day, 1..=2)?;
    let year = match year.len() {
        4 => clock_part(year, 4..=4)?,
        2 => 2000 + clock_part(year, 2..=2)?,
        _ => return None,
    };
    Date::from_ymd(year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_values() {
        let n = |text: &str| number(text).map(|value| value.to_string());
        assert_eq!(n("$1,234.50").as_deref(), Some("1234.5"));
        assert_eq!(n("1.234,50").as_deref(), Some("1234.5"));
        assert_eq!(n("12,5").as_deref(), Some("12.5"));
        assert_eq!(n("(40)").as_deref(), Some("-40"));
        assert_eq!(n("abc"), None);
        let h = |text: &str| duration_hours(text).map(|value| value.to_string());
        assert_eq!(h("1:30").as_deref(), Some("1.5"));
        assert_eq!(h("1h 30m").as_deref(), Some("1.5"));
        assert_eq!(h("45 min").as_deref(), Some("0.75"));
        assert_eq!(h("30s").as_deref(), Some("0.0083"));
        assert_eq!(h("2.5").as_deref(), Some("2.5"));
        assert_eq!(
            parse_date("3/4/26", "MDY")
                .map(|d| d.to_string())
                .as_deref(),
            Some("2026-03-04")
        );
        assert_eq!(
            parse_date("3/4/2026", "DMY")
                .map(|d| d.to_string())
                .as_deref(),
            Some("2026-04-03")
        );
        assert_eq!(parse_date("2/30/2026", "MDY"), None);
    }
}
