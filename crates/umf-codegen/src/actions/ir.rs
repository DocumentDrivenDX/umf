// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use umf_core::{
    literal::{exact_coefficient_digits, CanonicalInteger},
    Context, EngineError, Utf16,
};

use super::tx_v2::{
    MAX_SAFE_INTEGER, PROFILE_EMIT_V1, PROFILE_INSERT_V1, PROFILE_PATCH_V1, PROFILE_READ_V1,
    PROFILE_SETS_V1,
};

const MAX_PREDICATE_DEPTH: usize = 32;

fn ir_err(code: &str, path: &str, message: &str) -> EngineError {
    EngineError::new(code, Utf16::from(path), message)
}

fn exact_json_integer(
    number: &serde_json::Number,
    precision: Option<usize>,
) -> Option<CanonicalInteger> {
    exact_coefficient_digits(
        &Utf16::from(number.as_str()),
        0,
        precision,
        &mut Context::catalog(),
    )
    .ok()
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

    fn accepts_param(self, value: &JsonValue) -> bool {
        if value.is_null() {
            return true;
        }
        match self {
            Self::Text | Self::Timestamp => value.is_string(),
            Self::Int => value
                .as_number()
                .is_some_and(|number| exact_json_integer(number, None).is_some()),
            Self::Float => value.is_number(),
            Self::Bool => value.is_boolean(),
            Self::Json => true,
            Self::TextSet => value
                .as_array()
                .is_some_and(|items| items.iter().all(JsonValue::is_string)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeRule {
    AddOnly,
    NonDecreasing,
}

impl MergeRule {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AddOnly => "add_only",
            Self::NonDecreasing => "non_decreasing",
        }
    }

    pub fn is_valid_for(&self, ty: FieldType) -> bool {
        match self {
            Self::AddOnly => matches!(ty, FieldType::TextSet),
            Self::NonDecreasing => {
                matches!(ty, FieldType::Int | FieldType::Float | FieldType::Timestamp)
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FieldDecl {
    #[serde(rename = "type")]
    pub ty: FieldType,
    #[serde(default)]
    pub index: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeRule>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordDecl {
    #[serde(default)]
    pub key: Vec<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, FieldDecl>,
}

impl RecordDecl {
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadDecl {
    pub name: String,
    pub version: u32,
    #[serde(default)]
    pub params: BTreeMap<String, FieldType>,
    pub select: SelectSpec,
}

impl ReadDecl {
    /// parameters supplied at invocation time (CONTRACT-915 admission).
    pub fn resolve_params(
        &self,
        params: &BTreeMap<String, JsonValue>,
    ) -> Result<Self, EngineError> {
        for name in params.keys() {
            if !self.params.contains_key(name) {
                return Err(ir_err(
                    "READ_PARAM_UNDECLARED",
                    &format!("/reads/{}/params/{name}", self.name),
                    &format!("supplied parameter '{name}' is undeclared"),
                ));
            }
        }
        for (name, ty) in &self.params {
            let path = format!("/reads/{}/params/{name}", self.name);
            let value = params.get(name).ok_or_else(|| {
                ir_err(
                    "READ_PARAM_UNSUPPLIED",
                    &path,
                    &format!("declared parameter '{name}' was not supplied"),
                )
            })?;
            if !ty.accepts_param(value) {
                return Err(ir_err(
                    "READ_PARAM_TYPE",
                    &path,
                    &format!("parameter '{name}' requires a {} value", ty.as_str()),
                ));
            }
        }
        Ok(Self {
            name: self.name.clone(),
            version: self.version,
            params: self.params.clone(),
            select: self.select.resolve_refs("param", params, Some(&self.params))?,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnUnmet {
    #[default]
    Reject,
    Report,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActionExpect {
    #[serde(default)]
    pub on_unmet: OnUnmet,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
}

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
    fn resolve_refs(
        &self,
        kind: &str,
        refs: &BTreeMap<String, JsonValue>,
        declared: Option<&BTreeMap<String, FieldType>>,
    ) -> Result<Self, EngineError> {
        let mut matches = serde_json::Map::new();
        for (k, v) in &self.matches {
            matches.insert(k.clone(), resolve_ref_value(v, kind, refs, declared)?);
        }
        let filter = self
            .filter
            .as_ref()
            .map(|p| p.resolve_refs(kind, refs, declared).map(Box::new))
            .transpose()?;
        Ok(Self {
            record: self.record.clone(),
            matches: BTreeMap::from_iter(matches),
            filter,
        })
    }

    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs, None)
            .expect("input references always resolve")
    }

    pub fn resolve_params(
        &self,
        params: &BTreeMap<String, JsonValue>,
    ) -> Result<Self, EngineError> {
        self.resolve_refs("param", params, None)
    }
}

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
    pub fn has_top_level_indexed_access(&self, indexed: &BTreeSet<String>) -> bool {
        match self {
            Self::Eq(pair) | Self::In(pair) | Self::Contains(pair) => pair
                .first()
                .and_then(JsonValue::as_str)
                .is_some_and(|field| indexed.contains(field)),
            Self::And(terms) => terms
                .iter()
                .any(|t| t.has_top_level_indexed_access(indexed)),
            _ => false,
        }
    }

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

    fn resolve_refs(
        &self,
        kind: &str,
        refs: &BTreeMap<String, JsonValue>,
        declared: Option<&BTreeMap<String, FieldType>>,
    ) -> Result<Self, EngineError> {
        let resolve_pair = |pair: &[JsonValue]| -> Result<Vec<JsonValue>, EngineError> {
            pair.iter()
                .enumerate()
                .map(|(i, v)| {
                    if i == 0 {
                        Ok(v.clone())
                    } else {
                        resolve_ref_value(v, kind, refs, declared)
                    }
                })
                .collect()
        };
        match self {
            Self::And(terms) => {
                Ok(Self::And(terms.iter().map(|t| t.resolve_refs(kind, refs, declared)).collect::<Result<Vec<_>, EngineError>>()?))
            }
            Self::Or(terms) => Ok(Self::Or(
                terms
                    .iter()
                    .map(|t| t.resolve_refs(kind, refs, declared))
                    .collect::<Result<Vec<_>, EngineError>>()?,
            )),
            Self::Not(inner) => Ok(Self::Not(Box::new(inner.resolve_refs(kind, refs, declared)?))),
            Self::Eq(pair) => Ok(Self::Eq(resolve_pair(pair)?)),
            Self::Ne(pair) => Ok(Self::Ne(resolve_pair(pair)?)),
            Self::Lt(pair) => Ok(Self::Lt(resolve_pair(pair)?)),
            Self::Lte(pair) => Ok(Self::Lte(resolve_pair(pair)?)),
            Self::Gt(pair) => Ok(Self::Gt(resolve_pair(pair)?)),
            Self::Gte(pair) => Ok(Self::Gte(resolve_pair(pair)?)),
            Self::In(pair) => Ok(Self::In(resolve_pair(pair)?)),
            Self::Contains(pair) => Ok(Self::Contains(resolve_pair(pair)?)),
            Self::IsNull(v) => Ok(Self::IsNull(v.clone())),
            Self::NotNull(v) => Ok(Self::NotNull(v.clone())),
            Self::Exists(lookup) => Ok(Self::Exists(lookup.resolve_refs(kind, refs, declared)?)),
        }
    }

    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs, None)
            .expect("input references always resolve")
    }

    pub fn resolve_params(
        &self,
        params: &BTreeMap<String, JsonValue>,
    ) -> Result<Self, EngineError> {
        self.resolve_refs("param", params, None)
    }
}

/// strict (CONTRACT-915): a reference naming an undeclared parameter (when
fn resolve_ref_value(
    value: &JsonValue,
    kind: &str,
    refs: &BTreeMap<String, JsonValue>,
    declared: Option<&BTreeMap<String, FieldType>>,
) -> Result<JsonValue, EngineError> {
    match value {
        JsonValue::Object(map) => {
            if map.len() == 1 {
                if let Some(JsonValue::String(name)) = map.get(kind) {
                    if kind == "param" && declared.is_some_and(|d| !d.contains_key(name)) {
                        return Err(ir_err(
                            "READ_PARAM_UNDECLARED",
                            &format!("/param/{name}"),
                            &format!("select references undeclared parameter '{name}'"),
                        ));
                    }
                    if let Some(resolved) = refs.get(name) {
                        return Ok(resolved.clone());
                    }
                    if kind == "param" {
                        return Err(ir_err(
                            "READ_PARAM_UNSUPPLIED",
                            &format!("/param/{name}"),
                            &format!("parameter '{name}' was not supplied"),
                        ));
                    }
                    return Ok(JsonValue::Null);
                }
            }
            let mut resolved = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                resolved.insert(k.clone(), resolve_ref_value(v, kind, refs, declared)?);
            }
            Ok(JsonValue::Object(resolved))
        }
        JsonValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve_ref_value(item, kind, refs, declared)?);
            }
            Ok(JsonValue::Array(out))
        }
        other => Ok(other.clone()),
    }
}

pub fn resolve_input_value(
    value: &JsonValue,
    inputs: &BTreeMap<String, JsonValue>,
) -> JsonValue {
    resolve_ref_value(value, "input", inputs, None)
        .expect("input references always resolve")
}

fn resolve_map(
    map: &BTreeMap<String, JsonValue>,
    inputs: &BTreeMap<String, JsonValue>,
) -> BTreeMap<String, JsonValue> {
    map.iter()
        .map(|(k, v)| (k.clone(), resolve_input_value(v, inputs)))
        .collect()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    #[default]
    Reject,
    Skip,
    Update,
    Merge,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnLimit {
    #[default]
    Reject,
    Step,
}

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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrderBy {
    pub field: String,
    #[serde(default)]
    pub desc: bool,
}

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
    fn resolve_refs(
        &self,
        kind: &str,
        refs: &BTreeMap<String, JsonValue>,
        declared: Option<&BTreeMap<String, FieldType>>,
    ) -> Result<Self, EngineError> {
        Ok(Self {
            record: self.record.clone(),
            filter: self
                .filter
                .as_ref()
                .map(|p| p.resolve_refs(kind, refs, declared))
                .transpose()?,
            fields: self.fields.clone(),
            aggregate: self.aggregate.clone(),
            group_by: self.group_by.clone(),
            order_by: self.order_by.clone(),
            limit: self.limit,
        })
    }

    pub fn resolve_inputs(&self, inputs: &BTreeMap<String, JsonValue>) -> Self {
        self.resolve_refs("input", inputs, None)
            .expect("input references always resolve")
    }

    pub fn resolve_params(
        &self,
        params: &BTreeMap<String, JsonValue>,
    ) -> Result<Self, EngineError> {
        self.resolve_refs("param", params, None)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InsertEffect {
    pub id: String,
    pub record: String,
    pub rows: Vec<BTreeMap<String, JsonValue>>,
    #[serde(default)]
    pub on_conflict: OnConflict,
}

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectEffect {
    pub id: String,
    #[serde(flatten)]
    pub spec: SelectSpec,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadEffect {
    pub id: String,
    pub name: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, JsonValue>,
}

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

    pub fn required_profile(&self) -> &'static str {
        match self {
            Self::Insert(_) => PROFILE_INSERT_V1,
            Self::Set(_) | Self::Delete(_) | Self::Assert(_) => PROFILE_SETS_V1,
            Self::Emit(_) => PROFILE_EMIT_V1,
            Self::Select(_) | Self::Read(_) => PROFILE_READ_V1,
            Self::Patch(_) => PROFILE_PATCH_V1,
        }
    }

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
    pub fn indexed_fields_for(&self, record: &str) -> BTreeSet<String> {
        self.indexed_fields
            .get(record)
            .map(|fields| fields.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn declared_channels(&self) -> BTreeSet<String> {
        self.channels.keys().cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cursor {
    Key(String),
    Index(i64),
    Composite(BTreeMap<String, JsonValue>),
}

impl Cursor {
    pub fn from_json(raw: JsonValue) -> Result<Self, String> {
        match raw {
            JsonValue::String(s) if !s.is_empty() => Ok(Self::Key(s)),
            JsonValue::Number(n) => n
                .as_i64()
                .or_else(|| {
                    let integer = exact_json_integer(&n, Some(16))?;
                    let magnitude = integer.digits().parse::<i64>().ok()?;
                    Some(if integer.is_negative() {
                        -magnitude
                    } else {
                        magnitude
                    })
                })
                .filter(|i| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(i))
                .map(Self::Index)
                .ok_or_else(|| format!("cursor number {n} must be a safe integer")),
            JsonValue::Object(map) => {
                if map.is_empty() {
                    return Err("cursor object must have at least one property".to_string());
                }
                let mut out = BTreeMap::new();
                for (k, v) in map {
                    if !is_valid_id(&k) {
                        return Err(format!("cursor key '{k}' is not a valid identifier"));
                    }
                    match v {
                        JsonValue::String(_) | JsonValue::Bool(_) | JsonValue::Number(_) => {
                            out.insert(k, v);
                        }
                        _ => {
                            return Err(format!(
                                "cursor value for '{k}' must be a string, integer, number, or boolean"
                            ));
                        }
                    }
                }
                Ok(Self::Composite(out))
            }
            other => Err(format!(
                "cursor must be a non-empty string, an integer, or a composite-key object, got {other}"
            )),
        }
    }

    pub fn as_json(&self) -> JsonValue {
        match self {
            Self::Key(s) => JsonValue::String(s.clone()),
            Self::Index(i) => JsonValue::Number((*i).into()),
            Self::Composite(m) => JsonValue::Object(
                m.iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            ),
        }
    }
}

impl Serialize for Cursor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_json().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Cursor {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = JsonValue::deserialize(deserializer)?;
        Self::from_json(raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InvokeRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<String>,
    #[serde(default)]
    pub inputs: BTreeMap<String, JsonValue>,
    /// Step-continuation cursor (CONTRACT-911): a non-empty single-column string
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Cursor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepResult {
    pub matched: u64,
    pub more: bool,
    pub last: Option<JsonValue>,
}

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
        let p_le: ActionPred = serde_json::from_value(json!({"le": ["hours", 8]})).unwrap();
        let p_lte: ActionPred = serde_json::from_value(json!({"lte": ["hours", 8]})).unwrap();
        assert_eq!(p_le, p_lte);
        assert_eq!(serde_json::to_value(&p_le).unwrap(), json!({"lte": ["hours", 8]}));

        let p_ge: ActionPred = serde_json::from_value(json!({"ge": ["hours", 1]})).unwrap();
        let p_gte: ActionPred = serde_json::from_value(json!({"gte": ["hours", 1]})).unwrap();
        assert_eq!(p_ge, p_gte);
        assert_eq!(serde_json::to_value(&p_ge).unwrap(), json!({"gte": ["hours", 1]}));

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

        let serialized = serde_json::to_value(&doc).unwrap();
        let doc2: ActionDoc = serde_json::from_value(serialized).unwrap();
        assert_eq!(doc, doc2);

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

        let mut params = BTreeMap::new();
        params.insert("campaign".into(), json!("c-1"));
        let resolved = decl.resolve_params(&params).unwrap();
        assert_eq!(resolved.select.record, "deliveries");
        assert_eq!(
            serde_json::to_value(&resolved).unwrap()["select"]["where"],
            json!({"eq": ["campaign", "c-1"]})
        );

        // silently binding null (CONTRACT-915 admission rules).
        let missing = decl.resolve_params(&BTreeMap::new()).unwrap_err();
        assert_eq!(missing.code, "READ_PARAM_UNSUPPLIED");

        params.insert("campaign".into(), json!(1));
        let wrong_type = decl.resolve_params(&params).unwrap_err();
        assert_eq!(wrong_type.code, "READ_PARAM_TYPE");

        params.insert("campaign".into(), json!("c-1"));
        params.insert("extra".into(), json!(true));
        let extra = decl.resolve_params(&params).unwrap_err();
        assert_eq!(extra.code, "READ_PARAM_UNDECLARED");
    }

    #[test]
    fn read_param_references_must_be_declared() {
        let decl = ReadDecl {
            name: "undeclaredParamRead".to_string(),
            version: 1,
            params: BTreeMap::new(),
            select: SelectSpec {
                record: "deliveries".to_string(),
                filter: Some(ActionPred::Eq(vec![
                    json!("campaign"),
                    json!({"param": "ghost"}),
                ])),
                fields: Vec::new(),
                aggregate: BTreeMap::new(),
                group_by: Vec::new(),
                order_by: Vec::new(),
                limit: 10,
            },
        };
        let err = decl.resolve_params(&BTreeMap::new()).unwrap_err();
        assert_eq!(err.code, "READ_PARAM_UNDECLARED");
        let supplied = BTreeMap::from([("ghost".into(), json!("c-1"))]);
        let err = decl.resolve_params(&supplied).unwrap_err();
        assert_eq!(err.code, "READ_PARAM_UNDECLARED");

        let mut declared = BTreeMap::new();
        declared.insert("campaign".to_string(), FieldType::Text);
        let decl = ReadDecl {
            name: "nullableParamRead".to_string(),
            version: 1,
            params: declared,
            select: SelectSpec {
                record: "deliveries".to_string(),
                filter: Some(ActionPred::Eq(vec![
                    json!("campaign"),
                    json!({"param": "campaign"}),
                ])),
                fields: Vec::new(),
                aggregate: BTreeMap::new(),
                group_by: Vec::new(),
                order_by: Vec::new(),
                limit: 10,
            },
        };
        let mut params = BTreeMap::new();
        params.insert("campaign".to_string(), JsonValue::Null);
        let resolved = decl.resolve_params(&params).unwrap();
        assert_eq!(
            serde_json::to_value(&resolved).unwrap()["select"]["where"],
            json!({"eq": ["campaign", null]})
        );
    }

    #[test]
    fn cursor_integer_domain_matches_exact_interchange_range() {
        for (token, expected) in [
            ("42.0", 42),
            ("42e0", 42),
            ("-9007199254740991", -9_007_199_254_740_991),
            ("9007199254740991", 9_007_199_254_740_991),
            ("9007199254740991.0", 9_007_199_254_740_991),
        ] {
            assert_eq!(
                serde_json::from_str::<Cursor>(token).unwrap(),
                Cursor::Index(expected)
            );
        }
        for token in [
            "42.5",
            "42.000000000000001",
            "-9007199254740992",
            "9007199254740992.0",
            "9007199254740993",
            "9223372036854775808",
        ] {
            assert!(serde_json::from_str::<Cursor>(token).is_err(), "{token}");
        }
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
        assert_eq!(req.cursor, Some(Cursor::Key("entry-2".to_string())));
        assert_eq!(
            req,
            serde_json::from_value(serde_json::to_value(&req).unwrap()).unwrap()
        );

        let int_cursor: InvokeRequest = serde_json::from_value(json!({
            "key": "K2",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {},
            "cursor": 42
        }))
        .unwrap();
        assert_eq!(int_cursor.cursor, Some(Cursor::Index(42)));
        assert_eq!(
            int_cursor,
            serde_json::from_value(serde_json::to_value(&int_cursor).unwrap()).unwrap()
        );

        let obj_cursor: InvokeRequest = serde_json::from_value(json!({
            "key": "K3",
            "issued_at": "2026-01-15T12:00:00Z",
            "inputs": {},
            "cursor": {"tenant": "t-1", "week": "week-2"}
        }))
        .unwrap();
        let mut expected_composite = BTreeMap::new();
        expected_composite.insert("tenant".to_string(), json!("t-1"));
        expected_composite.insert("week".to_string(), json!("week-2"));
        assert_eq!(
            obj_cursor.cursor,
            Some(Cursor::Composite(expected_composite))
        );
        assert_eq!(
            obj_cursor,
            serde_json::from_value(serde_json::to_value(&obj_cursor).unwrap()).unwrap()
        );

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

        for bad in [
            json!(""),
            json!(4.5),
            json!(true),
            json!([]),
            json!([1]),
            json!({}),
            json!({"a": null}),
            json!({"": "x"}),
            json!({"a b": "x"}),
            json!({"a": {"b": 1}}),
            json!({"a": [1]}),
            json!(false),
        ] {
            let result: Result<InvokeRequest, _> = serde_json::from_value(json!({
                "key": "K5",
                "issued_at": "2026-01-15T12:00:00Z",
                "inputs": {},
                "cursor": bad
            }));
            assert!(
                result.is_err(),
                "cursor {bad} should be rejected by schema-shaped validation"
            );
        }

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
