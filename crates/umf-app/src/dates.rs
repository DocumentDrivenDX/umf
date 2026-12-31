// SPDX-License-Identifier: MIT OR Apache-2.0
//! Proleptic Gregorian dates and RFC 3339 instants, all UTC (CONTRACT-091 "Dates and times").
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date(pub i64);

#[derive(Clone, Debug)]
pub struct Instant {
    pub seconds: i64,
    pub fraction: String,
    pub text: String,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn month_length(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    pub fn from_ymd(year: i64, month: i64, day: i64) -> Option<Self> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return None;
        }
        if day < 1 || day > month_length(year, month) {
            return None;
        }
        let shifted_year = if month <= 2 { year - 1 } else { year };
        let era = shifted_year.div_euclid(400);
        let year_of_era = shifted_year - era * 400;
        let month_index = (month + 9) % 12;
        let day_of_year = (153 * month_index + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Some(Self(era * 146_097 + day_of_era - 719_468))
    }

    pub fn ymd(self) -> (i64, i64, i64) {
        let shifted = self.0 + 719_468;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_index = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_index + 2) / 5 + 1;
        let month = if month_index < 10 {
            month_index + 3
        } else {
            month_index - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let number = |range: std::ops::Range<usize>| -> Option<i64> {
            let part = &text[range];
            part.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| part.parse().ok())?
        };
        Self::from_ymd(number(0..4)?, number(5..7)?, number(8..10)?)
    }

    pub fn add_days(self, days: i64) -> Option<Self> {
        let moved = Self(self.0.checked_add(days)?);
        (1..=9999).contains(&moved.ymd().0).then_some(moved)
    }

    pub fn start_of_month(self) -> Self {
        let (year, month, _) = self.ymd();
        Self::from_ymd(year, month, 1).unwrap_or(self)
    }

    pub fn start_of_week(self) -> Self {
        let weekday = (self.0 + 3).rem_euclid(7);
        Self(self.0 - weekday)
    }

    pub fn month_text(self) -> String {
        let (year, month, _) = self.ymd();
        format!("{year:04}-{month:02}")
    }

    pub fn short(self, clock_year: i64) -> String {
        let (year, month, day) = self.ymd();
        let base = format!("{day} {}", MONTHS[(month - 1) as usize]);
        if year == clock_year {
            base
        } else {
            format!("{base} {year}")
        }
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (year, month, day) = self.ymd();
        write!(formatter, "{year:04}-{month:02}-{day:02}")
    }
}

impl Instant {
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() < 20 || !bytes.is_ascii() {
            return None;
        }
        let date = Date::parse(&text[..10])?;
        if !matches!(bytes[10], b'T' | b't') || bytes[13] != b':' || bytes[16] != b':' {
            return None;
        }
        let two = |at: usize| -> Option<i64> {
            let part = &text[at..at + 2];
            part.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| part.parse().ok())?
        };
        let (hour, minute, second) = (two(11)?, two(14)?, two(17)?);
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let mut at = 19;
        let mut fraction = String::new();
        if bytes[at] == b'.' {
            let end = text[at + 1..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(text.len(), |offset| at + 1 + offset);
            if end == at + 1 {
                return None;
            }
            fraction = text[at + 1..end].trim_end_matches('0').to_string();
            at = end;
        }
        let offset_seconds = match &text[at..] {
            "Z" | "z" => 0,
            zone if zone.len() == 6
                && matches!(zone.as_bytes()[0], b'+' | b'-')
                && zone.as_bytes()[3] == b':' =>
            {
                let (zone_hour, zone_minute) = (two(at + 1)?, two(at + 4)?);
                if zone_hour > 23 || zone_minute > 59 {
                    return None;
                }
                let magnitude = zone_hour * 3600 + zone_minute * 60;
                if zone.starts_with('-') {
                    -magnitude
                } else {
                    magnitude
                }
            }
            _ => return None,
        };
        let seconds = date.0 * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds;
        Some(Self {
            seconds,
            fraction,
            text: text.to_string(),
        })
    }

    pub fn date(&self) -> Date {
        Date(self.seconds.div_euclid(86_400))
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        self.seconds.cmp(&other.seconds).then_with(|| {
            let width = self.fraction.len().max(other.fraction.len());
            let pad = |text: &str| format!("{text:0<width$}");
            pad(&self.fraction).cmp(&pad(&other.fraction))
        })
    }

    pub fn seconds_until(&self, other: &Self) -> String {
        let width = self.fraction.len().max(other.fraction.len());
        let scaled = |instant: &Self| -> i128 {
            let digits = format!("{:0<width$}", instant.fraction);
            let fraction: i128 = if digits.is_empty() {
                0
            } else {
                digits.parse().unwrap_or(0)
            };
            i128::from(instant.seconds) * 10i128.pow(width as u32) + fraction
        };
        let difference = scaled(other) - scaled(self);
        if width == 0 {
            return difference.to_string();
        }
        let unit = 10i128.pow(width as u32);
        let sign = if difference < 0 { "-" } else { "" };
        let magnitude = difference.abs();
        format!("{sign}{}.{:0>width$}", magnitude / unit, magnitude % unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip_and_weekdays() {
        let date = Date::parse("2026-12-31").unwrap();
        assert_eq!(date.to_string(), "2026-12-31");
        assert_eq!(Date::parse("1970-01-01").unwrap().0, 0);
        assert_eq!(date.start_of_week().to_string(), "2026-12-28");
        assert!(Date::parse("2026-02-29").is_none());
        assert_eq!(
            Date::parse("2028-02-29")
                .unwrap()
                .add_days(1)
                .unwrap()
                .to_string(),
            "2028-03-01"
        );
    }

    #[test]
    fn instants_compare_by_exact_time() {
        let a = Instant::parse("2026-01-01T10:00:00+02:00").unwrap();
        let b = Instant::parse("2026-01-01T08:00:00.000Z").unwrap();
        assert_eq!(a.compare(&b), Ordering::Equal);
        assert_eq!(
            a.seconds_until(&Instant::parse("2026-01-01T09:30:00.5Z").unwrap()),
            "5400.5"
        );
    }
}
