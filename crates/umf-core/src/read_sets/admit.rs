// SPDX-License-Identifier: MIT OR Apache-2.0
//! CONTRACT-090 admission: references, binds, domains and bounds.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value};

use super::{pointer, reference, text, valid_text, Diag};

const MAX_DEPTH: usize = 4;
const MAX_NODES: usize = 16;
const MAX_READ_SETS: usize = 256;
const MAX_PARAMETERS: usize = 64;
const MAX_ROWS: u64 = 10_000;
pub const MAX_BYTES: u64 = 8_388_608;
const MAX_ID_BYTES: usize = 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultKind {
    Page,
    Many,
    One,
    Optional,
}

impl ResultKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Many => "many",
            Self::One => "one",
            Self::Optional => "optional",
        }
    }

    pub fn is_collection(self) -> bool {
        matches!(self, Self::Page | Self::Many)
    }
}

#[derive(Clone, Debug)]
pub struct FieldOut {
    pub name: String,
    pub scalar: String,
    pub nullable: bool,
}

#[derive(Clone, Debug)]
pub enum Bind {
    Parent(String),
    Input(String),
    Literal,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub path: String,
    pub name: String,
    pub parent: Option<usize>,
    pub read: String,
    pub result: ResultKind,
    pub page: u64,
    pub cursor: bool,
    pub fields: Vec<FieldOut>,
    pub after: Vec<String>,
    pub returned: Vec<(String, String)>,
    pub binds: BTreeMap<String, Bind>,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub id: String,
    pub scalar: String,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub module: String,
    pub id: String,
    pub row_bound: u64,
    pub parameters: Vec<Parameter>,
    pub max_bytes: u64,
    pub nodes: Vec<Node>,
}

impl Plan {
    pub fn node_at(&self, path: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.path == path)
    }

    pub fn roots(&self) -> Vec<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent.is_none())
            .map(|(index, _)| index)
            .collect()
    }

    pub fn summary(&self) -> Value {
        let nodes = self
            .nodes
            .iter()
            .map(|node| {
                let mut map = Map::new();
                map.insert("path".into(), node.path.clone().into());
                map.insert("read".into(), node.read.clone().into());
                map.insert("result".into(), node.result.name().into());
                map.insert("page".into(), node.page.into());
                map.insert(
                    "more".into(),
                    if node.cursor { "cursor" } else { "omit" }.into(),
                );
                map.insert(
                    "fields".into(),
                    node.fields
                        .iter()
                        .map(|field| Value::from(field.name.clone()))
                        .collect::<Vec<_>>()
                        .into(),
                );
                map.insert(
                    "after".into(),
                    if node.after.is_empty() {
                        Value::Null
                    } else {
                        node.after
                            .iter()
                            .cloned()
                            .map(Value::from)
                            .collect::<Vec<_>>()
                            .into()
                    },
                );
                Value::Object(map)
            })
            .collect::<Vec<_>>();
        let parameters = self
            .parameters
            .iter()
            .map(|parameter| {
                let mut map = Map::new();
                map.insert("id".into(), parameter.id.clone().into());
                map.insert("scalar".into(), parameter.scalar.clone().into());
                Value::Object(map)
            })
            .collect::<Vec<_>>();
        let mut map = Map::new();
        map.insert("module".into(), self.module.clone().into());
        map.insert("id".into(), self.id.clone().into());
        map.insert("rowBound".into(), self.row_bound.into());
        map.insert("maxBytes".into(), self.max_bytes.into());
        map.insert("parameters".into(), parameters.into());
        map.insert("nodes".into(), nodes.into());
        Value::Object(map)
    }
}

struct Element {
    kind: String,
    name: String,
    scalar: String,
    nullable: bool,
}

fn positive(value: &Value) -> Option<u64> {
    let number = value.as_u64()?;
    (number > 0).then_some(number)
}

fn closed(map: &Map<String, Value>, allowed: &[&str], path: &str, diags: &mut Vec<Diag>) {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(path, key),
                "Unknown member blocks interpretation of this read set",
            ));
        }
    }
}

