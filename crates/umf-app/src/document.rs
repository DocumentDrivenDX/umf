// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.validate`: the checks of CONTRACT-092 on an app document, with the `umf.app` 0.2.0 schema of
//! `spec/extensions/app` and the expression validation of CONTRACT-091.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as Json;

pub(crate) mod derive;
pub(crate) mod preview;

use crate::tree::{Lit, Node, Parser};
use crate::{rule_tree, Diag};

const SCHEMA: &str = include_str!("../../../spec/extensions/app/schema.json");
const PACKAGE_VERSION: &str = "0.2.0";
const OLD_VERSION: &str = "0.1.0";
const APP: &str = "/extensions/umf.app";
static VALIDATOR: std::sync::OnceLock<Option<jsonschema::Validator>> = std::sync::OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: String,
    pub path: String,
    pub severity: &'static str,
    pub message: String,
}

impl Finding {
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "code": self.code,
            "path": self.path,
            "severity": self.severity,
            "message": self.message,
        })
    }
}

struct Sink(Vec<Finding>);

impl Sink {
    fn add(&mut self, severity: &'static str, code: &str, path: &str, message: &str) {
        self.0.push(Finding {
            code: code.into(),
            path: path.into(),
            severity,
            message: message.into(),
        });
    }

    fn error(&mut self, code: &str, path: &str, message: &str) {
        self.add("error", code, path, message);
    }

    fn warning(&mut self, code: &str, path: &str, message: &str) {
        self.add("warning", code, path, message);
    }

    fn diags(&mut self, diags: Vec<Diag>) {
        for diag in diags {
            self.error(&diag.code, &diag.path, &diag.message);
        }
    }
}

struct Record {
    key_fields: Vec<String>,
    members: BTreeSet<String>,
    names: BTreeMap<String, String>,
    path: String,
}

struct Relationship {
    id: String,
    name: String,
    source: String,
    target: String,
    path: String,
}

#[derive(Default)]
struct Model {
    records: BTreeMap<String, Record>,
    relationships: Vec<Relationship>,
}

fn element_of(reference: &Json) -> Option<&str> {
    reference.get("element").and_then(Json::as_str)
}

fn array<'a>(json: &'a Json, name: &str) -> &'a [Json] {
    json.get(name)
        .and_then(Json::as_array)
        .map_or(&[], Vec::as_slice)
}

fn text<'a>(json: &'a Json, name: &str) -> &'a str {
    json.get(name).and_then(Json::as_str).unwrap_or_default()
}

fn model(doc: &Json) -> Model {
    let mut model = Model::default();
    for (m, module) in array(doc, "modules").iter().enumerate() {
        let elements = array(module, "elements");
        let fields: BTreeMap<&str, &Json> = elements
            .iter()
            .filter(|element| text(element, "kind") == "field")
            .map(|element| (text(element, "id"), element))
            .collect();
        for (e, element) in elements.iter().enumerate() {
            if text(element, "kind") != "record" {
                continue;
            }
            let keys = array(element, "keys");
            let key = keys
                .iter()
                .find(|key| key.get("primary").and_then(Json::as_bool) == Some(true))
                .or_else(|| keys.first());
            let members: BTreeSet<String> = array(element, "members")
                .iter()
                .filter_map(|member| element_of(member).map(str::to_string))
                .collect();
            let names = members
                .iter()
                .filter_map(|id| {
                    Some((
                        text(fields.get(id.as_str())?, "name").to_string(),
                        id.clone(),
                    ))
                })
                .collect();
            model.records.insert(
                text(element, "id").to_string(),
                Record {
                    key_fields: key.map_or_else(Vec::new, |key| {
                        array(key, "fields")
                            .iter()
                            .filter_map(|f| element_of(f).map(str::to_string))
                            .collect()
                    }),
                    members,
                    names,
                    path: format!("/modules/{m}/elements/{e}"),
                },
            );
        }
        for (r, relationship) in array(module, "relationships").iter().enumerate() {
            let end = |name: &str| {
                array(relationship, name)
                    .first()
                    .and_then(element_of)
                    .unwrap_or_default()
                    .to_string()
            };
            model.relationships.push(Relationship {
                id: text(relationship, "id").to_string(),
                name: text(relationship, "name").to_string(),
                source: end("source"),
                target: end("target"),
                path: format!("/modules/{m}/relationships/{r}"),
            });
        }
    }
    model
}

