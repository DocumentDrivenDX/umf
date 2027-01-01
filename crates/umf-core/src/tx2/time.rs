// SPDX-License-Identifier: MIT OR Apache-2.0
//! CONTRACT-911 timestamps and the receipt horizon.
use serde_json::{Map, Value};

use super::{diagnostics, text};
use crate::read_sets::Diag;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Horizon {
    Ok,
    Invalid,
    ReceiptExpired,
}

impl Horizon {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Invalid => "invalid",
            Self::ReceiptExpired => "receipt_expired",
        }
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn bad(path: &str, message: &str) -> Diag {
    Diag::new("TX2_TIMESTAMP_INVALID", path, message)
}

/// A strict UTC RFC 3339 timestamp ending in `Z`, as milliseconds since the epoch.
pub fn parse_utc_rfc3339_ms(text: &str, path: &str) -> Result<i64, Diag> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[bytes.len() - 1] != b'Z' || !text.is_ascii() {
        return Err(bad(
            path,
            "issued_at must be a strict UTC RFC 3339 timestamp ending in Z",
        ));
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return Err(bad(
            path,
            "issued_at must use YYYY-MM-DDTHH:MM:SS[.fff]Z format",
        ));
    }
    let number = |slice: &str| -> Result<u32, Diag> {
        if !slice.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad(path, "invalid digit in UTC timestamp"));
        }
        slice
            .parse::<u32>()
            .map_err(|_| bad(path, "invalid integer in UTC timestamp"))
    };
    let year = i64::from(number(&text[0..4])?);
    let month = number(&text[5..7])?;
    let day = number(&text[8..10])?;
    let hour = number(&text[11..13])?;
    let minute = number(&text[14..16])?;
    let second = number(&text[17..19])?;
    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(bad(path, "calendar date or clock value out of range"));
    }
    let fraction = &text[19..bytes.len() - 1];
    let millis: i64 = if fraction.is_empty() {
        0
    } else {
        let digits = fraction.strip_prefix('.').unwrap_or("");
        if digits.is_empty() || digits.len() > 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad(path, "invalid fractional seconds in UTC timestamp"));
        }
        let mut padded = digits.to_string();
        while padded.len() < 3 {
            padded.push('0');
        }
        padded[0..3]
            .parse::<i64>()
            .map_err(|_| bad(path, "invalid fractional milliseconds"))?
    };
    let days = days_from_civil(year, month, day);
    let seconds =
        days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second);
    Ok(seconds * 1_000 + millis)
}

/// CONTRACT-911: an `issued_at` ahead of the store clock by more than the future skew is
/// `Invalid`; one earlier than `max(horizon, store_now - retention)` is `ReceiptExpired`.
pub fn check_horizon(
    issued_at_ms: i64,
    store_now_ms: i64,
    persisted_horizon_ms: Option<i64>,
    retention_ms: i64,
    future_skew_ms: i64,
) -> Result<Horizon, Diag> {
    if retention_ms < 1 || future_skew_ms < 0 {
        return Err(Diag::new(
            "INVALID",
            "/retention",
            "retention_ms must be positive and future_skew_ms non-negative",
        ));
    }
    if issued_at_ms > store_now_ms.saturating_add(future_skew_ms) {
        return Ok(Horizon::Invalid);
    }
    let floor = store_now_ms.saturating_sub(retention_ms);
    let effective = persisted_horizon_ms.map_or(floor, |horizon| horizon.max(floor));
    Ok(if issued_at_ms < effective {
        Horizon::ReceiptExpired
    } else {
        Horizon::Ok
    })
}

fn instant(request: &Value, key: &str) -> Result<Option<i64>, Diag> {
    match text(request, key) {
        Some(value) => parse_utc_rfc3339_ms(value, &format!("/{key}")).map(Some),
        None if request.get(key).is_none_or(Value::is_null) => Ok(None),
        None => Err(Diag::new(
            "INVALID",
            format!("/{key}"),
            "A timestamp is a string",
        )),
    }
}

fn integer(request: &Value, key: &str) -> Result<i64, Diag> {
    request
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| Diag::new("INVALID", format!("/{key}"), "An integer is required"))
}

/// `actions/tx2/checkHorizon`: `{issued_at, store_now, horizon?, retention_ms, future_skew_ms}`
/// to `{verdict: "ok" | "invalid" | "receipt_expired"}`.
pub fn check_horizon_request(request: &Value) -> Value {
    let run = || -> Result<Horizon, Diag> {
        let issued = instant(request, "issued_at")?
            .ok_or_else(|| Diag::new("INVALID", "/issued_at", "issued_at is required"))?;
        let now = instant(request, "store_now")?
            .ok_or_else(|| Diag::new("INVALID", "/store_now", "store_now is required"))?;
        let horizon = instant(request, "horizon")?;
        check_horizon(
            issued,
            now,
            horizon,
            integer(request, "retention_ms")?,
            integer(request, "future_skew_ms")?,
        )
    };
    match run() {
        Ok(verdict) => {
            let mut map = Map::new();
            map.insert("verdict".into(), verdict.name().into());
            Value::Object(map)
        }
        Err(diag) => diagnostics(&[diag]),
    }
}
