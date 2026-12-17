// SPDX-License-Identifier: MIT OR Apache-2.0
use num_bigint::BigInt;
use num_traits::{FromPrimitive, Signed, ToPrimitive};
use saphyr_parser::{Event, Parser, ScalarStyle, ScanProfile};

use crate::{
    context::Context,
    error::EngineError,
    python_value::{PyText, PythonConsumerValue},
    value::{Utf16, Value},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Json,
    Yaml,
}

pub fn stringify_compact(value: &Value) -> Result<Utf16, EngineError> {
    let mut out = String::new();
    write_json(value, &mut out)?;
    Ok(Utf16::from(out))
}

/// Compact ECMAScript-compatible JSON serialization with cooperative work
/// metering before the output buffer is allocated.
pub fn stringify_compact_metered(
    value: &Value,
    ctx: &mut Context<'_>,
) -> Result<Utf16, EngineError> {
    let mut remaining = usize::MAX;
    measure_json(value, &mut remaining, ctx)?;
    let units = usize::MAX - remaining;
    ctx.charge_work(units, Utf16::default())?;
    let mut out = String::with_capacity(units);
    write_json(value, &mut out)?;
    Ok(Utf16::from(out))
}

/// Admit the compact JSON text size without serializing the value.
pub(crate) fn check_compact_json_text_limit(
    value: &Value,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let mut remaining = ctx.limits().max_text_units;
    measure_json(value, &mut remaining, ctx)
}

fn subtract_json_units(remaining: &mut usize, units: usize) -> Result<(), EngineError> {
    *remaining = remaining
        .checked_sub(units)
        .ok_or_else(|| fail("LIMIT", "Serialized JSON text exceeds limit"))?;
    Ok(())
}

// Plain JSON and the JSON-compatible YAML profile have no lossless
// representation for non-finite binary64 values. Tagged wire carries those bits.
pub(crate) fn document_number_token(value: f64) -> Result<String, EngineError> {
    if !value.is_finite() {
        return Err(fail("NUMBER", "Non-finite number requires tagged encoding"));
    }
    Ok(finite_number_token(value))
}

/// Preserve binary64 identity in canonical comparisons and digest preimages.
pub(crate) fn canonical_number_token(value: f64) -> String {
    if value.is_nan() {
        format!("NaN:{:016x}", value.to_bits())
    } else if value.is_infinite() {
        crate::ecma_number_to_string(value)
    } else {
        finite_number_token(value)
    }
}

fn finite_number_token(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0".to_owned();
    }
    let shortest = crate::ecma_number_to_string(value);
    if value.abs() >= 9_007_199_254_740_992.0 {
        // Every binary64 in this range is integral. Shortest-roundtrip
        // formatting can spell a different mathematical integer.
        let exact = format!("{value:.0}");
        if decimal_canonical(&shortest) != decimal_canonical(&exact) {
            return exact;
        }
    }
    shortest
}

fn measure_json(
    value: &Value,
    remaining: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    ctx.charge_work(1, Utf16::default())?;
    match value {
        Value::Null | Value::Bool(true) => subtract_json_units(remaining, 4),
        Value::Bool(false) => subtract_json_units(remaining, 5),
        Value::Number(n) => subtract_json_units(remaining, document_number_token(*n)?.len()),
        Value::String(s) => measure_string(s, remaining, ctx),
        Value::Array(items) => {
            subtract_json_units(remaining, 2 + items.len().saturating_sub(1))?;
            for item in items {
                measure_json(item, remaining, ctx)?;
            }
            Ok(())
        }
        Value::Object(items) => {
            ctx.charge_work_u64(order_work(items.len()), Utf16::default())?;
            subtract_json_units(remaining, 2 + items.len().saturating_sub(1))?;
            for (key, item) in items {
                measure_string(key, remaining, ctx)?;
                subtract_json_units(remaining, 1)?;
                measure_json(item, remaining, ctx)?;
            }
            Ok(())
        }
    }
}
fn measure_string(
    value: &Utf16,
    remaining: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let u = value.units();
    // Every original code unit contributes at least one unit, plus the quotes.
    subtract_json_units(remaining, u.len() + 2)?;
    let mut i = 0;
    while i < u.len() {
        if i % 1024 == 0 {
            poll_output(ctx)?;
        }
        let unit = u[i];
        let escape_extra = match unit {
            0x22 | 0x5c | 0x08 | 0x0c | 0x0a | 0x0d | 0x09 => 1,
            0..=0x1f => 5,
            0xd800..=0xdbff if i + 1 < u.len() && (0xdc00..=0xdfff).contains(&u[i + 1]) => {
                i += 1;
                0
            }
            0xd800..=0xdfff => 5,
            _ => 0,
        };
        subtract_json_units(remaining, escape_extra)?;
        i += 1;
    }
    Ok(())
}

/// Parse the YAML 1.2 event stream into the UMF value model. Aliases, tags,
/// duplicate keys and non-string mapping keys are rejected before admission.
pub fn read_json_value(
    source: &[u16],
    format: Format,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    read_json_value_inner(source, format, ctx, false)
}