#[derive(Clone, Default)]
struct Env {
    row: Option<String>,
    item: Option<String>,
    outer: Option<String>,
    params: BTreeMap<String, String>,
}

struct Derived {
    record: String,
    id: String,
}

struct Lowering<'a> {
    model: &'a Model,
    derived: &'a BTreeMap<(String, String), usize>,
    nodes: &'a BTreeMap<usize, Node>,
    params: &'a BTreeMap<String, String>,
}

impl Lowering<'_> {
    fn lowers(&self, node: &Node, row: Option<&str>, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        match node {
            Node::Lit { .. } => true,
            Node::List { items, .. } => items.iter().all(|item| self.lowers(item, row, depth)),
            Node::Op { name, args, .. } => match name.as_str() {
                "var" => {
                    args.len() == 1
                        && self.var(args[0].literal_text().unwrap_or_default(), row, depth)
                }
                "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                    let counted = |side: &Node| {
                        let (resolved, at) = self.resolve(side, row);
                        matches!(&resolved, Node::Op { name, .. } if name == "count")
                            .then_some((resolved, at))
                    };
                    let literal = |side: &Node| matches!(side, Node::Lit { .. });
                    match (counted(&args[0]), counted(&args[1])) {
                        (Some((count, at)), None) => {
                            literal(&args[1]) && self.existential(&count, at.as_deref(), depth)
                        }
                        (None, Some((count, at))) => {
                            literal(&args[0]) && self.existential(&count, at.as_deref(), depth)
                        }
                        _ => args.iter().all(|arg| self.lowers(arg, row, depth)),
                    }
                }
                "and" | "or" | "not" => args.iter().all(|arg| self.lowers(arg, row, depth)),
                "in" => {
                    matches!(&args[1], Node::List { items, .. } if items.iter().all(|i| matches!(i, Node::Lit { .. })))
                        && self.lowers(&args[0], row, depth)
                }
                "present" => {
                    matches!(&args[0], Node::Op { name, .. } if name == "var")
                        && self.lowers(&args[0], row, depth)
                }
                "some" => self.existential(node, row, depth),
                _ => false,
            },
        }
    }

    fn resolve(&self, node: &Node, row: Option<&str>) -> (Node, Option<String>) {
        let mut current = node.clone();
        let mut at = row.map(str::to_string);
        for _ in 0..16 {
            let Node::Op { name, args, .. } = &current else {
                break;
            };
            if name != "var" || args.len() != 1 {
                break;
            }
            let parts: Vec<&str> = args[0]
                .literal_text()
                .unwrap_or_default()
                .split('.')
                .collect();
            let target = match (parts[0], parts.len()) {
                ("row" | "item", 2) => at.clone().map(|record| (record, parts[1])),
                ("params", 3) => self
                    .params
                    .get(parts[1])
                    .map(|record| (record.clone(), parts[2])),
                _ => None,
            };
            let Some((record, field)) = target else { break };
            let Some(inlined) = self
                .derived
                .get(&(record.clone(), field.to_string()))
                .and_then(|i| self.nodes.get(i))
            else {
                break;
            };
            current = inlined.clone();
            at = Some(record);
        }
        (current, at)
    }

    fn existential(&self, node: &Node, row: Option<&str>, depth: usize) -> bool {
        let Node::Op { name, args, .. } = node else {
            return false;
        };
        let Some(Node::Op {
            name: list,
            args: list_args,
            ..
        }) = args.first()
        else {
            return false;
        };
        if list != "related" || list_args.len() != 1 {
            return false;
        }
        let Some(from) = row else { return false };
        let Some(relationship) = list_args[0].literal_text().and_then(|wanted| {
            self.model
                .relationships
                .iter()
                .find(|rel| rel.id == wanted || rel.name == wanted)
        }) else {
            return false;
        };
        let other = if relationship.source == from {
            &relationship.target
        } else {
            &relationship.source
        };
        match args.get(1) {
            Some(condition) => self.lowers(condition, Some(other), depth + 1),
            None => name == "count",
        }
    }

    fn var(&self, path: &str, row: Option<&str>, depth: usize) -> bool {
        let parts: Vec<&str> = path.split('.').collect();
        match (parts[0], parts.len()) {
            ("user", 2) => matches!(parts[1], "key" | "roles"),
            ("params", 2 | 4) => true,
            ("params", 3) => {
                let Some(record) = self.params.get(parts[1]) else {
                    return true;
                };
                let key = (record.clone(), parts[2].to_string());
                match self
                    .derived
                    .get(&key)
                    .and_then(|index| self.nodes.get(index))
                {
                    Some(inlined) => self.lowers(inlined, Some(record), depth + 1),
                    None => true,
                }
            }
            ("row" | "item", 2) => {
                let Some(record) = row.and_then(|record| self.model.records.get(record)) else {
                    return false;
                };
                if record.names.contains_key(parts[1]) {
                    return true;
                }
                let key = (row.unwrap_or_default().to_string(), parts[1].to_string());
                match self
                    .derived
                    .get(&key)
                    .and_then(|index| self.nodes.get(index))
                {
                    Some(inlined) => self.lowers(inlined, row, depth + 1),
                    None => false,
                }
            }
            _ => false,
        }
    }
}

