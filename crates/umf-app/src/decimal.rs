// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exact decimals of at most 38 significant digits (CONTRACT-091 "Values and types").
use std::cmp::Ordering;

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

pub const MAX_DIGITS: usize = 38;
const DIVISION_PLACES: u32 = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decimal {
    mantissa: BigInt,
    scale: u32,
}

fn pow10(exponent: u32) -> BigInt {
    num_traits::pow(BigInt::from(10u8), exponent as usize)
}

impl Decimal {
    fn new(mantissa: BigInt, scale: u32) -> Self {
        let ten = BigInt::from(10u8);
        let (mut mantissa, mut scale) = (mantissa, scale);
        while scale > 0 {
            let (quotient, remainder) = mantissa.div_rem(&ten);
            if !remainder.is_zero() {
                break;
            }
            mantissa = quotient;
            scale -= 1;
        }
        if mantissa.is_zero() {
            scale = 0;
        }
        Self { mantissa, scale }
    }

    pub fn from_i64(value: i64) -> Self {
        Self::new(BigInt::from(value), 0)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (body, exponent) = match text.find(['e', 'E']) {
            Some(at) => (&text[..at], text[at + 1..].parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (negative, digits) = match body.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, body.strip_prefix('+').unwrap_or(body)),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty()) || !all_digits(whole) || !all_digits(fraction)
        {
            return None;
        }
        if exponent.unsigned_abs() > 400 {
            return None;
        }
        let mut mantissa: BigInt = format!("{whole}{fraction}").parse().ok()?;
        if negative {
            mantissa = -mantissa;
        }
        let scale = fraction.len() as i64 - exponent as i64;
        if scale >= 0 {
            Some(Self::new(mantissa, scale as u32))
        } else {
            Some(Self::new(mantissa * pow10((-scale) as u32), 0))
        }
    }

    pub fn significant_digits(&self) -> usize {
        self.mantissa.abs().to_string().len()
    }

    pub fn within_limit(&self) -> bool {
        self.significant_digits() <= MAX_DIGITS
    }

    pub fn is_zero(&self) -> bool {
        self.mantissa.is_zero()
    }

    pub fn to_i64(&self) -> Option<i64> {
        if self.scale == 0 {
            self.mantissa.to_i64()
        } else {
            None
        }
    }

    fn aligned(&self, other: &Self) -> (BigInt, BigInt, u32) {
        let scale = self.scale.max(other.scale);
        (
            &self.mantissa * pow10(scale - self.scale),
            &other.mantissa * pow10(scale - other.scale),
            scale,
        )
    }

    pub fn add(&self, other: &Self) -> Self {
        let (left, right, scale) = self.aligned(other);
        Self::new(left + right, scale)
    }

    pub fn sub(&self, other: &Self) -> Self {
        let (left, right, scale) = self.aligned(other);
        Self::new(left - right, scale)
    }

    pub fn mul(&self, other: &Self) -> Self {
        Self::new(&self.mantissa * &other.mantissa, self.scale + other.scale)
    }

    pub fn neg(&self) -> Self {
        Self::new(-&self.mantissa, self.scale)
    }

    pub fn div(&self, other: &Self) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        let numerator = &self.mantissa * pow10(DIVISION_PLACES + other.scale);
        let denominator = &other.mantissa * pow10(self.scale);
        Some(Self::new(
            div_round_half_away(&numerator, &denominator),
            DIVISION_PLACES,
        ))
    }

    pub fn round(&self, places: i64) -> Self {
        if places >= self.scale as i64 {
            return self.clone();
        }
        if places >= 0 {
            let drop = self.scale - places as u32;
            return Self::new(
                div_round_half_away(&self.mantissa, &pow10(drop)),
                places as u32,
            );
        }
        let unit = pow10((-places) as u32) * pow10(self.scale);
        Self::new(
            div_round_half_away(&self.mantissa, &unit) * pow10((-places) as u32),
            0,
        )
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let (left, right, _) = self.aligned(other);
        left.cmp(&right)
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn div_round_half_away(numerator: &BigInt, denominator: &BigInt) -> BigInt {
    let negative = numerator.is_negative() != denominator.is_negative();
    let (numerator, denominator) = (numerator.abs(), denominator.abs());
    let (quotient, remainder) = numerator.div_rem(&denominator);
    let double = remainder * 2u8;
    let quotient = if double >= denominator {
        quotient + BigInt::one()
    } else {
        quotient
    };
    if negative {
        -quotient
    } else {
        quotient
    }
}

impl std::fmt::Display for Decimal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let digits = self.mantissa.abs().to_string();
        let sign = if self.mantissa.is_negative() { "-" } else { "" };
        if self.scale == 0 {
            return write!(formatter, "{sign}{digits}");
        }
        let scale = self.scale as usize;
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let (whole, fraction) = padded.split_at(padded.len() - scale);
        write!(formatter, "{sign}{whole}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn arithmetic_is_exact() {
        assert_eq!(d("0.1").add(&d("0.2")).to_string(), "0.3");
        assert_eq!(d("1.0"), d("1"));
        assert_eq!(d("-2.5").round(0).to_string(), "-3");
        assert_eq!(
            d("1").div(&d("3")).unwrap().to_string(),
            "0.3333333333333333"
        );
        assert_eq!(
            d("2").div(&d("3")).unwrap().to_string(),
            "0.6666666666666667"
        );
        assert!(d("1").div(&d("0")).is_none());
        assert_eq!(d("1250").round(-2).to_string(), "1300");
    }
}