/// Private owned CoreJSON handoff. No public format/profile selector exists.
pub(crate) fn read_construction_json_owned(source:&[u16],ctx:&mut Context<'_>)->Result<Value,EngineError> {
    read_construction_json_owned_inner(source,ctx,#[cfg(test)] None)
}
#[cfg(test)]
fn read_construction_json_owned_with_events(source:&[u16],ctx:&mut Context<'_>,observer:&mut dyn FnMut(&'static str))->Result<Value,EngineError> {
    read_construction_json_owned_inner(source,ctx,Some(observer))
}
/// Constructible only by the completed private parser, never by an Arc/hash.
#[derive(Debug)]
pub(crate) struct CompletedOwnedJson {
    value:std::sync::Arc<Value>,
    structure:Option<std::sync::Arc<crate::schema::admitted_structure::Structure>>,
    limits:crate::context::Limits,
    lifetime:std::sync::Arc<()>,
}
impl CompletedOwnedJson {
    pub(crate) fn value(&self)->&std::sync::Arc<Value>{&self.value}
    pub(crate) fn structure(&self)->Option<&std::sync::Arc<crate::schema::admitted_structure::Structure>>{self.structure.as_ref()}
    pub(crate) fn compatible(&self,ctx:&mut Context<'_>)->Result<bool,EngineError>{
        ctx.charge_work(3,Utf16::default())?;
        Ok(self.limits==ctx.limits()&&ctx.schema_construction.as_ref().is_some_and(|s|s.borrow().has_lifetime(&self.lifetime)))
    }
}
pub(crate) fn read_construction_json_completed(source:&[u16],ctx:&mut Context<'_>)->Result<CompletedOwnedJson,EngineError>{
    read_construction_json_completed_impl(source,ctx,#[cfg(test)] None)
}
#[cfg(test)]
pub(crate) fn read_construction_json_completed_with_events(source:&[u16],ctx:&mut Context<'_>,observer:&mut dyn FnMut(&'static str))->Result<CompletedOwnedJson,EngineError>{
    read_construction_json_completed_impl(source,ctx,Some(observer))
}
fn read_construction_json_completed_impl(source:&[u16],ctx:&mut Context<'_>,#[cfg(test)] observer:Option<&mut dyn FnMut(&'static str)>)->Result<CompletedOwnedJson,EngineError>{
    if !ctx.in_codegen_construction(){return Err(fail("RESOURCE_PROFILE_UNAVAILABLE","Completed reader requires a private construction lifetime"));}
    let (value,structure)=read_construction_json_owned_full(source,ctx,#[cfg(test)] observer)?;
    let lifetime=crate::schema::admitted_bank::construction_lifetime(ctx)?;
    ctx.charge_work(std::mem::size_of::<CompletedOwnedJson>().div_ceil(std::mem::size_of::<usize>()).saturating_add(2),Utf16::default())?;
    Ok(CompletedOwnedJson{value:std::sync::Arc::new(value),structure,limits:ctx.limits(),lifetime})
}
fn read_construction_json_owned_inner(source:&[u16],ctx:&mut Context<'_>,#[cfg(test)] observer:Option<&mut dyn FnMut(&'static str)>)->Result<Value,EngineError> {
    read_construction_json_owned_full(source,ctx,#[cfg(test)] observer).map(|(value,_)|value)
}
fn read_construction_json_owned_full(source:&[u16],ctx:&mut Context<'_>,#[cfg(test)] observer:Option<&mut dyn FnMut(&'static str)>)->Result<(Value,Option<std::sync::Arc<crate::schema::admitted_structure::Structure>>),EngineError> {
    if !ctx.in_codegen_construction() { return read_json_value(source,Format::Json,ctx).map(|v|(v,None)); }
    if ctx.profile()==crate::ResourceProfile::HardIsolated {return Err(fail("RESOURCE_PROFILE_UNAVAILABLE","HardIsolated resource profile is unavailable"));}
    if source.len()>ctx.limits().max_text_units {return Err(fail("LIMIT","Source text limit exceeded"));}
    ctx.charge_text(source.len(),Utf16::default())?;
    #[cfg(test)]
    let mut observer=observer;
    #[cfg(test)]
    if let Some(event)=observer.as_deref_mut(){event("source-text-admitted");}
    crate::schema::admitted_structure::closed::with_root(|root|{
    let mut parser=JsonParser::<_,CoreJsonBuilder,_>::with_metadata(source,ctx,closed_metadata::ClosedMetadata{root:Some(root)});
    parser.construction_owned=true;
    #[cfg(test)]
    { parser.construction_observer=observer.map(|o|{let o:&mut dyn FnMut(&'static str)=o;o}); }
    let value=parser.parse()?;
    // Full grammar, numeric/duplicates and trailing-input checks must succeed
    // before completed metadata or a public owning receipt can be returned.
    parser.ctx.charge_work(1,Utf16::default())?;
    parser.construction_event("owned-handoff");
    let final_count=parser.values;
    let structure=parser.metadata_call(|metadata,ctx,event|metadata.complete(final_count,ctx,event))?;
    parser.ctx.charge_work(1,Utf16::default())?;
    parser.construction_event("owned-publication");
    Ok((value,structure))
    })
}

/// Read a JSON-compatible value with the TypeScript JSON preflight ordering.
/// This is intended for the explicitly selected Node/WASM serialization alias;
/// generic Rust callers retain `read_json_value` behavior.
pub fn read_json_value_typescript_order(
    source: &[u16],
    format: Format,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    read_json_value_inner(source, format, ctx, true)
}

/// Read the TypeScript `readJsonValue` profile with its YAML default.
pub fn read_typescript_json_value(
    source: &[u16],
    format: Option<Format>,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    read_json_value_typescript_order(source, format.unwrap_or(Format::Yaml), ctx)
}

/// Continue ordinary JSON reading after the host's live `JSON.parse` preflight
/// has succeeded. The caller performs that host operation in source order;
/// Rust then composes through YAML and supplies duplicate-key positioning.
/// Broader flow-syntax diagnostic parity remains open.
pub fn read_typescript_json_value_after_json_preflight(
    source: &[u16],
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    if ctx.profile() == crate::ResourceProfile::HardIsolated {
        return Err(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    if source.len() > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Source text exceeds limit"));
    }
    ctx.charge_text(source.len(), Utf16::default())?;
    let value = parse_yaml_utf16(source, ctx, true)?;
    crate::copy_json(&value, ctx)
}

fn read_json_value_inner(
    source: &[u16],
    format: Format,
    ctx: &mut Context<'_>,
    typescript_json_order: bool,
) -> Result<Value, EngineError> {
    if ctx.profile() == crate::ResourceProfile::HardIsolated {
        return Err(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    if source.len() > ctx.limits().max_text_units {
        return Err(if typescript_json_order {
            fail("LIMIT", "Source text exceeds limit")
        } else {
            fail("LIMIT", "Source text limit exceeded")
        });
    }
    ctx.charge_text(source.len(), Utf16::default())?;
    let value = match format {
        Format::Yaml => parse_yaml_utf16(source, ctx, typescript_json_order)?,
        Format::Json => {
            // The TypeScript predecessor runs JSON.parse before YAML's unique-key
            // admission. Preflight syntax without acting on the duplicate result,
            // then let the bounded UMF parser report duplicate keys.
            if typescript_json_order {
                preflight_native_json(source, ctx).map_err(|error| {
                    if matches!(error.code.as_str(), "SYNTAX" | "DUPLICATE_KEY") {
                        fail("SYNTAX", "Invalid JSON syntax")
                    } else {
                        error
                    }
                })?;
            }
            let parsed = JsonParser::<_, CoreJsonBuilder>::new(source, ctx).parse();
            if typescript_json_order {
                parsed.map_err(|error| {
                    let message = error.message.to_utf8().unwrap_or_default();
                    if error.code == "LIMIT"
                        && matches!(
                            message.as_str(),
                            "Nesting depth exceeded" | "JSON structural value limit exceeded"
                        )
                    {
                        EngineError::new("LIMIT", error.path, "Source structural limit exceeded")
                    } else {
                        error
                    }
                })?
            } else {
                parsed?
            }
        }
    };
    crate::copy_json(&value, ctx)
}

/// Parse native JSON while retaining exact number tokens and arbitrary UTF-16
/// code units. A syntax-only pass establishes predecessor JSON.parse precedence;
/// a second pass rejects duplicate decoded keys; bounded tree admission runs
/// only after both whole-source checks have completed.
pub(crate) fn read_native_json_tree(
    source: &[u16],
    ctx: &mut Context<'_>,
) -> Result<crate::native_json::NativeJsonTree, EngineError> {
    if ctx.profile() == crate::ResourceProfile::HardIsolated {
        return Err(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    if source.len() > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Native JSON exceeds text limit"));
    }
    ctx.charge_text(source.len(), Utf16::default())?;
    // Precharge the complete syntax scan. The grammar walk below also charges
    // token and structural work as it proceeds, allowing host controls to stop
    // long scans before any caller-visible result is produced.
    ctx.charge_work(source.len(), Utf16::default())?;
    let duplicate = preflight_native_json(source, ctx).map_err(native_json_parse_error)?;
    if let Some(offset) = duplicate {
        let message = native_duplicate_key_message(source, offset, ctx)?;
        return Err(EngineError::new(
            "JSON_SCHEMA_SYNTAX",
            Utf16::default(),
            message,
        ));
    }
    let raw = JsonParser::<_, NativeJsonBuilder>::native(source, ctx)
        .parse()
        .map_err(native_json_parse_error)?;
    crate::native_json::finish_parsed_tree(raw, ctx)
}

/// Parse the bounded YAML 1.2 core scalar profile into an exact native tree.
/// This operation intentionally does not inherit `read_json_value`'s
/// floating-point number admission rules.
pub(crate) fn read_native_yaml_tree(
    source: &[u16],
    ctx: &mut Context<'_>,
) -> Result<crate::native_json::NativeJsonTree, EngineError> {
    read_native_yaml_tree_with_options(source, None, None, None, ctx)
}

pub(crate) fn read_native_yaml_tree_with_options(
    source: &[u16],
    version: Option<&str>,
    date_only: Option<&str>,
    boolean_lexicon: Option<&str>,
    ctx: &mut Context<'_>,
) -> Result<crate::native_json::NativeJsonTree, EngineError> {
    let yaml_11 = match version.unwrap_or("1.2") {
        "1.1" => true,
        "1.2" => false,
        _ => return Err(fail("NATIVE_YAML_VERSION", "Expected YAML 1.1 or 1.2 scalar profile")),
    };
    if source.len() > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Native YAML exceeds text limit"));
    }
    ctx.charge_text(source.len(), Utf16::default())?;
    let (events, prefix) = prepare_yaml_events(source, ScanProfile::Yaml12, ctx, true, true, yaml_11)
        .map_err(native_yaml_error_code)?;
    preflight_native_yaml_duplicates(&events, source, ctx).map_err(native_yaml_error_code)?;
    let builder = NativeYamlBuilder { yaml_11, date_only_string: date_only == Some("string"), pyyaml_booleans: boolean_lexicon == Some("pyyaml") };
    let mut root = parse_yaml_events::<NativeYamlBuilder>(events, ctx, builder, Some(source))
        .map_err(native_yaml_error_code)?;
    decode_native_private(&mut root, prefix)?;
    crate::native_json::finish_parsed_tree(root, ctx)
}

enum NativeYamlPreflightFrame {
    Sequence,
    Mapping {
        expect_key: bool,
        string_keys: std::collections::BTreeSet<Vec<u16>>,
    },
}

/// Match the predecessor's document-level `uniqueKeys` diagnostics before
/// value admission can reject an earlier alias, tag, or non-string key.
fn preflight_native_yaml_duplicates(
    events: &[LocatedEvent],
    source: &[u16],
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let mut stack = Vec::<NativeYamlPreflightFrame>::new();
    for located in events {
        match &located.event {
            Event::MappingStart(_, _) => stack.push(NativeYamlPreflightFrame::Mapping {
                expect_key: true,
                string_keys: std::collections::BTreeSet::new(),
            }),
            Event::SequenceStart(_, _) => stack.push(NativeYamlPreflightFrame::Sequence),
            Event::Scalar(raw, style, _, tag) => {
                if let Some(NativeYamlPreflightFrame::Mapping { expect_key, string_keys }) = stack.last_mut() {
                    if *expect_key {
                        let raw = raw.as_ref();
                        let tagged_string = tag.as_ref().is_some_and(|value| value.is_yaml_core_schema() && value.suffix == "str");
                        if *style != ScalarStyle::Plain || tagged_string || (tag.is_none() && native_yaml_string_scalar(raw)) {
                            ctx.charge_work(raw.encode_utf16().count(), Utf16::default())?;
                            let key: Vec<u16> = raw.encode_utf16().collect();
                            if !string_keys.insert(key) {
                                return Err(yaml_source_diagnostic(source, located.source_start, "Map keys must be unique", ctx)?);
                            }
                        }
                        *expect_key = false;
                    } else {
                        *expect_key = true;
                    }
                }
            }
            Event::Alias(_) => {
                if let Some(NativeYamlPreflightFrame::Mapping { expect_key, .. }) = stack.last_mut() {
                    if !*expect_key { *expect_key = true; }
                }
            }
            Event::MappingEnd | Event::SequenceEnd => {
                stack.pop();
                if let Some(NativeYamlPreflightFrame::Mapping { expect_key, .. }) = stack.last_mut() {
                    if !*expect_key { *expect_key = true; }
                }
            }
            Event::StreamStart | Event::StreamEnd | Event::DocumentStart(_) | Event::DocumentEnd | Event::Nothing => {}
        }
    }
    Ok(())
}

fn native_yaml_error_code(mut error: EngineError) -> EngineError {
    if error.code == "SYNTAX" {
        error.code = "NATIVE_YAML_SYNTAX".to_owned();
    }
    error
}

struct NativeYamlBuilder {
    yaml_11: bool,
    date_only_string: bool,
    pyyaml_booleans: bool,
}

impl YamlBuilder for NativeYamlBuilder {
    type Text = Utf16;
    type Value = crate::native_json::NativeJsonNode;

    fn scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        _path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError> {
        use crate::native_json::NativeJsonNode as Node;
        if tagged {
            return Err(fail(
                "NATIVE_YAML_TAG",
                "Explicit YAML tags are outside the JSON-compatible profile",
            ));
        }
        if style != ScalarStyle::Plain {
            return Ok(Node::String(Utf16::from(raw)));
        }
        ctx.charge_work(raw.encode_utf16().count(), Utf16::default())?;
        match raw {
            "" | "~" | "null" | "Null" | "NULL" => return Ok(Node::Null),
            "true" | "True" | "TRUE" => return Ok(Node::Boolean(true)),
            "false" | "False" | "FALSE" => return Ok(Node::Boolean(false)),
            "yes" | "Yes" | "YES" | "on" | "On" | "ON"
                if self.yaml_11 => return Ok(Node::Boolean(true)),
            "no" | "No" | "NO" | "off" | "Off" | "OFF"
                if self.yaml_11 => return Ok(Node::Boolean(false)),
            "y" | "Y" | "n" | "N" if self.yaml_11 && !self.pyyaml_booleans => {
                return Ok(Node::Boolean(matches!(raw, "y" | "Y")));
            }
            _ => {}
        }
        if self.yaml_11 && native_yaml_date_only(raw) {
            if self.date_only_string {
                return Ok(Node::String(Utf16::from(raw)));
            }
            return Err(fail("NATIVE_YAML_NODE", "Aliases and non-JSON YAML nodes are unsupported"));
        }
        if self.yaml_11 && native_yaml_timestamp(raw) {
            return Err(fail("NATIVE_YAML_NODE", "Aliases and non-JSON YAML nodes are unsupported"));
        }
        if let Some(number) = native_yaml_integer_profile(raw, self.yaml_11) {
            return Ok(Node::Number(number));
        }
        if native_yaml_float_profile(raw, self.yaml_11) {
            let cleaned;
            let candidate = if self.yaml_11 && raw.contains('_') {
                cleaned = raw.replace('_', "");
                &cleaned
            } else {
                raw
            };
            let number = normalize_native_yaml_float(candidate).ok_or_else(|| {
                fail("NATIVE_YAML_NUMBER", "Unsupported exact numeric spelling")
            })?;
            return Ok(Node::Number(number));
        }
        if matches!(raw, ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF" | "+.inf" | "+.Inf" | "+.INF" | ".nan" | ".NaN" | ".NAN") {
            return Err(fail(
                "NATIVE_YAML_NUMBER",
                "Unsupported exact numeric spelling",
            ));
        }
        Ok(Node::String(Utf16::from(raw)))
    }

    fn error_path(&self, _stack: &[YamlFrame<Utf16, Self::Value>]) -> Utf16 {
        Utf16::default()
    }
    fn alias_error(&self, _path: &Utf16) -> EngineError {
        fail("NATIVE_YAML_NODE", "Aliases and non-JSON YAML nodes are unsupported")
    }
    fn tag_error(&self, _path: &Utf16) -> EngineError {
        fail("NATIVE_YAML_TAG", "Explicit YAML tags are outside the JSON-compatible profile")
    }
    fn depth_error(&self, _path: &Utf16) -> EngineError {
        fail("LIMIT", "Native YAML structural limit exceeded")
    }
    fn value_limit_error(&self, _path: &Utf16) -> EngineError {
        fail("LIMIT", "Native YAML structural limit exceeded")
    }
    fn typescript_profile(&self) -> bool {
        true
    }
    fn validate_key_scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        ctx: &mut Context<'_>,
    ) -> Result<(), EngineError> {
        ctx.charge_work(raw.encode_utf16().count(), Utf16::default())?;
        if tagged || (style == ScalarStyle::Plain && !native_yaml_string_scalar_profile(raw, self.yaml_11, self.pyyaml_booleans)) {
            return Err(fail(
                "NATIVE_YAML_KEY",
                "JSON-compatible YAML requires untagged string keys",
            ));
        }
        Ok(())
    }
    fn into_key(&self, value: Self::Value) -> Result<Self::Text, EngineError> {
        let Self::Value::String(key) = value else {
            return Err(fail(
                "NATIVE_YAML_KEY",
                "JSON-compatible YAML requires untagged string keys",
            ));
        };
        Ok(key)
    }
    fn key_len(&self, text: &Self::Text) -> usize {
        text.len()
    }
    fn array(&self, items: Vec<Self::Value>) -> Self::Value {
        Self::Value::Array(items)
    }
    fn object(&self, items: Vec<(Self::Text, Self::Value)>) -> Self::Value {
        let mut items: Vec<_> = items.into_iter().map(|(key, value)| (key, value)).collect();
        crate::native_json::order_members(&mut items);
        Self::Value::Object(items)
    }
    fn null(&self) -> Self::Value {
        Self::Value::Null
    }
}

fn native_yaml_string_scalar(raw: &str) -> bool {
    !matches!(raw, "" | "~" | "null" | "Null" | "NULL" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE")
        && native_yaml_integer(raw).is_none()
        && !native_yaml_float(raw)
        && !matches!(raw, ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF" | "+.inf" | "+.Inf" | "+.INF" | ".nan" | ".NaN" | ".NAN")
}

fn native_yaml_string_scalar_profile(raw: &str, yaml_11: bool, pyyaml_booleans: bool) -> bool {
    if yaml_11 {
        let yaml11_bool = matches!(raw, "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF")
            || (!pyyaml_booleans && matches!(raw, "y" | "Y" | "n" | "N"));
        if yaml11_bool { return false; }
        if native_yaml_integer_profile(raw, true).is_some() { return false; }
    }
    native_yaml_string_scalar(raw)
}

fn native_yaml_date_only(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| {
            index == 4 || index == 7 || byte.is_ascii_digit()
        })
}

fn native_yaml_timestamp(raw: &str) -> bool {
    raw.len() >= 19
        && raw.is_char_boundary(10)
        && native_yaml_date_only(&raw[..10])
        && matches!(raw.as_bytes()[10], b'T' | b't' | b' ')
        && raw[11..].contains(':')
}

fn native_yaml_integer_profile(raw: &str, yaml_11: bool) -> Option<String> {
    if yaml_11 && raw.contains('_') {
        let digits = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')).unwrap_or(raw);
        // YAML 1.1 decimal separators; quoted scalars and YAML 1.2 stay strings.
        // Leave other unsupported numeric spellings uninterpreted, never round.
        if digits.as_bytes().first().is_some_and(|b| matches!(b, b'1'..=b'9'))
            && digits.bytes().all(|b| b.is_ascii_digit() || b == b'_') {
            return native_yaml_integer(&raw.replace('_', ""));
        }
    }
    native_yaml_integer(raw)
}

fn native_yaml_integer(raw: &str) -> Option<String> {
    if let Some(digits) = raw.strip_prefix("0x") {
        return yaml_radix_integer(digits, 16);
    }
    if let Some(digits) = raw.strip_prefix("0o") {
        return yaml_radix_integer(digits, 8);
    }
    let digits = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')).unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if raw == "-0" {
        return Some("-0".to_owned());
    }
    let negative = raw.starts_with('-');
    let integer = BigInt::parse_bytes(digits.as_bytes(), 10)?;
    Some(if negative { format!("-{integer}") } else { integer.to_string() })
}

fn yaml_radix_integer(digits: &str, radix: u32) -> Option<String> {
    if digits.is_empty() || !digits.bytes().all(|byte| (byte as char).to_digit(radix).is_some()) {
        return None;
    }
    BigInt::parse_bytes(digits.as_bytes(), radix).map(|value| value.to_string())
}

fn native_yaml_float(raw: &str) -> bool {
    let body = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')).unwrap_or(raw);
    if body.is_empty() { return false; }
    if let Some((mantissa, exponent)) = body.split_once(['e', 'E']) {
        return !exponent.is_empty()
            && exponent.strip_prefix('+').or_else(|| exponent.strip_prefix('-')).unwrap_or(exponent).bytes().all(|b| b.is_ascii_digit())
            && !exponent.strip_prefix('+').or_else(|| exponent.strip_prefix('-')).unwrap_or(exponent).is_empty()
            && native_yaml_float_mantissa(mantissa, true);
    }
    native_yaml_float_mantissa(body, false)
}

fn native_yaml_float_profile(raw: &str, yaml_11: bool) -> bool {
    if yaml_11 && raw.contains('_') {
        let digits = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')).unwrap_or(raw);
        // YAML 1.1 decimal separators; quoted scalars and YAML 1.2 stay strings.
        // Leave other unsupported numeric spellings uninterpreted, never round.
        if digits.as_bytes().first().is_some_and(|b| matches!(b, b'1'..=b'9'))
            && digits.bytes().all(|b| b.is_ascii_digit() || b == b'_' || b == b'.' || b == b'e' || b == b'E') {
            return native_yaml_float(&raw.replace('_', ""));
        }
        return false;
    }
    native_yaml_float(raw)
}

fn native_yaml_float_mantissa(body: &str, exponent: bool) -> bool {
    if exponent && !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if let Some(digits) = body.strip_prefix('.') {
        return !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    }
    let Some((whole, fraction)) = body.split_once('.') else { return false; };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) { return false; }
    if exponent { fraction.is_empty() || fraction.bytes().all(|b| b.is_ascii_digit()) }
    else { fraction.bytes().all(|b| b.is_ascii_digit()) }
}

fn normalize_native_yaml_float(raw: &str) -> Option<String> {
    let mut value = raw.to_owned();
    if value.starts_with('+') { value.remove(0); }
    if value.starts_with(".") { value.insert(0, '0'); }
    if value.starts_with("-.") { value.insert(1, '0'); }
    if let Some(index) = value.find('.') {
        if index + 1 == value.len() || matches!(value.as_bytes().get(index + 1), Some(b'e' | b'E')) {
            value.insert(index + 1, '0');
        }
    }
    let sign_len = usize::from(value.starts_with('-'));
    let bytes = value.as_bytes();
    let end = bytes[sign_len..]
        .iter()
        .position(|byte| matches!(*byte, b'.' | b'e' | b'E'))
        .map_or(bytes.len(), |offset| sign_len + offset);
    let mut first = sign_len;
    while first + 1 < end && bytes[first] == b'0' && bytes[first + 1].is_ascii_digit() {
        first += 1;
    }
    if first > sign_len {
        value.replace_range(sign_len..first, "");
    }
    if !native_yaml_float(&value) { return None; }
    Some(value)
}

fn decode_native_private(
    value: &mut crate::native_json::NativeJsonNode,
    prefix: (char, char),
) -> Result<(), EngineError> {
    use crate::native_json::NativeJsonNode;
    match value {
        NativeJsonNode::String(text) => decode_private_utf16(text, prefix)?,
        NativeJsonNode::Array(items) => for item in items { decode_native_private(item, prefix)?; },
        NativeJsonNode::Object(items) => for (key, child) in items {
            decode_private_utf16(key, prefix)?;
            decode_native_private(child, prefix)?;
        },
        NativeJsonNode::Null | NativeJsonNode::Boolean(_) | NativeJsonNode::Number(_) => {}
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum NativeArrayState {
    ValueOrEnd,
    Value,
    Separator,
}

#[derive(Clone, Copy)]
enum NativeObjectState {
    KeyOrEnd,
    Key,
    Colon,
    Value,
    Separator,
}

enum NativeFrame {
    Array(NativeArrayState),
    Object(NativeObjectState, std::collections::BTreeSet<Vec<u16>>),
}

#[derive(Clone, Copy)]
enum NativeAction {
    TopValue,
    TopEnd,
    ArrayValue(bool),
    ArraySeparator,
    ObjectKey(bool),
    ObjectColon,
    ObjectValue,
    ObjectSeparator,
}

/// Validate the complete JSON source without using the Rust call stack. A
/// duplicate is remembered while syntax scanning continues, preserving
/// syntax-before-duplicate-before-structural-limit precedence.
fn preflight_native_json(
    source: &[u16],
    ctx: &mut Context<'_>,
) -> Result<Option<usize>, EngineError> {
    let mut at = 0usize;
    let mut stack = Vec::<NativeFrame>::new();
    let mut root_done = false;
    let mut duplicate = None;
    loop {
        while source
            .get(at)
            .is_some_and(|unit| matches!(*unit, 0x20 | 0x09 | 0x0a | 0x0d))
        {
            at += 1;
            ctx.charge_work(1, Utf16::default())?;
        }
        let action = match stack.last() {
            None if root_done => NativeAction::TopEnd,
            None => NativeAction::TopValue,
            Some(NativeFrame::Array(NativeArrayState::ValueOrEnd)) => {
                NativeAction::ArrayValue(true)
            }
            Some(NativeFrame::Array(NativeArrayState::Value)) => NativeAction::ArrayValue(false),
            Some(NativeFrame::Array(NativeArrayState::Separator)) => NativeAction::ArraySeparator,
            Some(NativeFrame::Object(NativeObjectState::KeyOrEnd, _)) => {
                NativeAction::ObjectKey(true)
            }
            Some(NativeFrame::Object(NativeObjectState::Key, _)) => NativeAction::ObjectKey(false),
            Some(NativeFrame::Object(NativeObjectState::Colon, _)) => NativeAction::ObjectColon,
            Some(NativeFrame::Object(NativeObjectState::Value, _)) => NativeAction::ObjectValue,
            Some(NativeFrame::Object(NativeObjectState::Separator, _)) => {
                NativeAction::ObjectSeparator
            }
        };
        match action {
            NativeAction::TopEnd => {
                if at != source.len() {
                    return Err(fail("SYNTAX", "Trailing JSON source"));
                }
                return Ok(duplicate);
            }
            NativeAction::TopValue | NativeAction::ArrayValue(_) | NativeAction::ObjectValue => {
                let allow_end = matches!(action, NativeAction::ArrayValue(true));
                if allow_end && source.get(at) == Some(&(b']' as u16)) {
                    at += 1;
                    stack.pop();
                    complete_native_value(&mut stack, &mut root_done);
                    continue;
                }
                let Some(unit) = source.get(at).copied() else {
                    return Err(fail("SYNTAX", "Expected JSON value"));
                };
                ctx.charge_work(1, Utf16::default())?;
                match unit {
                    0x7b => {
                        at += 1;
                        stack.push(NativeFrame::Object(
                            NativeObjectState::KeyOrEnd,
                            std::collections::BTreeSet::new(),
                        ));
                    }
                    0x5b => {
                        at += 1;
                        stack.push(NativeFrame::Array(NativeArrayState::ValueOrEnd));
                    }
                    0x22 => {
                        scan_native_string(source, &mut at, ctx, false)?;
                        complete_native_value(&mut stack, &mut root_done);
                    }
                    0x6e => {
                        scan_native_literal(source, &mut at, b"null", ctx)?;
                        complete_native_value(&mut stack, &mut root_done);
                    }
                    0x74 => {
                        scan_native_literal(source, &mut at, b"true", ctx)?;
                        complete_native_value(&mut stack, &mut root_done);
                    }
                    0x66 => {
                        scan_native_literal(source, &mut at, b"false", ctx)?;
                        complete_native_value(&mut stack, &mut root_done);
                    }
                    0x2d | 0x30..=0x39 => {
                        scan_native_number(source, &mut at, ctx)?;
                        complete_native_value(&mut stack, &mut root_done);
                    }
                    _ => return Err(fail("SYNTAX", "Expected JSON value")),
                }
            }
            NativeAction::ArraySeparator => match source.get(at).copied() {
                Some(0x5d) => {
                    at += 1;
                    stack.pop();
                    complete_native_value(&mut stack, &mut root_done);
                }
                Some(0x2c) => {
                    at += 1;
                    if let Some(NativeFrame::Array(state)) = stack.last_mut() {
                        *state = NativeArrayState::Value;
                    }
                }
                _ => return Err(fail("SYNTAX", "Expected comma or closing bracket")),
            },
            NativeAction::ObjectKey(allow_end) => {
                if allow_end && source.get(at) == Some(&(b'}' as u16)) {
                    at += 1;
                    stack.pop();
                    complete_native_value(&mut stack, &mut root_done);
                    continue;
                }
                if source.get(at) != Some(&(b'"' as u16)) {
                    return Err(fail("SYNTAX", "JSON object keys must be strings"));
                }
                let key_offset = at;
                let key =
                    scan_native_string(source, &mut at, ctx, true)?.expect("decoded native key");
                if let Some(NativeFrame::Object(state, seen)) = stack.last_mut() {
                    let comparisons = btree_search_comparisons(seen.len());
                    ctx.charge_work_u64(
                        (key.len() as u64).saturating_mul(comparisons),
                        Utf16::default(),
                    )?;
                    if !seen.insert(key) && duplicate.is_none() {
                        duplicate = Some(key_offset);
                    }
                    *state = NativeObjectState::Colon;
                }
            }
            NativeAction::ObjectColon => {
                if source.get(at) != Some(&(b':' as u16)) {
                    return Err(fail("SYNTAX", "Expected colon after JSON object key"));
                }
                at += 1;
                if let Some(NativeFrame::Object(state, _)) = stack.last_mut() {
                    *state = NativeObjectState::Value;
                }
            }
            NativeAction::ObjectSeparator => match source.get(at).copied() {
                Some(0x7d) => {
                    at += 1;
                    stack.pop();
                    complete_native_value(&mut stack, &mut root_done);
                }
                Some(0x2c) => {
                    at += 1;
                    if let Some(NativeFrame::Object(state, _)) = stack.last_mut() {
                        *state = NativeObjectState::Key;
                    }
                }
                _ => return Err(fail("SYNTAX", "Expected comma or closing brace")),
            },
        }
    }
}

fn complete_native_value(stack: &mut [NativeFrame], root_done: &mut bool) {
    match stack.last_mut() {
        Some(NativeFrame::Array(state)) => *state = NativeArrayState::Separator,
        Some(NativeFrame::Object(state, _)) => *state = NativeObjectState::Separator,
        None => *root_done = true,
    }
}

fn scan_native_string(
    source: &[u16],
    at: &mut usize,
    ctx: &mut Context<'_>,
    decode: bool,
) -> Result<Option<Vec<u16>>, EngineError> {
    if source.get(*at) != Some(&(b'"' as u16)) {
        return Err(fail("SYNTAX", "Expected JSON string"));
    }
    *at += 1;
    let mut decoded = decode.then(Vec::new);
    loop {
        let Some(unit) = source.get(*at).copied() else {
            return Err(fail("SYNTAX", "Unterminated JSON string"));
        };
        *at += 1;
        ctx.charge_work(1, Utf16::default())?;
        match unit {
            0x22 => return Ok(decoded),
            0x5c => {
                let Some(escape) = source.get(*at).copied() else {
                    return Err(fail("SYNTAX", "Incomplete JSON escape"));
                };
                *at += 1;
                let value = match escape {
                    0x22 | 0x5c | 0x2f => escape,
                    0x62 => 8,
                    0x66 => 12,
                    0x6e => 10,
                    0x72 => 13,
                    0x74 => 9,
                    0x75 => scan_native_hex_escape(source, at, ctx)?,
                    _ => return Err(fail("SYNTAX", "Invalid JSON escape")),
                };
                if let Some(output) = decoded.as_mut() {
                    output.push(value);
                }
            }
            0x00..=0x1f => {
                return Err(fail("SYNTAX", "Unescaped control character in JSON string"));
            }
            other => {
                if let Some(output) = decoded.as_mut() {
                    output.push(other);
                }
            }
        }
    }
}

fn scan_native_hex_escape(
    source: &[u16],
    at: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<u16, EngineError> {
    let mut value = 0u16;
    for _ in 0..4 {
        let Some(unit) = source.get(*at).copied() else {
            return Err(fail("SYNTAX", "Incomplete Unicode escape"));
        };
        *at += 1;
        ctx.charge_work(1, Utf16::default())?;
        let digit = match unit {
            0x30..=0x39 => unit - 0x30,
            0x41..=0x46 => unit - 0x41 + 10,
            0x61..=0x66 => unit - 0x61 + 10,
            _ => return Err(fail("SYNTAX", "Invalid Unicode escape")),
        };
        value = value * 16 + digit;
    }
    Ok(value)
}

fn scan_native_literal(
    source: &[u16],
    at: &mut usize,
    literal: &[u8],
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    for expected in literal {
        if source.get(*at).copied() != Some(u16::from(*expected)) {
            return Err(fail("SYNTAX", "Malformed JSON literal"));
        }
        *at += 1;
        ctx.charge_work(1, Utf16::default())?;
    }
    Ok(())
}

fn scan_native_number(
    source: &[u16],
    at: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let start = *at;
    if source.get(*at) == Some(&(b'-' as u16)) {
        *at += 1;
    }
    match source.get(*at).copied() {
        Some(0x30) => {
            *at += 1;
            if source
                .get(*at)
                .is_some_and(|unit| (0x30..=0x39).contains(unit))
            {
                return Err(fail("SYNTAX", "Leading zero in JSON number"));
            }
        }
        Some(0x31..=0x39) => {
            while source
                .get(*at)
                .is_some_and(|unit| (0x30..=0x39).contains(unit))
            {
                *at += 1;
            }
        }
        _ => return Err(fail("SYNTAX", "Malformed JSON number")),
    }
    if source.get(*at) == Some(&(b'.' as u16)) {
        *at += 1;
        let fraction = *at;
        while source
            .get(*at)
            .is_some_and(|unit| (0x30..=0x39).contains(unit))
        {
            *at += 1;
        }
        if fraction == *at {
            return Err(fail("SYNTAX", "Malformed JSON fraction"));
        }
    }
    if source
        .get(*at)
        .is_some_and(|unit| matches!(*unit, 0x65 | 0x45))
    {
        *at += 1;
        if source
            .get(*at)
            .is_some_and(|unit| matches!(*unit, 0x2b | 0x2d))
        {
            *at += 1;
        }
        let exponent = *at;
        while source
            .get(*at)
            .is_some_and(|unit| (0x30..=0x39).contains(unit))
        {
            *at += 1;
        }
        if exponent == *at {
            return Err(fail("SYNTAX", "Malformed JSON exponent"));
        }
    }
    ctx.charge_work(*at - start, Utf16::default())
}

fn native_json_parse_error(error: EngineError) -> EngineError {
    if error.code == "SYNTAX" || error.code == "DUPLICATE_KEY" {
        EngineError::new("JSON_SCHEMA_SYNTAX", error.path, "Invalid native JSON")
    } else if error.code == "LIMIT"
        && matches!(
            error.message.to_utf8().ok().as_deref(),
            Some("Nesting depth exceeded" | "JSON structural value limit exceeded")
        )
    {
        EngineError::new("LIMIT", error.path, "Native JSON structural limit exceeded")
    } else {
        error
    }
}

fn native_duplicate_key_message(
    source: &[u16],
    offset: usize,
    ctx: &mut Context<'_>,
) -> Result<Utf16, EngineError> {
    let offset = offset.min(source.len());
    let line = source[..offset]
        .iter()
        .filter(|unit| **unit == b'\n' as u16)
        .count()
        + 1;
    let line_start = source[..offset]
        .iter()
        .rposition(|unit| *unit == b'\n' as u16)
        .map_or(0, |index| index + 1);
    let line_end = source[offset..]
        .iter()
        .position(|unit| *unit == b'\n' as u16)
        .map_or(source.len(), |index| offset + index);
    let column = offset.saturating_sub(line_start) + 1;
    let label = format!("Map keys must be unique at line {line}, column {column}:\n\n");
    let message_units = label
        .encode_utf16()
        .count()
        .saturating_add(line_end.saturating_sub(line_start))
        .saturating_add(1)
        .saturating_add(column.saturating_sub(1))
        .saturating_add(2);
    ctx.charge_text(message_units, Utf16::default())?;
    let excerpt = String::from_utf16_lossy(&source[line_start..line_end]);
    let message = format!(
        "{label}{excerpt}\n{}^\n",
        " ".repeat(column.saturating_sub(1))
    );
    Ok(Utf16::from(message))
}

/// Read JSON or YAML into Python's source-preserving value profile. Unlike
/// [`read_json_value`], this path retains Python code-point identity and the
/// distinction between integers and floats. It shares this module's JSON/YAML
/// grammar and event scanner while selecting a Python value builder.
pub fn read_python_value(
    source: &PyText,
    format: Format,
    ctx: &mut Context<'_>,
) -> Result<PythonConsumerValue, EngineError> {
    if ctx.profile() == crate::ResourceProfile::HardIsolated {
        return Err(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    let source_units = source.utf16_unit_len();
    if source_units > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Source text limit exceeded"));
    }
    ctx.charge_text(source_units, Utf16::default())?;
    match format {
        Format::Json => JsonParser::<_, PythonJsonBuilder>::new(source.codepoints(), ctx).parse(),
        Format::Yaml => parse_python_yaml(source, ctx),
    }
}

/// Write a Python-profile value through the common JSON/YAML emitter grammar.
/// JSON flow syntax is also a valid YAML 1.2 document and keeps quoted Python
/// strings, integer/float identity, and source code points unambiguous.
pub fn write_python_value(
    value: &PythonConsumerValue,
    format: Format,
    ctx: &mut Context<'_>,
) -> Result<PyText, EngineError> {
    if ctx.profile() == crate::ResourceProfile::HardIsolated {
        return Err(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    validate_python_value(value, 0, &mut 0usize, ctx)?;
    let mut measured = CountSink::default();
    write_json_pretty(OutputValue::Python(value), format, &mut measured, 0, ctx)?;
    measured.push_char('\n');
    if measured.units > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Serialized text limit exceeded"));
    }
    ctx.charge_text(measured.units, Utf16::default())?;
    let mut output = Vec::<u32>::with_capacity(measured.units);
    write_json_pretty(OutputValue::Python(value), format, &mut output, 0, ctx)?;
    output.push(0x0a);
    PyText::from_codepoints(output)
}

fn ascii_points(points: &[u32]) -> Option<String> {
    points
        .iter()
        .map(|p| u8::try_from(*p).ok().filter(u8::is_ascii).map(char::from))
        .collect()
}
fn parse_safe_integer(
    token: &str,
    ctx: &mut Context<'_>,
) -> Result<num_bigint::BigInt, EngineError> {
    let negative = token.starts_with('-');
    let digits = token.strip_prefix(['-', '+']).unwrap_or(token);
    ctx.charge_work(digits.len(), Utf16::default())?;
    let magnitude = parse_safe_magnitude(digits, 10).ok_or_else(|| {
        fail(
            "NUMBER",
            "Integer is outside the interoperable numeric profile",
        )
    })?;
    let value = num_bigint::BigInt::from(magnitude);
    Ok(if negative { -value } else { value })
}

fn parse_safe_magnitude(digits: &str, radix: u32) -> Option<u64> {
    const MAX: u64 = 9_007_199_254_740_991;
    let mut magnitude = 0u64;
    let mut too_large = false;
    for byte in digits.bytes() {
        let digit = (byte as char).to_digit(radix)? as u64;
        if !too_large {
            match magnitude
                .checked_mul(radix as u64)
                .and_then(|value| value.checked_add(digit))
            {
                Some(next) if next <= MAX => magnitude = next,
                _ => too_large = true,
            }
        }
    }
    (!too_large).then_some(magnitude)
}

trait JsonSource {
    fn len(&self) -> usize;
    fn point(&self, index: usize) -> Option<u32>;
}
impl JsonSource for [u16] {
    fn len(&self) -> usize {
        <[u16]>::len(self)
    }
    fn point(&self, index: usize) -> Option<u32> {
        self.get(index).map(|unit| *unit as u32)
    }
}
impl JsonSource for [u32] {
    fn len(&self) -> usize {
        <[u32]>::len(self)
    }
    fn point(&self, index: usize) -> Option<u32> {
        self.get(index).copied()
    }
}
trait JsonBuilder {
    type Text: Clone + Ord;
    type Value;
    fn null(&self) -> Self::Value;
    fn boolean(&self, value: bool) -> Self::Value;
    fn string(&self, points: Vec<(u32, bool)>) -> Result<Self::Text, EngineError>;
    fn string_value(&self, text: Self::Text) -> Self::Value;
    fn number(
        &self,
        token: &str,
        float: bool,
        path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError>;
    fn array(&self, items: Vec<Self::Value>) -> Self::Value;
    fn object(&self, members: Vec<(Self::Text, Self::Value)>) -> Self::Value;
    fn path_text(&self, text: &Self::Text, ctx: &mut Context<'_>) -> Result<Utf16, EngineError>;
    fn construction_key<'a>(&self, _: &'a Self::Text) -> Option<&'a Utf16> { None }
    fn construction_is_string(&self,_:&Self::Value)->bool{false}
    fn construction_number(&self,token:&str,float:bool,path:&mut Utf16,ctx:&mut Context<'_>)->Result<Self::Value,EngineError>{self.number(token,float,path,ctx)}
    fn construction_owned_text(&self,_:Vec<u16>)->Result<Self::Text,EngineError>{Err(fail("SOURCE_ENCODING","Private owned decoder requires CoreJSON builder"))}
}
#[derive(Default)]
struct CoreJsonBuilder;
#[derive(Default)]
struct PythonJsonBuilder;
#[derive(Default)]
struct NativeJsonBuilder;
impl JsonBuilder for CoreJsonBuilder {
    fn construction_key<'a>(&self, text: &'a Self::Text) -> Option<&'a Utf16> { Some(text) }
    fn construction_is_string(&self,value:&Value)->bool{matches!(value,Value::String(_))}
    fn construction_owned_text(&self,units:Vec<u16>)->Result<Utf16,EngineError>{Ok(Utf16::new(units))}
    type Text = Utf16;
    type Value = Value;
    fn null(&self) -> Value {
        Value::Null
    }
    fn boolean(&self, value: bool) -> Value {
        Value::Bool(value)
    }
    fn string(&self, points: Vec<(u32, bool)>) -> Result<Utf16, EngineError> {
        Ok(Utf16::new(
            points
                .into_iter()
                .map(|(p, _)| {
                    u16::try_from(p).map_err(|_| fail("SOURCE_ENCODING", "Invalid UTF-16 source"))
                })
                .collect::<Result<_, _>>()?,
        ))
    }
    fn string_value(&self, text: Utf16) -> Value {
        Value::String(text)
    }
    fn number(
        &self,
        token: &str,
        _float: bool,
        path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        ctx.charge_work(token.len().saturating_mul(3), Utf16::default())?;
        let number = token
            .parse::<f64>()
            .map_err(|_| EngineError::new("NUMBER", path.clone(), "Invalid JSON number"))?;
        let rendered = document_number_token(number).map_err(|mut error| { error.path = path.clone(); error })?;
        let source = decimal_canonical(token)
            .ok_or_else(|| EngineError::new("NUMBER", path.clone(), "Invalid decimal number"))?;
        let converted = decimal_canonical(&rendered)
            .ok_or_else(|| EngineError::new("NUMBER", path.clone(), "Invalid converted number"))?;
        if source != converted {
            return Err(EngineError::new(
                "NUMBER",
                path.clone(),
                "Parsing would change the decimal value",
            ));
        }
        Value::number(number, path.clone())
    }
    fn construction_number(&self,token:&str,_float:bool,path:&mut Utf16,ctx:&mut Context<'_>)->Result<Value,EngineError>{
        ctx.charge_work_with_path(token.len().saturating_mul(3),path)?;
        let number=token.parse::<f64>().map_err(|_|EngineError::new("NUMBER",std::mem::take(path),"Invalid JSON number"))?;
        let source=decimal_canonical(token).ok_or_else(||EngineError::new("NUMBER",std::mem::take(path),"Invalid decimal number"))?;
        let rendered=document_number_token(number).map_err(|mut error|{error.path=std::mem::take(path);error})?;
        let converted=decimal_canonical(&rendered).ok_or_else(||EngineError::new("NUMBER",std::mem::take(path),"Invalid converted number"))?;
        if source!=converted{return Err(EngineError::new("NUMBER",std::mem::take(path),"Parsing would change the decimal value"));}
        Ok(Value::Number(number))
    }
    fn array(&self, items: Vec<Value>) -> Value {
        Value::Array(items)
    }
    fn object(&self, members: Vec<(Utf16, Value)>) -> Value {
        Value::Object(members)
    }
    fn path_text(&self, text: &Utf16, _: &mut Context<'_>) -> Result<Utf16, EngineError> {
        Ok(text.clone())
    }
}
impl JsonBuilder for PythonJsonBuilder {
    type Text = PyText;
    type Value = PythonConsumerValue;
    fn null(&self) -> Self::Value {
        PythonConsumerValue::Null
    }
    fn boolean(&self, value: bool) -> Self::Value {
        PythonConsumerValue::Bool(value)
    }
    fn string(&self, points: Vec<(u32, bool)>) -> Result<PyText, EngineError> {
        let mut decoded = Vec::with_capacity(points.len());
        let mut i = 0;
        while i < points.len() {
            let (point, escaped) = points[i];
            if escaped
                && (0xd800..=0xdbff).contains(&point)
                && points.get(i + 1).is_some_and(|(next, from_escape)| {
                    *from_escape && (0xdc00..=0xdfff).contains(next)
                })
            {
                let low = points[i + 1].0;
                decoded.push(0x10000 + (((point - 0xd800) << 10) | (low - 0xdc00)));
                i += 2;
            } else {
                decoded.push(point);
                i += 1;
            }
        }
        PyText::from_codepoints(decoded)
    }
    fn string_value(&self, text: PyText) -> Self::Value {
        PythonConsumerValue::String(text)
    }
    fn number(
        &self,
        token: &str,
        float: bool,
        path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError> {
        let _ = path;
        if !float {
            if token == "-0" {
                return Err(fail("NUMBER", "Negative zero is outside the profile"));
            }
            return Ok(PythonConsumerValue::Integer(parse_safe_integer(
                token, ctx,
            )?));
        }
        ctx.charge_work(token.len().saturating_mul(3), Utf16::default())?;
        let number = token
            .parse::<f64>()
            .map_err(|_| fail("NUMBER", "Invalid JSON number"))?;
        if !number.is_finite()
            || (number == 0.0 && number.is_sign_negative())
            || (number.fract() == 0.0 && number.abs() > 9_007_199_254_740_991.0)
        {
            return Err(fail("NUMBER", "Outside the interoperable numeric profile"));
        }
        let source =
            decimal_canonical(token).ok_or_else(|| fail("NUMBER", "Invalid decimal number"))?;
        let converted = decimal_canonical(&crate::ecma_number_to_string(number))
            .ok_or_else(|| fail("NUMBER", "Invalid converted number"))?;
        if source != converted {
            return Err(fail("NUMBER", "Parsing would change the decimal value"));
        }
        Ok(PythonConsumerValue::Float(number.to_bits()))
    }
    fn array(&self, items: Vec<Self::Value>) -> Self::Value {
        PythonConsumerValue::Array(items)
    }
    fn object(&self, members: Vec<(PyText, Self::Value)>) -> Self::Value {
        PythonConsumerValue::Object(members)
    }
    fn path_text(&self, text: &PyText, ctx: &mut Context<'_>) -> Result<Utf16, EngineError> {
        text.to_utf16(ctx)
    }
}
impl JsonBuilder for NativeJsonBuilder {
    type Text = Utf16;
    type Value = crate::native_json::NativeJsonNode;
    fn null(&self) -> Self::Value {
        crate::native_json::NativeJsonNode::Null
    }
    fn boolean(&self, value: bool) -> Self::Value {
        crate::native_json::NativeJsonNode::Boolean(value)
    }
    fn string(&self, points: Vec<(u32, bool)>) -> Result<Utf16, EngineError> {
        Ok(Utf16::new(
            points
                .into_iter()
                .map(|(point, _)| {
                    u16::try_from(point)
                        .map_err(|_| fail("SOURCE_ENCODING", "Invalid UTF-16 source"))
                })
                .collect::<Result<_, _>>()?,
        ))
    }
    fn string_value(&self, text: Utf16) -> Self::Value {
        crate::native_json::NativeJsonNode::String(text)
    }
    fn number(
        &self,
        token: &str,
        _: bool,
        _: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError> {
        ctx.charge_work(token.len(), Utf16::default())?;
        Ok(crate::native_json::NativeJsonNode::Number(token.to_owned()))
    }
    fn array(&self, items: Vec<Self::Value>) -> Self::Value {
        crate::native_json::NativeJsonNode::Array(items)
    }
    fn object(&self, members: Vec<(Utf16, Self::Value)>) -> Self::Value {
        crate::native_json::NativeJsonNode::Object(members)
    }
    fn path_text(&self, text: &Utf16, _: &mut Context<'_>) -> Result<Utf16, EngineError> {
        Ok(text.clone())
    }
}
#[path="serialization_closed_metadata.rs"]
mod closed_metadata;
use closed_metadata::{ParserMetadata,NoMetadata};
struct JsonParser<'a,'b,'c,S:?Sized,B,M=NoMetadata> {
    units:&'a S,at:usize,ctx:&'b mut Context<'c>,values:usize,builder:B,
    enforce_tree_limits:bool,detect_duplicates:bool,create_paths:bool,
    construction_owned:bool,metadata:M,
    #[cfg(test)]
    construction_observer:Option<&'b mut dyn FnMut(&'static str)>,
}
impl<'a,'b,'c,S:JsonSource+?Sized,B:JsonBuilder+Default> JsonParser<'a,'b,'c,S,B,NoMetadata> {
    fn new(units:&'a S,ctx:&'b mut Context<'c>)->Self{Self::with_metadata(units,ctx,NoMetadata)}
    fn native(units:&'a S,ctx:&'b mut Context<'c>)->Self{Self{enforce_tree_limits:true,detect_duplicates:false,create_paths:false,..Self::new(units,ctx)}}
}
impl<'a,'b,'c,S:JsonSource+?Sized,B:JsonBuilder+Default,M:ParserMetadata> JsonParser<'a,'b,'c,S,B,M> {
    fn with_metadata(units:&'a S,ctx:&'b mut Context<'c>,metadata:M)->Self{
        Self{units,at:0,ctx,values:0,builder:B::default(),enforce_tree_limits:true,detect_duplicates:true,create_paths:true,construction_owned:false,metadata,#[cfg(test)] construction_observer:None}
    }
    fn metadata_call<T>(&mut self,run:impl FnOnce(&mut M,&mut Context<'c>,&mut dyn FnMut(&'static str))->Result<T,EngineError>)->Result<T,EngineError>{
        #[cfg(test)]
        if let Some(event)=self.construction_observer.as_mut(){return run(&mut self.metadata,self.ctx,&mut **event);}
        run(&mut self.metadata,self.ctx,&mut |_|{})
    }
    fn construction_event(&mut self, label: &'static str) {
        #[cfg(test)]
        if let Some(observer)=self.construction_observer.as_deref_mut() { observer(label); }
        #[cfg(not(test))]
        let _=label;
    }
    fn push_construction_path(&mut self,path:&mut Utf16,segment:&Utf16)->Result<usize,EngineError>{
        #[cfg(test)] {
            let observer=&mut self.construction_observer;
            return path.push_owned_path_segment_with_events(segment,self.ctx,&mut |label|if let Some(observer)=observer.as_deref_mut(){observer(label)});
        }
        #[cfg(not(test))] {path.push_owned_path_segment(segment,self.ctx)}
    }
    fn parse(&mut self) -> Result<B::Value, EngineError> {
        self.ws();
        let root = self.value(0, &mut Utf16::default())?;
        self.ws();
        if self.at != self.units.len() {
            return Err(fail("SYNTAX", "Trailing JSON source"));
        }
        Ok(root)
    }
    fn ws(&mut self) {
        while self
            .units
            .point(self.at)
            .is_some_and(|p| matches!(p, 0x20 | 0x09 | 0x0a | 0x0d))
        {
            self.at += 1;
        }
    }
    fn take(&mut self, point: u32) -> bool {
        if self.units.point(self.at) == Some(point) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn error_path(&self,path:&mut Utf16)->Utf16{
        if self.construction_owned{std::mem::take(path)}else{path.clone()}
    }
    fn value(&mut self,depth:usize,path:&mut Utf16)->Result<B::Value,EngineError>{self.value_with_metadata(depth,path,None).map(|(value,_)|value)}
    fn value_with_metadata(&mut self,depth:usize,path:&mut Utf16,parent:Option<(&M::Node,usize)>)->Result<(B::Value,M::Summary),EngineError>{
        if self.enforce_tree_limits && depth > self.ctx.limits().max_depth {
            return Err(EngineError::new(
                "LIMIT",
                self.error_path(path),
                "Nesting depth exceeded",
            ));
        }
        if self.enforce_tree_limits {
            self.values = self
                .values
                .checked_add(1)
                .ok_or_else(|| EngineError::new("LIMIT", self.error_path(path), "Value counter overflow"))?;
            if self.construction_owned {self.ctx.check_tree_value_count_with_path(self.values,path)?;}
            else {self.ctx.check_tree_value_count(self.values, self.error_path(path))?;}
        }
        if self.construction_owned { self.ctx.charge_work_with_path(1,path)?; }
        else {        self.ctx.charge_work(
            1,
            if self.create_paths {
                path.clone()
            } else {
                Utf16::default()
            },
        )?;        }
        let entry_count=self.values;
        self.ws();
        let result=match self.units.point(self.at) {
            Some(0x5b)=>return self.array(depth,path,entry_count,parent),
            Some(0x7b)=>return self.object(depth,path,entry_count,parent),
            Some(0x6e) => {
                self.keyword("null")?;
                Ok(self.builder.null())
            }
            Some(0x74) => {
                self.keyword("true")?;
                Ok(self.builder.boolean(true))
            }
            Some(0x66) => {
                self.keyword("false")?;
                Ok(self.builder.boolean(false))
            }
            Some(0x22) => {
                let text = self.string(path)?;
                Ok(self.builder.string_value(text))
            }
            Some(0x2d | 0x30..=0x39) => self.number(path),
            _ => Err(EngineError::new(
                "SYNTAX",
                self.error_path(path),
                "Expected JSON value",
            )),
        };
        let value=result?;
        let summary=self.metadata_call(|metadata,ctx,event|metadata.scalar(entry_count,depth,parent,ctx,path,event))?;
        Ok((value,summary))
    }
    fn keyword(&mut self, word: &str) -> Result<(), EngineError> {
        for point in word.bytes().map(u32::from) {
            if !self.take(point) {
                return Err(fail("SYNTAX", "Malformed JSON literal"));
            }
        }
        Ok(())
    }
    fn string(&mut self, path: &mut Utf16) -> Result<B::Text, EngineError> {
        if self.construction_owned { return self.construction_string(path); }
        if !self.take(0x22) {
            return Err(fail("SYNTAX", "Expected JSON string"));
        }
        let mut output = Vec::<(u32, bool)>::new();
        loop {
            let Some(point) = self.units.point(self.at) else {
                return Err(fail("SYNTAX", "Unterminated JSON string"));
            };
            self.at += 1;
            match point {
                0x22 => return self.builder.string(output),
                0x5c => {
                    let Some(escape) = self.units.point(self.at) else {
                        return Err(fail("SYNTAX", "Incomplete JSON escape"));
                    };
                    self.at += 1;
                    match escape {
                        0x22 | 0x5c | 0x2f => output.push((escape, true)),
                        0x62 => output.push((8, true)),
                        0x66 => output.push((12, true)),
                        0x6e => output.push((10, true)),
                        0x72 => output.push((13, true)),
                        0x74 => output.push((9, true)),
                        0x75 => output.push((self.hex_escape()?, true)),
                        _ => return Err(fail("SYNTAX", "Invalid JSON escape")),
                    }
                }
                0x00..=0x1f => {
                    return Err(fail("SYNTAX", "Unescaped control character in JSON string"));
                }
                other => output.push((other, false)),
            }
            self.ctx.charge_work(1, Utf16::default())?;
        }
    }
    fn construction_string(&mut self,path:&mut Utf16)->Result<B::Text,EngineError> {
        if !self.take(0x22) {return Err(fail("SYNTAX","Expected JSON string"));}
        let mut output=Vec::<u16>::new();
        loop {
            let Some(point)=self.units.point(self.at) else{return Err(fail("SYNTAX","Unterminated JSON string"));};
            self.at+=1;
            let decoded=match point {
                0x22=>{
                    self.ctx.charge_work_with_path(1,path)?;
                    self.construction_event("decoded-publication");
                    return self.builder.construction_owned_text(output);
                },
                0x5c=>{
                    let Some(escape)=self.units.point(self.at) else{return Err(fail("SYNTAX","Incomplete JSON escape"));};
                    self.at+=1;
                    match escape {
                        0x22|0x5c|0x2f=>escape,0x62=>8,0x66=>12,0x6e=>10,0x72=>13,0x74=>9,
                        0x75=>self.hex_escape()?,_=>return Err(fail("SYNTAX","Invalid JSON escape")),
                    }
                },
                0x00..=0x1f=>return Err(fail("SYNTAX","Unescaped control character in JSON string")),
                other=>other,
            };
            self.ctx.charge_work_with_path(1,path)?;
            if output.len()==output.capacity() {
                let wanted=output.capacity().checked_mul(2).unwrap_or(usize::MAX).max(1);
                self.ctx.charge_work_with_path(output.len().saturating_add(wanted),path)?;
                self.construction_event("decoded-growth");
                output.try_reserve_exact(wanted-output.len()).map_err(|_|EngineError::new("LIMIT",std::mem::take(path),"Owned JSON string allocation unavailable"))?;
            }
            self.construction_event("decoded-store");
            output.push(u16::try_from(decoded).map_err(|_|fail("SOURCE_ENCODING","Invalid UTF-16 source"))?);
        }
    }
    fn hex_escape(&mut self) -> Result<u32, EngineError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let Some(point) = self.units.point(self.at) else {
                return Err(fail("SYNTAX", "Incomplete Unicode escape"));
            };
            self.at += 1;
            let digit = match point {
                0x30..=0x39 => point - 0x30,
                0x41..=0x46 => point - 0x41 + 10,
                0x61..=0x66 => point - 0x61 + 10,
                _ => return Err(fail("SYNTAX", "Invalid Unicode escape")),
            };
            value = value * 16 + digit;
        }
        Ok(value)
    }
    fn number(&mut self, path: &mut Utf16) -> Result<B::Value, EngineError> {
        let start = self.at;
        if self.take(0x2d) && self.at >= self.units.len() {
            return Err(EngineError::new(
                "SYNTAX",
                self.error_path(path),
                "Incomplete JSON number",
            ));
        }
        if self.take(0x30) {
            if self
                .units
                .point(self.at)
                .is_some_and(|p| (0x30..=0x39).contains(&p))
            {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Leading zero in JSON number",
                ));
            }
        } else {
            let first = self.at;
            while self
                .units
                .point(self.at)
                .is_some_and(|p| (0x30..=0x39).contains(&p))
            {
                self.at += 1;
            }
            if first == self.at {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Malformed JSON number",
                ));
            }
        }
        let mut is_float = false;
        if self.take(0x2e) {
            is_float = true;
            let first = self.at;
            while self
                .units
                .point(self.at)
                .is_some_and(|p| (0x30..=0x39).contains(&p))
            {
                self.at += 1;
            }
            if first == self.at {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Malformed JSON fraction",
                ));
            }
        }
        if self.take(0x65) || self.take(0x45) {
            is_float = true;
            if self
                .units
                .point(self.at)
                .is_some_and(|p| matches!(p, 0x2b | 0x2d))
            {
                self.at += 1;
            }
            let first = self.at;
            while self
                .units
                .point(self.at)
                .is_some_and(|p| (0x30..=0x39).contains(&p))
            {
                self.at += 1;
            }
            if first == self.at {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Malformed JSON exponent",
                ));
            }
        }
        let token_len = self.at - start;
        if self.construction_owned {
            self.ctx.charge_work_with_path(token_len,path)?;
            self.ctx.charge_work_with_path(token_len.saturating_mul(2).saturating_add(2),path)?;
        } else {self.ctx.charge_work(token_len, Utf16::default())?;}
        let token = ascii_points(
            &(start..self.at)
                .map(|index| self.units.point(index).unwrap())
                .collect::<Vec<_>>(),
        )
        .ok_or_else(|| fail("SYNTAX", "Malformed JSON number"))?;
        if self.construction_owned{self.builder.construction_number(&token,is_float,path,self.ctx)}
        else {self.builder.number(&token, is_float, path, self.ctx)}
    }
    fn array(&mut self,depth:usize,path:&mut Utf16,entry_count:usize,parent:Option<(&M::Node,usize)>)->Result<(B::Value,M::Summary),EngineError> {
        self.at += 1;
        self.ws();
        let mut items = Vec::new();
        let mut node=self.metadata_call(|metadata,ctx,event|metadata.container(entry_count,depth,parent,ctx,path,event))?;
        if self.take(0x5d) {
            let accepted=items.len();let value=self.builder.array(items);let end_count=self.values;
            let summary=self.metadata_call(|metadata,ctx,event|metadata.finish(node,accepted,end_count,ctx,path,event))?;
            return Ok((value,summary));
        }
        loop {
            if self.construction_owned { self.ctx.charge_work_with_path(3,path)?; }
            if self.construction_owned && items.len()==items.capacity() {
                let wanted=items.capacity().checked_mul(2).unwrap_or(usize::MAX).max(1);
                let words=std::mem::size_of::<B::Value>().div_ceil(std::mem::size_of::<usize>());
                self.ctx.charge_work_with_path(items.len().saturating_add(wanted).saturating_mul(words),path)?;
                items.try_reserve_exact(wanted-items.len()).map_err(|_|EngineError::new("LIMIT",std::mem::take(path),"Owned JSON array allocation unavailable"))?;
            }
            if self.construction_owned {
                let digits=if items.is_empty(){1}else{items.len().ilog10() as usize+1};
                self.ctx.charge_work_with_path(digits.saturating_mul(3).saturating_add(2),path)?;
                self.construction_event("array-index-format");
                let segment=Utf16::from(items.len().to_string());
                let parent=self.push_construction_path(path,&segment)?;
                self.construction_event("path-appended");
                let (value,child_summary)=self.value_with_metadata(depth+1,path,Some((&node,items.len())))?;
                path.restore_owned_path(parent,self.ctx)?;
                self.construction_event("path-restored");
                items.push(value);
                self.metadata_call(|metadata,ctx,event|metadata.merge(&mut node,child_summary,ctx,path,event))?;
            } else {
                let mut item_path = if self.create_paths {
                append_path(path, &Utf16::from(items.len().to_string()))
            } else {
                Utf16::default()
            };
            let(value,child_summary)=self.value_with_metadata(depth+1,&mut item_path,Some((&node,items.len())))?;
            items.push(value);
            self.metadata_call(|metadata,ctx,event|metadata.merge(&mut node,child_summary,ctx,path,event))?;
            }
            self.ws();
            if self.take(0x5d) {
                break;
            }
            if !self.take(0x2c) {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Expected comma or closing bracket",
                ));
            }
            self.ws();
        }
        let accepted=items.len();let value=self.builder.array(items);let end_count=self.values;
        let summary=self.metadata_call(|metadata,ctx,event|metadata.finish(node,accepted,end_count,ctx,path,event))?;
        Ok((value,summary))
    }
    fn object(&mut self,depth:usize,path:&mut Utf16,entry_count:usize,parent:Option<(&M::Node,usize)>)->Result<(B::Value,M::Summary),EngineError> {
        self.at += 1;
        self.ws();
        let mut members: Vec<(B::Text,B::Value)> = Vec::new();
        let mut seen = std::collections::BTreeSet::<B::Text>::new();
        let mut node=self.metadata_call(|metadata,ctx,event|metadata.container(entry_count,depth,parent,ctx,path,event))?;
        if self.take(0x7d) {
            let accepted=members.len();let value=self.builder.object(members);let end_count=self.values;
            let summary=self.metadata_call(|metadata,ctx,event|metadata.finish(node,accepted,end_count,ctx,path,event))?;
            return Ok((value,summary));
        }
        loop {
            if self.units.point(self.at) != Some(0x22) {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "JSON object keys must be strings",
                ));
            }
            let key = self.string(path)?;
            let key_path = if self.construction_owned { Utf16::default() }
                else { self.builder.path_text(&key, self.ctx)? };
            if self.construction_owned {
                let mut duplicate=false;
                self.ctx.charge_work_with_path(1,path)?;
                let completed_count=members.len();
                for index in 0..completed_count {
                    self.ctx.charge_work_with_path(3,path)?;
                    self.construction_event("key-metadata");
                    let candidate=self.builder.construction_key(&key).expect("private CoreJsonBuilder route");
                    let previous=self.builder.construction_key(&members[index].0).expect("private CoreJsonBuilder route");
                    let key_len=candidate.len();let previous_len=previous.len();
                    if key_len!=previous_len { continue; }
                    let mut equal=true;
                    for unit in 0..key_len {
                        self.ctx.charge_work_with_path(3,path)?;
                        self.construction_event("key-unit");
                        let candidate=self.builder.construction_key(&key).expect("private CoreJsonBuilder route");
                        let previous=self.builder.construction_key(&members[index].0).expect("private CoreJsonBuilder route");
                        if candidate.units()[unit]!=previous.units()[unit] { equal=false;break; }
                    }
                    if equal { duplicate=true;break; }
                }
                if duplicate {return Err(EngineError::new("DUPLICATE_KEY",std::mem::take(path),"Duplicate object key"));}
            } else {
            if self.detect_duplicates {
                self.ctx.charge_work_u64(
                    (key_path.len() as u64).saturating_mul(btree_search_comparisons(seen.len())),
                    if self.create_paths {
                        self.error_path(path)
                    } else {
                        Utf16::default()
                    },
                )?;
            }
            if self.detect_duplicates && !seen.insert(key.clone()) {
                return Err(EngineError::new(
                    "DUPLICATE_KEY",
                    self.error_path(path),
                    "Duplicate object key",
                ));
            }
            }
            self.ws();
            if !self.take(0x3a) {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Expected colon after object key",
                ));
            }
            self.ws();
            if self.construction_owned { self.ctx.charge_work_with_path(3,path)?; }
            if self.construction_owned && members.len()==members.capacity() {
                let wanted=members.capacity().checked_mul(2).unwrap_or(usize::MAX).max(1);
                let words=std::mem::size_of::<(B::Text,B::Value)>().div_ceil(std::mem::size_of::<usize>());
                self.ctx.charge_work_with_path(members.len().saturating_add(wanted).saturating_mul(words),path)?;
                self.construction_event("member-growth");
                members.try_reserve_exact(wanted-members.len()).map_err(|_|EngineError::new("LIMIT",std::mem::take(path),"Owned JSON member allocation unavailable"))?;
            }
            if self.construction_owned {
                let borrowed=self.builder.construction_key(&key).expect("private CoreJsonBuilder route");
                let parent=self.push_construction_path(path,borrowed)?;
                self.construction_event("path-appended");
                let(value,child_summary)=self.value_with_metadata(depth+1,path,Some((&node,members.len())))?;
                path.restore_owned_path(parent,self.ctx)?;
                self.construction_event("path-restored");
                let ordinal=members.len();let member_key=self.builder.construction_key(&key).expect("owned CoreJSON key");let is_string=self.builder.construction_is_string(&value);
                self.metadata_call(|metadata,ctx,event|metadata.member(&mut node,ordinal,member_key,is_string,ctx,path,event))?;
                members.push((key,value));
                self.metadata_call(|metadata,ctx,event|metadata.merge(&mut node,child_summary,ctx,path,event))?;
            } else {
                let mut child_path = if self.create_paths {
                append_path(path, &key_path)
            } else {
                Utf16::default()
            };
            let(value,child_summary)=self.value_with_metadata(depth+1,&mut child_path,Some((&node,members.len())))?;
            members.push((key,value));
            self.metadata_call(|metadata,ctx,event|metadata.merge(&mut node,child_summary,ctx,path,event))?;
            }
            self.ws();
            if self.take(0x7d) {
                break;
            }
            if !self.take(0x2c) {
                return Err(EngineError::new(
                    "SYNTAX",
                    self.error_path(path),
                    "Expected comma or closing brace",
                ));
            }
            self.ws();
        }
        let accepted=members.len();let value=self.builder.object(members);let end_count=self.values;
        let summary=self.metadata_call(|metadata,ctx,event|metadata.finish(node,accepted,end_count,ctx,path,event))?;
        Ok((value,summary))
    }
}
fn hex(unit: u16) -> Option<u32> {
    match unit {
        0x30..=0x39 => Some((unit - 0x30) as u32),
        0x41..=0x46 => Some((unit - 0x41 + 10) as u32),
        0x61..=0x66 => Some((unit - 0x61 + 10) as u32),
        _ => None,
    }
}
fn append_path(path: &Utf16, segment: &Utf16) -> Utf16 {
    let mut units = path.units().to_vec();
    units.push(0x2f);
    for u in segment.units() {
        match u {
            0x7e => units.extend([0x7e, 0x30]),
            0x2f => units.extend([0x7e, 0x31]),
            other => units.push(*other),
        }
    }
    Utf16::new(units)
}

