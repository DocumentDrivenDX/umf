// SPDX-License-Identifier: MIT OR Apache-2.0
//! Typed serde IR for portable UMF action profiles (`umf.actions.tx/2`,
//! `umf.actions.sets/1`, `umf.actions.emit/1`, `umf.actions.insert/1`,
//! `umf.actions.read/1`, `umf.actions.patch/1`, and `umf.actions.merge/1`).
//!
//! Downstream Rust executors can deserialize action definitions, predicates,
//! effects, and invocation envelopes directly with `serde_json` or YAML without
//! converting through `umf_core::Value` (UTF-16) trees.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use umf_core::{EngineError, Utf16};

use super::tx_v2::{
    PROFILE_EMIT_V1, PROFILE_INSERT_V1, PROFILE_PATCH_V1, PROFILE_READ_V1, PROFILE_SETS_V1,
};

const MAX_PREDICATE_DEPTH: usize = 32;

fn ir_err(code: &str, path: &str, message: &str) -> EngineError {
    EngineError::new(code, Utf16::from(path), message)
}

fn is_valid_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }
    bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

// ---------------------------------------------------------------------------
// Record & Space Schema IR
// ---------------------------------------------------------------------------

/// Portable field data types for action record schemas and declared read parameters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Int,
    Float,
    Bool,
    Timestamp,
    Json,
    TextSet,
}

impl FieldType {
    /// Canonical snake_case type name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Int => "int",
            Self::Float => "float",
            Self::Bool => "bool",
            Self::Timestamp => "timestamp",
            Self::Json => "json",
            Self::TextSet => "text_set",
        }
    }
}

/// Monotonic field merge discipline (`umf.actions.merge/1`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeRule {
    AddOnly,
    NonDecreasing,
}

impl MergeRule {
    /// Canonical snake_case rule name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AddOnly => "add_only",
            Self::NonDecreasing => "non_decreasing",
        }
    }

    /// Returns true when this merge rule is valid for `ty`.
    pub fn is_valid_for(&self, ty: FieldType) -> bool {
        match self {
            Self::AddOnly => matches!(ty, FieldType::TextSet),
            Self::NonDecreasing => {
                matches!(ty, FieldType::Int | FieldType::Float | FieldType::Timestamp)
            }
        }
    }
}

/// Field declaration on a portable record schema.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FieldDecl {
    #[serde(rename = "type")]
    pub ty: FieldType,
    #[serde(default)]
    pub index: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeRule>,
}

/// Portable record schema declaration.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordDecl {
    #[serde(default)]
    pub key: Vec<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, FieldDecl>,
}

impl RecordDecl {
    /// Returns the set of fields eligible for indexed `where` access
    /// (declared key columns plus fields marked `index: true`).
    pub fn indexed_fields(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.key.iter().cloned().collect();
        for (name, decl) in &self.fields {
            if decl.index {
                out.insert(name.clone());
            }
        }
        out
    }
}

/// Versioned declared read (`umf.actions.read/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadDecl {
    pub name: String,
    pub version: u32,
    #[serde(default)]
    pub params: BTreeMap<String, FieldType>,
    pub select: SelectSpec,
}

impl ReadDecl {
    /// Resolves `{"param": "<name>"}` references in `select` against the
    /// parameters supplied at invocation time. Unknown params resolve to
    /// [`serde_json::Value::Null`] rather than being dropped.
    pub fn resolve_params(&self, params: &BTreeMap<String, JsonValue>) -> Self {
        Self {
            name: self.name.clone(),
            version: self.version,
            params: self.params.clone(),
            select: self.select.resolve_params(params),
        }
    }
}

// ---------------------------------------------------------------------------
// Predicate & Expectation IR
// ---------------------------------------------------------------------------

/// Behavior when an `expect` bound is not met.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnUnmet {
    #[default]
    Reject,
    Report,
}

/// Cardinality expectation on a `set`, `delete`, `assert`, or `patch` effect.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActionExpect {
    #[serde(default)]
    pub on_unmet: OnUnmet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
}

/// Cross-record semi-join lookup used inside `ActionPred::Exists`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionLookup {
    #[serde(rename = "in")]
    pub record: String,
    #[serde(rename = "match")]
    pub matches: BTreeMap<String, JsonValue>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<Box<ActionPred>>,
}

impl ActionLookup {
    /// Resolves `<kind>`-tagged (`input` or `param`) placeholder expressions in
    /// `matches` and nested `filter`.
    fn resolve_refs(&self, kind: &str, refs: &BTreeMap<String, JsonValue>) -> Self {
        let matches = self
            .matches
            .iter()
            .map(|(k, v)| (k.clone(), resolve_ref_value(v, kind, refs)))
            .collect();
        let filter = self
            .filter
            .as_ref()
            .map(|p| Box::new(p.resolve_refs(kind, refs)));
        Self {
            record: self.record.clone(),
            matches,
            filter,
        }
    }