fn carrier_tag(scalar: &str) -> Option<&'static str> {
    Some(match scalar {
        "boolean" => "boolean",
        "string" => "string",
        "integer" => "integerToken",
        "decimal" => "decimalToken",
        "float" => "floatToken",
        "date" => "date",
        "timestamp" => "timestamp",
        "uuid" => "uuid",
        "bits128" => "bits128Hex",
        "binary" => "binaryHex",
        _ => return None,
    })
}

pub fn literal_matches(scalar: &str, literal: &Value) -> bool {
    let Some(map) = literal.as_object().filter(|map| map.len() == 1) else {
        return false;
    };
    let (key, value) = map.iter().next().unwrap();
    if Some(key.as_str()) != carrier_tag(scalar) {
        return false;
    }
    match value {
        Value::Bool(_) => scalar == "boolean",
        Value::String(text) => scalar != "boolean" && valid_text(scalar, text),
        _ => false,
    }
}

pub fn scalar_supported(scalar: &str) -> bool {
    matches!(
        scalar,
        "boolean"
            | "string"
            | "integer"
            | "decimal"
            | "float"
            | "date"
            | "timestamp"
            | "uuid"
            | "bits128"
            | "binary"
    )
}

struct ModuleCtx<'a> {
    module: &'a str,
    elements: &'a HashMap<(String, String), Element>,
    records: &'a HashMap<(String, String), &'a Value>,
    commands: HashMap<String, (usize, &'a Value)>,
    tables: HashMap<String, &'a Value>,
}

struct SetCtx<'a, 'b> {
    module: &'b ModuleCtx<'a>,
    diags: &'b mut Vec<Diag>,
    parameters: BTreeMap<String, (String, usize)>,
    used: BTreeSet<String>,
    nodes: Vec<Node>,
    page_products: Vec<u64>,
    table_errors: &'b [String],
    tables_base: &'b str,
}

pub fn admit(document: &Value, table_errors: &[String]) -> (Vec<Diag>, Vec<Plan>) {
    let mut diags = Vec::new();
    let mut plans = Vec::new();
    let Some(modules) = document.get("modules").and_then(Value::as_array) else {
        return (diags, plans);
    };
    let mut elements = HashMap::new();
    let mut records = HashMap::new();
    for module in modules {
        let Some(module_id) = text(module, "id") else {
            continue;
        };
        for element in module
            .get("elements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = text(element, "id") else {
                continue;
            };
            elements.insert(
                (module_id.to_owned(), id.to_owned()),
                Element {
                    kind: text(element, "kind").unwrap_or_default().to_owned(),
                    name: text(element, "name").unwrap_or(id).to_owned(),
                    scalar: text(element, "scalarType").unwrap_or_default().to_owned(),
                    nullable: text(element, "nullability") != Some("required"),
                },
            );
            if text(element, "kind") == Some("record") {
                records.insert((module_id.to_owned(), id.to_owned()), element);
            }
        }
    }
    let vocabulary = |name: &str| {
        document
            .get("vocabularies")
            .and_then(|map| map.get(name))
            .and_then(|entry| text(entry, "version"))
            .map(str::to_owned)
    };
    for (module_index, module) in modules.iter().enumerate() {
        let Some(extension) = module
            .get("extensions")
            .and_then(|map| map.get("umf.read-sets"))
        else {
            continue;
        };
        let module_id = text(module, "id").unwrap_or_default();
        let base = format!("/modules/{module_index}/extensions/umf.read-sets");
        if vocabulary("umf.read-sets").as_deref() != Some("0.1.0") {
            diags.push(Diag::new(
                "READ_SET_SHAPE",
                "/vocabularies/umf.read-sets",
                "The module must declare vocabulary umf.read-sets 0.1.0",
            ));
            continue;
        }
        let Some(tables) = module
            .get("extensions")
            .and_then(|map| map.get("umf.tables"))
            .filter(|_| vocabulary("umf.tables").is_some())
        else {
            diags.push(Diag::new(
                "READ_SET_SHAPE",
                "/vocabularies/umf.tables",
                "Read sets require the module to declare umf.tables",
            ));
            continue;
        };
        let context = ModuleCtx {
            module: module_id,
            elements: &elements,
            records: &records,
            commands: tables
                .get("commands")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(index, command)| {
                    text(command, "id").map(|id| (id.to_owned(), (index, command)))
                })
                .collect(),
            tables: tables
                .get("tables")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|table| text(table, "id").map(|id| (id.to_owned(), table)))
                .collect(),
        };
        let Some(map) = extension.as_object() else {
            diags.push(Diag::new("READ_SET_SHAPE", &base, "Expected an object"));
            continue;
        };
        closed(map, &["readSets"], &base, &mut diags);
        let Some(sets) = map.get("readSets").and_then(Value::as_array) else {
            diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(&base, "readSets"),
                "readSets must be an array",
            ));
            continue;
        };
        if sets.len() > MAX_READ_SETS {
            diags.push(Diag::new(
                "READ_SET_BOUND",
                pointer(&base, "readSets"),
                "At most 256 read sets per module",
            ));
        }
        let tables_base = format!("/modules/{module_index}/extensions/umf.tables");
        let outside_commands = table_errors.iter().any(|error| {
            error.starts_with(&tables_base)
                && !error.starts_with(&format!("{tables_base}/commands/"))
        });
        let mut seen = BTreeSet::new();
        for (index, set) in sets.iter().enumerate() {
            let path = pointer(&pointer(&base, "readSets"), &index.to_string());
            let before = diags.len();
            if outside_commands {
                diags.push(Diag::new(
                    "READ_SET_REFERENCE",
                    &tables_base,
                    "The module's umf.tables admission reports errors",
                ));
            }
            let plan = admit_set(&context, set, &path, &mut diags, table_errors, &tables_base);
            if let Some(plan) = plan {
                if !seen.insert(plan.id.clone()) {
                    diags.push(Diag::new(
                        "READ_SET_SHAPE",
                        &path,
                        "A read set id is unique in the module",
                    ));
                }
                if diags.len() == before {
                    plans.push(plan);
                }
            }
        }
    }
    (diags, plans)
}