trait OutputSink {
    fn push_point(&mut self, point: u32);
    fn push_char(&mut self, c: char) {
        self.push_point(c as u32)
    }
    fn push_str(&mut self, s: &str);
}
impl OutputSink for String {
    fn push_point(&mut self, point: u32) {
        self.push(char::from_u32(point).expect("writer emits Unicode scalar values"))
    }
    fn push_str(&mut self, s: &str) {
        String::push_str(self, s)
    }
}
#[derive(Default)]
struct CountSink {
    units: usize,
    bytes: usize,
}
impl OutputSink for CountSink {
    fn push_point(&mut self, point: u32) {
        self.units += if point > 0xffff { 2 } else { 1 };
        self.bytes += char::from_u32(point).map(char::len_utf8).unwrap_or(3)
    }
    fn push_str(&mut self, s: &str) {
        self.units += s.encode_utf16().count();
        self.bytes += s.len()
    }
}
impl OutputSink for Vec<u32> {
    fn push_point(&mut self, point: u32) {
        self.push(point)
    }
    fn push_str(&mut self, s: &str) {
        self.extend(s.chars().map(u32::from))
    }
}

pub fn write_json_value(
    value: &Value,
    format: Format,
    ctx: &mut Context<'_>,
) -> Result<Utf16, EngineError> {
    let value = crate::copy_json(value, ctx)?;
    let mut count = CountSink::default();
    match format {
        Format::Json => {
            write_json_pretty(OutputValue::Core(&value), Format::Json, &mut count, 0, ctx)?
        }
        Format::Yaml => write_yaml(&value, &mut count, 0, ctx)?,
    }
    count.push_char('\n');
    if count.units > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Serialized text limit exceeded"));
    }
    // Charge the exact public output before allocating its UTF-8 backing
    // buffer. Capacity is exact in bytes, so the render pass cannot grow it.
    ctx.charge_text(count.units, Utf16::default())?;
    let mut out = String::with_capacity(count.bytes);
    match format {
        Format::Json => {
            write_json_pretty(OutputValue::Core(&value), Format::Json, &mut out, 0, ctx)?
        }
        Format::Yaml => write_yaml(&value, &mut out, 0, ctx)?,
    }
    out.push('\n');
    debug_assert_eq!(out.len(), count.bytes);
    Ok(Utf16::from(out))
}

/// Write through the TypeScript `writeJsonValue` profile. This keeps the
/// legacy generic writer unchanged while matching the predecessor's YAML
/// defaults and its conservative plain-key spelling.
pub fn write_typescript_json_value(
    value: &Value,
    format: Option<Format>,
    ctx: &mut Context<'_>,
) -> Result<Utf16, EngineError> {
    let format = format.unwrap_or(Format::Yaml);
    let value = crate::copy_json(value, ctx)?;
    let mut count = CountSink::default();
    match format {
        Format::Json => {
            write_json_pretty(OutputValue::Core(&value), Format::Json, &mut count, 0, ctx)?
        }
        Format::Yaml => write_yaml_typescript(&value, &mut count, 0, ctx)?,
    }
    count.push_char('\n');
    if count.units > ctx.limits().max_text_units {
        return Err(fail("LIMIT", "Serialized text exceeds limit"));
    }
    ctx.charge_text(count.units, Utf16::default())?;
    let mut out = String::with_capacity(count.bytes);
    match format {
        Format::Json => {
            write_json_pretty(OutputValue::Core(&value), Format::Json, &mut out, 0, ctx)?
        }
        Format::Yaml => write_yaml_typescript(&value, &mut out, 0, ctx)?,
    }
    out.push('\n');
    debug_assert_eq!(out.len(), count.bytes);
    Ok(Utf16::from(out))
}