struct Walk<'a> {
    model: &'a Model,
    derived: &'a BTreeMap<(String, String), usize>,
    reads: BTreeSet<usize>,
    reads_rows: bool,
}

impl Walk<'_> {
    fn relationship_end(&self, name: &str, from: &str) -> Option<String> {
        let found = self
            .model
            .relationships
            .iter()
            .find(|rel| rel.id == name || rel.name == name)?;
        Some(if found.source == from {
            found.target.clone()
        } else {
            found.source.clone()
        })
    }

    fn list_record(&self, node: &Node, env: &Env) -> Option<String> {
        let Node::Op { name, args, .. } = node else {
            return None;
        };
        match name.as_str() {
            "rows" => args[0]
                .literal_text()
                .filter(|record| self.model.records.contains_key(*record))
                .map(str::to_string),
            "related" => self.relationship_end(args[0].literal_text()?, env.row.as_deref()?),
            "filter" | "distinct" => self.list_record(&args[0], env),
            _ => None,
        }
    }

    fn read(&mut self, record: Option<&String>, name: Option<&str>) {
        if let (Some(record), Some(name)) = (record, name) {
            if let Some(index) = self.derived.get(&(record.clone(), name.to_string())) {
                self.reads.insert(*index);
            }
        }
    }

    fn walk(&mut self, node: &Node, env: &Env) {
        match node {
            Node::Lit { .. } => {}
            Node::List { items, .. } => items.iter().for_each(|item| self.walk(item, env)),
            Node::Op { name, args, .. } => self.walk_op(name, args, env),
        }
    }

    fn inner(&self, record: Option<String>, env: &Env) -> Env {
        Env {
            row: record.clone(),
            item: record,
            outer: env.row.clone(),
            params: env.params.clone(),
        }
    }

    fn walk_op(&mut self, name: &str, args: &[Node], env: &Env) {
        match name {
            "var" => {
                if let Some(path) = args[0].literal_text() {
                    let parts: Vec<&str> = path.split('.').collect();
                    match parts[0] {
                        "row" => self.read(env.row.as_ref(), parts.get(1).copied()),
                        "item" => self.read(env.item.as_ref(), parts.get(1).copied()),
                        "outer" => self.read(env.outer.as_ref(), parts.get(1).copied()),
                        "params" => {
                            let record = parts.get(1).and_then(|param| env.params.get(*param));
                            self.read(record, parts.get(2).copied());
                        }
                        _ => {}
                    }
                }
                args[1..].iter().for_each(|arg| self.walk(arg, env));
            }
            "rows" | "related" => {
                self.reads_rows = true;
                let record = self.list_record(
                    &Node::Op {
                        name: name.into(),
                        args: args.to_vec(),
                        path: String::new(),
                    },
                    env,
                );
                if let Some(filter) = args.get(1) {
                    let inner = self.inner(record, env);
                    self.walk(filter, &inner);
                }
            }
            "filter" | "map" | "some" | "all" | "count" => {
                self.walk(&args[0], env);
                if let Some(inner_tree) = args.get(1) {
                    let inner = self.inner(self.list_record(&args[0], env), env);
                    self.walk(inner_tree, &inner);
                }
            }
            "sum" | "min" | "max" => {
                self.walk(&args[0], env);
                let record = self.list_record(&args[0], env);
                match args.get(1) {
                    Some(Node::Lit {
                        value: Lit::Text(path),
                        ..
                    }) => {
                        self.read(record.as_ref(), path.split('.').next());
                    }
                    Some(tree) => {
                        let inner = self.inner(record, env);
                        self.walk(tree, &inner);
                    }
                    None => {}
                }
            }
            _ => args.iter().for_each(|arg| self.walk(arg, env)),
        }
    }
}