    /// Resolves `{"input": "<name>"}` placeholders in `matches` and nested `filter`.
    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs)
    }

    /// Resolves `{"param": "<name>"}` placeholders in `matches` and nested `filter`.
    pub fn resolve_params(&self, params: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("param", params)
    }
}

/// Portable predicate AST for `sets/1` and `read/1` `where` clauses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionPred {
    And(Vec<ActionPred>),
    Or(Vec<ActionPred>),
    Not(Box<ActionPred>),
    Eq(Vec<JsonValue>),
    Ne(Vec<JsonValue>),
    Lt(Vec<JsonValue>),
    #[serde(alias = "le")]
    Lte(Vec<JsonValue>),
    Gt(Vec<JsonValue>),
    #[serde(alias = "ge")]
    Gte(Vec<JsonValue>),
    In(Vec<JsonValue>),
    Contains(Vec<JsonValue>),
    IsNull(JsonValue),
    NotNull(JsonValue),
    Exists(ActionLookup),
}

impl ActionPred {
    /// Returns true if this predicate contains a top-level conjunctive
    /// `eq`, `in`, or `contains` term targeting a field in `indexed`.
    pub fn has_top_level_indexed_access(&self, indexed: &BTreeSet<String>) -> bool {
        match self {
            Self::Eq(pair) | Self::In(pair) | Self::Contains(pair) => pair
                .first()
                .and_then(JsonValue::as_str)
                .is_some_and(|field| indexed.contains(field)),
            Self::And(terms) => terms
                .iter()
                .any(|t| t.has_top_level_indexed_access(indexed)),
            // Terms inside `or`, `not`, `ne`, `is_null`, `not_null`, `exists`,
            // or standalone ranges (`lt`/`lte`/`gt`/`gte`) do not qualify.
            _ => false,
        }
    }

    /// Validates structural well-formedness and the depth limit (<= 32)
    /// directly on the typed IR without converting to `umf_core::Value`.
    pub fn validate_structure(&self, path: &str) -> Result<(), EngineError> {
        self.validate_structure_depth(path, 0)
    }