fn poll_output(ctx: &mut Context<'_>) -> Result<(), EngineError> {
    ctx.check_cancelled(Utf16::default())?;
    ctx.check_deadline(Utf16::default())
}
fn pad<S: OutputSink>(out: &mut S, n: usize, c: char) {
    for _ in 0..n {
        out.push_char(c)
    }
}
fn write_hex_escape<S: OutputSink>(out: &mut S, unit: u16, upper: bool) {
    const LOWER: &[u8; 16] = b"0123456789abcdef";
    const UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let digits = if upper { UPPER } else { LOWER };
    out.push_str("\\u");
    for shift in [12, 8, 4, 0] {
        out.push_char(digits[((unit >> shift) & 0xf) as usize] as char);
    }
}
enum OutputValue<'a> {
    Core(&'a Value),
    Python(&'a PythonConsumerValue),
}
enum OutputText<'a> {
    Core(&'a Utf16),
    Python(&'a PyText),
}
fn write_output_text<S: OutputSink>(
    text: OutputText<'_>,
    format: Format,
    out: &mut S,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    out.push_char('"');
    match text {
        OutputText::Core(value) => {
            let units = value.units();
            let mut i = 0;
            while i < units.len() {
                if i % 1024 == 0 {
                    poll_output(ctx)?;
                }
                let u = units[i];
                match u {
                    0x22 => out.push_str("\\\""),
                    0x5c => out.push_str("\\\\"),
                    0x08 => out.push_str("\\b"),
                    0x0c => out.push_str("\\f"),
                    0x0a => out.push_str("\\n"),
                    0x0d => out.push_str("\\r"),
                    0x09 => out.push_str("\\t"),
                    0..=0x1f => write_hex_escape(out, u, false),
                    0xd800..=0xdbff
                        if i + 1 < units.len() && (0xdc00..=0xdfff).contains(&units[i + 1]) =>
                    {
                        let cp = 0x10000
                            + (((u as u32 - 0xd800) << 10) + (units[i + 1] as u32 - 0xdc00));
                        out.push_point(cp);
                        i += 1;
                    }
                    0xd800..=0xdfff => write_hex_escape(out, u, false),
                    _ => out.push_point(u as u32),
                }
                i += 1;
            }
        }
        OutputText::Python(value) => {
            for (index, point) in value.codepoints().iter().copied().enumerate() {
                if index % 1024 == 0 {
                    poll_output(ctx)?;
                }
                match point {
                    0x22 => out.push_str("\\\""),
                    0x5c => out.push_str("\\\\"),
                    0x08 => out.push_str("\\b"),
                    0x0c => out.push_str("\\f"),
                    0x0a => out.push_str("\\n"),
                    0x0d => out.push_str("\\r"),
                    0x09 => out.push_str("\\t"),
                    0..=0x1f => write_hex_escape(out, point as u16, false),
                    0x7f..=0x84 | 0x85..=0x9f | 0xfffe | 0xffff if format == Format::Yaml => {
                        write_hex_escape(out, point as u16, true)
                    }
                    0xd800..=0xdfff if format == Format::Yaml => {
                        write_hex_escape(out, point as u16, true)
                    }
                    _ => out.push_point(point),
                }
            }
        }
    }
    out.push_char('"');
    Ok(())
}
fn write_json_pretty<S: OutputSink>(
    value: OutputValue<'_>,
    format: Format,
    out: &mut S,
    depth: usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    poll_output(ctx)?;
    match value {
        OutputValue::Core(Value::Null) => out.push_str("null"),
        OutputValue::Core(Value::Bool(v)) => out.push_str(if *v { "true" } else { "false" }),
        OutputValue::Core(Value::Number(v)) => out.push_str(&document_number_token(*v)?),
        OutputValue::Core(Value::String(v)) => {
            write_output_text(OutputText::Core(v), format, out, ctx)?
        }
        OutputValue::Python(PythonConsumerValue::Null) => out.push_str("null"),
        OutputValue::Python(PythonConsumerValue::Bool(v)) => {
            out.push_str(if *v { "true" } else { "false" })
        }
        OutputValue::Python(PythonConsumerValue::Integer(v)) => out.push_str(&v.to_string()),
        OutputValue::Python(PythonConsumerValue::Float(bits)) => {
            out.push_str(&python_float_token(f64::from_bits(*bits)))
        }
        OutputValue::Python(PythonConsumerValue::String(v)) => {
            write_output_text(OutputText::Python(v), format, out, ctx)?
        }
        OutputValue::Core(Value::Array(items)) => {
            if items.is_empty() {
                out.push_str("[]")
            } else {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    pad(out, (depth + 1) * 2, ' ');
                    write_json_pretty(OutputValue::Core(item), format, out, depth + 1, ctx)?;
                    if i + 1 < items.len() {
                        out.push_char(',')
                    }
                    out.push_char('\n');
                }
                pad(out, depth * 2, ' ');
                out.push_char(']')
            }
        }
        OutputValue::Python(PythonConsumerValue::Array(items)) => {
            if items.is_empty() {
                out.push_str("[]")
            } else {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    pad(out, (depth + 1) * 2, ' ');
                    write_json_pretty(OutputValue::Python(item), format, out, depth + 1, ctx)?;
                    if i + 1 < items.len() {
                        out.push_char(',')
                    }
                    out.push_char('\n');
                }
                pad(out, depth * 2, ' ');
                out.push_char(']')
            }
        }
        OutputValue::Core(Value::Object(items)) => {
            if items.is_empty() {
                out.push_str("{}")
            } else {
                out.push_str("{\n");
                for (i, index) in enumerable_order_metered(items, ctx)?
                    .into_iter()
                    .enumerate()
                {
                    let (key, item) = &items[index];
                    pad(out, (depth + 1) * 2, ' ');
                    write_output_text(OutputText::Core(key), format, out, ctx)?;
                    out.push_str(": ");
                    write_json_pretty(OutputValue::Core(item), format, out, depth + 1, ctx)?;
                    if i + 1 < items.len() {
                        out.push_char(',')
                    }
                    out.push_char('\n');
                }
                pad(out, depth * 2, ' ');
                out.push_char('}')
            }
        }
        OutputValue::Python(PythonConsumerValue::Object(items)) => {
            if items.is_empty() {
                out.push_str("{}")
            } else {
                out.push_str("{\n");
                // Charge the index buffer before allocation for both formats.
                // YAML additionally sorts by Python's Unicode-code-point order;
                // a conservative comparison bound accounts for long shared
                // prefixes before the comparator can scan them.
                let mut sort_work = items.len() as u64;
                if format == Format::Yaml {
                    let mut total_key_units = 0u64;
                    for (key, _) in items {
                        let len = key.codepoints().len();
                        ctx.charge_work(len, Utf16::default())?;
                        total_key_units = total_key_units.saturating_add(len as u64);
                    }
                    let levels = log2_work_levels(items.len() as u64).max(1);
                    sort_work = sort_work.saturating_add(
                        total_key_units.saturating_mul(levels.saturating_mul(2).max(1)),
                    );
                }
                ctx.charge_work_u64(sort_work, Utf16::default())?;
                let mut order = (0..items.len()).collect::<Vec<_>>();
                if format == Format::Yaml {
                    order.sort_by(|a, b| items[*a].0.codepoints().cmp(items[*b].0.codepoints()));
                }
                for (i, index) in order.into_iter().enumerate() {
                    let (key, item) = &items[index];
                    pad(out, (depth + 1) * 2, ' ');
                    write_output_text(OutputText::Python(key), format, out, ctx)?;
                    out.push_str(": ");
                    write_json_pretty(OutputValue::Python(item), format, out, depth + 1, ctx)?;
                    if i + 1 < items.len() {
                        out.push_char(',')
                    }
                    out.push_char('\n');
                }
                pad(out, depth * 2, ' ');
                out.push_char('}')
            }
        }
    }
    Ok(())
}

fn write_yaml_string<S: OutputSink>(
    value: &Utf16,
    out: &mut S,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    // JSON quoted strings are valid YAML 1.2 double-quoted scalars.
    out.push_char('"');
    let units = value.units();
    let mut i = 0;
    while i < units.len() {
        if i % 1024 == 0 {
            poll_output(ctx)?;
        }
        let u = units[i];
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0xd800..=0xdbff if i + 1 < units.len() && (0xdc00..=0xdfff).contains(&units[i + 1]) => {
                let cp = 0x10000 + (((u as u32 - 0xd800) << 10) + (units[i + 1] as u32 - 0xdc00));
                out.push_char(char::from_u32(cp).unwrap());
                i += 1;
            }
            0xd800..=0xdfff => write_hex_escape(out, u, false),
            0..=0x1f => write_hex_escape(out, u, true),
            _ => out.push_char(
                char::from_u32(u as u32)
                    .ok_or_else(|| fail("SOURCE_ENCODING", "Invalid UTF-16"))?,
            ),
        }
        i += 1;
    }
    out.push_char('"');
    Ok(())
}
fn write_yaml_scalar<S: OutputSink>(
    value: &Value,
    out: &mut S,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Value::Number(v) => out.push_str(&document_number_token(*v)?),
        Value::String(s) => write_yaml_string(s, out, ctx)?,
        Value::Array(_) | Value::Object(_) => write_yaml(value, out, 0, ctx)?,
    }
    Ok(())
}
fn write_yaml<S: OutputSink>(
    value: &Value,
    out: &mut S,
    indent: usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    poll_output(ctx)?;
    match value {
        Value::Object(items) if items.is_empty() => out.push_str("{}"),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Object(items) => {
            for (index, member) in enumerable_order_metered(items, ctx)?
                .into_iter()
                .enumerate()
            {
                let (key, value) = &items[member];
                if index > 0 {
                    out.push_char('\n');
                }
                pad(out, indent, ' ');
                write_yaml_string(key, out, ctx)?;
                match value {
                    Value::Array(children) if !children.is_empty() => {
                        out.push_str(":\n");
                        write_yaml(value, out, indent + 2, ctx)?
                    }
                    Value::Object(children) if !children.is_empty() => {
                        out.push_str(":\n");
                        write_yaml(value, out, indent + 2, ctx)?
                    }
                    _ => {
                        out.push_str(": ");
                        write_yaml_scalar(value, out, ctx)?
                    }
                }
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                if index > 0 {
                    out.push_char('\n');
                }
                pad(out, indent, ' ');
                out.push_char('-');
                match value {
                    Value::Array(children) if !children.is_empty() => {
                        out.push_char('\n');
                        write_yaml(value, out, indent + 2, ctx)?
                    }
                    Value::Object(children) if !children.is_empty() => {
                        out.push_char('\n');
                        write_yaml(value, out, indent + 2, ctx)?
                    }
                    _ => {
                        out.push_char(' ');
                        write_yaml_scalar(value, out, ctx)?
                    }
                }
            }
        }
        _ => write_yaml_scalar(value, out, ctx)?,
    }
    Ok(())
}

fn write_typescript_yaml_string<S: OutputSink>(
    value: &Utf16,
    out: &mut S,
    block_indent: Option<usize>,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    ctx.charge_work(value.len(), Utf16::default())?;
    let text = match String::from_utf16(value.units()) {
        Ok(text) => text,
        Err(_) => return write_yaml_string(value, out, ctx),
    };
    let document_marker = text
        .lines()
        .any(|line| line.starts_with('%') || line.starts_with("---") || line.starts_with("..."));
    let root_document_marker = block_indent == Some(0) && document_marker;
    if block_indent.is_some()
        && (text.contains('\n') || root_document_marker)
        && text.chars().all(|ch| ch == '\n' || !ch.is_control())
    {
        // The TypeScript YAML package chooses literal block scalars for safe
        // multiline strings. Keep the body unallocated and write it directly
        // to the bounded sink.
        let trailing_breaks = text.chars().rev().take_while(|ch| *ch == '\n').count();
        let body_end = text.len() - trailing_breaks;
        let explicit_indent = text.split('\n').find(|line| !line.is_empty()).is_some_and(|line| line.starts_with(' '));
        out.push_str(match (explicit_indent, trailing_breaks == 0, trailing_breaks == 1 && body_end > 0) {
            (true, true, _) => "|2-",
            (true, false, true) => "|2",
            (true, false, false) => "|2+",
            (false, true, _) => "|-",
            (false, false, true) => "|",
            (false, false, false) => "|+",
        });
        out.push_char('\n');
        let body = &text[..body_end];
        for (index, line) in body.split('\n').enumerate() {
            if index > 0 {
                out.push_char('\n');
            }
            if !line.is_empty() {
                pad(
                    out,
                    if root_document_marker || explicit_indent && block_indent == Some(0) { 2 }
                    else { block_indent.expect("block scalar indentation") },
                    ' ',
                );
                out.push_str(line);
            }
        }
        if trailing_breaks > 1 {
            for _ in 1..trailing_breaks {
                out.push_char('\n');
            }
        }
    } else if (block_indent.is_some() || !document_marker) && typescript_yaml_plain_string(&text) {
        out.push_str(&text);
    } else {
        write_typescript_yaml_quoted(&text, out, ctx)?;
    }
    Ok(())
}

fn write_typescript_yaml_quoted<S: OutputSink>(
    value: &str,
    out: &mut S,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let control = value
        .chars()
        .any(|ch| matches!(ch as u32, 0..=8 | 11..=31 | 127..=159));
    if value.contains('"') && !value.contains('\'') && !value.contains('\n') && !control {
        out.push_char('\'');
        out.push_str(value);
        out.push_char('\'');
        return Ok(());
    }
    out.push_char('"');
    for (index, ch) in value.chars().enumerate() {
        if index % 1024 == 0 {
            poll_output(ctx)?;
        }
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0' => out.push_str("\\0"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\u{1b}' => out.push_str("\\e"),
            c if (c as u32) < 0x20 => {
                let digits = b"0123456789abcdef";
                out.push_str("\\x");
                out.push_char(digits[(c as usize >> 4) & 0xf] as char);
                out.push_char(digits[(c as usize) & 0xf] as char);
            }
            c => out.push_char(c),
        }
    }
    out.push_char('"');
    Ok(())
}

fn typescript_yaml_plain_string(value: &str) -> bool {
    let date_like = value.len() == 10
        && value.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[5..7].iter().all(u8::is_ascii_digit)
        && value.as_bytes()[7] == b'-'
        && value.as_bytes()[8..].iter().all(u8::is_ascii_digit);
    let bytes = value.as_bytes();
    let first = bytes.first().copied().unwrap_or_default();
    let yaml_radix_number = value.strip_prefix("0x").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) || value.strip_prefix("0o").is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| matches!(byte, b'0'..=b'7'))
    });
    if value.is_empty()
        || value.contains('\n')
        || value
            .chars()
            .any(|ch| matches!(ch as u32, 0..=8 | 11..=31 | 127..=159))
        || matches!(
            first,
            b' ' | b'\t'
                | b','
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'#'
                | b'&'
                | b'*'
                | b'!'
                | b'|'
                | b'>'
                | b'\''
                | b'"'
                | b'%'
                | b'@'
                | b'`'
        )
        || matches!(bytes.last(), Some(&b' ' | &b'\t' | &b':'))
        || matches!(first, b'?' | b'-')
            && (bytes.len() == 1 || matches!(bytes.get(1), Some(&b' ' | &b'\t')))
        || bytes
            .windows(2)
            .any(|pair| pair[0] == b':' && matches!(pair[1], b' ' | b'\t'))
        || bytes
            .windows(2)
            .any(|pair| matches!(pair[0], b' ' | b'\t') && pair[1] == b'#')
        || !date_like && (value.parse::<f64>().is_ok() || yaml_radix_number)
        || value == "~"
    {
        return false;
    }
    !matches!(
        value.to_ascii_lowercase().as_str(),
        "null" | "true" | "false" | ".nan" | ".inf" | "-.inf" | "+.inf"
    )
}

fn write_typescript_yaml_scalar<S: OutputSink>(
    value: &Value,
    out: &mut S,
    block_indent: usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Number(value) => out.push_str(&document_number_token(*value)?),
        Value::String(value) => write_typescript_yaml_string(value, out, Some(block_indent), ctx)?,
        Value::Array(_) | Value::Object(_) => write_yaml_typescript(value, out, 0, ctx)?,
    }
    Ok(())
}

fn write_yaml_typescript<S: OutputSink>(
    value: &Value,
    out: &mut S,
    indent: usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    poll_output(ctx)?;
    match value {
        Value::Object(items) if items.is_empty() => out.push_str("{}"),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Object(items) => {
            for (index, member) in enumerable_order_metered(items, ctx)?
                .into_iter()
                .enumerate()
            {
                let (key, value) = &items[member];
                if index > 0 {
                    out.push_char('\n');
                }
                pad(out, indent, ' ');
                write_typescript_yaml_string(key, out, None, ctx)?;
                match value {
                    Value::Array(children) if !children.is_empty() => {
                        out.push_str(":\n");
                        write_yaml_typescript(value, out, indent + 2, ctx)?;
                    }
                    Value::Object(children) if !children.is_empty() => {
                        out.push_str(":\n");
                        write_yaml_typescript(value, out, indent + 2, ctx)?;
                    }
                    _ => {
                        out.push_str(": ");
                        write_typescript_yaml_scalar(value, out, indent + 2, ctx)?;
                    }
                }
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                if index > 0 {
                    out.push_char('\n');
                }
                pad(out, indent, ' ');
                out.push_char('-');
                match value {
                    Value::Array(children) if !children.is_empty() => {
                        out.push_char('\n');
                        write_yaml_typescript(value, out, indent + 2, ctx)?;
                    }
                    Value::Object(children) if !children.is_empty() => {
                        out.push_char('\n');
                        write_yaml_typescript(value, out, indent + 2, ctx)?;
                    }
                    _ => {
                        out.push_char(' ');
                        write_typescript_yaml_scalar(value, out, indent + 2, ctx)?;
                    }
                }
            }
        }
        _ => write_typescript_yaml_scalar(value, out, indent, ctx)?,
    }
    Ok(())
}

fn yaml_source_diagnostic(
    source: &[u16],
    offset: usize,
    headline: &str,
    ctx: &mut Context<'_>,
) -> Result<EngineError, EngineError> {
    // Account for the source-location scan before doing it. Excerpt storage
    // below is capped at the formatter's 80-unit line limit plus one context line.
    ctx.charge_work(source.len(), Utf16::default())?;
    let mut line = 1usize;
    let mut line_start = 0usize;
    let mut previous_line_start = 0usize;
    for (index, unit) in source.iter().take(offset).enumerate() {
        if *unit == 0x0a {
            line += 1;
            previous_line_start = line_start;
            line_start = index + 1;
        }
    }
    let col = offset.saturating_sub(line_start) + 1;
    let line_end = source[offset..]
        .iter()
        .position(|unit| *unit == 0x0a)
        .map_or(source.len(), |relative| offset + relative + 1);
    let mut end = line_end;
    while end > line_start && matches!(source[end - 1], 0x0a | 0x0d) {
        end -= 1;
    }
    let line_len = end - line_start;
    let mut caret = col - 1;
    let mut line_text = Vec::with_capacity(80);
    if caret >= 60 && line_len > 80 {
        let trim = (caret - 39).min(line_len - 79);
        line_text.push(0x2026);
        line_text.extend_from_slice(
            &source[line_start + trim..line_start + trim + 79.min(line_len - trim)],
        );
        caret = caret.saturating_sub(trim).saturating_add(1);
    } else if line_len > 80 {
        line_text.extend_from_slice(&source[line_start..line_start + 79]);
        line_text.truncate(79);
        line_text.push(0x2026);
    } else {
        line_text.extend_from_slice(&source[line_start..end]);
    }
    if line > 1
        && line_text[..caret.min(line_text.len())]
            .iter()
            .all(|unit| *unit == 0x20)
    {
        let prev_end = line_start;
        let prev_start = previous_line_start;
        let prev_len = prev_end - prev_start;
        let prev_excerpt_len = if prev_len > 80 { 81 } else { prev_len };
        ctx.charge_work(prev_excerpt_len + line_text.len(), Utf16::default())?;
        let mut previous = Vec::with_capacity(prev_excerpt_len + line_text.len());
        if prev_len > 80 {
            previous.extend_from_slice(&source[prev_start..prev_start + 79]);
            previous.extend([0x2026, 0x0a]);
        } else {
            previous.extend_from_slice(&source[prev_start..prev_end]);
        }
        previous.extend_from_slice(&line_text);
        line_text = previous;
    } else {
        ctx.charge_work(line_text.len(), Utf16::default())?;
    }
    let mut message: Vec<u16> = format!("{headline} at line {line}, column {col}")
        .encode_utf16()
        .collect();
    if line_text.iter().any(|unit| *unit != 0x20) {
        message.push(0x3a);
        message.extend([0x0a, 0x0a]);
        message.extend_from_slice(&line_text);
        message.push(0x0a);
        message.extend(std::iter::repeat(0x20).take(caret));
        message.extend([0x5e, 0x0a]);
    }
    Ok(EngineError::new(
        "SYNTAX",
        Utf16::default(),
        Utf16::new(message),
    ))
}

fn fail(code: &str, message: &str) -> EngineError {
    EngineError::new(code, Utf16::default(), message)
}

#[derive(Debug)]
enum YamlFrame<T, V> {
    Seq(Vec<V>),
    Map {
        values: Vec<(T, V)>,
        key: Option<T>,
        key_start: usize,
        key_positions: Vec<usize>,
    },
}

#[derive(Clone)]
struct LocatedEvent {
    event: Event<'static>,
    start: usize,
    end: usize,
    source_start: usize,
}

fn yaml_events_with_profile(
    text: &str,
    profile: ScanProfile,
    typescript_profile: bool,
    native_yaml_diagnostics: bool,
    diagnostic_source: Option<&[u16]>,
    source_offsets: Option<&[usize]>,
    ctx: &mut Context<'_>,
) -> Result<Vec<LocatedEvent>, EngineError> {
    struct Events(Vec<LocatedEvent>);
    impl<'a> saphyr_parser::SpannedEventReceiver<'a> for Events {
        fn on_event(&mut self, event: Event<'a>, span: saphyr_parser::Span) {
            let event = match event {
                Event::Scalar(s, style, anchor, tag) => Event::Scalar(
                    std::borrow::Cow::Owned(s.into_owned()),
                    style,
                    anchor,
                    tag.map(|x| std::borrow::Cow::Owned(x.into_owned())),
                ),
                Event::SequenceStart(a, t) => {
                    Event::SequenceStart(a, t.map(|x| std::borrow::Cow::Owned(x.into_owned())))
                }
                Event::MappingStart(a, t) => {
                    Event::MappingStart(a, t.map(|x| std::borrow::Cow::Owned(x.into_owned())))
                }
                Event::Alias(a) => Event::Alias(a),
                Event::SequenceEnd => Event::SequenceEnd,
                Event::MappingEnd => Event::MappingEnd,
                Event::StreamStart => Event::StreamStart,
                Event::StreamEnd => Event::StreamEnd,
                Event::DocumentStart(x) => Event::DocumentStart(x),
                Event::DocumentEnd => Event::DocumentEnd,
                Event::Nothing => Event::Nothing,
            };
            self.0.push(LocatedEvent {
                event,
                start: span.start.index(),
                end: span.end.index(),
                source_start: span.start.index(),
            });
        }
    }
    let mut events = Events(Vec::new());
    let parse_result = Parser::new_from_str_with_profile(text, profile)
        .keep_tags(true)
        .load(&mut events, true);
    if let Err(error) = parse_result {
        if typescript_profile && profile == ScanProfile::Yaml12 {
            if let Some(source) = diagnostic_source {
                // The vendored scanner's marker index counts Unicode scalar
                // positions even though its Display text labels them bytes.
                let char_offset = error.marker().index().min(text.chars().count());
                let offset = source_offsets
                    .and_then(|offsets| offsets.get(char_offset))
                    .copied()
                    .unwrap_or(char_offset)
                    .min(source.len());
                // `yaml` reports an unresolved alias as a node-admission
                // failure, even though the Rust scanner calls it syntax.
                if native_yaml_diagnostics && error.info().starts_with("while parsing node, found unknown anchor") {
                    return Err(fail("NATIVE_YAML_NODE", "Aliases and non-JSON YAML nodes are unsupported"));
                }
                let mut diagnostic = typescript_yaml_parser_diagnostic(
                    source,
                    offset,
                    error.info(),
                    ctx,
                )?;
                let is_tagged_alias = native_yaml_diagnostics && source.get(offset) == Some(&0x2a)
                    && yaml_tag_precedes_alias(source, offset);
                if is_tagged_alias {
                    let alias_len = source[offset..]
                        .iter()
                        .take_while(|unit| !matches!(unit, 0x20 | 0x09 | 0x0a | 0x0d | 0x2c | 0x5d | 0x7d))
                        .count();
                    let mut message = diagnostic.message.units().to_vec();
                    let old_headline = error.info().encode_utf16().collect::<Vec<_>>();
                    let new_headline = "An alias node must not specify any properties".encode_utf16().collect::<Vec<_>>();
                    if let Some(at) = message.windows(old_headline.len()).position(|window| window == old_headline) {
                        message.splice(at..at + old_headline.len(), new_headline);
                    }
                    if alias_len > 1 {
                        if let Some(caret) = message.iter().rposition(|unit| *unit == 0x5e) {
                            message.splice(caret + 1..caret + 1, std::iter::repeat(0x5e).take(alias_len - 1));
                        }
                    }
                    diagnostic.message = Utf16::new(message);
                }
                // Keep already observed duplicate keys when a later scanner
                // error aborts event production; the predecessor aggregates
                // both diagnostics in source order.
                if native_yaml_diagnostics {
                    match preflight_native_yaml_duplicates(&events.0, source, ctx) {
                        Err(duplicate) if duplicate.code == "SYNTAX" => {
                            let mut message = duplicate.message.into_units();
                            message.extend("; ".encode_utf16());
                            message.extend(diagnostic.message.into_units());
                            diagnostic.message = Utf16::new(message);
                        }
                        _ => {}
                    }
                    // Match the native-tree predecessor's more specific
                    // wording for this scanner paraphrase.
                    diagnostic.message = replace_utf16_text(
                        diagnostic.message,
                        "Flow sequence must end with a ]",
                        "Flow sequence in block collection must be sufficiently indented and end with a ]",
                    );
                }
                return Err(diagnostic);
            }
        }
        return Err(fail("YAML_SYNTAX", &error.to_string()));
    }
    Ok(events.0)
}

fn yaml_tag_precedes_alias(source: &[u16], alias: usize) -> bool {
    let line_start = source[..alias]
        .iter()
        .rposition(|unit| matches!(unit, 0x0a | 0x0d))
        .map_or(0, |at| at + 1);
    let mut at = alias;
    while at > line_start && matches!(source[at - 1], 0x20 | 0x09) { at -= 1; }
    let token_end = at;
    while at > line_start && !matches!(source[at - 1], 0x20 | 0x09 | 0x3a | 0x5b | 0x7b | 0x2c) { at -= 1; }
    token_end > at && source[at] == 0x21
}

fn replace_utf16_text(value: Utf16, from: &str, to: &str) -> Utf16 {
    let mut units = value.into_units();
    let from: Vec<u16> = from.encode_utf16().collect();
    let to: Vec<u16> = to.encode_utf16().collect();
    if let Some(at) = units.windows(from.len()).position(|window| window == from) {
        units.splice(at..at + from.len(), to);
    }
    Utf16::new(units)
}