fn admit_set(
    module: &ModuleCtx<'_>,
    set: &Value,
    path: &str,
    diags: &mut Vec<Diag>,
    table_errors: &[String],
    tables_base: &str,
) -> Option<Plan> {
    let Some(map) = set.as_object() else {
        diags.push(Diag::new("READ_SET_SHAPE", path, "A read set is an object"));
        return None;
    };
    closed(map, &["id", "parameters", "nodes", "maxBytes"], path, diags);
    let id = map.get("id").and_then(Value::as_str);
    if !id.is_some_and(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES && !id.contains('\0')) {
        diags.push(Diag::new(
            "READ_SET_SHAPE",
            pointer(path, "id"),
            "An id is 1 to 63 UTF-8 bytes without NUL",
        ));
    }
    let mut context = SetCtx {
        module,
        diags,
        parameters: BTreeMap::new(),
        used: BTreeSet::new(),
        nodes: Vec::new(),
        page_products: Vec::new(),
        table_errors,
        tables_base,
    };
    parameters(
        &mut context,
        map.get("parameters"),
        &pointer(path, "parameters"),
    );
    let max_bytes = max_bytes(
        &mut context,
        map.get("maxBytes"),
        &pointer(path, "maxBytes"),
    );
    let nodes_path = pointer(path, "nodes");
    match map.get("nodes").and_then(Value::as_array) {
        Some(nodes) if !nodes.is_empty() => {
            walk(&mut context, nodes, &nodes_path, None, 1, "");
        }
        _ => context.diags.push(Diag::new(
            "READ_SET_SHAPE",
            &nodes_path,
            "nodes is a nonempty array",
        )),
    }
    for (id, (_, index)) in &context.parameters {
        if !context.used.contains(id) {
            context.diags.push(Diag::new(
                "READ_SET_BIND",
                pointer(&pointer(path, "parameters"), &index.to_string()),
                "A parameter must be used by at least one bind",
            ));
        }
    }
    let row_bound: u64 = context
        .page_products
        .iter()
        .fold(0u64, |sum, product| sum.saturating_add(*product));
    if row_bound > MAX_ROWS {
        context.diags.push(Diag::new(
            "READ_SET_BOUND",
            pointer(path, "nodes"),
            format!("Static row bound {row_bound} exceeds {MAX_ROWS}"),
        ));
    }
    let parameters = context
        .parameters
        .iter()
        .map(|(id, (scalar, _))| Parameter {
            id: id.clone(),
            scalar: scalar.clone(),
        })
        .collect();
    let nodes = std::mem::take(&mut context.nodes);
    Some(Plan {
        module: module.module.to_owned(),
        id: id.unwrap_or_default().to_owned(),
        row_bound,
        parameters,
        max_bytes,
        nodes,
    })
}