    fn validate_structure_depth(&self, path: &str, depth: usize) -> Result<(), EngineError> {
        if depth > MAX_PREDICATE_DEPTH {
            return Err(ir_err(
                "SETS_PREDICATE_DEPTH",
                path,
                "predicate depth limit exceeded",
            ));
        }
        match self {
            Self::Eq(pair)
            | Self::Ne(pair)
            | Self::Lt(pair)
            | Self::Lte(pair)
            | Self::Gt(pair)
            | Self::Gte(pair)
            | Self::Contains(pair) => {
                if pair.len() != 2 {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "operator requires [field, value]",
                    ));
                }
                let Some(field) = pair[0].as_str() else {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "first operand must be a field name",
                    ));
                };
                if !is_valid_id(field) {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "invalid field identifier",
                    ));
                }
                Ok(())
            }
            Self::In(pair) => {
                if pair.len() != 2 {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "in requires 2 elements",
                    ));
                }
                let Some(field) = pair[0].as_str() else {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "first operand must be a field name",
                    ));
                };
                if !is_valid_id(field) {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "invalid field identifier",
                    ));
                }
                let Some(list) = pair[1].as_array() else {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "in values must be a non-empty array",
                    ));
                };
                if list.is_empty() {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "in values must be non-empty",
                    ));
                }
                Ok(())
            }
            Self::IsNull(arg) | Self::NotNull(arg) => {
                let Some(field) = arg.as_str() else {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "null check requires a field name string",
                    ));
                };
                if !is_valid_id(field) {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "invalid field identifier",
                    ));
                }
                Ok(())
            }
            Self::Not(inner) => {
                inner.validate_structure_depth(&format!("{path}/not"), depth + 1)
            }
            Self::And(terms) => {
                if terms.is_empty() {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "and must be non-empty",
                    ));
                }
                for (idx, term) in terms.iter().enumerate() {
                    term.validate_structure_depth(&format!("{path}/and/{idx}"), depth + 1)?;
                }
                Ok(())
            }
            Self::Or(terms) => {
                if terms.len() < 2 {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        path,
                        "or requires at least 2 branches",
                    ));
                }
                for (idx, term) in terms.iter().enumerate() {
                    term.validate_structure_depth(&format!("{path}/or/{idx}"), depth + 1)?;
                }
                Ok(())
            }
            Self::Exists(lookup) => {
                if !is_valid_id(&lookup.record) {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        &format!("{path}/exists/in"),
                        "exists.in must be a valid record identifier",
                    ));
                }
                if lookup.matches.is_empty() {
                    return Err(ir_err(
                        "SETS_PREDICATE_SYNTAX",
                        &format!("{path}/exists/match"),
                        "exists.match must be a non-empty object",
                    ));
                }
                for key in lookup.matches.keys() {
                    if !is_valid_id(key) {
                        return Err(ir_err(
                            "SETS_PREDICATE_SYNTAX",
                            &format!("{path}/exists/match"),
                            "exists.match keys must be valid field identifiers",
                        ));
                    }
                }
                if let Some(nested) = &lookup.filter {
                    nested.validate_structure_depth(&format!("{path}/exists/where"), depth + 1)?;
                }
                Ok(())
            }
        }
    }

    /// Resolves `<kind>`-tagged (`input` or `param`) value expressions
    /// throughout this predicate. Operand position 0 is a field name and is
    /// never substituted.
    fn resolve_refs(&self, kind: &str, refs: &BTreeMap<String, JsonValue>) -> Self {
        let resolve_pair = |pair: &[JsonValue]| -> Vec<JsonValue> {
            pair.iter()
                .enumerate()
                .map(|(i, v)| {
                    if i == 0 {
                        v.clone()
                    } else {
                        resolve_ref_value(v, kind, refs)
                    }
                })
                .collect()
        };
        match self {
            Self::And(terms) => {
                Self::And(terms.iter().map(|t| t.resolve_refs(kind, refs)).collect())
            }
            Self::Or(terms) => Self::Or(terms.iter().map(|t| t.resolve_refs(kind, refs)).collect()),
            Self::Not(inner) => Self::Not(Box::new(inner.resolve_refs(kind, refs))),
            Self::Eq(pair) => Self::Eq(resolve_pair(pair)),
            Self::Ne(pair) => Self::Ne(resolve_pair(pair)),
            Self::Lt(pair) => Self::Lt(resolve_pair(pair)),
            Self::Lte(pair) => Self::Lte(resolve_pair(pair)),
            Self::Gt(pair) => Self::Gt(resolve_pair(pair)),
            Self::Gte(pair) => Self::Gte(resolve_pair(pair)),
            Self::In(pair) => Self::In(resolve_pair(pair)),
            Self::Contains(pair) => Self::Contains(resolve_pair(pair)),
            Self::IsNull(v) => Self::IsNull(v.clone()),
            Self::NotNull(v) => Self::NotNull(v.clone()),
            Self::Exists(lookup) => Self::Exists(lookup.resolve_refs(kind, refs)),
        }
    }

    /// Resolves `{"input": "<name>"}` value expressions throughout this predicate.
    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs)
    }

    /// Resolves `{"param": "<name>"}` value expressions throughout this predicate.
    pub fn resolve_params(&self, params: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("param", params)
    }
}

/// Resolves `<kind>`-tagged (`input` or `param`) expressions recursively inside a
/// `serde_json::Value`. Missing references resolve to `JsonValue::Null`.
fn resolve_ref_value(
    value: &JsonValue,
    kind: &str,
    refs: &BTreeMap<String, JsonValue>,
) -> JsonValue {
    match value {
        JsonValue::Object(map) => {
            if map.len() == 1 {
                if let Some(JsonValue::String(name)) = map.get(kind) {
                    return refs.get(name).cloned().unwrap_or(JsonValue::Null);
                }
            }
            let resolved = map
                .iter()
                .map(|(k, v)| (k.clone(), resolve_ref_value(v, kind, refs)))
                .collect();
            JsonValue::Object(resolved)
        }
        JsonValue::Array(items) => JsonValue::Array(
            items
                .iter()
                .map(|item| resolve_ref_value(item, kind, refs))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Resolves `{"input": "<name>"}` expressions recursively inside a `serde_json::Value`.
///
/// Missing inputs resolve to `JsonValue::Null`.
pub fn resolve_input_value(
    value: &JsonValue,
    inputs: &BTreeMap<String, JsonValue>,
) -> JsonValue {
    resolve_ref_value(value, "input", inputs)
}

fn resolve_map(
    map: &BTreeMap<String, JsonValue>,
    inputs: &BTreeMap<String, JsonValue>,
) -> BTreeMap<String, JsonValue> {
    map.iter()
        .map(|(k, v)| (k.clone(), resolve_input_value(v, inputs)))
        .collect()
}

// ---------------------------------------------------------------------------
// Effect & Program IR
// ---------------------------------------------------------------------------

/// Conflict policy for `umf.actions.insert/1`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    #[default]
    Reject,
    Skip,
    Update,
    Merge,
}

/// Overflow policy for `where`-addressed effects when more than `limit` rows match.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnLimit {
    #[default]
    Reject,
    Step,
}

/// JSON field patch operation (`umf.actions.patch/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PatchOp {
    Set {
        set: String,
        value: JsonValue,
    },
    Remove {
        remove: String,
    },
    Append {
        append: String,
        value: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_last: Option<u32>,
    },
    Replace {
        replace: JsonValue,
    },
}