fn typescript_yaml_parser_diagnostic(
    source: &[u16],
    error_offset: usize,
    parser_info: &str,
    ctx: &mut Context<'_>,
) -> Result<EngineError, EngineError> {
    const MAX_DIAGNOSTIC_PARTS: usize = 32;
    ctx.charge_work(source.len(), Utf16::default())?;
    let mut headlines = Vec::<(usize, String)>::new();
    let mut stack = Vec::<(u16, usize)>::new();
    let mut quote = None::<(u16, usize)>;
    let mut escaped = false;
    let mut line_comment = false;
    let mut previous_nonspace = None::<u16>;
    let mut invalid_escape = None::<(usize, u16)>;
    let mut mismatched_closer = None::<(usize, u16)>;
    let mut at = 0usize;
    while at < source.len() {
        let unit = source[at];
        if line_comment {
            if unit == 0x0a || unit == 0x0d {
                line_comment = false;
                previous_nonspace = None;
            }
            at += 1;
            continue;
        }
        if let Some((delimiter, _)) = quote {
            if escaped {
                if delimiter == 0x22
                    && !matches!(unit, 0x22 | 0x5c | 0x2f | 0x62 | 0x66 | 0x6e | 0x72 | 0x74 | 0x75)
                    && invalid_escape.is_none()
                {
                    invalid_escape = Some((at - 1, unit));
                }
                escaped = false;
            } else if delimiter == 0x22 && unit == 0x5c {
                escaped = true;
            } else if unit == delimiter {
                quote = None;
            }
            at += 1;
            continue;
        }
        if unit == 0x22 || unit == 0x27 {
            quote = Some((unit, at));
        } else if unit == 0x23 && !stack.is_empty() {
            line_comment = true;
            previous_nonspace = None;
        } else if unit == 0x7b || unit == 0x5b {
            stack.push((unit, at));
        } else if unit == 0x7d || unit == 0x5d {
            let expected = if unit == 0x7d { 0x7b } else { 0x5b };
            if stack.last().is_some_and(|(opening, _)| *opening == expected) {
                stack.pop();
            } else {
                // A mismatched closer ends this lexical walk. Later closers
                // cannot repair the collection that the parser already rejected.
                mismatched_closer = Some((at, unit));
                break;
            }
        } else if unit == 0x2c && stack.last().is_some_and(|(opening, _)| *opening == 0x5b) {
            if (previous_nonspace == Some(0x5b) || previous_nonspace == Some(0x2c))
                && headlines.is_empty()
            {
                headlines.push((at, "Unexpected , in flow sequence".to_owned()));
            }
        }
        if !matches!(unit, 0x20 | 0x09 | 0x0a | 0x0d) {
            previous_nonspace = Some(unit);
        }
        at += 1;
    }

    if let Some((delimiter, _)) = quote {
        headlines.push((source.len(), format!("Missing closing {}quote", delimiter as u8 as char)));
    }
    if let Some((slash, escaped)) = invalid_escape {
        headlines.push((slash, format!("Invalid escape sequence \\{}", escaped as u8 as char)));
    }
    if parser_info.contains("invalid trailing content after double-quoted scalar") {
        headlines.push((error_offset, "Missing , or : between flow map items".to_owned()));
    }
    if parser_info.contains("unknown escape character") {
        if invalid_escape.is_none() && !(quote.is_some() && escaped) {
            headlines.push((error_offset, "Invalid escape sequence".to_owned()));
        }
    }
    let mut trailing = Vec::<(usize, String)>::new();
    if let Some((offset, closer)) = mismatched_closer {
        if closer == 0x5d
            && source.get(error_offset) == Some(&0x7d)
            && parser_info.contains("misplaced bracket")
        {
            trailing.push((error_offset, "Unexpected flow-map-end token in YAML stream: \"}\"".to_owned()));
        }
        let _ = offset;
    }
    if !stack.is_empty() {
        let collection_offset = quote.map_or_else(
            || mismatched_closer.map_or(error_offset, |(offset, _)| offset),
            |_| source.len(),
        );
        let remaining = MAX_DIAGNOSTIC_PARTS.saturating_sub(headlines.len());
        let visible = remaining.saturating_sub(1).min(stack.len());
        for index in (stack.len() - visible..stack.len()).rev() {
            let (opening, _) = stack[index];
            let is_map = opening == 0x7b;
            let parent_is_collection = index > 0;
            let parent_is_seq = index > 0 && stack[index - 1].0 == 0x5b;
            let headline = match (is_map, parent_is_collection, parent_is_seq) {
                (true, true, true) => "Flow map in block collection must be sufficiently indented and end with a }",
                (false, true, false) => "Flow sequence in block collection must be sufficiently indented and end with a ]",
                (true, _, _) => "Flow map must end with a }",
                (false, _, _) => "Flow sequence must end with a ]",
            };
            headlines.push((collection_offset, headline.to_owned()));
        }
        if stack.len() > visible {
            headlines.push((
                collection_offset,
                format!(
                    "{} additional nested collection diagnostics omitted",
                    stack.len() - visible
                ),
            ));
        }
    }
    headlines.extend(trailing);
    if headlines.is_empty() {
        headlines.push((error_offset, parser_info.to_owned()));
    }
    let mut rendered = Vec::new();
    for (offset, headline) in headlines {
        match yaml_source_diagnostic(source, offset.min(source.len()), &headline, ctx) {
            Ok(error) => rendered.push(error.message),
            Err(error) => return Err(error),
        }
    }
    let mut message = Vec::new();
    for (index, part) in rendered.iter().enumerate() {
        if index > 0 {
            message.extend("; ".encode_utf16());
        }
        message.extend_from_slice(part.units());
    }
    Ok(EngineError::new("SYNTAX", Utf16::default(), Utf16::new(message)))
}

fn parse_yaml_utf16(
    source: &[u16],
    ctx: &mut Context<'_>,
    typescript_profile: bool,
) -> Result<Value, EngineError> {
    let (events, prefix) = prepare_yaml_events(
        source,
        ScanProfile::Yaml12,
        ctx,
        typescript_profile,
        false,
        false,
    )?;
    let builder = CoreYamlBuilder { typescript_profile };
    let mut value = parse_yaml_events::<CoreYamlBuilder>(events, ctx, builder, Some(source))?;
    decode_private_value(&mut value, prefix)?;
    Ok(value)
}

fn prepare_yaml_events(
    source: &[u16],
    profile: ScanProfile,
    ctx: &mut Context<'_>,
    typescript_profile: bool,
    native_yaml_diagnostics: bool,
    allow_yaml_11: bool,
) -> Result<(Vec<LocatedEvent>, (char, char)), EngineError> {
    // YAML permits one stream BOM; keeping it out of both private views
    // leaves their spans aligned with the corresponding original source slice.
    let original_source = source;
    let source_base = usize::from(source.starts_with(&[0xfeff]));
    let source = source.strip_prefix(&[0xfeff]).unwrap_or(source);
    // Budget both private source views and the original-source offset map
    // before allocating them. The final adapter can expand an isolated unit
    // to a seven-character token.
    let private_work = source
        .len()
        .checked_mul(9)
        .and_then(|work| work.checked_add(1))
        .ok_or_else(|| fail("LIMIT", "YAML private-view size overflow"))?;
    ctx.charge_work(private_work, Utf16::default())?;
    let mut first_chars = Vec::with_capacity(source.len());
    let mut first_source_offsets = Vec::with_capacity(source.len() + 1);
    let mut i = 0;
    let mut next_poll = 0;
    while i < source.len() {
        if i >= next_poll {
            ctx.charge_work(0, Utf16::default())?;
            next_poll = i + 1024;
        }
        let u = source[i];
        first_source_offsets.push(i + source_base);
        if (0xd800..=0xdbff).contains(&u)
            && source
                .get(i + 1)
                .is_some_and(|v| (0xdc00..=0xdfff).contains(v))
        {
            let cp = 0x10000 + (((u as u32 - 0xd800) << 10) + (source[i + 1] as u32 - 0xdc00));
            first_chars.push(char::from_u32(cp).unwrap());
            i += 2;
        } else if (0xd800..=0xdfff).contains(&u) {
            first_chars.push('\u{e000}');
            i += 1;
        } else {
            first_chars.push(char::from_u32(u as u32).unwrap());
            i += 1;
        }
    }
    first_source_offsets.push(source.len() + source_base);
    rewrite_surrogate_escape_slashes(&mut first_chars, None, ctx)?;
    let first_text: String = first_chars.iter().collect();
    reject_yaml_11_directive(&first_text, profile, allow_yaml_11)?;
    let first = yaml_events_with_profile(
        &first_text,
        profile,
        typescript_profile,
        native_yaml_diagnostics,
        Some(original_source),
        Some(&first_source_offsets),
        ctx,
    )?;
    let quoted_ranges: Vec<(usize, usize)> = first
        .iter()
        .filter_map(|located| match &located.event {
            Event::Scalar(_, ScalarStyle::DoubleQuoted, _, _) => Some((located.start, located.end)),
            _ => None,
        })
        .collect();
    let mut decoded = Vec::<Vec<char>>::new();
    for located in &first {
        if let Event::Scalar(text, _, _, _) = &located.event {
            decoded.push(text.chars().collect());
        }
    }
    let prefix = choose_private_prefix(&decoded, ctx)?;
    let mut final_chars = Vec::with_capacity(first_chars.len());
    let mut source_offsets = Vec::with_capacity(first_chars.len() + 1);
    let mut source_index = 0usize;
    let mut char_index = 0usize;
    let mut next_poll = 0;
    while source_index < source.len() {
        if source_index >= next_poll {
            ctx.charge_work(0, Utf16::default())?;
            next_poll = source_index + 1024;
        }
        let u = source[source_index];
        if (0xd800..=0xdbff).contains(&u)
            && source
                .get(source_index + 1)
                .is_some_and(|v| (0xdc00..=0xdfff).contains(v))
        {
            let cp = 0x10000
                + (((u as u32 - 0xd800) << 10) + (source[source_index + 1] as u32 - 0xdc00));
            source_offsets.push(source_index + source_base);
            final_chars.push(char::from_u32(cp).unwrap());
            source_index += 2;
            char_index += 1;
        } else if (0xd800..=0xdfff).contains(&u) {
            for _ in 0..7 {
                source_offsets.push(source_index + source_base);
            }
            push_private_token(&mut final_chars, prefix, u);
            source_index += 1;
            char_index += 1;
        } else {
            let c = char::from_u32(u as u32).unwrap();
            if c == '\\' && is_double_quoted_index_metered(char_index, &quoted_ranges, ctx)? {
                if let Some((length, unit)) = surrogate_escape_at(source, source_index) {
                    let preceding = source_index
                        .checked_sub(1)
                        .map(|prev| {
                            let mut n = 0;
                            let mut at = prev;
                            while source[at] == 0x5c {
                                n += 1;
                                if at == 0 {
                                    break;
                                }
                                at -= 1;
                            }
                            n
                        })
                        .unwrap_or(0);
                    if preceding % 2 == 0 {
                        for _ in 0..7 {
                            source_offsets.push(source_index + source_base);
                        }
                        push_private_token(&mut final_chars, prefix, unit);
                        source_index += length;
                        char_index += length;
                        continue;
                    }
                }
            }
            source_offsets.push(source_index + source_base);
            final_chars.push(c);
            source_index += 1;
            char_index += 1;
        }
    }
    let final_text: String = final_chars.iter().collect();
    source_offsets.push(source.len() + source_base);
    let mut final_events = yaml_events_with_profile(
        &final_text,
        profile,
        typescript_profile,
        native_yaml_diagnostics,
        Some(original_source),
        Some(&source_offsets),
        ctx,
    )?;
    for located in &mut final_events {
        located.source_start = source_offsets
            .get(located.start)
            .copied()
            .unwrap_or(source.len() + source_base);
    }
    if !same_yaml_structure(&first, &final_events) {
        return Err(fail(
            "YAML_PROFILE",
            "YAML surrogate adaptation changed the parse structure",
        ));
    }
    Ok((final_events, prefix))
}

fn rewrite_surrogate_escape_slashes(
    chars: &mut [char],
    ranges: Option<&[(usize, usize)]>,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let mut i = 0;
    let mut next_poll = 0;
    while i < chars.len() {
        if i >= next_poll {
            ctx.charge_work(0, Utf16::default())?;
            next_poll = i + 1024;
        }
        if chars[i] == '\\'
            && match ranges {
                Some(ranges) => is_double_quoted_index_metered(i, ranges, ctx)?,
                None => true,
            }
        {
            if let Some((length, _)) = surrogate_escape_chars(chars, i) {
                let mut preceding = 0;
                let mut j = i;
                while j > 0 && chars[j - 1] == '\\' {
                    preceding += 1;
                    j -= 1;
                }
                if preceding % 2 == 0 {
                    chars[i] = '\u{e000}';
                    i += length;
                    continue;
                }
            }
        }
        i += 1;
    }
    Ok(())
}
fn surrogate_escape_chars(chars: &[char], i: usize) -> Option<(usize, u16)> {
    let (length, digit_start) = if chars.get(i + 1) == Some(&'u') {
        (6, 2)
    } else if chars.get(i + 1) == Some(&'U') {
        (10, 2)
    } else {
        return None;
    };
    if i + length > chars.len() {
        return None;
    }
    let mut n = 0u32;
    for c in &chars[i + digit_start..i + length] {
        n = n.checked_mul(16)?.checked_add(c.to_digit(16)?)?;
    }
    if (length == 6 && (0xd800..=0xdfff).contains(&n))
        || (length == 10 && (0xd800..=0xdfff).contains(&n))
    {
        Some((length, n as u16))
    } else {
        None
    }
}
fn surrogate_escape_at(source: &[u16], i: usize) -> Option<(usize, u16)> {
    let (length, digit_count) = match source.get(i + 1).copied()? {
        0x75 => (6, 4),
        0x55 => (10, 8),
        _ => return None,
    };
    let end = i.checked_add(length)?;
    if end > source.len() {
        return None;
    }
    let mut value = 0u32;
    for unit in &source[i + 2..end] {
        value = value.checked_mul(16)?.checked_add(hex(*unit)?)?;
    }
    if (digit_count == 4 && (0xd800..=0xdfff).contains(&value))
        || (digit_count == 8 && (0xd800..=0xdfff).contains(&value))
    {
        Some((length, value as u16))
    } else {
        None
    }
}
fn push_private_token(out: &mut Vec<char>, prefix: (char, char), unit: u16) {
    out.push(prefix.0);
    out.push(prefix.1);
    for c in format!("{unit:04X}").chars() {
        out.push(c);
    }
    out.push(';');
}
fn is_double_quoted_index_metered(
    index: usize,
    ranges: &[(usize, usize)],
    ctx: &mut Context<'_>,
) -> Result<bool, EngineError> {
    // Charge the maximum partition-point comparisons before the binary search.
    let comparisons = (usize::BITS - ranges.len().max(1).leading_zeros()) as usize + 1;
    ctx.charge_work(comparisons, Utf16::default())?;
    let at = ranges.partition_point(|(_, end)| *end <= index);
    Ok(ranges
        .get(at)
        .is_some_and(|(start, end)| *start <= index && index < *end))
}
fn choose_private_prefix(
    scalars: &[Vec<char>],
    ctx: &mut Context<'_>,
) -> Result<(char, char), EngineError> {
    let pairs = scalars
        .iter()
        .map(|s| {
            s.windows(2)
                .filter(|w| is_private_use(w[0]) && is_private_use(w[1]))
                .count()
        })
        .sum::<usize>();
    let sort_work = (pairs as u64).saturating_mul(log2_work_levels(pairs as u64).saturating_add(2));
    ctx.charge_work_u64(sort_work, Utf16::default())?;
    let mut used = Vec::<u32>::with_capacity(pairs);
    for scalar in scalars {
        for pair in scalar.windows(2) {
            if is_private_use(pair[0]) && is_private_use(pair[1]) {
                let a = pair[0] as u32 - 0xe000;
                let b = pair[1] as u32 - 0xe000;
                used.push(a * 6399 + b - u32::from(b > a));
            }
        }
    }
    used.sort_unstable();
    used.dedup();
    let mut candidate = 0u32;
    for pair in used {
        if pair == candidate {
            candidate += 1;
        } else if pair > candidate {
            break;
        }
    }
    if candidate >= 6400 * 6399 {
        return Err(fail(
            "YAML_PROFILE",
            "No collision-free private token prefix found",
        ));
    }
    let a = 0xe000 + candidate / 6399;
    let b_index = candidate % 6399;
    let a_index = candidate / 6399;
    let b = 0xe000 + b_index + u32::from(b_index >= a_index);
    Ok((char::from_u32(a).unwrap(), char::from_u32(b).unwrap()))
}
fn is_private_use(c: char) -> bool {
    (0xe000..=0xf8ff).contains(&(c as u32))
}
fn same_yaml_structure(a: &[LocatedEvent], b: &[LocatedEvent]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).all(|(a, b)| match (&a.event, &b.event) {
        (Event::Scalar(_, sa, aa, ta), Event::Scalar(_, sb, ab, tb)) => {
            sa == sb && aa == ab && ta == tb
        }
        (Event::SequenceStart(aa, ta), Event::SequenceStart(ab, tb)) => aa == ab && ta == tb,
        (Event::MappingStart(aa, ta), Event::MappingStart(ab, tb)) => aa == ab && ta == tb,
        (Event::Alias(a), Event::Alias(b)) => a == b,
        (Event::DocumentStart(a), Event::DocumentStart(b)) => a == b,
        (Event::SequenceEnd, Event::SequenceEnd)
        | (Event::MappingEnd, Event::MappingEnd)
        | (Event::DocumentEnd, Event::DocumentEnd)
        | (Event::StreamStart, Event::StreamStart)
        | (Event::StreamEnd, Event::StreamEnd)
        | (Event::Nothing, Event::Nothing) => true,
        _ => false,
    })
}
fn decode_private_value(value: &mut Value, prefix: (char, char)) -> Result<(), EngineError> {
    match value {
        Value::String(text) => decode_private_utf16(text, prefix)?,
        Value::Array(items) => {
            for v in items {
                decode_private_value(v, prefix)?
            }
        }
        Value::Object(items) => {
            for (k, v) in items {
                decode_private_utf16(k, prefix)?;
                decode_private_value(v, prefix)?
            }
        }
        _ => {}
    }
    Ok(())
}
fn decode_private_utf16(text: &mut Utf16, prefix: (char, char)) -> Result<(), EngineError> {
    let utf8 = text.to_utf8().map_err(|_| {
        fail(
            "YAML_PROFILE",
            "Parser produced invalid UTF-16 before private-token decoding",
        )
    })?;
    let chars: Vec<char> = utf8.chars().collect();
    let mut units = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if i + 7 <= chars.len()
            && chars[i] == prefix.0
            && chars[i + 1] == prefix.1
            && chars[i + 2..i + 6].iter().all(|c| c.is_ascii_hexdigit())
            && chars[i + 6] == ';'
        {
            let hex: String = chars[i + 2..i + 6].iter().collect();
            units.push(
                u16::from_str_radix(&hex, 16)
                    .map_err(|_| fail("YAML_PROFILE", "Malformed private token"))?,
            );
            i += 7;
        } else {
            let mut buf = [0u16; 2];
            let encoded = chars[i].encode_utf16(&mut buf);
            units.extend_from_slice(encoded);
            i += 1;
        }
    }
    *text = Utf16::new(units);
    Ok(())
}
fn reject_yaml_11_directive(text: &str, profile: ScanProfile, allow_yaml_11: bool) -> Result<(), EngineError> {
    // YAML directive separation is space or tab, and an initial BOM is legal.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut start = 0usize;
    while start <= text.len() {
        let rest = &text[start..];
        let mut end = text.len();
        let mut separator = None;
        for (offset, c) in rest.char_indices() {
            if matches!(c, '\n' | '\r')
                || (profile == ScanProfile::PythonRuamel12
                    && matches!(c, '\u{0085}' | '\u{2028}' | '\u{2029}'))
            {
                end = start + offset;
                separator = Some(c);
                break;
            }
        }
        let line = &text[start..end];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            // Continue below to advance across this physical scanner line.
        } else if line.starts_with("---") {
            break;
        } else if let Some(directive) = line.strip_prefix('%') {
            let mut tokens = directive
                .split([' ', '\t'])
                .filter(|token| !token.is_empty());
            match tokens.next() {
                Some("YAML") => match tokens.next() {
                    Some("1.1") if !allow_yaml_11 => return Err(fail("YAML_VERSION", "YAML 1.1 is not supported")),
                    Some("1.1") => {}
                    Some("1.2") => {}
                    _ => return Err(fail("YAML_DIRECTIVE", "Unsupported YAML version")),
                },
                Some("TAG") => {}
                // The selected scanner profile has already validated and
                // consumed unknown directives using its reserved-directive
                // grammar. They are intentionally ignored here, as ruamel
                // does; this preflight owns only the version policy.
                _ if profile == ScanProfile::PythonRuamel12 => {}
                _ => {
                    return Err(fail(
                        "YAML_DIRECTIVE",
                        "Unknown or unsupported YAML directive",
                    ));
                }
            }
        } else {
            break;
        }
        let Some(separator) = separator else { break };
        start = end + separator.len_utf8();
        if separator == '\r' && text[start..].starts_with('\n') {
            start += 1;
        }
    }
    Ok(())
}

trait YamlBuilder {
    type Text: Clone + Ord;
    type Value;
    fn scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError>;
    fn error_path(&self, stack: &[YamlFrame<Self::Text, Self::Value>]) -> Utf16;
    fn alias_error(&self, path: &Utf16) -> EngineError;
    fn tag_error(&self, path: &Utf16) -> EngineError;
    fn depth_error(&self, path: &Utf16) -> EngineError;
    fn value_limit_error(&self, path: &Utf16) -> EngineError;
    fn typescript_profile(&self) -> bool;
    fn validate_key_scalar(
        &self,
        _raw: &str,
        _style: ScalarStyle,
        _tagged: bool,
        _ctx: &mut Context<'_>,
    ) -> Result<(), EngineError> {
        Ok(())
    }
    fn into_key(&self, value: Self::Value) -> Result<Self::Text, EngineError>;
    fn key_len(&self, text: &Self::Text) -> usize;
    fn array(&self, items: Vec<Self::Value>) -> Self::Value;
    fn object(&self, items: Vec<(Self::Text, Self::Value)>) -> Self::Value;
    fn null(&self) -> Self::Value;
}
struct CoreYamlBuilder {
    typescript_profile: bool,
}
#[derive(Default)]
struct PythonYamlBuilder;
impl YamlBuilder for CoreYamlBuilder {
    type Text = Utf16;
    type Value = Value;
    fn scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        resolve_scalar(raw, style, tagged, path, self.typescript_profile, ctx)
    }
    fn error_path(&self, stack: &[YamlFrame<Utf16, Value>]) -> Utf16 {
        if !self.typescript_profile {
            return Utf16::default();
        }
        let mut path = Utf16::default();
        for frame in stack {
            let segment = match frame {
                YamlFrame::Seq(values) => Some(Utf16::from(values.len().to_string())),
                YamlFrame::Map { key: Some(key), .. } => Some(key.clone()),
                YamlFrame::Map { key: None, .. } => None,
            };
            if let Some(segment) = segment {
                path = append_path(&path, &segment);
            }
        }
        path
    }
    fn alias_error(&self, path: &Utf16) -> EngineError {
        if self.typescript_profile {
            EngineError::new(
                "ALIAS",
                path.clone(),
                "YAML aliases are outside the JSON-compatible profile",
            )
        } else {
            fail("YAML_ALIAS", "YAML aliases are not allowed")
        }
    }
    fn tag_error(&self, path: &Utf16) -> EngineError {
        if self.typescript_profile {
            EngineError::new(
                "TAG",
                path.clone(),
                "Explicit YAML tags are outside the profile",
            )
        } else {
            fail("YAML_TAG", "Explicit YAML tags are not allowed")
        }
    }
    fn depth_error(&self, path: &Utf16) -> EngineError {
        if self.typescript_profile {
            EngineError::new("LIMIT", path.clone(), "Source structural limit exceeded")
        } else {
            fail("LIMIT", "Nesting depth exceeded")
        }
    }
    fn value_limit_error(&self, path: &Utf16) -> EngineError {
        if self.typescript_profile {
            EngineError::new("LIMIT", path.clone(), "Source structural limit exceeded")
        } else {
            fail("LIMIT", "JSON structural value limit exceeded")
        }
    }
    fn typescript_profile(&self) -> bool {
        self.typescript_profile
    }
    fn into_key(&self, value: Value) -> Result<Utf16, EngineError> {
        let Value::String(key) = value else {
            return Err(fail("YAML_KEY", "Mapping keys must be strings"));
        };
        Ok(key)
    }
    fn key_len(&self, text: &Utf16) -> usize {
        text.len()
    }
    fn array(&self, items: Vec<Value>) -> Value {
        Value::Array(items)
    }
    fn object(&self, items: Vec<(Utf16, Value)>) -> Value {
        Value::Object(items)
    }
    fn null(&self) -> Value {
        Value::Null
    }
}
impl YamlBuilder for PythonYamlBuilder {
    type Text = PyText;
    type Value = PythonConsumerValue;
    fn scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        _path: &Utf16,
        ctx: &mut Context<'_>,
    ) -> Result<Self::Value, EngineError> {
        resolve_python_scalar(raw, style, tagged, ctx)
    }
    fn error_path(&self, _stack: &[YamlFrame<PyText, PythonConsumerValue>]) -> Utf16 {
        Utf16::default()
    }
    fn alias_error(&self, _path: &Utf16) -> EngineError {
        fail("YAML_ALIAS", "YAML aliases are not allowed")
    }
    fn tag_error(&self, _path: &Utf16) -> EngineError {
        fail("YAML_TAG", "Explicit YAML tags are not allowed")
    }
    fn depth_error(&self, _path: &Utf16) -> EngineError {
        fail("LIMIT", "Nesting depth exceeded")
    }
    fn value_limit_error(&self, _path: &Utf16) -> EngineError {
        fail("LIMIT", "JSON structural value limit exceeded")
    }
    fn typescript_profile(&self) -> bool {
        false
    }
    fn validate_key_scalar(
        &self,
        raw: &str,
        style: ScalarStyle,
        tagged: bool,
        ctx: &mut Context<'_>,
    ) -> Result<(), EngineError> {
        ctx.charge_work(raw.encode_utf16().count(), Utf16::default())?;
        if !tagged && style == ScalarStyle::Plain && python_yaml_timestamp_resolves(raw) {
            return Err(fail("YAML_KEY", "Mappings require string keys"));
        }
        Ok(())
    }
    fn into_key(&self, value: Self::Value) -> Result<Self::Text, EngineError> {
        let PythonConsumerValue::String(key) = value else {
            return Err(fail("YAML_KEY", "Mappings require string keys"));
        };
        Ok(key)
    }
    fn key_len(&self, text: &PyText) -> usize {
        text.len()
    }
    fn array(&self, items: Vec<Self::Value>) -> Self::Value {
        PythonConsumerValue::Array(items)
    }
    fn object(&self, items: Vec<(PyText, Self::Value)>) -> Self::Value {
        PythonConsumerValue::Object(items)
    }
    fn null(&self) -> Self::Value {
        PythonConsumerValue::Null
    }
}
fn parse_yaml_events<B: YamlBuilder>(
    events: Vec<LocatedEvent>,
    ctx: &mut Context<'_>,
    builder: B,
    diagnostic_source: Option<&[u16]>,
) -> Result<B::Value, EngineError> {
    let mut stack: Vec<YamlFrame<B::Text, B::Value>> = Vec::new();
    let mut root = None;
    let mut documents = 0usize;
    let mut values = 0usize;
    for located in events {
        let event = located.event;
        let source_start = located.source_start;
        ctx.charge_work(1, Utf16::default())?;
        match event {
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    if builder.typescript_profile() {
                        if let Some(source) = diagnostic_source {
                            return Err(yaml_source_diagnostic(
                                source,
                                source_start,
                                "Source contains multiple documents; please use YAML.parseAllDocuments()",
                                ctx,
                            )?);
                        }
                    }
                    return Err(fail(
                        "YAML_DOCUMENTS",
                        "Exactly one YAML document is required",
                    ));
                }
            }
            Event::Alias(_) => return Err(builder.alias_error(&builder.error_path(&stack))),
            Event::Scalar(raw, style, anchor, tag) => {
                let _ = anchor;
                let is_key = matches!(stack.last(), Some(YamlFrame::Map { key: None, .. }));
                let path = builder.error_path(&stack);
                if is_key {
                    builder.validate_key_scalar(&raw, style, tag.is_some(), ctx)?;
                }
                if !is_key {
                    if stack.len() > ctx.limits().max_depth {
                        return Err(builder.depth_error(&path));
                    }
                    values += 1;
                    if builder.typescript_profile() && values > ctx.limits().max_values {
                        return Err(builder.value_limit_error(&path));
                    }
                    if !builder.typescript_profile() {
                        ctx.check_tree_value_count(values, Utf16::default())?;
                    }
                }
                let scalar = builder.scalar(&raw, style, tag.is_some(), &path, ctx)?;
                add_yaml_value(scalar, source_start, &mut stack, &mut root, &builder)?;
            }
            Event::SequenceStart(anchor, tag) => {
                let _ = anchor;
                if tag.is_some() {
                    return Err(builder.tag_error(&builder.error_path(&stack)));
                }
                if stack.len() > ctx.limits().max_depth {
                    return Err(builder.depth_error(&builder.error_path(&stack)));
                }
                stack.push(YamlFrame::Seq(Vec::new()));
            }
            Event::MappingStart(anchor, tag) => {
                let _ = anchor;
                if tag.is_some() {
                    return Err(builder.tag_error(&builder.error_path(&stack)));
                }
                if stack.len() > ctx.limits().max_depth {
                    return Err(builder.depth_error(&builder.error_path(&stack)));
                }
                stack.push(YamlFrame::Map {
                    values: Vec::new(),
                    key: None,
                    key_start: 0,
                    key_positions: Vec::new(),
                });
            }
            Event::SequenceEnd => {
                let Some(YamlFrame::Seq(items)) = stack.pop() else {
                    return Err(fail("YAML_SYNTAX", "Unexpected sequence end"));
                };
                add_yaml_value(
                    builder.array(items),
                    source_start,
                    &mut stack,
                    &mut root,
                    &builder,
                )?;
                values += 1;
                check_yaml_value_count(values, &builder, &stack, ctx)?;
            }
            Event::MappingEnd => {
                let Some(YamlFrame::Map {
                    values: members,
                    key: None,
                    key_positions,
                    ..
                }) = stack.pop()
                else {
                    return Err(fail("YAML_SYNTAX", "Unexpected or incomplete mapping"));
                };
                ctx.charge_work_u64(order_work(members.len()), Utf16::default())?;
                let mut seen = std::collections::BTreeSet::new();
                for (index, (name, _)) in members.iter().enumerate() {
                    ctx.charge_work_u64(
                        (builder.key_len(name) as u64)
                            .saturating_mul(btree_search_comparisons(index)),
                        Utf16::default(),
                    )?;
                    if !seen.insert(name) {
                        if builder.typescript_profile() {
                            if let Some(source) = diagnostic_source {
                                return Err(yaml_source_diagnostic(
                                    source,
                                    key_positions[index],
                                    "Map keys must be unique",
                                    ctx,
                                )?);
                            }
                        }
                        return Err(fail("DUPLICATE_KEY", "Duplicate mapping key"));
                    }
                }
                add_yaml_value(
                    builder.object(members),
                    source_start,
                    &mut stack,
                    &mut root,
                    &builder,
                )?;
                values += 1;
                check_yaml_value_count(values, &builder, &stack, ctx)?;
            }
            Event::StreamStart | Event::StreamEnd | Event::DocumentEnd | Event::Nothing => {}
        }
    }
    if !stack.is_empty() {
        return Err(fail("YAML_SYNTAX", "Unclosed YAML collection"));
    }
    Ok(root.unwrap_or_else(|| builder.null()))
}