fn parameters(context: &mut SetCtx<'_, '_>, value: Option<&Value>, path: &str) {
    let Some(items) = value.and_then(Value::as_array) else {
        context
            .diags
            .push(Diag::new("READ_SET_SHAPE", path, "parameters is an array"));
        return;
    };
    if items.len() > MAX_PARAMETERS {
        context
            .diags
            .push(Diag::new("READ_SET_BOUND", path, "At most 64 parameters"));
    }
    for (index, item) in items.iter().enumerate() {
        let item_path = pointer(path, &index.to_string());
        let Some(map) = item.as_object() else {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                &item_path,
                "Expected an object",
            ));
            continue;
        };
        closed(map, &["id", "field"], &item_path, context.diags);
        let id = map.get("id").and_then(Value::as_str);
        let field = map.get("field").and_then(reference);
        let (Some(id), Some(field)) = (id, field) else {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                &item_path,
                "A parameter has an id and a field reference",
            ));
            continue;
        };
        let Some(element) = context
            .module
            .elements
            .get(&field)
            .filter(|element| element.kind == "field" && scalar_supported(&element.scalar))
        else {
            context.diags.push(Diag::new(
                "READ_SET_REFERENCE",
                pointer(&item_path, "field"),
                "A parameter domain is a declared Field with a supported scalar type",
            ));
            continue;
        };
        if context
            .parameters
            .insert(id.to_owned(), (element.scalar.clone(), index))
            .is_some()
        {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(&item_path, "id"),
                "Duplicate parameter id",
            ));
        }
    }
}

fn max_bytes(context: &mut SetCtx<'_, '_>, value: Option<&Value>, path: &str) -> u64 {
    match value {
        None => MAX_BYTES,
        Some(value) => match positive(value).filter(|number| *number <= MAX_BYTES) {
            Some(number) => number,
            None => {
                context.diags.push(Diag::new(
                    "READ_SET_BOUND",
                    path,
                    "maxBytes is 1 to 8388608",
                ));
                MAX_BYTES
            }
        },
    }
}

fn walk(
    context: &mut SetCtx<'_, '_>,
    nodes: &[Value],
    path: &str,
    parent: Option<usize>,
    depth: usize,
    prefix: &str,
) {
    let mut names = BTreeSet::new();
    for (index, node) in nodes.iter().enumerate() {
        let node_path = pointer(path, &index.to_string());
        if depth > MAX_DEPTH {
            context.diags.push(Diag::new(
                "READ_SET_BOUND",
                &node_path,
                "Depth is at most 4",
            ));
            continue;
        }
        if context.nodes.len() >= MAX_NODES {
            context.diags.push(Diag::new(
                "READ_SET_BOUND",
                &node_path,
                "At most 16 nodes per read set",
            ));
            continue;
        }
        let Some(map) = node.as_object() else {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                &node_path,
                "Expected an object",
            ));
            continue;
        };
        closed(
            map,
            &["name", "read", "bind", "fields", "page", "more", "children"],
            &node_path,
            context.diags,
        );
        let name = map.get("name").and_then(Value::as_str);
        let Some(name) = name.filter(|name| valid_name(name)) else {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(&node_path, "name"),
                "A node name matches ^[a-z][a-z0-9_]{0,62}$",
            ));
            continue;
        };
        if !names.insert(name.to_owned()) {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(&node_path, "name"),
                "A node name is unique among siblings",
            ));
            continue;
        }
        let Some(index_in_plan) = read_node(context, map, name, &node_path, parent, prefix) else {
            continue;
        };
        if let Some(children) = map.get("children") {
            match children.as_array() {
                Some(children) if !children.is_empty() => {
                    let child_prefix = context.nodes[index_in_plan].path.clone();
                    walk(
                        context,
                        children,
                        &pointer(&node_path, "children"),
                        Some(index_in_plan),
                        depth + 1,
                        &child_prefix,
                    );
                }
                _ => context.diags.push(Diag::new(
                    "READ_SET_SHAPE",
                    pointer(&node_path, "children"),
                    "children is a nonempty array",
                )),
            }
        }
    }
}

fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

fn read_node(
    context: &mut SetCtx<'_, '_>,
    map: &Map<String, Value>,
    name: &str,
    node_path: &str,
    parent: Option<usize>,
    prefix: &str,
) -> Option<usize> {
    let read_id = map.get("read").and_then(Value::as_str);
    let command = read_id.and_then(|id| context.module.commands.get(id).copied());
    let Some((command_index, command)) = command else {
        context.diags.push(Diag::new(
            "READ_SET_REFERENCE",
            pointer(node_path, "read"),
            "The read is not a declared read of this module",
        ));
        return None;
    };
    let command_base = format!("{}/commands/{command_index}", context.tables_base);
    if context.table_errors.iter().any(|error| {
        error == &command_base
            || error
                .strip_prefix(&command_base)
                .is_some_and(|rest| rest.starts_with('/'))
    }) {
        context.diags.push(Diag::new(
            "READ_SET_REFERENCE",
            pointer(node_path, "read"),
            "The read is not admitted by umf.tables",
        ));
        return None;
    }
    let body = command.get("body").unwrap_or(&Value::Null);
    let result = text(body, "result").unwrap_or_default();
    let kind = match result {
        "page" => Some(ResultKind::Page),
        "many" => Some(ResultKind::Many),
        "one" => Some(ResultKind::One),
        "optional" => Some(ResultKind::Optional),
        _ => None,
    };
    let admitted = text(command, "version") == Some("umf.table-operation/0.1")
        && text(body, "kind") == Some("read")
        && text(command, "replay") == Some("none")
        && command
            .get("batch")
            .is_none_or(|batch| batch == &Value::Bool(false));
    let (true, Some(kind)) = (admitted, kind) else {
        context.diags.push(Diag::new(
            "READ_SET_REFERENCE",
            pointer(node_path, "read"),
            "The read must be a non-replayed row read, not a write, count or batch",
        ));
        return None;
    };
    let max_rows = body.get("maxRows").and_then(Value::as_u64).unwrap_or(0);
    let read_fields: Vec<(String, String)> = body
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(reference)
        .collect();
    let mut key_refs: Vec<(String, String)> = Vec::new();
    let mut order_refs: Vec<(String, String)> = Vec::new();
    if kind == ResultKind::Page {
        match cursor_key(context.module, body) {
            Some(keys) => key_refs = keys,
            None => {
                context.diags.push(Diag::new(
                    "READ_SET_REFERENCE",
                    pointer(node_path, "read"),
                    "The page read's cursorKey does not resolve to a Key",
                ));
                return None;
            }
        }
        order_refs = body
            .get("orderBy")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("field").and_then(reference))
            .collect();
    }
    let mut returned: Vec<(String, String)> = Vec::new();
    match map.get("fields") {
        None => returned = read_fields.clone(),
        Some(value) => {
            match value.as_array().filter(|items| !items.is_empty()) {
                None => context.diags.push(Diag::new(
                    "READ_SET_SHAPE",
                    pointer(node_path, "fields"),
                    "fields is a nonempty array",
                )),
                Some(items) => {
                    for (index, item) in items.iter().enumerate() {
                        let item_path = pointer(&pointer(node_path, "fields"), &index.to_string());
                        match reference(item).filter(|found| read_fields.contains(found)) {
                            None => context.diags.push(Diag::new(
                                "READ_SET_REFERENCE",
                                &item_path,
                                "fields must be a subset of the read's fields",
                            )),
                            Some(found) if returned.contains(&found) => context
                                .diags
                                .push(Diag::new("READ_SET_SHAPE", &item_path, "Duplicate field")),
                            Some(found) => returned.push(found),
                        }
                    }
                }
            }
        }
    }
    let mut after_refs: Vec<(String, String)> = Vec::new();
    for found in order_refs.iter().chain(&key_refs) {
        if !after_refs.contains(found) {
            after_refs.push(found.clone());
        }
        if !returned.contains(found) {
            returned.push(found.clone());
        }
    }
    let mut fields = Vec::new();
    let mut seen_names = BTreeSet::new();
    for field in &returned {
        let Some(element) = context
            .module
            .elements
            .get(field)
            .filter(|element| element.kind == "field" && scalar_supported(&element.scalar))
        else {
            context.diags.push(Diag::new(
                "READ_SET_REFERENCE",
                pointer(node_path, "fields"),
                "A returned Field must be declared with a supported scalar type",
            ));
            continue;
        };
        if !seen_names.insert(element.name.clone()) {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(node_path, "fields"),
                "Two returned Fields have the same output name",
            ));
        }
        fields.push(FieldOut {
            name: element.name.clone(),
            scalar: element.scalar.clone(),
            nullable: element.nullable,
        });
    }
    if let Some(parent_index) = parent {
        let collides = context.nodes[parent_index]
            .fields
            .iter()
            .any(|field| field.name == name);
        if collides {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(node_path, "name"),
                "A node name equals a field name its parent returns",
            ));
        }
    }
    let page = map.get("page").and_then(positive);
    let page_ok = page.is_some_and(|page| page <= max_rows && (kind.is_collection() || page == 1));
    if !page_ok {
        context.diags.push(Diag::new(
            "READ_SET_BOUND",
            pointer(node_path, "page"),
            "page is 1 to the read's maxRows, and 1 for one and optional reads",
        ));
    }
    let page = if page_ok { page.unwrap_or(1) } else { 1 };
    let cursor = match map.get("more").map(|more| more.as_str()) {
        None => kind.is_collection(),
        Some(Some("cursor")) => true,
        Some(Some("omit")) => false,
        Some(_) => {
            context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(node_path, "more"),
                "more is cursor or omit",
            ));
            false
        }
    };
    if !kind.is_collection() && map.contains_key("more") {
        context.diags.push(Diag::new(
            "READ_SET_SHAPE",
            pointer(node_path, "more"),
            "more is meaningful only for page and many reads",
        ));
    }
    if kind == ResultKind::Many && cursor {
        context.diags.push(Diag::new(
            "READ_SET_SHAPE",
            pointer(node_path, "more"),
            "A many read has no cursor key; declare more as omit",
        ));
    }
    let after = if kind == ResultKind::Page {
        after_refs
            .iter()
            .filter_map(|found| context.module.elements.get(found).map(|e| e.name.clone()))
            .collect()
    } else {
        Vec::new()
    };
    let binds = binds(context, map.get("bind"), node_path, command, parent);
    let path = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    let product = match parent {
        None => page,
        Some(parent_index) => context.page_products[parent_index].saturating_mul(page),
    };
    let plan_index = context.nodes.len();
    context.page_products.push(product);
    context.nodes.push(Node {
        path,
        name: name.to_owned(),
        parent,
        read: read_id.unwrap_or_default().to_owned(),
        result: kind,
        page,
        cursor,
        fields,
        after,
        returned,
        binds,
        children: Vec::new(),
    });
    if let Some(parent_index) = parent {
        context.nodes[parent_index].children.push(plan_index);
    }
    Some(plan_index)
}