fn parse_rule(rule: &Json, path: &str, roots: &[&str], sink: &mut Sink) -> Option<Node> {
    let tree = match rule_tree(rule, path) {
        Ok(tree) => tree,
        Err(diags) => {
            sink.diags(diags);
            return None;
        }
    };
    let roots: BTreeSet<String> = roots.iter().map(|root| root.to_string()).collect();
    match Parser::parse(&tree, &roots) {
        Ok(node) => Some(node),
        Err(diags) => {
            let base = format!("{path}/expression");
            for diag in diags {
                sink.error(&diag.code, &format!("{base}{}", diag.path), &diag.message);
            }
            None
        }
    }
}

fn shape(payload: &Json, version: &str, sink: &mut Sink) -> bool {
    let Some(compiled) = VALIDATOR
        .get_or_init(|| {
            let schema: Json = serde_json::from_str(SCHEMA).ok()?;
            jsonschema::validator_for(&schema).ok()
        })
        .as_ref()
    else {
        sink.error("APP_SHAPE", APP, "The umf.app schema did not compile");
        return false;
    };
    let mut payload = payload.clone();
    if version == OLD_VERSION {
        relax_rule_versions(&mut payload);
    }
    let mut ok = true;
    for error in compiled.iter_errors(&payload) {
        ok = false;
        sink.error(
            "APP_SHAPE",
            &format!("{APP}{}", error.instance_path),
            &error.to_string(),
        );
    }
    ok
}

fn relax_rule_versions(json: &mut Json) {
    match json {
        Json::Object(members) => {
            if members.get("language").and_then(Json::as_str) == Some("umf.app.expr") {
                members.insert("version".into(), "2".into());
            }
            members.values_mut().for_each(relax_rule_versions);
        }
        Json::Array(items) => items.iter_mut().for_each(relax_rule_versions),
        _ => {}
    }
}

fn unique<'a>(items: impl Iterator<Item = (String, &'a str)>, sink: &mut Sink) {
    let mut seen = BTreeSet::new();
    for (path, id) in items {
        if !seen.insert(id) {
            sink.error("APP_DUPLICATE_ID", &path, "The id is used twice");
        }
    }
}

pub fn validate(doc: &Json) -> Vec<Finding> {
    let mut sink = Sink(Vec::new());
    run(doc, &mut sink);
    sink.0
        .sort_by(|a, b| (&a.path, &a.code, &a.message).cmp(&(&b.path, &b.code, &b.message)));
    sink.0
}

