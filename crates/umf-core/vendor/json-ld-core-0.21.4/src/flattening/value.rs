// Exact equality for unordered flattened property values. List positions are
// never compared here, and the node map retains the first spelling.
use crate::{object::Literal, IndexedObject, Value};
use json_syntax::Value as Json;
use num_bigint::BigInt;
use std::hash::Hash;

pub(super) fn equivalent<I: Eq + Hash, B: Eq + Hash>(
	a: &IndexedObject<I, B>,
	b: &IndexedObject<I, B>,
) -> bool {
	if a.index() != b.index() {
		return false;
	}
	match (a.as_value(), b.as_value()) {
		(
			Some(Value::Literal(Literal::Number(a), at)),
			Some(Value::Literal(Literal::Number(b), bt)),
		) => at == bt && equal_numbers(a.as_str(), b.as_str()),
		(Some(Value::Json(a)), Some(Value::Json(b))) => equal_json(a, b),
		_ => a.equivalent(b),
	}
}

fn equal_numbers(a: &str, b: &str) -> bool {
	a == b || decimal(a) == decimal(b)
}

// The inputs are validated JSON number tokens. Compare the sign even when the
// coefficient is zero, and keep the exponent exact at arbitrary magnitude.
fn decimal(token: &str) -> (bool, String, BigInt) {
	let negative = token.starts_with('-');
	let token = token.strip_prefix('-').unwrap_or(token);
	let (mantissa, exponent) = token.split_once(['e', 'E']).unwrap_or((token, "0"));
	let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
	let digits = format!("{whole}{fraction}");
	let significant = digits.trim_start_matches('0');
	let coefficient = significant.trim_end_matches('0');
	if coefficient.is_empty() {
		return (negative, String::new(), BigInt::ZERO);
	}
	let power = exponent.parse::<BigInt>().expect("valid JSON exponent") - fraction.len()
		+ (significant.len() - coefficient.len());
	(negative, coefficient.to_owned(), power)
}

fn equal_json(a: &Json, b: &Json) -> bool {
	match (a, b) {
		(Json::Number(a), Json::Number(b)) => equal_numbers(a.as_str(), b.as_str()),
		(Json::Array(a), Json::Array(b)) => {
			a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal_json(a, b))
		}
		(Json::Object(a), Json::Object(b)) => {
			if a.len() != b.len() {
				return false;
			}
			let mut a: Vec<_> = a.iter().collect();
			let mut b: Vec<_> = b.iter().collect();
			a.sort_by(|a, b| a.key.cmp(&b.key));
			b.sort_by(|a, b| a.key.cmp(&b.key));
			a.into_iter()
				.zip(b)
				.all(|(a, b)| a.key == b.key && equal_json(&a.value, &b.value))
		}
		_ => a == b,
	}
}