impl PatchOp {
    /// Resolves `{"input": "<name>"}` value expressions inside this patch op.
    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        match self {
            Self::Set { set, value } => Self::Set {
                set: set.clone(),
                value: resolve_input_value(value, inputs),
            },
            Self::Remove { remove } => Self::Remove {
                remove: remove.clone(),
            },
            Self::Append {
                append,
                value,
                keep_last,
            } => Self::Append {
                append: append.clone(),
                value: resolve_input_value(value, inputs),
                keep_last: *keep_last,
            },
            Self::Replace { replace } => Self::Replace {
                replace: resolve_input_value(replace, inputs),
            },
        }
    }
}

/// Sort specification entry for `SelectSpec`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrderBy {
    pub field: String,
    #[serde(default)]
    pub desc: bool,
}

/// Query specification shared by `SelectEffect` and `ReadDecl` (`umf.actions.read/1`).
/// `record` is required by `$defs/selectSpec` in `spec/extensions/actions/read.schema.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectSpec {
    pub record: String,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ActionPred>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aggregate: BTreeMap<String, JsonValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order_by: Vec<OrderBy>,
    pub limit: u32,
}

impl SelectSpec {
    /// Resolves `<kind>`-tagged (`input` or `param`) expressions in `filter`.
    fn resolve_refs(&self, kind: &str, refs: &BTreeMap<String, JsonValue>) -> Self {
        Self {
            record: self.record.clone(),
            filter: self.filter.as_ref().map(|p| p.resolve_refs(kind, refs)),
            fields: self.fields.clone(),
            aggregate: self.aggregate.clone(),
            group_by: self.group_by.clone(),
            order_by: self.order_by.clone(),
            limit: self.limit,
        }
    }

    /// Resolves `{"input": "<name>"}` expressions in `filter`.
    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs)
    }

    /// Resolves `{"param": "<name>"}` expressions in `filter`.
    pub fn resolve_params(&self, params: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("param", params)
    }
}

/// Batch insert effect (`umf.actions.insert/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InsertEffect {
    pub id: String,
    pub record: String,
    pub rows: Vec<BTreeMap<String, JsonValue>>,
    #[serde(default)]
    pub on_conflict: OnConflict,
}

/// Update effect (`umf.actions.sets/1`, with optional `umf.actions.merge/1` override).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetEffect {
    pub id: String,
    pub record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<JsonValue>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ActionPred>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default)]
    pub on_limit: OnLimit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<ActionExpect>,
    pub values: BTreeMap<String, JsonValue>,
    #[serde(default)]
    pub override_merge: bool,
}

/// Delete effect (`umf.actions.sets/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeleteEffect {
    pub id: String,
    pub record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<JsonValue>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ActionPred>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default)]
    pub on_limit: OnLimit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<ActionExpect>,
}

/// Cardinality assertion effect (`umf.actions.sets/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssertEffect {
    pub id: String,
    pub record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<JsonValue>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ActionPred>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    pub expect: ActionExpect,
}

/// Transactional outbox publication effect (`umf.actions.emit/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmitEffect {
    pub id: String,
    pub channel: String,
    pub payload: BTreeMap<String, JsonValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
}

/// Bounded query/aggregate effect (`umf.actions.read/1`). The target record
/// lives in the flattened [`SelectSpec`], matching `selectEffect` in the schema.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectEffect {
    pub id: String,
    #[serde(flatten)]
    pub spec: SelectSpec,
}

/// Declared read invocation effect (`umf.actions.read/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadEffect {
    pub id: String,
    pub name: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, JsonValue>,
}

/// In-place JSON document field patch effect (`umf.actions.patch/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatchEffect {
    pub id: String,
    pub record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<JsonValue>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<ActionPred>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default)]
    pub on_limit: OnLimit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<ActionExpect>,
    pub field: String,
    pub ops: Vec<PatchOp>,
}

/// Tagged union of all 8 portable UMF action effect kinds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionEffect {
    Insert(InsertEffect),
    Set(SetEffect),
    Delete(DeleteEffect),
    Assert(AssertEffect),
    Emit(EmitEffect),
    Select(SelectEffect),
    Read(ReadEffect),
    Patch(PatchEffect),
}