fn check_yaml_value_count<B: YamlBuilder>(
    values: usize,
    builder: &B,
    stack: &[YamlFrame<B::Text, B::Value>],
    ctx: &Context<'_>,
) -> Result<(), EngineError> {
    if values > ctx.limits().max_values {
        if builder.typescript_profile() {
            return Err(builder.value_limit_error(&builder.error_path(stack)));
        }
        ctx.check_tree_value_count(values, Utf16::default())?;
    }
    Ok(())
}
fn add_yaml_value<B: YamlBuilder>(
    value: B::Value,
    source_start: usize,
    stack: &mut [YamlFrame<B::Text, B::Value>],
    root: &mut Option<B::Value>,
    builder: &B,
) -> Result<(), EngineError> {
    match stack.last_mut() {
        None => {
            if root.replace(value).is_some() {
                return Err(fail("YAML_DOCUMENTS", "Multiple root values"));
            }
        }
        Some(YamlFrame::Seq(items)) => items.push(value),
        Some(YamlFrame::Map {
            values,
            key,
            key_start,
            key_positions,
        }) => {
            if let Some(name) = key.take() {
                values.push((name, value));
                key_positions.push(*key_start);
            } else {
                *key = Some(builder.into_key(value)?);
                *key_start = source_start;
            }
        }
    }
    Ok(())
}

fn parse_python_yaml(
    source: &PyText,
    ctx: &mut Context<'_>,
) -> Result<PythonConsumerValue, EngineError> {
    if source.codepoints().iter().any(|point| {
        matches!(point, 0x00..=0x08 | 0x0b..=0x0c | 0x0e..=0x1f | 0x7f..=0x84 | 0x86..=0x9f | 0xfffe | 0xffff)
    }) {
        return Err(fail(
            "YAML_SYNTAX",
            "Source contains a character forbidden by the Python YAML reader",
        ));
    }
    // ruamel's Python reader rejects raw surrogate source code points. Escaped
    // surrogates are handled by the collision-free private-token adapter below.
    if source
        .codepoints()
        .iter()
        .any(|point| (0xd800..=0xdfff).contains(point))
    {
        return Err(fail(
            "YAML_SYNTAX",
            "Raw surrogate code points are not valid YAML source",
        ));
    }
    let units = source.to_utf16(ctx)?;
    let (events, prefix) = prepare_yaml_events(
        units.units(),
        ScanProfile::PythonRuamel12,
        ctx,
        false,
        false,
        false,
    )?;
    let mut value = parse_yaml_events::<PythonYamlBuilder>(events, ctx, PythonYamlBuilder, None)?;
    decode_private_python_value(&mut value, prefix, ctx)?;
    check_python_duplicate_keys(&value, ctx)?;
    Ok(value)
}

fn resolve_python_scalar(
    raw: &str,
    style: ScalarStyle,
    tagged: bool,
    ctx: &mut Context<'_>,
) -> Result<PythonConsumerValue, EngineError> {
    if tagged {
        return Err(fail("YAML_TAG", "Explicit YAML tags are not allowed"));
    }
    if style != ScalarStyle::Plain {
        return Ok(PythonConsumerValue::String(PyText::from_utf8(raw)));
    }
    ctx.charge_work(raw.encode_utf16().count(), Utf16::default())?;
    // ruamel's YAML 1.2 resolver gives these two plain spellings semantic
    // tags which this value profile deliberately cannot represent.
    if raw == "<<" || raw == "=" {
        return Err(fail("YAML_TAG", "Unsupported implicit YAML scalar tag"));
    }
    match raw {
        "" | "~" | "null" | "Null" | "NULL" => return Ok(PythonConsumerValue::Null),
        "true" | "True" | "TRUE" => return Ok(PythonConsumerValue::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(PythonConsumerValue::Bool(false)),
        ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF" | "+.inf" | "+.Inf" | "+.INF"
        | ".nan" | ".NaN" | ".NAN" => {
            return Err(fail("NUMBER", "Non-finite numbers are not supported"));
        }
        _ => {}
    }
    let Some(token) = yaml_python_number(raw) else {
        return Ok(PythonConsumerValue::String(PyText::from_utf8(raw)));
    };
    ctx.charge_work(raw.len().saturating_mul(3), Utf16::default())?;
    match token {
        PythonYamlNumber::Integer {
            digits,
            radix,
            negative,
        } => {
            if radix == 2 {
                return Err(fail("NUMBER", "Invalid literal for decimal integer parser"));
            }
            ctx.charge_work(digits.len(), Utf16::default())?;
            if digits.is_empty() {
                return Err(fail("NUMBER", "Invalid integer scalar"));
            }
            let magnitude = parse_safe_magnitude(&digits, radix).ok_or_else(|| {
                fail(
                    "NUMBER",
                    "Integer is outside the interoperable numeric profile",
                )
            })?;
            if negative && magnitude == 0 {
                return Err(fail("NUMBER", "Negative zero is outside the profile"));
            }
            let value = BigInt::from(magnitude);
            Ok(PythonConsumerValue::Integer(if negative {
                -value
            } else {
                value
            }))
        }
        PythonYamlNumber::Float { spelling } => {
            let normalized = spelling.replace('_', "");
            let number = normalized
                .parse::<f64>()
                .map_err(|_| fail("NUMBER", "Invalid numeric scalar"))?;
            if !number.is_finite()
                || (number == 0.0 && number.is_sign_negative())
                || (number.fract() == 0.0 && number.abs() > 9_007_199_254_740_991.0)
            {
                return Err(fail("NUMBER", "Outside the interoperable numeric profile"));
            }
            let source = decimal_canonical(&normalized)
                .ok_or_else(|| fail("NUMBER", "Malformed decimal source token"))?;
            let rendered = crate::ecma_number_to_string(number);
            let converted = decimal_canonical(&rendered)
                .ok_or_else(|| fail("NUMBER", "Malformed converted number"))?;
            if source != converted {
                return Err(fail("NUMBER", "Parsing would change the decimal value"));
            }
            Ok(PythonConsumerValue::Float(number.to_bits()))
        }
    }
}
enum PythonYamlNumber {
    Integer {
        digits: String,
        radix: u32,
        negative: bool,
    },
    Float {
        spelling: String,
    },
}
fn yaml_python_number(raw: &str) -> Option<PythonYamlNumber> {
    // Match ruamel.yaml's YAML 1.2 implicit resolver, including its first
    // character dispatch. The tag resolver runs before conversion: some
    // lexically tagged integers (notably binary and 0x_) then fail in the
    // predecessor's decimal/hex/octal conversion step.
    let first = raw.chars().next()?;
    if !matches!(first, '-' | '+' | '.' | '0'..='9') {
        return None;
    }
    if yaml_python_float_resolves(raw) {
        return Some(PythonYamlNumber::Float {
            spelling: raw.replace('_', ""),
        });
    }
    if yaml_python_integer_resolves(raw) {
        let (negative, body) = if let Some(rest) = raw.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = raw.strip_prefix('+') {
            (false, rest)
        } else {
            (false, raw)
        };
        if let Some(digits) = body.strip_prefix("0b") {
            return Some(PythonYamlNumber::Integer {
                digits: digits.replace('_', ""),
                radix: 2,
                negative,
            });
        }
        for (prefix, radix) in [("0x", 16), ("0o", 8)] {
            if let Some(digits) = body.strip_prefix(prefix) {
                return Some(PythonYamlNumber::Integer {
                    digits: digits.replace('_', ""),
                    radix,
                    negative,
                });
            }
        }
        let digits = body.replace('_', "");
        return Some(PythonYamlNumber::Integer {
            digits,
            radix: 10,
            negative,
        });
    }
    None
}

fn yaml_python_float_resolves(raw: &str) -> bool {
    let body = raw
        .strip_prefix('+')
        .or_else(|| raw.strip_prefix('-'))
        .unwrap_or(raw);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };
    let exponent_signed_digits = |value: &str, sign_required: bool| {
        let digits = if let Some(rest) = value.strip_prefix('+').or_else(|| value.strip_prefix('-'))
        {
            rest
        } else if sign_required {
            return false;
        } else {
            value
        };
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    };
    let exponent_general = exponent.is_none_or(|value| exponent_signed_digits(value, false));
    let digits_underscores = |value: &str| {
        value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'_')
    };
    if let Some((whole, fraction)) = mantissa.split_once('.') {
        if mantissa.matches('.').count() != 1 || !exponent_general {
            return false;
        }
        let whole_ok = whole.is_empty()
            || (whole.as_bytes()[0].is_ascii_digit()
                && whole
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'_'));
        let fraction_ok = digits_underscores(fraction);
        if whole_ok && fraction_ok && (!whole.is_empty() || !fraction.is_empty()) {
            // The leading-dot alternative in ruamel's resolver requires an
            // explicit exponent sign; the whole-number alternative does not.
            return exponent.is_none()
                || !whole.is_empty()
                || exponent.is_some_and(|value| exponent_signed_digits(value, true));
        }
        return false;
    }
    if let Some(exponent) = exponent {
        return !mantissa.is_empty()
            && mantissa.as_bytes()[0].is_ascii_digit()
            && mantissa
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'_')
            && exponent_signed_digits(exponent, false);
    }
    false
}

fn yaml_python_integer_resolves(raw: &str) -> bool {
    let body = raw
        .strip_prefix('+')
        .or_else(|| raw.strip_prefix('-'))
        .unwrap_or(raw);
    if let Some(digits) = body.strip_prefix("0b") {
        return !digits.is_empty()
            && digits
                .bytes()
                .all(|byte| matches!(byte, b'0' | b'1' | b'_'));
    }
    if let Some(digits) = body.strip_prefix("0x") {
        return !digits.is_empty()
            && digits
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'_');
    }
    if let Some(digits) = body.strip_prefix("0o") {
        return !digits.is_empty()
            && digits
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'7' | b'_'));
    }
    if let Some(digits) = body.strip_prefix('0') {
        return digits
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'7' | b'_'))
            || body
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'_');
    }
    !body.is_empty()
        && body
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'_')
}

fn python_yaml_timestamp_resolves(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut index = 0;
    if !consume_exact_digits(bytes, &mut index, 4) || !consume_byte(bytes, &mut index, b'-') {
        return false;
    }
    if !consume_digits(bytes, &mut index, 1, 2) || !consume_byte(bytes, &mut index, b'-') {
        return false;
    }
    if !consume_digits(bytes, &mut index, 1, 2) {
        return false;
    }
    if index == bytes.len() {
        // The date-only arm in ruamel's resolver requires fixed-width month/day.
        return bytes.get(5).is_some_and(u8::is_ascii_digit)
            && bytes.get(6).is_some_and(u8::is_ascii_digit)
            && bytes.get(8).is_some_and(u8::is_ascii_digit)
            && bytes.get(9).is_some_and(u8::is_ascii_digit);
    }
    if bytes
        .get(index)
        .is_some_and(|byte| matches!(*byte, b'T' | b't'))
    {
        index += 1;
    } else {
        let start = index;
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        if index == start {
            return false;
        }
    }
    if !consume_digits(bytes, &mut index, 1, 2)
        || !consume_byte(bytes, &mut index, b':')
        || !consume_exact_digits(bytes, &mut index, 2)
        || !consume_byte(bytes, &mut index, b':')
        || !consume_exact_digits(bytes, &mut index, 2)
    {
        return false;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
    }
    if index == bytes.len() {
        return true;
    }
    let zone_start = index;
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
        index += 1;
    }
    let had_space = index > zone_start;
    if index < bytes.len() && bytes[index] == b'Z' {
        index += 1;
    } else if index < bytes.len() && matches!(bytes[index], b'+' | b'-') {
        index += 1;
        if !consume_digits(bytes, &mut index, 1, 2) {
            return false;
        }
        if index < bytes.len() && bytes[index] == b':' {
            index += 1;
            if !consume_exact_digits(bytes, &mut index, 2) {
                return false;
            }
        }
    } else if had_space {
        return false;
    }
    index == bytes.len()
}

fn consume_exact_digits(bytes: &[u8], index: &mut usize, count: usize) -> bool {
    let end = match index.checked_add(count) {
        Some(end) => end,
        None => return false,
    };
    if end > bytes.len() || !bytes[*index..end].iter().all(u8::is_ascii_digit) {
        return false;
    }
    *index = end;
    true
}

fn consume_digits(bytes: &[u8], index: &mut usize, min: usize, max: usize) -> bool {
    let start = *index;
    while *index < bytes.len() && *index - start < max && bytes[*index].is_ascii_digit() {
        *index += 1;
    }
    *index - start >= min
}

fn consume_byte(bytes: &[u8], index: &mut usize, expected: u8) -> bool {
    if bytes.get(*index) == Some(&expected) {
        *index += 1;
        true
    } else {
        false
    }
}