fn cursor_key(module: &ModuleCtx<'_>, body: &Value) -> Option<Vec<(String, String)>> {
    let table = module.tables.get(text(body, "table")?)?;
    let record = module.records.get(&reference(table.get("record")?)?)?;
    let key_id = text(body, "cursorKey")?;
    let key = record
        .get("keys")?
        .as_array()?
        .iter()
        .find(|key| text(key, "id") == Some(key_id))?;
    key.get("fields")?
        .as_array()?
        .iter()
        .map(reference)
        .collect()
}

fn binds(
    context: &mut SetCtx<'_, '_>,
    value: Option<&Value>,
    node_path: &str,
    command: &Value,
    parent: Option<usize>,
) -> BTreeMap<String, Bind> {
    let path = pointer(node_path, "bind");
    let mut out = BTreeMap::new();
    let Some(map) = value.and_then(Value::as_object) else {
        context
            .diags
            .push(Diag::new("READ_SET_BIND", &path, "bind is an object"));
        return out;
    };
    let declared: BTreeMap<String, (String, String)> = command
        .get("parameters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|parameter| {
            Some((
                text(parameter, "id")?.to_owned(),
                reference(parameter.get("field")?)?,
            ))
        })
        .collect();
    for key in map.keys() {
        if !declared.contains_key(key) {
            context.diags.push(Diag::new(
                "READ_SET_BIND",
                pointer(&path, key),
                "A bind names a parameter the read does not declare",
            ));
        }
    }
    for (parameter, field) in &declared {
        let Some(bind) = map.get(parameter) else {
            context.diags.push(Diag::new(
                "READ_SET_BIND",
                &path,
                format!("Parameter {parameter} is not bound"),
            ));
            continue;
        };
        let bind_path = pointer(&path, parameter);
        let Some(target) = context
            .module
            .elements
            .get(field)
            .filter(|element| scalar_supported(&element.scalar))
        else {
            context.diags.push(Diag::new(
                "READ_SET_REFERENCE",
                &bind_path,
                "The read's parameter domain is not a supported Field",
            ));
            continue;
        };
        let Some(entry) = bind.as_object().filter(|entry| entry.len() == 1) else {
            context.diags.push(Diag::new(
                "READ_SET_BIND",
                &bind_path,
                "A bind has exactly one of parent, input or literal",
            ));
            continue;
        };
        let (kind, source) = entry.iter().next().unwrap();
        match kind.as_str() {
            "parent" => {
                let Some(parent_index) = parent else {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        pointer(&bind_path, "parent"),
                        "parent binds are for child nodes only",
                    ));
                    continue;
                };
                let found = reference(source)
                    .filter(|found| context.nodes[parent_index].returned.contains(found))
                    .and_then(|found| context.module.elements.get(&found));
                let Some(element) = found else {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        pointer(&bind_path, "parent"),
                        "The parent node does not return this Field",
                    ));
                    continue;
                };
                if element.scalar != target.scalar || element.nullable {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        &bind_path,
                        "The parent Field's domain or availability does not match the parameter",
                    ));
                    continue;
                }
                out.insert(parameter.clone(), Bind::Parent(element.name.clone()));
            }
            "input" => {
                let Some(name) = source.as_str() else {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        &bind_path,
                        "input names a parameter",
                    ));
                    continue;
                };
                let Some((scalar, _)) = context.parameters.get(name) else {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        pointer(&bind_path, "input"),
                        "The read set declares no such parameter",
                    ));
                    continue;
                };
                if *scalar != target.scalar {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        &bind_path,
                        "The input's domain does not match the parameter",
                    ));
                    continue;
                }
                context.used.insert(name.to_owned());
                out.insert(parameter.clone(), Bind::Input(name.to_owned()));
            }
            "literal" => {
                if !literal_matches(&target.scalar, source) {
                    context.diags.push(Diag::new(
                        "READ_SET_BIND",
                        pointer(&bind_path, "literal"),
                        "The literal's carrier does not match the parameter's domain",
                    ));
                    continue;
                }
                out.insert(parameter.clone(), Bind::Literal);
            }
            _ => context.diags.push(Diag::new(
                "READ_SET_SHAPE",
                pointer(&bind_path, kind),
                "A bind has exactly one of parent, input or literal",
            )),
        }
    }
    out
}

pub fn validate_inputs(plan: &Plan, inputs: &Value) -> Vec<Diag> {
    let mut diags = Vec::new();
    let Some(map) = inputs.as_object() else {
        diags.push(Diag::new("INVALID", "/inputs", "inputs is an object"));
        return diags;
    };
    for key in map.keys() {
        if !plan.parameters.iter().any(|parameter| &parameter.id == key) {
            diags.push(Diag::new(
                "INVALID",
                pointer("/inputs", key),
                "The read set declares no such parameter",
            ));
        }
    }
    for parameter in &plan.parameters {
        let path = pointer("/inputs", &parameter.id);
        match map.get(&parameter.id) {
            None => diags.push(Diag::new("INVALID", path, "A required input is missing")),
            Some(Value::Null) => {
                diags.push(Diag::new("INVALID", path, "A required input is not null"))
            }
            Some(value) if !literal_matches(&parameter.scalar, value) => diags.push(Diag::new(
                "INVALID",
                path,
                "The input is not an exact carrier of the parameter's domain",
            )),
            Some(_) => {}
        }
    }
    diags
}