impl ActionEffect {
    /// Returns the effect's identifier.
    pub fn id(&self) -> &str {
        match self {
            Self::Insert(e) => &e.id,
            Self::Set(e) => &e.id,
            Self::Delete(e) => &e.id,
            Self::Assert(e) => &e.id,
            Self::Emit(e) => &e.id,
            Self::Select(e) => &e.id,
            Self::Read(e) => &e.id,
            Self::Patch(e) => &e.id,
        }
    }

    /// Returns the canonical `kind` tag string for this effect.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Insert(_) => "insert",
            Self::Set(_) => "set",
            Self::Delete(_) => "delete",
            Self::Assert(_) => "assert",
            Self::Emit(_) => "emit",
            Self::Select(_) => "select",
            Self::Read(_) => "read",
            Self::Patch(_) => "patch",
        }
    }

    /// Returns the target record name if this effect addresses a record.
    pub fn record(&self) -> Option<&str> {
        match self {
            Self::Insert(e) => Some(&e.record),
            Self::Set(e) => Some(&e.record),
            Self::Delete(e) => Some(&e.record),
            Self::Assert(e) => Some(&e.record),
            Self::Select(e) => Some(&e.spec.record),
            Self::Patch(e) => Some(&e.record),
            Self::Emit(_) | Self::Read(_) => None,
        }
    }

    /// Returns the primary extension profile required by this effect kind.
    pub fn required_profile(&self) -> &'static str {
        match self {
            Self::Insert(_) => PROFILE_INSERT_V1,
            Self::Set(_) | Self::Delete(_) | Self::Assert(_) => PROFILE_SETS_V1,
            Self::Emit(_) => PROFILE_EMIT_V1,
            Self::Select(_) | Self::Read(_) => PROFILE_READ_V1,
            Self::Patch(_) => PROFILE_PATCH_V1,
        }
    }

    /// Resolves `{"input": "<name>"}` placeholders across this effect.
    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        match self {
            Self::Insert(e) => Self::Insert(InsertEffect {
                id: e.id.clone(),
                record: e.record.clone(),
                rows: e.rows.iter().map(|r| resolve_map(r, inputs)).collect(),
                on_conflict: e.on_conflict,
            }),
            Self::Set(e) => Self::Set(SetEffect {
                id: e.id.clone(),
                record: e.record.clone(),
                key: e.key.as_ref().map(|k| resolve_input_value(k, inputs)),
                filter: e.filter.as_ref().map(|p| p.resolve_inputs(inputs)),
                limit: e.limit,
                on_limit: e.on_limit,
                expect: e.expect.clone(),
                values: resolve_map(&e.values, inputs),
                override_merge: e.override_merge,
            }),
            Self::Delete(e) => Self::Delete(DeleteEffect {
                id: e.id.clone(),
                record: e.record.clone(),
                key: e.key.as_ref().map(|k| resolve_input_value(k, inputs)),
                filter: e.filter.as_ref().map(|p| p.resolve_inputs(inputs)),
                limit: e.limit,
                on_limit: e.on_limit,
                expect: e.expect.clone(),
            }),
            Self::Assert(e) => Self::Assert(AssertEffect {
                id: e.id.clone(),
                record: e.record.clone(),
                key: e.key.as_ref().map(|k| resolve_input_value(k, inputs)),
                filter: e.filter.as_ref().map(|p| p.resolve_inputs(inputs)),
                limit: e.limit,
                expect: e.expect.clone(),
            }),
            Self::Emit(e) => Self::Emit(EmitEffect {
                id: e.id.clone(),
                channel: e.channel.clone(),
                payload: resolve_map(&e.payload, inputs),
                headers: e.headers.clone(),
                correlation_id: e.correlation_id.clone(),
            }),
            Self::Select(e) => Self::Select(SelectEffect {
                id: e.id.clone(),
                spec: e.spec.resolve_inputs(inputs),
            }),
            Self::Read(e) => Self::Read(ReadEffect {
                id: e.id.clone(),
                name: e.name.clone(),
                version: e.version,
                params: resolve_map(&e.params, inputs),
            }),
            Self::Patch(e) => Self::Patch(PatchEffect {
                id: e.id.clone(),
                record: e.record.clone(),
                key: e.key.as_ref().map(|k| resolve_input_value(k, inputs)),
                filter: e.filter.as_ref().map(|p| p.resolve_inputs(inputs)),
                limit: e.limit,
                on_limit: e.on_limit,
                expect: e.expect.clone(),
                field: e.field.clone(),
                ops: e.ops.iter().map(|op| op.resolve_inputs(inputs)).collect(),
            }),
        }
    }
}