fn run(doc: &Json, sink: &mut Sink) {
    let Some(payload) = doc
        .get("extensions")
        .and_then(|extensions| extensions.get("umf.app"))
    else {
        sink.error("APP_SHAPE", APP, "The document has no umf.app extension");
        return;
    };
    let version = doc
        .get("vocabularies")
        .and_then(|vocabularies| vocabularies.get("umf.app"))
        .and_then(|vocabulary| vocabulary.get("version"))
        .and_then(Json::as_str)
        .unwrap_or_default();
    if version != PACKAGE_VERSION {
        sink.error(
            "APP_VERSION",
            "/vocabularies/umf.app/version",
            &format!(
                "umf.app {version:?} is not interpreted; this version reads {PACKAGE_VERSION}"
            ),
        );
        if version != OLD_VERSION {
            return;
        }
    }
    if !shape(payload, version, sink) || version != PACKAGE_VERSION {
        return;
    }
    semantics(doc, payload, sink);
}

fn semantics(doc: &Json, payload: &Json, sink: &mut Sink) {
    let model = model(doc);
    let roles: BTreeSet<&str> = array(payload, "roles")
        .iter()
        .map(|role| text(role, "id"))
        .collect();
    let record_ref = |reference: &Json, path: &str, sink: &mut Sink| -> Option<String> {
        let element = element_of(reference).unwrap_or_default();
        if model.records.contains_key(element) {
            Some(element.to_string())
        } else {
            sink.error(
                "APP_REF",
                path,
                "The reference names no record of the document",
            );
            None
        }
    };
    let known_role = |role: &str, path: String, sink: &mut Sink| {
        if !roles.contains(role) {
            sink.error(
                "APP_ROLE_UNKNOWN",
                &path,
                "The role is not one of the app's roles",
            );
        }
    };

    unique(
        array(payload, "roles")
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("{APP}/roles/{i}/id"), text(r, "id"))),
        sink,
    );
    unique(
        array(payload, "derived")
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("{APP}/derived/{i}/id"), text(r, "id"))),
        sink,
    );
    unique(
        array(payload, "access")
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("{APP}/access/{i}/id"), text(r, "id"))),
        sink,
    );
    unique(
        array(payload, "checks")
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("{APP}/checks/{i}/id"), text(r, "id"))),
        sink,
    );

    for (name, record) in &model.records {
        if record.key_fields.len() > 1 {
            sink.error(
                "APP_KEY_COMPOSITE",
                &format!("{}/keys", record.path),
                &format!("The key of {name} has more than one field"),
            );
        }
    }

    for relationship in &model.relationships {
        if !model.records.contains_key(&relationship.source)
            || !model.records.contains_key(&relationship.target)
        {
            continue;
        }
        let has_key = array(payload, "foreignKeys")
            .iter()
            .any(|fk| text(fk, "relationship") == relationship.id);
        if !has_key {
            sink.error(
                "APP_FK_MISSING",
                &relationship.path,
                "The relationship has no foreignKeys entry",
            );
        }
    }
    for (i, fk) in array(payload, "foreignKeys").iter().enumerate() {
        let path = format!("{APP}/foreignKeys/{i}");
        let Some(relationship) = model
            .relationships
            .iter()
            .find(|rel| rel.id == text(fk, "relationship"))
        else {
            sink.error(
                "APP_REF",
                &format!("{path}/relationship"),
                "The relationship is not in the document",
            );
            continue;
        };
        let element = fk.get("field").and_then(element_of).unwrap_or_default();
        let member = model
            .records
            .get(&relationship.source)
            .is_some_and(|source| source.members.contains(element));
        if !member {
            sink.error(
                "APP_REF",
                &format!("{path}/field"),
                "The field is not a field of the relationship's source record",
            );
        }
    }

    if let Some(identity) = payload.get("identity") {
        record_ref(&identity["record"], &format!("{APP}/identity/record"), sink);
    }

    let mut derived = Vec::new();
    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (i, value) in array(payload, "derived").iter().enumerate() {
        let Some(record) = record_ref(&value["record"], &format!("{APP}/derived/{i}/record"), sink)
        else {
            continue;
        };
        let name = text(value, "name").to_string();
        if index.insert((record.clone(), name.clone()), i).is_some() {
            sink.error(
                "APP_DUPLICATE_ID",
                &format!("{APP}/derived/{i}/name"),
                "The record has two derived values of this name",
            );
        }
        if model.records[&record].names.contains_key(&name) {
            sink.error(
                "APP_DUPLICATE_ID",
                &format!("{APP}/derived/{i}/name"),
                "A derived value takes the name of a field of its record",
            );
        }
        derived.push((
            i,
            Derived {
                record,
                id: text(value, "id").to_string(),
            },
        ));
    }
    let derived_by_index: BTreeMap<usize, &Derived> =
        derived.iter().map(|(i, d)| (*i, d)).collect();

    let mut deps: BTreeMap<usize, (BTreeSet<usize>, bool)> = BTreeMap::new();
    let mut nodes: BTreeMap<usize, Node> = BTreeMap::new();
    for (i, d) in &derived {
        let path = format!("{APP}/derived/{i}/expression");
        let Some(node) = parse_rule(
            &array(payload, "derived")[*i]["expression"],
            &path,
            &["user", "app", "row"],
            sink,
        ) else {
            continue;
        };
        let mut walk = Walk {
            model: &model,
            derived: &index,
            reads: BTreeSet::new(),
            reads_rows: false,
        };
        let env = Env {
            row: Some(d.record.clone()),
            item: Some(d.record.clone()),
            ..Env::default()
        };
        walk.walk(&node, &env);
        deps.insert(*i, (walk.reads, walk.reads_rows));
        nodes.insert(*i, node);
    }

    for i in deps.keys() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<usize> = deps[i].0.iter().copied().collect();
        let mut cyclic = false;
        while let Some(next) = stack.pop() {
            if next == *i {
                cyclic = true;
                break;
            }
            if seen.insert(next) {
                stack.extend(
                    deps.get(&next)
                        .map(|d| d.0.iter().copied())
                        .into_iter()
                        .flatten(),
                );
            }
        }
        if cyclic {
            sink.error(
                "APP_DERIVED_CYCLE",
                &format!("{APP}/derived/{i}"),
                "The derived value reads itself through other derived values",
            );
        }
    }

    let cross_row = |start: usize| -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(next) = stack.pop() {
            if !seen.insert(next) {
                continue;
            }
            if let Some((reads, rows)) = deps.get(&next) {
                if *rows {
                    return true;
                }
                stack.extend(reads.iter().copied());
            }
        }
        false
    };
    let state_warning = |walk: &Walk,
                         node: &Node,
                         row: Option<&str>,
                         params: &BTreeMap<String, String>,
                         path: &str,
                         what: &str,
                         sink: &mut Sink| {
        let lowering = Lowering {
            model: &model,
            derived: &index,
            nodes: &nodes,
            params,
        };
        if lowering.lowers(node, row, 0) {
            return;
        }
        for read in &walk.reads {
            if cross_row(*read) {
                let d = derived_by_index[read];
                sink.warning(
                    "APP_STATE_DERIVED_READ",
                    path,
                    &format!(
                        "{what} reads the derived value {} of {}, which reads other rows and does not lower; store that state in a field written by the actions (CONTRACT-092, State that actions store)",
                        d.id, d.record
                    ),
                );
            }
        }
    };

    for (i, rule) in array(payload, "access").iter().enumerate() {
        let path = format!("{APP}/access/{i}");
        let record = record_ref(&rule["record"], &format!("{path}/record"), sink);
        for (r, role) in array(rule, "roles").iter().enumerate() {
            known_role(
                role.as_str().unwrap_or_default(),
                format!("{path}/roles/{r}"),
                sink,
            );
        }
        if let (Some(when), Some(record)) = (rule.get("when"), record) {
            if let Some(node) = parse_rule(when, &format!("{path}/when"), &["user", "row"], sink) {
                let mut walk = Walk {
                    model: &model,
                    derived: &index,
                    reads: BTreeSet::new(),
                    reads_rows: false,
                };
                walk.walk(
                    &node,
                    &Env {
                        row: Some(record.clone()),
                        item: Some(record.clone()),
                        ..Env::default()
                    },
                );
                state_warning(
                    &walk,
                    &node,
                    Some(record.as_str()),
                    &BTreeMap::new(),
                    &format!("{path}/when"),
                    &format!("The access rule {}", text(rule, "id")),
                    sink,
                );
            }
        }
    }

    let identities: BTreeSet<&str> = array(&payload["samples"], "identities")
        .iter()
        .map(|identity| text(identity, "id"))
        .collect();
    for (i, identity) in array(&payload["samples"], "identities").iter().enumerate() {
        for (r, role) in array(identity, "roles").iter().enumerate() {
            known_role(
                role.as_str().unwrap_or_default(),
                format!("{APP}/samples/identities/{i}/roles/{r}"),
                sink,
            );
        }
    }
    for (i, records) in array(&payload["samples"], "records").iter().enumerate() {
        record_ref(
            &records["record"],
            &format!("{APP}/samples/records/{i}/record"),
            sink,
        );
    }

    let mut action_ids = BTreeSet::new();
    for (m, module) in array(doc, "modules").iter().enumerate() {
        let actions = module
            .pointer("/extensions/umf.actions")
            .map_or(&[][..], |actions| array(actions, "actions"));
        for (a, action) in actions.iter().enumerate() {
            let path = format!("/modules/{m}/extensions/umf.actions/actions/{a}");
            action_ids.insert(text(action, "id").to_string());
            let params: BTreeMap<String, String> = array(action, "parameters")
                .iter()
                .filter(|param| text(param, "kind") == "entity")
                .filter_map(|param| {
                    Some((
                        text(param, "id").to_string(),
                        element_of(param.get("target")?)?.to_string(),
                    ))
                })
                .collect();
            for (r, role) in array(&action["authorization"], "roles").iter().enumerate() {
                known_role(
                    role.as_str().unwrap_or_default(),
                    format!("{path}/authorization/roles/{r}"),
                    sink,
                );
            }
            for (p, precondition) in array(action, "preconditions").iter().enumerate() {
                let rule_path = format!("{path}/preconditions/{p}/rule");
                if let Some(node) =
                    parse_rule(&precondition["rule"], &rule_path, &["user", "params"], sink)
                {
                    let mut walk = Walk {
                        model: &model,
                        derived: &index,
                        reads: BTreeSet::new(),
                        reads_rows: false,
                    };
                    walk.walk(
                        &node,
                        &Env {
                            params: params.clone(),
                            ..Env::default()
                        },
                    );
                    state_warning(
                        &walk,
                        &node,
                        None,
                        &params,
                        &rule_path,
                        &format!("The precondition {}", text(precondition, "id")),
                        sink,
                    );
                }
            }
        }
    }

    for (c, check) in array(payload, "checks").iter().enumerate() {
        for (s, step) in array(check, "steps").iter().enumerate() {
            let path = format!("{APP}/checks/{c}/steps/{s}");
            if !identities.contains(text(step, "as")) {
                sink.error(
                    "APP_REF",
                    &format!("{path}/as"),
                    "The step runs as no sample identity",
                );
            }
            if let Some(action) = step.get("action").and_then(Json::as_str) {
                if !action_ids.contains(action) {
                    sink.error(
                        "APP_REF",
                        &format!("{path}/action"),
                        "The step runs no action of the document",
                    );
                }
            }
            if let Some(rule) = step.get("assert") {
                parse_rule(rule, &format!("{path}/assert"), &["user", "app"], sink);
            }
            if let Some(Json::Object(binds)) = step.get("bind") {
                for (name, rule) in binds {
                    parse_rule(
                        rule,
                        &format!("{path}/bind/{}", name.replace('~', "~0").replace('/', "~1")),
                        &["user", "app"],
                        sink,
                    );
                }
            }
        }
    }

    for (name, constructs) in [
        ("sources", "A source"),
        ("schedules", "A schedule"),
        ("channels", "A channel"),
        ("actionSteps", "Action steps"),
    ] {
        for i in 0..array(payload, name).len() {
            sink.warning(
                "APP_NOT_LOWERED",
                &format!("{APP}/{name}/{i}"),
                &format!("{constructs} is not interpreted by UMF in this version"),
            );
        }
    }
}