fn decode_private_python_value(
    value: &mut PythonConsumerValue,
    prefix: (char, char),
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    match value {
        PythonConsumerValue::String(text) => *text = decode_private_pytext(text, prefix, ctx)?,
        PythonConsumerValue::Array(items) => {
            for item in items {
                decode_private_python_value(item, prefix, ctx)?
            }
        }
        PythonConsumerValue::Object(members) => {
            for (key, value) in members {
                *key = decode_private_pytext(key, prefix, ctx)?;
                decode_private_python_value(value, prefix, ctx)?
            }
        }
        _ => {}
    }
    Ok(())
}
fn check_python_duplicate_keys(
    value: &PythonConsumerValue,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    match value {
        PythonConsumerValue::Array(items) => {
            for item in items {
                check_python_duplicate_keys(item, ctx)?
            }
        }
        PythonConsumerValue::Object(members) => {
            let mut seen: std::collections::BTreeSet<&[u32]> = std::collections::BTreeSet::new();
            for (key, item) in members {
                let points = key.codepoints();
                // A balanced B-tree compares against logarithmically many keys.
                // Each comparison may inspect the full shared key prefix.
                ctx.charge_work_u64(
                    (points.len() as u64).saturating_mul(btree_search_comparisons(seen.len())),
                    Utf16::default(),
                )?;
                if !seen.insert(points) {
                    return Err(fail("DUPLICATE_KEY", "Duplicate mapping key"));
                }
                check_python_duplicate_keys(item, ctx)?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn decode_private_pytext(
    text: &PyText,
    prefix: (char, char),
    ctx: &mut Context<'_>,
) -> Result<PyText, EngineError> {
    let points = text.codepoints();
    // The decoded result cannot be longer than the private text. Meter the
    // full scan and reserve before allocating the replacement buffer.
    ctx.charge_work(points.len(), Utf16::default())?;
    let mut out = Vec::with_capacity(points.len());
    let mut i = 0;
    while i < points.len() {
        if i + 7 <= points.len()
            && points[i] == prefix.0 as u32
            && points[i + 1] == prefix.1 as u32
            && points[i + 2..i + 6]
                .iter()
                .all(|p| (*p as u8 as char).is_ascii_hexdigit() && *p <= 0x7f)
            && points[i + 6] == b';' as u32
        {
            let mut unit = 0u16;
            for point in &points[i + 2..i + 6] {
                let ch = *point as u8 as char;
                unit = unit * 16
                    + ch.to_digit(16)
                        .ok_or_else(|| fail("YAML_PROFILE", "Malformed private token"))?
                        as u16;
            }
            out.push(unit as u32);
            i += 7;
        } else {
            out.push(points[i]);
            i += 1;
        }
    }
    PyText::from_codepoints(out)
}

fn validate_python_value(
    value: &PythonConsumerValue,
    depth: usize,
    values: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    *values = values
        .checked_add(1)
        .ok_or_else(|| fail("LIMIT", "Value counter overflow"))?;
    ctx.check_tree_value_count(*values, Utf16::default())?;
    ctx.charge_work(1, Utf16::default())?;
    if depth > ctx.limits().max_depth {
        return Err(fail("LIMIT", "JSON nesting depth exceeded"));
    }
    match value {
        PythonConsumerValue::Null | PythonConsumerValue::Bool(_) => Ok(()),
        PythonConsumerValue::Integer(integer) => {
            let max = num_bigint::BigInt::from(9_007_199_254_740_991u64);
            if integer.abs() > max {
                Err(fail(
                    "NUMBER",
                    "Integer is outside the interoperable numeric profile",
                ))
            } else {
                Ok(())
            }
        }
        PythonConsumerValue::Float(bits) => {
            let number = f64::from_bits(*bits);
            if !number.is_finite()
                || (number == 0.0 && number.is_sign_negative())
                || (number.fract() == 0.0 && number.abs() > 9_007_199_254_740_991.0)
            {
                Err(fail("NUMBER", "Outside the interoperable numeric profile"))
            } else {
                Ok(())
            }
        }
        PythonConsumerValue::String(text) => ctx.charge_work(text.len(), Utf16::default()),
        PythonConsumerValue::Array(items) => {
            for item in items {
                validate_python_value(item, depth + 1, values, ctx)?;
            }
            Ok(())
        }
        PythonConsumerValue::Object(members) => {
            let mut seen = std::collections::BTreeSet::<&[u32]>::new();
            for (index, (key, item)) in members.iter().enumerate() {
                ctx.charge_work_u64(
                    (key.len() as u64).saturating_mul(btree_search_comparisons(index)),
                    Utf16::default(),
                )?;
                if !seen.insert(key.codepoints()) {
                    return Err(fail("DUPLICATE_KEY", "Duplicate mapping key"));
                }
                validate_python_value(item, depth + 1, values, ctx)?;
            }
            Ok(())
        }
    }
}
fn python_float_token(value: f64) -> String {
    let mut token = crate::ecma_number_to_string(value);
    if !token.contains('.') && !token.contains('e') && !token.contains('E') {
        token.push_str(".0");
    }
    token
}

fn resolve_scalar(
    value: &str,
    style: ScalarStyle,
    tagged: bool,
    path: &Utf16,
    typescript_profile: bool,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    if tagged {
        return Err(if typescript_profile {
            EngineError::new(
                "TAG",
                path.clone(),
                "Explicit YAML tags are outside the profile",
            )
        } else {
            fail("YAML_TAG", "Explicit YAML tags are not allowed")
        });
    }
    if style != ScalarStyle::Plain {
        return Ok(Value::string_utf8(value));
    }
    ctx.charge_work(value.encode_utf16().count(), Utf16::default())?;
    match value {
        "" | "~" | "null" | "Null" | "NULL" => return Ok(Value::Null),
        "true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
        ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF" | "+.inf" | "+.Inf" | "+.INF"
        | ".nan" | ".NaN" | ".NAN" => {
            return Err(fail("NUMBER", "Non-finite numbers are not supported"));
        }
        _ => {}
    }
    let Some(numeric) = yaml_number_token(value) else {
        return Ok(Value::string_utf8(value));
    };
    ctx.charge_work(value.len().saturating_mul(3), Utf16::default())?;
    let number = match &numeric {
        YamlNumber::Decimal => value.parse::<f64>().ok(),
        YamlNumber::Radix { digits, radix } => {
            ctx.charge_work(digits.len(), Utf16::default())?;
            // More than 1024 significant bits cannot fit in binary64.
            let digits = digits.trim_start_matches('0');
            let magnitude = if digits.is_empty() {
                BigInt::from(0u8)
            } else {
                if digits.len() > 1024 / radix.ilog2() as usize + 1 {
                    return Err(yaml_number_error(typescript_profile, path, "Radix number exceeds binary64 range"));
                }
                BigInt::parse_bytes(digits.as_bytes(), *radix)
                    .ok_or_else(|| yaml_number_error(typescript_profile, path, "Invalid radix number"))?
            };
            let number = magnitude.to_f64().filter(|number| number.is_finite())
                .ok_or_else(|| yaml_number_error(typescript_profile, path, "Radix number exceeds binary64 range"))?;
            if BigInt::from_f64(number).as_ref() != Some(&magnitude) {
                return Err(yaml_number_error(typescript_profile, path, "Parsing would change the integer value"));
            }
            Some(number)
        }
    };
    let number = number
        .ok_or_else(|| yaml_number_error(typescript_profile, path, "Invalid numeric scalar"))?;
    if matches!(&numeric, YamlNumber::Decimal) {
        let source = decimal_canonical(value).ok_or_else(|| {
            yaml_number_error(typescript_profile, path, "Malformed decimal source token")
        })?;
        let rendered = document_number_token(number)
            .map_err(|_| yaml_number_error(typescript_profile, path, "Non-finite number requires tagged encoding"))?;
        let converted = decimal_canonical(&rendered).ok_or_else(|| {
            yaml_number_error(typescript_profile, path, "Malformed converted number")
        })?;
        if source != converted {
            return Err(yaml_number_error(
                typescript_profile,
                path,
                "Parsing would change the decimal value",
            ));
        }
    }
    Ok(Value::Number(number))
}

fn yaml_number_error(profile: bool, path: &Utf16, message: &str) -> EngineError {
    if profile {
        EngineError::new("NUMBER", path.clone(), message)
    } else {
        fail("NUMBER", message)
    }
}

#[derive(Clone)]
enum YamlNumber {
    Decimal,
    Radix { digits: String, radix: u32 },
}
fn yaml_number_token(raw: &str) -> Option<YamlNumber> {
    // Match the predecessor yaml package's core-schema profile: radix
    // integers are unsigned hexadecimal/octal only; signed radix, binary and
    // underscore forms remain strings.
    for (prefix, radix) in [("0x", 16), ("0o", 8)] {
        if let Some(digits) = raw.strip_prefix(prefix) {
            if !digits.is_empty()
                && digits
                    .bytes()
                    .all(|b| (b as char).to_digit(radix).is_some())
            {
                return Some(YamlNumber::Radix {
                    digits: digits.to_owned(),
                    radix,
                });
            }
            return None;
        }
    }
    let body = raw
        .strip_prefix('-')
        .or_else(|| raw.strip_prefix('+'))
        .unwrap_or(raw);
    if body.is_empty() {
        return None;
    }
    let (mantissa, exponent) = if let Some(index) = body.find(['e', 'E']) {
        let exp = &body[index + 1..];
        let exp = exp
            .strip_prefix('+')
            .or_else(|| exp.strip_prefix('-'))
            .unwrap_or(exp);
        if exp.is_empty() || !exp.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (&body[..index], true)
    } else {
        (body, false)
    };
    if let Some((whole, fraction)) = mantissa.split_once('.') {
        if mantissa.matches('.').count() != 1 {
            return None;
        }
        let left = whole.is_empty() || whole.bytes().all(|b| b.is_ascii_digit());
        let right = fraction.is_empty() || fraction.bytes().all(|b| b.is_ascii_digit());
        if left && right && (!whole.is_empty() || !fraction.is_empty()) {
            return Some(YamlNumber::Decimal);
        }
        return None;
    }
    if exponent {
        if !mantissa.is_empty() && mantissa.bytes().all(|b| b.is_ascii_digit()) {
            return Some(YamlNumber::Decimal);
        }
        return None;
    }
    if body.bytes().all(|b| b.is_ascii_digit()) {
        return Some(YamlNumber::Decimal);
    }
    None
}
pub(crate) fn decimal_canonical(source: &str) -> Option<(bool, String, i64)> {
    let (negative, body) = if let Some(body) = source.strip_prefix('-') {
        (true, body)
    } else if let Some(body) = source.strip_prefix('+') {
        (false, body)
    } else {
        (false, source)
    };
    let (mantissa, exponent) = if let Some((m, e)) = body.split_once(['e', 'E']) {
        (m, e.parse::<i64>().ok()?)
    } else {
        (body, 0)
    };
    let mut parts = mantissa.split('.');
    let integer = parts.next()?;
    let fraction = parts.next().unwrap_or("");
    if parts.next().is_some() {
        return None;
    }
    if integer.is_empty() && fraction.is_empty() {
        return None;
    }
    if !integer.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut digits = format!("{integer}{fraction}");
    let first = digits.find(|c| c != '0');
    let Some(first) = first else {
        return Some((false, "0".into(), 0));
    };
    digits.drain(..first);
    let mut power = exponent.checked_sub(fraction.len() as i64)?;
    while digits.ends_with('0') {
        digits.pop();
        power = power.checked_add(1)?;
    }
    Some((negative, digits, power))
}

fn write_json(value: &Value, out: &mut String) -> Result<(), EngineError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Value::Number(v) => {
            out.push_str(&document_number_token(*v)?);
        }
        Value::String(s) => write_string(s, out)?,
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',')
                }
                write_json(item, out)?;
            }
            out.push(']');
        }
        Value::Object(items) => {
            out.push('{');
            for (i, index) in enumerable_order(items).into_iter().enumerate() {
                let (key, value) = &items[index];
                if i > 0 {
                    out.push(',')
                }
                write_string(key, out)?;
                out.push(':');
                write_json(value, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}
fn btree_search_comparisons(prior_entries: usize) -> u64 {
    // std::collections::BTreeSet linearly scans each node (up to 11 keys for
    // B=6), then descends logarithmically. This bounds per-insert key
    // comparisons without assuming one comparison per tree level.
    let entries = prior_entries as u64;
    let log_bound = log2_work_levels(prior_entries as u64).saturating_add(1);
    entries.min(11u64.saturating_mul(log_bound))
}

fn log2_work_levels(entries: u64) -> u64 {
    (u64::BITS - entries.max(1).leading_zeros()) as u64
}

fn order_work(len: usize) -> u64 {
    let len = len as u64;
    len.saturating_mul(log2_work_levels(len).saturating_add(1))
}
fn enumerable_order(items: &[(Utf16, Value)]) -> Vec<usize> {
    let mut order = (0..items.len()).collect::<Vec<_>>();
    order.sort_by_key(|index| match array_index(&items[*index].0) {
        Some(n) => (0u8, n, *index),
        None => (1u8, 0, *index),
    });
    order
}
fn enumerable_order_metered(
    items: &[(Utf16, Value)],
    ctx: &mut Context<'_>,
) -> Result<Vec<usize>, EngineError> {
    ctx.charge_work_u64(order_work(items.len()), Utf16::default())?;
    Ok(enumerable_order(items))
}
fn array_index(key: &Utf16) -> Option<u32> {
    let units = key.units();
    if units.is_empty() || units.len() > 10 {
        return None;
    }
    if units.len() > 1 && units[0] == b'0' as u16 {
        return None;
    }
    let mut n = 0u64;
    for unit in units {
        if !(b'0' as u16..=b'9' as u16).contains(unit) {
            return None;
        }
        n = n * 10 + (*unit - b'0' as u16) as u64;
    }
    if n <= u32::MAX as u64 - 1 {
        Some(n as u32)
    } else {
        None
    }
}
fn write_string(value: &Utf16, out: &mut String) -> Result<(), EngineError> {
    out.push('"');
    let units = value.units();
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0..=0x1f => out.push_str(&format!("\\u{u:04x}")),
            0xd800..=0xdbff if i + 1 < units.len() && (0xdc00..=0xdfff).contains(&units[i + 1]) => {
                let cp = 0x10000 + (((u as u32 - 0xd800) << 10) + (units[i + 1] as u32 - 0xdc00));
                out.push(char::from_u32(cp).unwrap());
                i += 1;
            }
            0xd800..=0xdfff => out.push_str(&format!("\\u{u:04x}")),
            _ => out.push(
                char::from_u32(u as u32)
                    .ok_or_else(|| fail("SOURCE_ENCODING", "Invalid UTF-16"))?,
            ),
        }
        i += 1;
    }
    out.push('"');
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use saphyr_parser::EventReceiver;

    #[derive(Default)]
    struct DebugEventSink(Vec<String>);

    impl<'input> EventReceiver<'input> for DebugEventSink {
        fn on_event(&mut self, event: Event<'input>) {
            self.0.push(format!("{event:?}"));
        }
    }

    fn scanner_outcome_from_str(source: &str) -> Result<Vec<String>, String> {
        let mut parser =
            Parser::new_from_str_with_profile(source, ScanProfile::PythonRuamel12).keep_tags(true);
        let mut events = DebugEventSink::default();
        parser
            .load(&mut events, true)
            .map(|()| events.0)
            .map_err(|error| error.to_string())
    }

    fn scanner_outcome_from_buffered(source: &str) -> Result<Vec<String>, String> {
        let mut parser =
            Parser::new_from_iter_with_profile(source.chars(), ScanProfile::PythonRuamel12)
                .keep_tags(true);
        let mut events = DebugEventSink::default();
        parser
            .load(&mut events, true)
            .map(|()| events.0)
            .map_err(|error| error.to_string())
    }

    fn receipt_source(case: &serde_json::Value) -> (PyText, String) {
        let codepoints = case["sourceCodepoints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_u64().unwrap() as u32)
            .collect::<Vec<_>>();
        let text = codepoints
            .iter()
            .map(|point| char::from_u32(*point).unwrap())
            .collect::<String>();
        (PyText::from_codepoints(codepoints).unwrap(), text)
    }

    fn parse(source: &str, format: Format) -> Result<Value, EngineError> {
        read_json_value(
            &source.encode_utf16().collect::<Vec<_>>(),
            format,
            &mut Context::ordinary(),
        )
    }

    fn parse_units(source: &[u16], format: Format) -> Result<Value, EngineError> {
        read_json_value(source, format, &mut Context::ordinary())
    }

    #[test]
    fn r8_frozen_json_value_read_error_inventory() {
        let packet: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/rust-core/fixtures/r8-json-value-serialization/predecessor.json"
        ))
        .unwrap();
        for case in packet["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            if !id.starts_with("read.") {
                continue;
            }
            let input = &case["input"];
            let source = if let Some(source) = input["source"].as_str() {
                source.to_owned()
            } else if let Some(depth) = input["depth"].as_u64() {
                format!(
                    "{}0{}",
                    "[".repeat(depth as usize),
                    "]".repeat(depth as usize)
                )
            } else if let Some(count) = input["arrayItems"].as_u64() {
                format!("[{}]", vec!["null"; count as usize].join(","))
            } else {
                panic!("unhandled frozen read input {id}");
            };
            let format = match input["format"].as_str().unwrap_or("yaml") {
                "json" => Format::Json,
                "yaml" => Format::Yaml,
                other => panic!("unhandled format {other}"),
            };
            let actual = read_json_value_typescript_order(
                &source.encode_utf16().collect::<Vec<_>>(),
                format,
                &mut Context::ordinary(),
            );
            let admitted = match id {
                "read.number.unsafe-integer" => Some(9_007_199_254_740_992.0_f64),
                "read.number.negative-zero" => Some(-0.0_f64),
                _ => None,
            };
            if let Some(number) = admitted {
                let Value::Object(members) = actual.unwrap() else { panic!("{id}: expected an object") };
                let [(key, Value::Number(value))] = members.as_slice() else { panic!("{id}: expected a number member") };
                assert_eq!(key, &Utf16::from("n"));
                assert_eq!(value.to_bits(), number.to_bits(), "{id}");
                continue;
            }
            let expected = &case["outcome"];
            if expected["status"] == "returned" {
                let value = actual.unwrap_or_else(|error| panic!("{id}: {error}"));
                let mut context = Context::ordinary();
                let rendered = write_json_value(&value, Format::Json, &mut context).unwrap();
                let rendered =
                    serde_json::from_str::<serde_json::Value>(&rendered.to_utf8().unwrap())
                        .unwrap();
                assert_eq!(rendered, expected["value"], "{id}");
            } else {
                let error = actual.expect_err(id);
                let code = error.code.as_str();
                let path = error.path.to_utf8().unwrap();
                let message = error.message.to_utf8().unwrap();
                assert_eq!(code, expected["code"], "{id}");
                assert_eq!(path, expected["path"], "{id}");
                assert_eq!(message, expected["message"], "{id}");
            }
        }
    }

    #[test]
    fn typescript_yaml_diagnostics_retain_original_source_locations() {
        for (source, expected) in [
            (
                "é: 1\né: 2\n",
                "Map keys must be unique at line 2, column 1:\n\né: 1\né: 2\n^\n".to_owned(),
            ),
            (
                "\"a\\u0062\": 1\nab: 2\n",
                "Map keys must be unique at line 2, column 1:\n\n\"a\\u0062\": 1\nab: 2\n^\n".to_owned(),
            ),
            (
                "\u{feff}x: 1\nx: 2\n",
                "Map keys must be unique at line 2, column 1:\n\n\u{feff}x: 1\nx: 2\n^\n".to_owned(),
            ),
            (
                "x: 1\n---\ny: 2\n",
                "Source contains multiple documents; please use YAML.parseAllDocuments() at line 2, column 1:\n\nx: 1\n---\n^\n".to_owned(),
            ),
        ] {
            let error = read_json_value_typescript_order(
                &source.encode_utf16().collect::<Vec<_>>(),
                Format::Yaml,
                &mut Context::ordinary(),
            )
            .unwrap_err();
            assert_eq!(error.code, "SYNTAX", "{source:?}");
            assert_eq!(error.path, Utf16::default(), "{source:?}");
            assert_eq!(error.message.to_utf8().unwrap(), expected, "{source:?}");
        }
    }

    #[test]
    fn json_after_live_preflight_uses_typescript_duplicate_diagnostic() {
        let duplicate = r#"{"x":1,"x":2}"#;
        let error = read_typescript_json_value_after_json_preflight(
            &duplicate.encode_utf16().collect::<Vec<_>>(),
            &mut Context::ordinary(),
        )
        .unwrap_err();
        assert_eq!(error.code, "SYNTAX");
        assert_eq!(error.path, Utf16::default());
        assert_eq!(
            error.message.to_utf8().unwrap(),
            "Map keys must be unique at line 1, column 8:\n\n{\"x\":1,\"x\":2}\n       ^\n"
        );
    }

    #[test]
    fn typescript_yaml_diagnostic_preserves_bom_source_position() {
        let source = "\u{feff}{";
        let error = read_typescript_json_value(
            &source.encode_utf16().collect::<Vec<_>>(),
            Some(Format::Yaml),
            &mut Context::ordinary(),
        )
        .unwrap_err();
        assert_eq!(error.code, "SYNTAX");
        assert_eq!(error.path, Utf16::default());
        assert_eq!(
            error.message.to_utf8().unwrap(),
            "Flow map must end with a } at line 1, column 3:\n\n\u{feff}{\n  ^\n"
        );
    }

    #[test]
    fn r8_json_after_live_preflight_matches_diagnostic_source_oracle() {
        const SOURCE_ORACLE: &str = r###"{"count":40,"rows":[{"id":"map-empty-head","source":"{","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map must end with a } at line 1, column 2:\n\n{\n ^\n"}},{"id":"map-missing-value","source":"{\"a\":}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"map-truncated-key","source":"{\"a\": 1, \"b\"","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map must end with a } at line 1, column 13:\n\n{\"a\": 1, \"b\"\n            ^\n"}},{"id":"map-missing-colon","source":"{\"a\" 1}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing , or : between flow map items at line 1, column 6:\n\n{\"a\" 1}\n     ^\n"}},{"id":"map-trailing-comma","source":"{\"a\":1,}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"map-adjacent-members","source":"{\"a\":1 \"b\":2}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":7,"utf16Sha256":"53ae612831e776f7d3a648485e668cdd66717d193d0e757c4a0c2c323e156818"}}]}}},{"id":"map-unquoted-key","source":"{a:1}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a:1"],"descriptors":[{"key":"a:1","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"map-comment-line","source":"{\"a\":1 // trailing comment\n}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":21,"utf16Sha256":"6707ab9dd28f382ea0fb8ed6a556f72b898c78c2e3215bc2566ef40166b19fb7"}}]}}},{"id":"map-comment-hash","source":"{\"a\":1 # trailing comment\n}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"map-block-comment","source":"{/* comment */\"a\":1}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["/* comment */\"a\":1"],"descriptors":[{"key":"/* comment */\"a\":1","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"map-single-quoted-key","source":"{'a':1}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"map-unterminated-key","source":"{\"a:1}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing \"quote at line 1, column 7:\n\n{\"a:1}\n      ^\n; Flow map must end with a } at line 1, column 7:\n\n{\"a:1}\n      ^\n"}},{"id":"map-unterminated-double-value","source":"{\"a\":\"value}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing \"quote at line 1, column 13:\n\n{\"a\":\"value}\n            ^\n; Flow map must end with a } at line 1, column 13:\n\n{\"a\":\"value}\n            ^\n"}},{"id":"map-single-quoted-value","source":"{\"a\":'value'}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["a"],"descriptors":[{"key":"a","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":5,"utf16Sha256":"6c5d15002e0d0e64e65846c5bddd6c4fb059504262397e76b9a385ef7337669d"}}]}}},{"id":"map-bad-escape","source":"{\"a\":\"\\q\"}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Invalid escape sequence \\q at line 1, column 7:\n\n{\"a\":\"\\q\"}\n      ^\n"}},{"id":"sequence-empty-head","source":"[","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow sequence must end with a ] at line 1, column 2:\n\n[\n ^\n"}},{"id":"sequence-leading-comma","source":"[,1]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Unexpected , in flow sequence at line 1, column 2:\n\n[,1]\n ^\n"}},{"id":"sequence-double-comma","source":"[1,,2]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Unexpected , in flow sequence at line 1, column 4:\n\n[1,,2]\n   ^\n"}},{"id":"sequence-trailing-comma","source":"[1,]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"sequence-missing-separator","source":"[1 2]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":3,"utf16Sha256":"ef680b19553f69fcadd5c677e14f93de788778a6b67f4e0c63ca4b8f9002595d"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"sequence-truncated-nested-map","source":"[{\"a\":1]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map in block collection must be sufficiently indented and end with a } at line 1, column 8:\n\n[{\"a\":1]\n       ^\n; Flow sequence must end with a ] at line 1, column 8:\n\n[{\"a\":1]\n       ^\n"}},{"id":"sequence-comment-between-values","source":"[1 // comment\n,2]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","1","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":12,"utf16Sha256":"8b69410cee7c8d169d1c543de28b6bd4d4cd52fb782eb0a913c1b25d863fd771"}},{"key":"1","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":2}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":2}}]}}},{"id":"nested-map-truncated-inner","source":"{\"a\":{\"b\":1}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map must end with a } at line 1, column 13:\n\n{\"a\":{\"b\":1}\n            ^\n"}},{"id":"nested-sequence-truncated-inner","source":"{\"a\":[1,2}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow sequence in block collection must be sufficiently indented and end with a ] at line 1, column 10:\n\n{\"a\":[1,2}\n         ^\n; Flow map must end with a } at line 1, column 10:\n\n{\"a\":[1,2}\n         ^\n"}},{"id":"nested-flow-mixed-truncated","source":"[{\"a\":[1,{\"b\":2}]}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow sequence must end with a ] at line 1, column 19:\n\n[{\"a\":[1,{\"b\":2}]}\n                  ^\n"}},{"id":"nested-extra-close","source":"{\"a\":[1,2]]}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map must end with a } at line 1, column 11:\n\n{\"a\":[1,2]]}\n          ^\n; Unexpected flow-map-end token in YAML stream: \"}\" at line 1, column 12:\n\n{\"a\":[1,2]]}\n           ^\n"}},{"id":"multiline-map-missing-value","source":"{\n  \"first\": 1,\n  \"second\":\n}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["first","second"],"descriptors":[{"key":"first","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"second","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"multiline-sequence-truncated","source":"[\n  1,\n  {\"x\": 2\n]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Flow map in block collection must be sufficiently indented and end with a } at line 4, column 1:\n\n  {\"x\": 2\n]\n^\n; Flow sequence must end with a ] at line 4, column 1:\n\n  {\"x\": 2\n]\n^\n"}},{"id":"multiline-comment-separator","source":"[1,\n // comment\n 2,]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","1","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"1","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":12,"utf16Sha256":"519030ea252d0765e3d374b305b9dabd190ead9e615d7a1036b50dce48f17347"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":2}}]}}},{"id":"unicode-key-bad-member","source":"{\"名\":1, \"壊れ\":}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["名","壊れ"],"descriptors":[{"key":"名","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"壊れ","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"unicode-astral-truncated-quote","source":"{\"😀\":\"値}","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing \"quote at line 1, column 10:\n\n{\"😀\":\"値}\n         ^\n; Flow map must end with a } at line 1, column 10:\n\n{\"😀\":\"値}\n         ^\n"}},{"id":"unicode-line-separator","source":"[\"a b\",]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":3,"utf16Sha256":"57a277ce899a6413dc55fb22c8882eba680c5385317f83082e2ca90c51ca1a90"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"unicode-crlf-comment","source":"{\r\n \"é\": 1, // comment\r\n}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["é","// comment"],"descriptors":[{"key":"é","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"// comment","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}}]}}},{"id":"quote-unclosed-single","source":"['unterminated]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing 'quote at line 1, column 16:\n\n['unterminated]\n               ^\n; Flow sequence must end with a ] at line 1, column 16:\n\n['unterminated]\n               ^\n"}},{"id":"quote-unclosed-double","source":"[\"unterminated]","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing \"quote at line 1, column 16:\n\n[\"unterminated]\n               ^\n; Flow sequence must end with a ] at line 1, column 16:\n\n[\"unterminated]\n               ^\n"}},{"id":"quote-after-escape-truncated","source":"[\"trailing\\","reference":{"kind":"throw","code":"SYNTAX","path":"","message":"Missing closing \"quote at line 1, column 12:\n\n[\"trailing\\\n           ^\n; Flow sequence must end with a ] at line 1, column 12:\n\n[\"trailing\\\n           ^\n"}},{"id":"truncated-exponent","source":"[1e+]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":3,"utf16Sha256":"ffb499b0c4ae623700331950af01615e7b1dc7111fc5ed14f554c78bca3435c3"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"truncated-literal","source":"[tru]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":3,"utf16Sha256":"9e224e14adb868dcdc6f4777d83b08054d97b04191383b773a79bc561ea29b25"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"leading-zero","source":"[01]","reference":{"kind":"return","shape":{"type":"array","id":0,"prototype":"Array.prototype","keys":["0","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":1}}]}}},{"id":"valid-json-control","source":"{\"ok\":[1,true,null,\"x\"]}","reference":{"kind":"return","shape":{"type":"object","id":0,"prototype":"null","keys":["ok"],"descriptors":[{"key":"ok","enumerable":true,"configurable":true,"writable":true,"value":{"type":"array","id":1,"prototype":"Array.prototype","keys":["0","1","2","3","length"],"descriptors":[{"key":"0","enumerable":true,"configurable":true,"writable":true,"value":{"type":"number","value":1}},{"key":"1","enumerable":true,"configurable":true,"writable":true,"value":{"type":"boolean","value":true}},{"key":"2","enumerable":true,"configurable":true,"writable":true,"value":{"type":"null","value":null}},{"key":"3","enumerable":true,"configurable":true,"writable":true,"value":{"type":"string","utf16Length":1,"utf16Sha256":"14f825b2bbc32dd8d196367fa8776873069c12a8954d8da7513aa7704ddd09eb"}},{"key":"length","enumerable":false,"configurable":false,"writable":true,"value":{"type":"number","value":4}}]}}]}}}]}"###;
        let packet: serde_json::Value = serde_json::from_str(SOURCE_ORACLE).unwrap();
        let mut matches = 0usize;
        let mut mismatches = Vec::new();
        for row in packet["rows"].as_array().unwrap() {
            let id = row["id"].as_str().unwrap();
            let source = row["source"].as_str().unwrap();
            let actual = read_typescript_json_value_after_json_preflight(
                &source.encode_utf16().collect::<Vec<_>>(),
                &mut Context::ordinary(),
            );
            let expected = &row["reference"];
            let same = if expected["kind"] == "throw" {
                actual.as_ref().is_err_and(|error| {
                    error.code == expected["code"].as_str().unwrap()
                        && error.path.to_utf8().unwrap() == expected["path"].as_str().unwrap()
                        && error.message.to_utf8().unwrap() == expected["message"].as_str().unwrap()
                })
            } else {
                actual.as_ref().is_ok_and(|value| {
                    let mut next_id = 0;
                    value_matches_oracle_shape(value, &expected["shape"], &mut next_id)
                })
            };
            if same {
                matches += 1;
            } else {
                let got = match actual {
                    Ok(value) => {
                        let mut context = Context::ordinary();
                        let rendered = write_json_value(&value, Format::Json, &mut context)
                            .unwrap()
                            .to_utf8()
                            .unwrap();
                        format!("return {rendered}")
                    }
                    Err(error) => format!(
                        "throw {} {} {:?}",
                        error.code,
                        error.path.to_utf8().unwrap(),
                        error.message.to_utf8().unwrap()
                    ),
                };
                mismatches.push(format!("{id}: expected {:?}; got {got}", expected));
            }
        }
        eprintln!(
            "ordinary JSON diagnostic oracle: {matches}/{} matched; {} mismatched",
            packet["rows"].as_array().unwrap().len(),
            mismatches.len()
        );
        for mismatch in &mismatches {
            eprintln!("{mismatch}");
        }
        assert!(mismatches.is_empty());
    }

    #[test]
    fn typescript_diagnostic_source_walk_respects_work_meter_before_allocation() {
        let source = "[".repeat(100_000);
        let units = source.encode_utf16().collect::<Vec<_>>();
        let mut charged = 0usize;
        let mut meter = |amount: usize| {
            if charged.saturating_add(amount) > 1_050_000 {
                return Err(EngineError::new(
                    "RESOURCE_LIMIT",
                    Utf16::default(),
                    "Host work budget exceeded",
                ));
            }
            charged += amount;
            Ok(())
        };
        let error = read_typescript_json_value_after_json_preflight(
            &units,
            &mut Context::ordinary().with_meter(&mut meter),
        )
        .unwrap_err();
        assert_eq!(error.code, "RESOURCE_LIMIT");
        assert_eq!(error.message.to_utf8().unwrap(), "Host work budget exceeded");
        assert!(charged <= 1_050_000);
    }

    fn value_matches_oracle_shape(
        value: &Value,
        shape: &serde_json::Value,
        next_id: &mut usize,
    ) -> bool {
        let id = *next_id;
        *next_id += 1;
        match value {
            Value::Null => shape["type"] == "null" && shape["value"].is_null(),
            Value::Bool(value) => {
                shape["type"] == "boolean" && shape["value"] == *value
            }
            Value::Number(value) => {
                shape["type"] == "number" && shape["value"].as_f64() == Some(*value)
            }
            Value::String(value) => {
                let units = value.units();
                let mut bytes = Vec::with_capacity(units.len() * 2);
                for unit in units {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
                use sha2::{Digest, Sha256};
                let digest = Sha256::digest(&bytes);
                let digest = digest.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
                shape["type"] == "string"
                    && shape["utf16Length"] == units.len()
                    && shape["utf16Sha256"] == digest
            }
            Value::Array(values) => {
                shape["type"] == "array"
                    && shape["id"] == id
                    && shape["prototype"] == "Array.prototype"
                    && shape["descriptors"].as_array().is_some_and(|descriptors| {
                        descriptors.len() == values.len() + 1
                            && values.iter().zip(descriptors).enumerate().all(
                                |(index, (value, descriptor))| {
                                    descriptor["key"] == index.to_string()
                                        && descriptor["enumerable"] == true
                                        && descriptor["configurable"] == true
                                        && descriptor["writable"] == true
                                        && value_matches_oracle_shape(
                                            value,
                                            &descriptor["value"],
                                            next_id,
                                        )
                                },
                            )
                            && descriptors.last().is_some_and(|descriptor| {
                                descriptor["key"] == "length"
                                    && descriptor["value"]["value"] == values.len()
                                    && descriptor["enumerable"] == false
                                    && descriptor["configurable"] == false
                                    && descriptor["writable"] == true
                            })
                    })
            }
            Value::Object(values) => {
                shape["type"] == "object"
                    && shape["id"] == id
                    && shape["prototype"] == "null"
                    && shape["descriptors"].as_array().is_some_and(|descriptors| {
                        descriptors.len() == values.len()
                            && shape["keys"].as_array().is_some_and(|keys| {
                                keys.len() == values.len()
                                    && values.iter().zip(keys).all(|((key, _), expected)| {
                                        key.to_utf8().ok().as_deref() == expected.as_str()
                                    })
                            })
                            && values.iter().zip(descriptors).all(|((key, value), descriptor)| {
                                descriptor["key"].as_str().is_some_and(|expected_key| {
                                    key.to_utf8().ok().as_deref() == Some(expected_key)
                                        && descriptor["enumerable"] == true
                                        && descriptor["configurable"] == true
                                        && descriptor["writable"] == true
                                        && value_matches_oracle_shape(
                                            value,
                                            &descriptor["value"],
                                            next_id,
                                        )
                                })
                            })
                    })
            }
        }
    }

    #[test]
    fn r8_json_value_profile_preserves_generic_reader_and_host_controls() {
        let source = "{\"x\":1,\"x\":2,}";
        assert_eq!(
            parse(source, Format::Json).unwrap_err().code,
            "DUPLICATE_KEY"
        );
        assert_eq!(
            read_json_value_typescript_order(
                &source.encode_utf16().collect::<Vec<_>>(),
                Format::Json,
                &mut Context::ordinary(),
            )
            .unwrap_err()
            .message
            .to_utf8()
            .unwrap(),
            "Invalid JSON syntax"
        );

        let generic_alias = parse("é/~x: &a value\nnext: *a\n", Format::Yaml).unwrap_err();
        assert_eq!(generic_alias.code, "YAML_ALIAS");
        assert_eq!(generic_alias.path.to_utf8().unwrap(), "");

        let alias = read_typescript_json_value(
            &"é/~x: &a value\nnext: *a\n"
                .encode_utf16()
                .collect::<Vec<_>>(),
            None,
            &mut Context::ordinary(),
        )
        .unwrap_err();
        assert_eq!(alias.code, "ALIAS");
        assert_eq!(alias.path.to_utf8().unwrap(), "/next");
        let escaped = read_typescript_json_value(
            &"anchor: &a value\n\"é/~x\": *a\n"
                .encode_utf16()
                .collect::<Vec<_>>(),
            None,
            &mut Context::ordinary(),
        )
        .unwrap_err();
        assert_eq!(escaped.path.to_utf8().unwrap(), "/é~1~0x");

        let mut control = |_amount: usize| {
            Err(EngineError::new(
                "RESOURCE_LIMIT",
                Utf16::default(),
                "Host work budget exceeded",
            ))
        };
        let mut ctx = Context::ordinary().with_host_control(&mut control);
        let error = read_json_value_typescript_order(
            &"{bad".encode_utf16().collect::<Vec<_>>(),
            Format::Json,
            &mut ctx,
        )
        .unwrap_err();
        assert_eq!(error.code, "RESOURCE_LIMIT");
        assert_eq!(
            error.message.to_utf8().unwrap(),
            "Host work budget exceeded"
        );
    }

    #[test]
    fn yaml_empty_stream_and_directive_whitespace_match_predecessor() {
        for source in ["", " \n\t", "# comment\n", "...\n", "---\n", "\u{feff}"] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap(),
                Value::Null,
                "{source:?}"
            );
        }
        for directive in [
            "%YAML\t1.2",
            "%YAML  1.2",
            "%YAML 1.2\t#comment",
            "%TAG\t!e!\ttag:example.com,2020:",
        ] {
            assert!(
                parse(&format!("{directive}\n---\nx: value"), Format::Yaml).is_ok(),
                "{directive:?}"
            );
        }
        assert_eq!(
            parse("\u{feff}x: \"value\"", Format::Yaml).unwrap(),
            parse("x: \"value\"", Format::Yaml).unwrap()
        );
        assert_eq!(
            parse("\u{feff}%YAML 1.1\n---\nx: yes", Format::Yaml)
                .unwrap_err()
                .code,
            "YAML_VERSION"
        );
    }

    #[test]
    fn python_unknown_directives_match_the_frozen_174_case_oracle() {
        const RECEIPT: &str = include_str!(
            "../../../tests/rust-core/fixtures/r2/sol-python-yaml-directive-predecessor.json"
        );
        let receipt: serde_json::Value = serde_json::from_str(RECEIPT).unwrap();
        assert_eq!(
            receipt["generatorSha256"].as_str(),
            Some("afcc0c246d84e984f53ec6d3db2a5c8669bcc6c84b8f7d81192c8bad202e6032")
        );
        let oracles = receipt["oracles"].as_object().unwrap();
        let mut cases_seen = 0;
        for (profile, oracle) in oracles {
            let cases = oracle["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 29, "oracle profile {profile}");
            for case in cases {
                let source = case["sourceCodepoints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_u64().unwrap() as u32)
                    .collect::<Vec<_>>();
                let source = PyText::from_codepoints(source).unwrap();
                let expected_value = case["predecessor"]["status"] == "value";
                let actual_value =
                    read_python_value(&source, Format::Yaml, &mut Context::ordinary()).is_ok();
                assert_eq!(
                    actual_value,
                    expected_value,
                    "{} from {profile}",
                    case["id"].as_str().unwrap()
                );
                let (_, text) = receipt_source(case);
                assert_eq!(
                    scanner_outcome_from_str(&text),
                    scanner_outcome_from_buffered(&text),
                    "scanner input backends differ for {} from {profile}",
                    case["id"].as_str().unwrap()
                );
                cases_seen += 1;
            }
        }
        assert_eq!(cases_seen, 174);
    }

    #[test]
    fn python_unknown_directive_tails_match_the_frozen_48_observations() {
        const RECEIPT: &str = include_str!(
            "../../../tests/rust-core/fixtures/r2/sol-python-yaml-directive-tail-predecessor.json"
        );
        let receipt: serde_json::Value = serde_json::from_str(RECEIPT).unwrap();
        assert_eq!(
            receipt["generatorSha256"].as_str(),
            Some("1a03fcf6cf80c99509b8115945a564b316fe32146541aadaa9024ca0881df52b")
        );
        let mut cases_seen = 0;
        for (profile, oracle) in receipt["oracles"].as_object().unwrap() {
            let cases = oracle["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 8, "oracle profile {profile}");
            for case in cases {
                let (source, text) = receipt_source(case);
                let expected_value = case["predecessor"]["status"] == "value";
                let actual_value =
                    read_python_value(&source, Format::Yaml, &mut Context::ordinary()).is_ok();
                assert_eq!(
                    actual_value,
                    expected_value,
                    "{} from {profile}",
                    case["id"].as_str().unwrap()
                );
                assert_eq!(
                    scanner_outcome_from_str(&text),
                    scanner_outcome_from_buffered(&text),
                    "scanner input backends differ for {} from {profile}",
                    case["id"].as_str().unwrap()
                );
                cases_seen += 1;
            }
        }
        assert_eq!(cases_seen, 48);
    }

    #[test]
    fn json_mapping_budget_excludes_keys_at_actual_large_boundary() {
        let source = format!(
            "{{{}}}",
            (0..99_999)
                .map(|i| format!("\"key{i}\":null"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(parse(&source, Format::Json).is_ok());
        let over = source.trim_end_matches('}').to_owned() + ",\"extra\":null}";
        assert_eq!(parse(&over, Format::Json).unwrap_err().code, "LIMIT");
    }

    #[test]
    fn yaml_value_budget_excludes_keys_and_accepts_exact_depth() {
        let source = (0..99_999)
            .map(|i| format!("\"key{i}\": null\n"))
            .collect::<String>();
        assert!(parse(&source, Format::Yaml).is_ok());
        assert_eq!(
            parse(&(source + "extra: null\n"), Format::Yaml)
                .unwrap_err()
                .code,
            "LIMIT"
        );
        for leaf in ["null", "[]", "{}"] {
            let at_limit = format!("{}{}{}", "[".repeat(128), leaf, "]".repeat(128));
            assert!(parse(&at_limit, Format::Yaml).is_ok(), "{leaf}");
            let over = format!("[{at_limit}]");
            assert_eq!(
                parse(&over, Format::Yaml).unwrap_err().code,
                "LIMIT",
                "{leaf}"
            );
        }
    }

    #[test]
    fn every_writer_uses_ecmascript_integer_key_enumeration() {
        let value = parse(r#"{"2":2,"1":1,"01":3,"4294967295":4,"0":0}"#, Format::Json).unwrap();
        assert_eq!(
            stringify_compact(&value).unwrap().to_utf8().unwrap(),
            r#"{"0":0,"1":1,"2":2,"01":3,"4294967295":4}"#
        );
        let json = write_json_value(&value, Format::Json, &mut Context::ordinary())
            .unwrap()
            .to_utf8()
            .unwrap();
        assert_eq!(
            json,
            "{\n  \"0\": 0,\n  \"1\": 1,\n  \"2\": 2,\n  \"01\": 3,\n  \"4294967295\": 4\n}\n"
        );
        let yaml = write_json_value(&value, Format::Yaml, &mut Context::ordinary())
            .unwrap()
            .to_utf8()
            .unwrap();
        assert_eq!(
            yaml,
            "\"0\": 0\n\"1\": 1\n\"2\": 2\n\"01\": 3\n\"4294967295\": 4\n"
        );
    }

    #[test]
    fn json_parser_preserves_surrogates_and_rejects_decoded_duplicate_keys() {
        let value = parse(r#"{"x":"\ud800"}"#, Format::Json).unwrap();
        let Value::Object(fields) = value else {
            panic!("object expected")
        };
        let Value::String(text) = &fields[0].1 else {
            panic!("string expected")
        };
        assert_eq!(text.units(), &[0xd800]);
        assert_eq!(
            parse(r#"{"x":1,"\u0078":2}"#, Format::Json)
                .unwrap_err()
                .code,
            "DUPLICATE_KEY"
        );
    }

    #[test]
    fn json_number_admission_rejects_rounding_and_uses_ecmascript_format() {
        assert_eq!(
            parse("0.10000000000000001", Format::Json).unwrap_err().code,
            "NUMBER"
        );
        assert!(parse("0.1", Format::Json).is_ok());
        let value = Value::Array(vec![Value::Number(1e-7)]);
        let text = write_json_value(&value, Format::Json, &mut Context::ordinary()).unwrap();
        assert_eq!(text.to_utf8().unwrap(), "[\n  1e-7\n]\n");
        assert_eq!(crate::ecma_number_to_string(1e21), "1e+21");
    }

    #[test]
    fn yaml_numeric_profile_matches_predecessor_sign_radix_and_decimal_rules() {
        for source in ["0b10", "1_000", "-0x1", "+0o1", "+0x1", "-0o1"] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap(),
                Value::string_utf8(source),
                "{source}"
            );
        }
        for (source, expected) in [
            ("01", 1.0),
            ("010", 10.0),
            ("-01", -1.0),
            ("+01", 1.0),
            ("+0", 0.0),
            ("0o10", 8.0),
            ("0x1", 1.0),
            ("+.5", 0.5),
            (".5", 0.5),
            ("1.", 1.0),
            ("1e+2", 100.0),
        ] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap(),
                Value::Number(expected),
                "{source}"
            );
        }
        for source in ["-0", "-0.0", "-0e2"] {
            let Value::Number(number) = parse(source, Format::Yaml).unwrap() else {
                panic!("expected a number for {source}");
            };
            assert_eq!(number.to_bits(), (-0.0_f64).to_bits());
        }
        for source in [
            ".inf", "+.inf", "-.inf", ".Inf", "+.Inf", "-.Inf", ".nan", ".NaN",
        ] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap_err().code,
                "NUMBER",
                "{source}"
            );
        }
        for source in ["+.nan", "-.nan", "+.NaN", "-.NaN"] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap(),
                Value::string_utf8(source),
                "{source}"
            );
        }
        assert_eq!(parse("0x10000000000000000", Format::Yaml).unwrap(), Value::Number(2.0_f64.powi(64)));
        for source in ["0o777777777777777777777777", "0x20000000000001", "9007199254740993"] {
            assert_eq!(
                parse(source, Format::Yaml).unwrap_err().code,
                "NUMBER",
                "{source}"
            );
        }
        assert_eq!(parse("9007199254740992", Format::Yaml).unwrap(), Value::Number(9007199254740992.0));
    }

    #[test]
    fn yaml_writer_roundtrips_nested_values() {
        let value = parse("id: \"a:b\"\nitems:\n  - 1\n  - true\n", Format::Yaml).unwrap();
        let encoded = write_json_value(&value, Format::Yaml, &mut Context::ordinary()).unwrap();
        let decoded =
            read_json_value(encoded.units(), Format::Yaml, &mut Context::ordinary()).unwrap();
        assert_eq!(decoded, value);
        let lone = Value::String(Utf16::new(vec![0xd800]));
        let yaml = write_json_value(&lone, Format::Yaml, &mut Context::ordinary()).unwrap();
        assert_eq!(yaml.to_utf8().unwrap(), "\"\\ud800\"\n");
        assert_eq!(
            read_json_value(yaml.units(), Format::Yaml, &mut Context::ordinary()).unwrap(),
            lone
        );
    }

    #[test]
    fn typescript_yaml_block_scalars_preserve_leading_whitespace_at_every_scope() {
        for text in [" {\"x\":1}\n", "  first\nsecond", "\n  first\nsecond\n", "  \nfirst\n", " first\n\n"] {
            let leaf = Value::String(Utf16::from(text));
            for value in [leaf.clone(), Value::Array(vec![leaf.clone()]), Value::Object(vec![(Utf16::from("archive"), leaf)])] {
                let yaml = write_typescript_json_value(&value, Some(Format::Yaml), &mut Context::ordinary()).unwrap();
                let restored = read_typescript_json_value(yaml.units(), Some(Format::Yaml), &mut Context::ordinary()).unwrap();
                assert_eq!(restored, value, "{:?}", yaml);
            }
        }
    }

    #[test]
    fn typescript_yaml_writer_matches_proven_scalar_corpus() {
        let cases = [
            (Value::String(Utf16::from("hello")), "hello\n"),
            (Value::String(Utf16::from("123")), "\"123\"\n"),
            (Value::String(Utf16::from("TRUE")), "\"TRUE\"\n"),
            (Value::String(Utf16::from("null")), "\"null\"\n"),
            (Value::String(Utf16::from("one # two")), "\"one # two\"\n"),
            (Value::String(Utf16::from("a b")), "a b\n"),
            (Value::String(Utf16::from("a:b")), "a:b\n"),
            (Value::String(Utf16::from("foo/bar")), "foo/bar\n"),
            (Value::String(Utf16::from("a,b")), "a,b\n"),
            (Value::String(Utf16::from("a#b")), "a#b\n"),
            (Value::String(Utf16::from("-leading")), "-leading\n"),
            (Value::String(Utf16::from("?mark")), "?mark\n"),
            (Value::String(Utf16::from("a\tb")), "a\tb\n"),
            (Value::String(Utf16::from("a\0b")), "\"a\\0b\"\n"),
            (Value::String(Utf16::from("a\u{1}b")), "\"a\\x01b\"\n"),
            (Value::String(Utf16::from("a\u{1b}b")), "\"a\\eb\"\n"),
            (Value::String(Utf16::from("a\" b:")), "'a\" b:'\n"),
            (Value::String(Utf16::from("a: b")), "\"a: b\"\n"),
            (Value::String(Utf16::from("a #b")), "\"a #b\"\n"),
            (Value::String(Utf16::from("[foo]")), "\"[foo]\"\n"),
            (Value::String(Utf16::from("~")), "\"~\"\n"),
            (Value::String(Utf16::from("-1")), "\"-1\"\n"),
            (Value::String(Utf16::from("+1")), "\"+1\"\n"),
            (Value::String(Utf16::from(".1")), "\".1\"\n"),
            (Value::String(Utf16::from("0x10")), "\"0x10\"\n"),
            (Value::String(Utf16::from("0o10")), "\"0o10\"\n"),
            (Value::String(Utf16::from("0b10")), "0b10\n"),
            (Value::String(Utf16::from("1_000")), "1_000\n"),
            (Value::String(Utf16::from("1abc")), "1abc\n"),
            (Value::String(Utf16::from("---x")), "|-\n  ---x\n"),
            (Value::String(Utf16::from("...x")), "|-\n  ...x\n"),
            (Value::String(Utf16::from("2024-01-01")), "2024-01-01\n"),
            (Value::String(Utf16::from("café")), "café\n"),
            (Value::String(Utf16::from("東京")), "東京\n"),
            (Value::String(Utf16::from("🙂")), "🙂\n"),
            (Value::String(Utf16::new(vec![0xd800])), "\"\\ud800\"\n"),
            (
                Value::String(Utf16::new(vec![b'x' as u16, 0xd800, b'y' as u16])),
                "\"x\\ud800y\"\n",
            ),
            (Value::String(Utf16::new(vec![0xdc00])), "\"\\udc00\"\n"),
            (Value::String(Utf16::from("x\ny")), "|-\nx\ny\n"),
            (Value::String(Utf16::from("x\n")), "|\nx\n"),
            (Value::String(Utf16::from("x\n\ny\n\n")), "|+\nx\n\ny\n\n"),
            (
                Value::Object(vec![
                    (Utf16::from("multi"), Value::String(Utf16::from("x\ny"))),
                    (
                        Utf16::from("date"),
                        Value::String(Utf16::from("2024-01-01")),
                    ),
                ]),
                "multi: |-\n  x\n  y\ndate: 2024-01-01\n",
            ),
            (
                Value::Array(vec![Value::String(Utf16::from("x\ny"))]),
                "- |-\n  x\n  y\n",
            ),
            (
                Value::Object(vec![(Utf16::from("x\ny"), Value::Number(1.0))]),
                "\"x\\ny\": 1\n",
            ),
            (
                Value::Object(vec![(Utf16::from("---x"), Value::Number(1.0))]),
                "\"---x\": 1\n",
            ),
        ];
        for (value, expected) in cases {
            let actual =
                write_typescript_json_value(&value, Some(Format::Yaml), &mut Context::ordinary())
                    .unwrap()
                    .to_utf8()
                    .unwrap();
            assert_eq!(actual, expected);
            if matches!(value, Value::String(_)) {
                let decoded = read_json_value_typescript_order(
                    &actual.encode_utf16().collect::<Vec<_>>(),
                    Format::Yaml,
                    &mut Context::ordinary(),
                )
                .unwrap();
                assert_eq!(decoded, value);
            }
        }

        let original = Value::Object(vec![(
            Utf16::from("x\ny"),
            Value::String(Utf16::from("root\nmultiline")),
        )]);
        let encoded =
            write_typescript_json_value(&original, Some(Format::Yaml), &mut Context::ordinary())
                .unwrap();
        assert_eq!(
            encoded.to_utf8().unwrap(),
            "\"x\\ny\": |-\n  root\n  multiline\n"
        );
        let decoded = read_json_value_typescript_order(
            encoded.units(),
            Format::Yaml,
            &mut Context::ordinary(),
        )
        .unwrap();
        assert_eq!(decoded, original);

        let root = Value::String(Utf16::from("root\nmultiline"));
        let encoded =
            write_typescript_json_value(&root, Some(Format::Yaml), &mut Context::ordinary())
                .unwrap();
        assert_eq!(encoded.to_utf8().unwrap(), "|-\nroot\nmultiline\n");
        assert_eq!(
            read_json_value_typescript_order(
                encoded.units(),
                Format::Yaml,
                &mut Context::ordinary(),
            )
            .unwrap(),
            root
        );

        for (root, expected) in [
            (Value::String(Utf16::from("\n")), "|+\n\n"),
            (Value::String(Utf16::from("\n\n")), "|+\n\n\n"),
        ] {
            let encoded =
                write_typescript_json_value(&root, Some(Format::Yaml), &mut Context::ordinary())
                    .unwrap();
            assert_eq!(encoded.to_utf8().unwrap(), expected);
            assert_eq!(
                read_json_value_typescript_order(
                    encoded.units(),
                    Format::Yaml,
                    &mut Context::ordinary(),
                )
                .unwrap(),
                root
            );
        }
    }

    #[test]
    fn yaml_adapter_preserves_raw_and_escaped_surrogates_without_private_use_collisions() {
        for source in [
            vec![
                b'x' as u16,
                b':' as u16,
                b' ' as u16,
                b'"' as u16,
                0xd800,
                b'"' as u16,
            ],
            vec![b'x' as u16, b':' as u16, b' ' as u16, 0xd800],
            r#"x: "\uD800""#.encode_utf16().collect(),
        ] {
            let parsed = parse_units(&source, Format::Yaml).unwrap();
            let Value::Object(members) = parsed else {
                panic!("mapping expected")
            };
            let Value::String(value) = &members[0].1 else {
                panic!("string expected")
            };
            assert_eq!(value.units(), &[0xd800]);
        }
        let pua = parse(r#"x: "\U000FD800""#, Format::Yaml).unwrap();
        let Value::Object(members) = pua else {
            panic!("mapping expected")
        };
        let Value::String(value) = &members[0].1 else {
            panic!("string expected")
        };
        assert_ne!(value.units(), &[0xd800]);
        assert_eq!(value.units().len(), 2);
    }

    #[test]
    fn yaml_adapter_decodes_surrogate_keys_before_duplicate_admission() {
        let mut source = r#""#.encode_utf16().collect::<Vec<_>>();
        source.extend([0x22, 0xd800, 0x22, 0x3a, 0x20, 0x31, 0x0a]);
        source.extend(r#""\uD800": 2"#.encode_utf16());
        assert_eq!(
            parse_units(&source, Format::Yaml).unwrap_err().code,
            "DUPLICATE_KEY"
        );
        let mut astral = r#""#.encode_utf16().collect::<Vec<_>>();
        astral.extend([
            0x22, 0xd800, 0x5c, 0x75, 0x44, 0x43, 0x30, 0x30, 0x22, 0x3a, 0x20, 0x31, 0x0a,
        ]);
        astral.extend([0x22, 0xd800, 0xdc00, 0x22, 0x3a, 0x20, 0x32]);
        assert_eq!(
            parse_units(&astral, Format::Yaml).unwrap_err().code,
            "DUPLICATE_KEY"
        );
    }

    #[test]
    fn yaml_source_profile_rejects_11_aliases_and_unknown_directives_but_keeps_unused_anchors() {
        assert_eq!(
            parse("%YAML 1.1\n---\nx: yes", Format::Yaml)
                .unwrap_err()
                .code,
            "YAML_VERSION"
        );
        assert!(parse("%YAML 1.2\n---\nx: yes", Format::Yaml).is_ok());
        assert!(parse(
            "%TAG !e! tag:example.com,2020:\n---\nx: value",
            Format::Yaml
        )
        .is_ok());
        assert!(parse("x: &unused value", Format::Yaml).is_ok());
        assert!(parse("x: &unused {y: 1}", Format::Yaml).is_ok());
        assert!(parse("x: &unused [1, 2]", Format::Yaml).is_ok());
        assert_eq!(
            parse("x: &a value\ny: *a", Format::Yaml).unwrap_err().code,
            "YAML_ALIAS"
        );
        assert!(parse("%FOO bar\n---\nx: 1", Format::Yaml).is_err());
        let block = parse("x: |\n  %YAML 1.1\n", Format::Yaml).unwrap();
        let Value::Object(items) = block else {
            panic!("mapping expected")
        };
        assert_eq!(items[0].1, Value::string_utf8("%YAML 1.1\n"));
    }

    #[test]
    fn yaml_tokens_do_not_collide_with_literal_private_use_or_escaped_backslashes() {
        let source = r#"x: "\uE000\uE001 \uD800 \\uD801""#;
        let value = parse(source, Format::Yaml).unwrap();
        let Value::Object(items) = value else {
            panic!("mapping expected")
        };
        let Value::String(text) = &items[0].1 else {
            panic!("string expected")
        };
        let expected: Vec<u16> = "\u{e000}\u{e001} "
            .encode_utf16()
            .chain([0xd800])
            .chain(" \\uD801".encode_utf16())
            .collect();
        assert_eq!(text.units(), expected.as_slice());
    }

    #[test]
    fn yaml_escape_lookahead_never_decodes_unrelated_surrogate_or_astral_units() {
        let mut newline = vec![
            b'x' as u16,
            b':' as u16,
            b' ' as u16,
            b'"' as u16,
            b'\\' as u16,
            b'n' as u16,
            0xd800,
            b'"' as u16,
        ];
        let parsed = parse_units(&newline, Format::Yaml).unwrap();
        let Value::Object(items) = parsed else {
            panic!("mapping expected")
        };
        let Value::String(value) = &items[0].1 else {
            panic!("string expected")
        };
        assert_eq!(value.units(), &[0x0a, 0xd800]);

        newline = vec![
            b'x' as u16,
            b':' as u16,
            b' ' as u16,
            b'"' as u16,
            b'\\' as u16,
            b't' as u16,
            0xd83d,
            0xde00,
            b'"' as u16,
        ];
        let parsed = parse_units(&newline, Format::Yaml).unwrap();
        let Value::Object(items) = parsed else {
            panic!("mapping expected")
        };
        let Value::String(value) = &items[0].1 else {
            panic!("string expected")
        };
        assert_eq!(value.units(), &[0x09, 0xd83d, 0xde00]);
    }

    #[test]
    fn source_and_output_limits_are_checked_at_four_million_utf16_units() {
        let mut source = Vec::with_capacity(4_000_001);
        source.push(b'"' as u16);
        source.extend(std::iter::repeat_n(b'a' as u16, 3_999_998));
        source.push(b'"' as u16);
        assert_eq!(source.len(), 4_000_000);
        assert!(read_json_value(&source, Format::Json, &mut Context::ordinary()).is_ok());
        source.push(b' ' as u16);
        assert_eq!(
            read_json_value(&source, Format::Json, &mut Context::ordinary())
                .unwrap_err()
                .code,
            "LIMIT"
        );

        for format in [Format::Json, Format::Yaml] {
            let mut just_under = vec![0; 666_666];
            just_under.push(b'a' as u16);
            let value = Value::String(Utf16::new(just_under));
            let output = write_json_value(&value, format, &mut Context::ordinary()).unwrap();
            assert_eq!(output.len(), 4_000_000);
            let too_large = Value::String(Utf16::new(vec![0; 666_667]));
            assert_eq!(
                write_json_value(&too_large, format, &mut Context::ordinary())
                    .unwrap_err()
                    .code,
                "LIMIT"
            );
        }
    }

    #[test]
    fn output_charge_denial_and_mid_render_cancel_or_deadline_propagate() {
        let value = Value::String(Utf16::new(vec![0; 1000]));
        let mut meter = |amount| {
            if amount == 6003 {
                Err(EngineError::new(
                    "OUTPUT_METER",
                    Utf16::default(),
                    "denied output",
                ))
            } else {
                Ok(())
            }
        };
        assert_eq!(
            write_json_value(
                &value,
                Format::Json,
                &mut Context::ordinary().with_meter(&mut meter)
            )
            .unwrap_err()
            .code,
            "OUTPUT_METER"
        );

        let value = Value::String(Utf16::new(vec![b'a' as u16; 4096]));
        let mut baseline_cancel_calls = 0usize;
        {
            let mut never = || {
                baseline_cancel_calls += 1;
                false
            };
            write_json_value(
                &value,
                Format::Json,
                &mut Context::ordinary().with_cancellation(&mut never),
            )
            .unwrap();
        }
        let cancel_at = baseline_cancel_calls - 1;
        let mut cancel_calls = 0usize;
        let mut cancel = || {
            cancel_calls += 1;
            cancel_calls >= cancel_at
        };
        assert_eq!(
            write_json_value(
                &value,
                Format::Json,
                &mut Context::ordinary().with_cancellation(&mut cancel)
            )
            .unwrap_err()
            .code,
            "CANCELLED"
        );

        let mut baseline_clock_calls = 0u64;
        {
            let mut clock = || {
                baseline_clock_calls += 1;
                Some(baseline_clock_calls)
            };
            let context = Context::ordinary().with_clock(&mut clock, u64::MAX);
            write_json_value(&value, Format::Json, &mut {
                let mut context = context;
                context
            })
            .unwrap();
        }
        let mut clock_calls = 0u64;
        let mut clock = || {
            clock_calls += 1;
            Some(clock_calls)
        };
        let deadline = baseline_clock_calls - 2;
        let context = Context::ordinary().with_clock(&mut clock, deadline);
        assert_eq!(
            write_json_value(&value, Format::Json, &mut {
                let mut context = context;
                context
            })
            .unwrap_err()
            .code,
            "DEADLINE"
        );
    }
}

#[cfg(test)]
#[path="serialization_construction_owned_independent_tests.rs"]
mod construction_owned_independent_tests;

#[cfg(test)]
mod construction_array_index_admission_tests {
    use super::*;
    use std::cell::{Cell,RefCell};
    #[test]
    fn decimal_formatting_is_not_entered_when_its_own_precharge_is_denied() {
        let source:Vec<u16>="[null]".encode_utf16().collect();
        let calls=Cell::new(0usize);
        let charges=RefCell::new(Vec::new());
        let format_call=Cell::new(None);
        let mut meter=|amount| {calls.set(calls.get()+1);charges.borrow_mut().push(amount);Ok(())};
        let mut event=|label|if label=="array-index-format" {format_call.set(Some(calls.get()));};
        let mut ctx=Context::catalog().with_meter(&mut meter);
        ctx.with_codegen_construction(|ctx|read_construction_json_owned_with_events(&source,ctx,&mut event)).unwrap();
        drop(ctx);
        let target=format_call.get().expect("actual formatter must be reached");
        assert_eq!(charges.borrow()[target-1],5); // one digit + two stores
        let calls=Cell::new(0usize);
        let formats=Cell::new(0usize);
        let mut meter=|_| {calls.set(calls.get()+1);if calls.get()==target {
            Err(EngineError::new("FORMAT_DENIED",Utf16::from("host-path"),"stop before formatting"))
        }else{Ok(())}};
        let mut event=|label|if label=="array-index-format" {formats.set(formats.get()+1);};
        let mut ctx=Context::catalog().with_meter(&mut meter);
        let error=ctx.with_codegen_construction(|ctx|read_construction_json_owned_with_events(&source,ctx,&mut event)).unwrap_err();
        assert_eq!(error.code,"FORMAT_DENIED");
        assert_eq!(error.path,Utf16::from("host-path"));
        assert_eq!(calls.get(),target);
        assert_eq!(formats.get(),0);
    }
}

#[cfg(test)]
#[path="serialization_owned_decode_stack_independent_tests.rs"]
mod owned_decode_stack_independent_tests;

#[cfg(test)]
mod native_yaml_11_integer_tests {
    use super::*;
    #[test]
    fn explicit_yaml_11_keeps_separated_big_integers_exact_and_keys_closed() {
        for (raw, exact) in [("9_223_372_036_854_775_807","9223372036854775807"),("-9_223_372_036_854_775_808","-9223372036854775808"),("18_446_744_073_709_551_615","18446744073709551615")] {
            let units=raw.encode_utf16().collect::<Vec<_>>();
            let tree=crate::native_json::NativeJsonTree::parse_yaml_with_options(&units,Some("1.1"),None,Some("pyyaml"),&mut Context::ordinary()).unwrap();
            assert_eq!(tree.render_compact(&mut Context::ordinary()).unwrap(),Utf16::from(exact));
            let default=crate::native_json::NativeJsonTree::parse_yaml(&units,&mut Context::ordinary()).unwrap();
            assert!(matches!(default.root(),crate::native_json::NativeJsonNode::String(s) if s==&Utf16::from(raw)));
            let quoted=format!("\"{raw}\"").encode_utf16().collect::<Vec<_>>();
            let tree=crate::native_json::NativeJsonTree::parse_yaml_with_options(&quoted,Some("1.1"),None,None,&mut Context::ordinary()).unwrap();
            assert!(matches!(tree.root(),crate::native_json::NativeJsonNode::String(s) if s==&Utf16::from(raw)));
        }
        let key="1_024: value".encode_utf16().collect::<Vec<_>>();
        assert_eq!(crate::native_json::NativeJsonTree::parse_yaml_with_options(&key,Some("1.1"),None,None,&mut Context::ordinary()).unwrap_err().code,"NATIVE_YAML_KEY");
    }
}