/// Top-level portable action declaration document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionDoc {
    pub id: String,
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub channels: BTreeMap<String, JsonValue>,
    #[serde(default)]
    pub indexed_fields: BTreeMap<String, Vec<String>>,
    pub effects: Vec<ActionEffect>,
}

impl ActionDoc {
    /// Returns the declared indexed fields for `record`.
    pub fn indexed_fields_for(&self, record: &str) -> BTreeSet<String> {
        self.indexed_fields
            .get(record)
            .map(|fields| fields.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Returns the set of declared channel names.
    pub fn declared_channels(&self) -> BTreeSet<String> {
        self.channels.keys().cloned().collect()
    }
}

/// Invocation envelope for `umf.actions.tx/2`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InvokeRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<String>,
    #[serde(default)]
    pub inputs: BTreeMap<String, JsonValue>,
    /// Step-continuation cursor (CONTRACT-911): a single-column string or integer
    /// key, a composite-key object, or absent/null when no cursor applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<JsonValue>,
}

/// Pagination progress returned by `on_limit: step`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepResult {
    pub matched: u64,
    pub more: bool,
    pub last: Option<JsonValue>,
}

/// Committed outbox publication receipt returned by `umf.actions.emit/1`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PublicationReceipt {
    pub channel: String,
    pub message_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn record_and_read_decl_roundtrip() {
        let raw = json!({
            "key": ["id"],
            "fields": {
                "id": {"type": "text"},
                "week": {"type": "text", "index": true},
                "tags": {"type": "text_set", "merge": "add_only"},
                "attempts": {"type": "int", "merge": "non_decreasing"},
                "body": {"type": "json"}
            }
        });
        let decl: RecordDecl = serde_json::from_value(raw).unwrap();
        assert_eq!(
            decl.indexed_fields(),
            ["id", "week"].into_iter().map(String::from).collect()
        );
        assert!(MergeRule::AddOnly.is_valid_for(FieldType::TextSet));
        assert!(!MergeRule::AddOnly.is_valid_for(FieldType::Text));
        assert!(MergeRule::NonDecreasing.is_valid_for(FieldType::Int));
        assert!(MergeRule::NonDecreasing.is_valid_for(FieldType::Float));
        assert!(MergeRule::NonDecreasing.is_valid_for(FieldType::Timestamp));
        assert!(!MergeRule::NonDecreasing.is_valid_for(FieldType::Bool));

        let back = serde_json::to_value(&decl).unwrap();
        let decl2: RecordDecl = serde_json::from_value(back).unwrap();
        assert_eq!(decl, decl2);

        let read_raw = json!({
            "name": "open_entries",
            "version": 1,
            "params": {"week": "text"},
            "select": {
                "record": "entries",
                "where": {"eq": ["week", {"input": "week"}]},
                "fields": ["id", "hours"],
                "order_by": [{"field": "id", "desc": false}],
                "limit": 50
            }
        });
        let read_decl: ReadDecl = serde_json::from_value(read_raw).unwrap();
        assert_eq!(read_decl.name, "open_entries");
        assert_eq!(read_decl.version, 1);
        assert_eq!(read_decl.select.record, "entries");
        assert_eq!(read_decl.select.limit, 50);
        let read_back: ReadDecl =
            serde_json::from_value(serde_json::to_value(&read_decl).unwrap()).unwrap();
        assert_eq!(read_decl, read_back);
    }

    #[test]
    fn predicate_roundtrip_aliases_and_helpers() {
        // Canonical lte/gte and le/ge aliases decode to the same AST and serialize canonically.
        let p_le: ActionPred = serde_json::from_value(json!({"le": ["hours", 8]})).unwrap();
        let p_lte: ActionPred = serde_json::from_value(json!({"lte": ["hours", 8]})).unwrap();
        assert_eq!(p_le, p_lte);
        assert_eq!(serde_json::to_value(&p_le).unwrap(), json!({"lte": ["hours", 8]}));

        let p_ge: ActionPred = serde_json::from_value(json!({"ge": ["hours", 1]})).unwrap();
        let p_gte: ActionPred = serde_json::from_value(json!({"gte": ["hours", 1]})).unwrap();
        assert_eq!(p_ge, p_gte);
        assert_eq!(serde_json::to_value(&p_ge).unwrap(), json!({"gte": ["hours", 1]}));

        // Complex predicate with not, is_null, not_null, exists, and input resolution.
        let complex: ActionPred = serde_json::from_value(json!({
            "and": [
                {"eq": ["week", {"input": "week"}]},
                {"not": {"eq": ["status", "archived"]}},
                {"is_null": "deleted_at"},
                {"not_null": "owner"},
                {
                    "exists": {
                        "in": "weeks",
                        "match": {"id": {"input": "week"}},
                        "where": {"eq": ["status", "open"]}
                    }
                }
            ]
        }))
        .unwrap();

        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();
        assert!(complex.validate_structure("/where").is_ok());
        assert!(complex.has_top_level_indexed_access(&indexed));

        // Standalone not/is_null/not_null/exists do not satisfy index access.
        let not_only: ActionPred =
            serde_json::from_value(json!({"not": {"eq": ["week", "w1"]}})).unwrap();
        assert!(!not_only.has_top_level_indexed_access(&indexed));

        let mut inputs = BTreeMap::new();
        inputs.insert("week".into(), json!("week-42"));
        let resolved = complex.resolve_inputs(&inputs);
        let resolved_json = serde_json::to_value(&resolved).unwrap();
        assert_eq!(resolved_json["and"][0], json!({"eq": ["week", "week-42"]}));
        assert_eq!(
            resolved_json["and"][4]["exists"]["match"]["id"],
            json!("week-42")
        );
    }

    #[test]
    fn all_eight_action_effects_roundtrip() {
        let doc_json = json!({
            "id": "fullFlow",
            "profiles": [
                "umf.actions.tx/2",
                "umf.actions.sets/1",
                "umf.actions.emit/1",
                "umf.actions.insert/1",
                "umf.actions.read/1",
                "umf.actions.patch/1",
                "umf.actions.merge/1"
            ],
            "inputs": {"week": "text", "note": "text"},
            "channels": {"events": {"type": "text"}},
            "indexed_fields": {"entries": ["id", "week"]},
            "effects": [
                {
                    "id": "e1",
                    "kind": "insert",
                    "record": "entries",
                    "rows": [{"id": "ent-1", "week": {"input": "week"}}],
                    "on_conflict": "merge"
                },
                {
                    "id": "e2",
                    "kind": "set",
                    "record": "entries",
                    "key": "ent-1",
                    "values": {"locked": true},
                    "override_merge": true,
                    "expect": {"min": 1, "max": 1, "on_unmet": "report"}
                },
                {
                    "id": "e3",
                    "kind": "delete",
                    "record": "entries",
                    "where": {"eq": ["week", {"input": "week"}]},
                    "limit": 10,
                    "on_limit": "step"
                },
                {
                    "id": "e4",
                    "kind": "assert",
                    "record": "entries",
                    "where": {"eq": ["week", {"input": "week"}]},
                    "limit": 10,
                    "expect": {"max": 0, "on_unmet": "reject"}
                },
                {
                    "id": "e5",
                    "kind": "emit",
                    "channel": "events",
                    "payload": {"type": "done", "week": {"input": "week"}},
                    "headers": {"x-trace": "t1"},
                    "correlation_id": "c-1"
                },
                {
                    "id": "e6",
                    "kind": "select",
                    "record": "entries",
                    "where": {"eq": ["week", {"input": "week"}]},
                    "fields": ["id", "week"],
                    "order_by": [{"field": "id", "desc": true}],
                    "limit": 25
                },
                {
                    "id": "e7",
                    "kind": "read",
                    "name": "summary",
                    "version": 2,
                    "params": {"week": {"input": "week"}}
                },
                {
                    "id": "e8",
                    "kind": "patch",
                    "record": "entries",
                    "key": "ent-1",
                    "field": "body",
                    "ops": [
                        {"set": "/status", "value": "reviewed"},
                        {"remove": "/draft"},
                        {"append": "/audit", "value": {"input": "note"}, "keep_last": 16},
                        {"replace": {"ok": true}}
                    ],
                    "expect": {"min": 1, "max": 1, "on_unmet": "report"}
                }
            ]
        });

        let doc: ActionDoc = serde_json::from_value(doc_json).unwrap();
        assert_eq!(doc.effects.len(), 8);
        assert_eq!(doc.effects[0].kind(), "insert");
        assert_eq!(doc.effects[1].kind(), "set");
        assert_eq!(doc.effects[2].kind(), "delete");
        assert_eq!(doc.effects[3].kind(), "assert");
        assert_eq!(doc.effects[4].kind(), "emit");
        assert_eq!(doc.effects[5].kind(), "select");
        assert_eq!(doc.effects[6].kind(), "read");
        assert_eq!(doc.effects[7].kind(), "patch");

        // Round-trip through serde_json.
        let serialized = serde_json::to_value(&doc).unwrap();
        let doc2: ActionDoc = serde_json::from_value(serialized).unwrap();
        assert_eq!(doc, doc2);

        // Input resolution across all effect kinds.
        let mut inputs = BTreeMap::new();
        inputs.insert("week".into(), json!("w-99"));
        inputs.insert("note".into(), json!("approved"));
        let resolved_patch = doc.effects[7].resolve_inputs(&inputs);
        if let ActionEffect::Patch(p) = resolved_patch {
            assert_eq!(
                p.ops[2],
                PatchOp::Append {
                    append: "/audit".into(),
                    value: json!("approved"),
                    keep_last: Some(16),
                }
            );
        } else {
            panic!("expected patch effect");
        }
    }

    #[test]
    fn read_decl_fixture_select_record_roundtrip() {
        // The shared conformance fixture declares a read whose selectSpec carries
        // the required `record`; the typed IR must preserve it across a round trip.
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/actions-tx/read-and-exists.json");
        let raw: JsonValue =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let reads = raw["reads"].as_array().expect("fixture declares reads");
        let decl: ReadDecl = serde_json::from_value(reads[0].clone()).unwrap();
        assert_eq!(decl.name, "deliveriesByCampaign");
        assert_eq!(decl.version, 1);
        assert_eq!(decl.select.record, "deliveries");

        let serialized = serde_json::to_value(&decl).unwrap();
        assert_eq!(serialized["select"]["record"], json!("deliveries"));
        let back: ReadDecl = serde_json::from_value(serialized).unwrap();
        assert_eq!(decl, back);

        // `{"param": ...}` references in select resolve against invocation params.
        let mut params = BTreeMap::new();
        params.insert("campaign".into(), json!("c-1"));
        let resolved = decl.resolve_params(&params);
        assert_eq!(resolved.select.record, "deliveries");
        assert_eq!(
            serde_json::to_value(&resolved).unwrap()["select"]["where"],
            json!({"eq": ["campaign", "c-1"]})
        );

        // Unknown params resolve to null instead of being dropped or left unresolved.
        let missing = decl.resolve_params(&BTreeMap::new());
        assert_eq!(
            serde_json::to_value(&missing).unwrap()["select"]["where"],
            json!({"eq": ["campaign", null]})
        );
    }

    #[test]
    fn envelope_structs_roundtrip() {
        // cursor accepts a single-column string key (CONTRACT-911 line 138).
        let req: InvokeRequest = serde_json::from_value(json!({
            "key": "K1",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {"week": "week-1"},
            "cursor": "entry-2"
        }))
        .unwrap();
        assert_eq!(req.cursor, Some(json!("entry-2")));
        assert_eq!(
            req,
            serde_json::from_value(serde_json::to_value(&req).unwrap()).unwrap()
        );

        // cursor accepts an integer single-column key.
        let int_cursor: InvokeRequest = serde_json::from_value(json!({
            "key": "K2",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {},
            "cursor": 42
        }))
        .unwrap();
        assert_eq!(int_cursor.cursor, Some(json!(42)));
        assert_eq!(
            int_cursor,
            serde_json::from_value(serde_json::to_value(&int_cursor).unwrap()).unwrap()
        );

        // cursor accepts a composite-key object mapping key fields to scalars.
        let obj_cursor: InvokeRequest = serde_json::from_value(json!({
            "key": "K3",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {},
            "cursor": {"tenant": "t-1", "week": "week-2"}
        }))
        .unwrap();
        assert_eq!(
            obj_cursor.cursor,
            Some(json!({"tenant": "t-1", "week": "week-2"}))
        );
        assert_eq!(
            obj_cursor,
            serde_json::from_value(serde_json::to_value(&obj_cursor).unwrap()).unwrap()
        );

        // An explicit null cursor means "no cursor" and round-trips as absent.
        let null_cursor: InvokeRequest = serde_json::from_value(json!({
            "key": "K4",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {},
            "cursor": null
        }))
        .unwrap();
        assert_eq!(null_cursor.cursor, None);
        assert_eq!(
            null_cursor,
            serde_json::from_value(serde_json::to_value(&null_cursor).unwrap()).unwrap()
        );

        let step: StepResult = serde_json::from_value(json!({
            "matched": 2,
            "more": true,
            "last": "entry-2"
        }))
        .unwrap();
        assert_eq!(
            step,
            serde_json::from_value(serde_json::to_value(&step).unwrap()).unwrap()
        );

        let receipt: PublicationReceipt = serde_json::from_value(json!({
            "channel": "timesheet-events",
            "message_id": "m-0123456789abcdef"
        }))
        .unwrap();
        assert_eq!(
            receipt,
            serde_json::from_value(serde_json::to_value(&receipt).unwrap()).unwrap()
        );
    }
}
