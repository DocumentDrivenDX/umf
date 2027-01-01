// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value as Json};

use super::Model;
use crate::tree::{Lit, Node};

type Res<T> = Result<T, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Access,
    Precondition,
    Action,
}

/// One to-one hop of `params.<entity>.<relationship>.<field>` through a foreign key.
#[derive(Clone)]
pub(super) struct Hop {
    pub fk: String,
    pub target: String,
    pub key: String,
}

/// What a lowered action knows beyond the model: its value parameters and the foreign key
/// field (by name) of each relationship.
pub(super) struct ActionScope {
    pub values: BTreeSet<String>,
    pub foreign_keys: BTreeMap<String, String>,
}

#[derive(Clone)]
pub(super) enum Expr {
    Field {
        record: String,
        name: String,
    },
    Opaque,
    UserKey,
    Lit(Lit),
    Cmp(String, Box<Expr>, Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    In(Box<Expr>, Vec<Lit>),
    Present(Box<Expr>),
    Input(String),
    Entity {
        param: String,
        name: String,
    },
    Related {
        param: String,
        hops: Vec<Hop>,
        name: String,
    },
}

#[derive(Clone)]
pub(super) enum Rule {
    Allow,
    Deny,
    Where(Expr),
    Owner {
        record: String,
        field: String,
    },
    Role(String),
    Via {
        relationship: String,
        forward: bool,
        inner: Box<Rule>,
    },
    All(Vec<Rule>),
    Any(Vec<Rule>),
}

pub(super) struct Lowering<'a> {
    pub model: &'a Model,
    pub derived: &'a BTreeMap<(String, String), usize>,
    pub nodes: &'a BTreeMap<usize, Node>,
    pub params: &'a BTreeMap<String, String>,
    pub target: Target,
    pub action: Option<&'a ActionScope>,
}

fn text_of(node: &Node) -> Option<&str> {
    node.literal_text()
}

fn is_var(node: &Node, path: &str) -> bool {
    matches!(node, Node::Op { name, args, .. } if name == "var" && args.len() == 1 && text_of(&args[0]) == Some(path))
}

impl Lowering<'_> {
    pub fn lowers(&self, node: &Node, row: Option<&str>) -> bool {
        self.rule(node, row, 0).is_ok()
    }

    pub fn lower(&self, node: &Node, row: Option<&str>) -> Res<Rule> {
        self.rule(node, row, 0)
    }

    fn rule(&self, node: &Node, row: Option<&str>, depth: usize) -> Res<Rule> {
        if depth > 16 {
            return Err("The rule nests derived values or relationships too deeply".into());
        }
        match node {
            Node::Lit {
                value: Lit::Bool(flag),
                ..
            } => Ok(if *flag { Rule::Allow } else { Rule::Deny }),
            Node::Lit { .. } | Node::List { .. } => {
                Err("A condition is a boolean, not a value list".into())
            }
            Node::Op { name, args, .. } => match name.as_str() {
                "and" | "or" => {
                    let rules: Vec<Rule> = args
                        .iter()
                        .map(|arg| self.rule(arg, row, depth))
                        .collect::<Res<_>>()?;
                    let exprs: Option<Vec<Expr>> = rules
                        .iter()
                        .map(|rule| match rule {
                            Rule::Where(expr) => Some(expr.clone()),
                            _ => None,
                        })
                        .collect();
                    Ok(match (exprs, name.as_str()) {
                        (Some(exprs), "and") => Rule::Where(Expr::And(exprs)),
                        (Some(exprs), _) => Rule::Where(Expr::Or(exprs)),
                        (None, "and") => Rule::All(rules),
                        (None, _) => Rule::Any(rules),
                    })
                }
                "not" => match self.rule(&args[0], row, depth)? {
                    Rule::Where(expr) => Ok(Rule::Where(Expr::Not(Box::new(expr)))),
                    Rule::Allow => Ok(Rule::Deny),
                    Rule::Deny => Ok(Rule::Allow),
                    _ if self.target == Target::Precondition => Ok(Rule::Allow),
                    _ => Err(
                        "A row rule has no negation of a role, an owner or a relationship test"
                            .into(),
                    ),
                },
                "==" | "!=" | "<" | "<=" | ">" | ">=" => self.comparison(name, args, row, depth),
                "in" => self.membership(args, row, depth),
                "present" => {
                    if !matches!(&args[0], Node::Op { name, .. } if name == "var") {
                        return Err("present takes a field".into());
                    }
                    Ok(Rule::Where(Expr::Present(Box::new(
                        self.operand(&args[0], row, depth)?,
                    ))))
                }
                "some" if self.target == Target::Action => {
                    Err("An aggregate over rows is not lowered yet (C4)".into())
                }
                "some" => self.existential(node, row, depth),
                "var" => {
                    let (resolved, at) = self.resolve(node, row);
                    if self.target != Target::Action && !is_same(&resolved, node) {
                        return self.rule(&resolved, at.as_deref(), depth + 1);
                    }
                    let operand = self.operand(node, row, depth)?;
                    Ok(Rule::Where(Expr::Cmp(
                        "==".into(),
                        Box::new(operand),
                        Box::new(Expr::Lit(Lit::Bool(true))),
                    )))
                }
                _ => Err(format!(
                    "The operator {name} is outside the lowering subset"
                )),
            },
        }
    }

    fn membership(&self, args: &[Node], row: Option<&str>, depth: usize) -> Res<Rule> {
        if is_var(&args[1], "user.roles") {
            return match text_of(&args[0]) {
                Some(role) => Ok(Rule::Role(role.to_string())),
                None => Err("A role test names a literal role".into()),
            };
        }
        match &args[1] {
            Node::List { items, .. } => {
                let literals: Option<Vec<Lit>> = items
                    .iter()
                    .map(|item| match item {
                        Node::Lit { value, .. } => Some(value.clone()),
                        _ => None,
                    })
                    .collect();
                match literals {
                    Some(literals) => Ok(Rule::Where(Expr::In(
                        Box::new(self.operand(&args[0], row, depth)?),
                        literals,
                    ))),
                    None => Err("in takes a list of literals".into()),
                }
            }
            _ => Err("in takes a list of literals or user.roles".into()),
        }
    }

    fn comparison(&self, op: &str, args: &[Node], row: Option<&str>, depth: usize) -> Res<Rule> {
        let counted = |side: &Node| {
            let (resolved, at) = self.resolve(side, row);
            matches!(&resolved, Node::Op { name, .. } if name == "count").then_some((resolved, at))
        };
        let literal = |side: &Node| match side {
            Node::Lit {
                value: Lit::Number(number),
                ..
            } => Some(number.to_string()),
            Node::Lit { .. } => Some(String::new()),
            _ => None,
        };
        let action = self.target == Target::Action;
        if action
            && args.iter().any(
                |side| matches!(side, Node::Op { name, .. } if name == "count" || name == "sum"),
            )
        {
            return Err("An aggregate over rows is not lowered yet (C4)".into());
        }
        let sides = match (
            counted(&args[0]).filter(|_| !action),
            counted(&args[1]).filter(|_| !action),
        ) {
            (Some(count), None) => literal(&args[1]).map(|lit| (count, op.to_string(), lit)),
            (None, Some(count)) => literal(&args[0]).map(|lit| (count, flip(op).to_string(), lit)),
            _ => None,
        };
        if let Some(((count, at), op, lit)) = sides {
            let via = self.existential(&count, at.as_deref(), depth)?;
            if self.target == Target::Precondition {
                return Ok(via);
            }
            return match (op.as_str(), lit.as_str()) {
                (">", "0") | (">=", "1") | ("!=", "0") => Ok(via),
                _ => Err("A count lowers in a row rule only as at least one related row".into()),
            };
        }
        let left = self.operand(&args[0], row, depth)?;
        let right = self.operand(&args[1], row, depth)?;
        let key = |expr: &Expr| matches!(expr, Expr::UserKey);
        if key(&left) || key(&right) {
            return match (op, &left, &right) {
                ("==", Expr::Field { record, name }, Expr::UserKey)
                | ("==", Expr::UserKey, Expr::Field { record, name })
                    if self.target == Target::Access =>
                {
                    Ok(Rule::Owner {
                        record: record.clone(),
                        field: name.clone(),
                    })
                }
                _ if self.target == Target::Action => Ok(Rule::Where(Expr::Cmp(
                    op.into(),
                    Box::new(left),
                    Box::new(right),
                ))),
                _ if self.target == Target::Precondition => Ok(Rule::Allow),
                _ => Err("user.key lowers in a row rule only as a field equal to it".into()),
            };
        }
        Ok(Rule::Where(Expr::Cmp(
            op.into(),
            Box::new(left),
            Box::new(right),
        )))
    }

    fn operand(&self, node: &Node, row: Option<&str>, depth: usize) -> Res<Expr> {
        match node {
            Node::Lit { value, .. } => Ok(Expr::Lit(value.clone())),
            Node::List { .. } => Err("A list is not an operand".into()),
            Node::Op { name, args, .. } if name == "var" && args.len() == 1 => {
                let path = text_of(&args[0]).unwrap_or_default();
                let parts: Vec<&str> = path.split('.').collect();
                if self.target == Target::Action {
                    return self.action_operand(&parts);
                }
                match (parts[0], parts.len()) {
                    ("user", 2) if parts[1] == "key" => Ok(Expr::UserKey),
                    ("user", 2) if parts[1] == "roles" && self.target == Target::Precondition => {
                        Ok(Expr::Opaque)
                    }
                    ("params", 2 | 4) if self.target == Target::Precondition => Ok(Expr::Opaque),
                    ("params", 3) if self.target == Target::Precondition => {
                        let Some(record) = self.params.get(parts[1]) else {
                            return Ok(Expr::Opaque);
                        };
                        match self.derived_node(record, parts[2]) {
                            Some(inlined) => self
                                .rule(inlined, Some(record), depth + 1)
                                .map(|_| Expr::Opaque),
                            None => Ok(Expr::Opaque),
                        }
                    }
                    ("row" | "item", 2) => {
                        let Some(record) = row.and_then(|record| self.model.records.get(record))
                        else {
                            return Err("row names no record here".into());
                        };
                        if record.names.contains_key(parts[1]) {
                            return Ok(Expr::Field {
                                record: row.unwrap_or_default().to_string(),
                                name: parts[1].to_string(),
                            });
                        }
                        match self.derived_node(row.unwrap_or_default(), parts[1]) {
                            Some(inlined) if self.target == Target::Precondition => {
                                self.rule(inlined, row, depth + 1).map(|_| Expr::Opaque)
                            }
                            Some(_) => Err(format!(
                                "The derived value {} is used as an operand of a row rule",
                                parts[1]
                            )),
                            None => Err(format!("{} is not a field of the record", parts[1])),
                        }
                    }
                    _ => Err(format!("{path} is not available to a row rule")),
                }
            }
            _ => Err("An operand is a literal or a field".into()),
        }
    }

    fn derived_node(&self, record: &str, name: &str) -> Option<&Node> {
        self.derived
            .get(&(record.to_string(), name.to_string()))
            .and_then(|index| self.nodes.get(index))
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
            let Some(inlined) = self.derived_node(&record, field) else {
                break;
            };
            current = inlined.clone();
            at = Some(record);
        }
        (current, at)
    }

    fn existential(&self, node: &Node, row: Option<&str>, depth: usize) -> Res<Rule> {
        let Node::Op { name, args, .. } = node else {
            return Err("An existential is some or count over related rows".into());
        };
        let Some(Node::Op {
            name: list,
            args: list_args,
            ..
        }) = args.first()
        else {
            return Err("An existential reads related rows".into());
        };
        if list != "related" || list_args.len() != 1 {
            return Err("Only related rows lower; rows, filter and sum do not".into());
        }
        let Some(from) = row else {
            return Err("related needs the row it starts from".into());
        };
        let Some(relationship) = text_of(&list_args[0]).and_then(|wanted| {
            self.model
                .relationships
                .iter()
                .find(|rel| rel.id == wanted || rel.name == wanted)
        }) else {
            return Err("The relationship is not in the document".into());
        };
        let forward = relationship.source == from;
        let other = if forward {
            &relationship.target
        } else {
            &relationship.source
        };
        let inner = match args.get(1) {
            Some(condition) => self.rule(condition, Some(other), depth + 1)?,
            None if name == "count" => Rule::Allow,
            None => return Err("some takes a condition".into()),
        };
        Ok(Rule::Via {
            relationship: relationship.id.clone(),
            forward,
            inner: Box::new(inner),
        })
    }

    fn action_operand(&self, parts: &[&str]) -> Res<Expr> {
        let scope = self.action.ok_or("The lowering has no action scope")?;
        match (parts[0], parts.len()) {
            ("user", 2) if parts[1] == "key" => Ok(Expr::UserKey),
            ("params", 2)
                if self.params.contains_key(parts[1]) || scope.values.contains(parts[1]) =>
            {
                Ok(Expr::Input(parts[1].to_string()))
            }
            ("params", n) if n >= 3 && self.params.contains_key(parts[1]) => {
                let mut record = self.params[parts[1]].clone();
                let relationships = &parts[2..n - 1];
                if relationships.len() > 2 {
                    return Err("A to-one relationship chain is at most two deep".into());
                }
                let mut hops = Vec::new();
                for step in relationships {
                    let found = self
                        .model
                        .relationships
                        .iter()
                        .find(|rel| (rel.id == *step || rel.name == *step) && rel.source == record)
                        .ok_or_else(|| {
                            format!("{step} is not a to-one relationship of {record}")
                        })?;
                    let fk = scope
                        .foreign_keys
                        .get(&found.id)
                        .ok_or_else(|| format!("{step} has no foreignKeys entry"))?;
                    let target = self
                        .model
                        .records
                        .get(&found.target)
                        .ok_or("The relationship target is not a record")?;
                    let key = target
                        .key_fields
                        .first()
                        .and_then(|id| target.names.iter().find(|(_, found)| *found == id))
                        .map(|(name, _)| name.clone())
                        .ok_or("The relationship target has no key")?;
                    hops.push(Hop {
                        fk: fk.clone(),
                        target: found.target.clone(),
                        key,
                    });
                    record = found.target.clone();
                }
                let name = parts[n - 1];
                let owner = self
                    .model
                    .records
                    .get(&record)
                    .ok_or("The row is not a record")?;
                if !owner.names.contains_key(name) {
                    return Err(if self.derived_node(&record, name).is_some() {
                        format!("{name} is a derived value, and stored state is what a precondition reads (D-23)")
                    } else {
                        format!("{name} is not a field of {record}")
                    });
                }
                Ok(if hops.is_empty() {
                    Expr::Entity {
                        param: parts[1].to_string(),
                        name: name.to_string(),
                    }
                } else {
                    Expr::Related {
                        param: parts[1].to_string(),
                        hops,
                        name: name.to_string(),
                    }
                })
            }
            _ => Err(format!(
                "{} is not available to a precondition on a row",
                parts.join(".")
            )),
        }
    }

    /// The `tx/2` predicate (CONTRACT-912) of a precondition that reads one entity parameter's
    /// row, with that parameter's name.
    pub fn action_predicate(&self, expr: &Expr) -> Res<(String, Json)> {
        let mut param = None;
        let predicate = self.predicate(expr, false, &mut param)?;
        match param {
            Some(param) => Ok((param, predicate)),
            None => Err("The condition reads no field of an entity parameter".into()),
        }
    }

    fn predicate(&self, expr: &Expr, negated: bool, param: &mut Option<String>) -> Res<Json> {
        let join = |name: &str, args: &[Expr], param: &mut Option<String>| -> Res<Json> {
            let terms: Vec<Json> = args
                .iter()
                .map(|arg| self.predicate(arg, negated, param))
                .collect::<Res<_>>()?;
            Ok(match terms.len() {
                1 => terms[0].clone(),
                _ => json!({ name: terms }),
            })
        };
        match expr {
            Expr::And(args) => join("and", args, param),
            Expr::Or(args) => join("or", args, param),
            Expr::Not(inner) => Ok(json!({"not": self.predicate(inner, !negated, param)?})),
            Expr::Present(inner) => {
                self.term(inner, negated, param, |name| json!({"not_null": name}))
            }
            Expr::In(inner, values) => {
                let values: Vec<Json> = values.iter().map(literal_value).collect();
                self.term(inner, negated, param, |name| json!({"in": [name, values]}))
            }
            Expr::Cmp(op, left, right) => {
                let (field, value, op) = if is_stored(left) {
                    (left, right, op.as_str())
                } else {
                    (right, left, flip(op))
                };
                if !is_stored(field) {
                    return Err("A condition compares a stored field of the row".into());
                }
                if let (Some(a), Some(b)) = (owner_of(field), owner_of(value)) {
                    if a != b {
                        return Err("A condition reads more than one entity parameter".into());
                    }
                }
                let value = operand_value(value)
                    .ok_or("A stored field is compared with a literal, a parameter or user.key")?;
                let null = value.is_null();
                self.term(field, negated, param, |name| match (op, null) {
                    ("==", true) => json!({"is_null": name}),
                    ("!=", true) => json!({"not_null": name}),
                    ("==", _) => json!({"eq": [name, value]}),
                    ("!=", _) => json!({"ne": [name, value]}),
                    ("<", _) => json!({"lt": [name, value]}),
                    ("<=", _) => json!({"lte": [name, value]}),
                    (">", _) => json!({"gt": [name, value]}),
                    _ => json!({"gte": [name, value]}),
                })
            }
            _ => Err("The condition is outside the lowering subset".into()),
        }
    }

    fn term(
        &self,
        field: &Expr,
        negated: bool,
        param: &mut Option<String>,
        build: impl FnOnce(&str) -> Json,
    ) -> Res<Json> {
        let (owner, name, hops) = match field {
            Expr::Entity { param, name } => (param, name, &[][..]),
            Expr::Related { param, hops, name } => (param, name, hops.as_slice()),
            _ => return Err("A condition tests a stored field of an entity parameter".into()),
        };
        if param.as_ref().is_some_and(|seen| seen != owner) {
            return Err("A condition reads more than one entity parameter".into());
        }
        *param = Some(owner.clone());
        let mut predicate = build(name);
        if !hops.is_empty() && negated {
            return Err(
                "A related row the person cannot see must refuse, so a related field is not negated"
                    .into(),
            );
        }
        for hop in hops.iter().rev() {
            predicate = json!({"exists": {
                "in": hop.target,
                "match": {hop.key.clone(): {"field": hop.fk}},
                "where": predicate,
            }});
        }
        Ok(predicate)
    }

    pub fn row_rule(&self, rule: &Rule) -> Res<Json> {
        Ok(match rule {
            Rule::Allow => json!({"kind": "allow"}),
            Rule::Deny => json!({"kind": "deny"}),
            Rule::Where(expr) => json!({"kind": "where", "expr": self.expr(expr)?}),
            Rule::Owner { record, field } => {
                json!({"kind": "owner", "field": self.field_ref(record, field)?})
            }
            Rule::Role(role) => json!({"kind": "memberOfRole", "role": role}),
            Rule::Via {
                relationship,
                forward,
                inner,
            } => {
                let module = self
                    .model
                    .relationships
                    .iter()
                    .find(|rel| &rel.id == relationship)
                    .map_or("", |rel| rel.module.as_str());
                json!({
                    "kind": "via",
                    "path": [{
                        "module": module,
                        "id": relationship,
                        "direction": if *forward { "forward" } else { "inverse" },
                    }],
                    "rule": self.row_rule(inner)?,
                })
            }
            Rule::All(rules) | Rule::Any(rules) => {
                let kind = if matches!(rule, Rule::All(_)) {
                    "all"
                } else {
                    "any"
                };
                let mut flat = Vec::new();
                for inner in rules {
                    let json = self.row_rule(inner)?;
                    if json["kind"] == kind {
                        flat.extend(json["rules"].as_array().cloned().unwrap_or_default());
                    } else {
                        flat.push(json);
                    }
                }
                if flat.len() == 1 {
                    flat.remove(0)
                } else {
                    json!({"kind": kind, "rules": flat})
                }
            }
        })
    }

    fn field_ref(&self, record: &str, name: &str) -> Res<Json> {
        let found = self.model.records.get(record);
        match found.and_then(|found| Some((found, found.names.get(name)?))) {
            Some((found, id)) => Ok(json!({"module": found.module, "element": id})),
            None => Err(format!("{name} is not a field of {record}")),
        }
    }

    fn literal(lit: &Lit) -> Json {
        match lit {
            Lit::Null => Json::Null,
            Lit::Bool(flag) => json!({"boolean": flag}),
            Lit::Text(text) => json!({"string": text}),
            Lit::Number(number) => {
                let text = number.to_string();
                if text.contains('.') {
                    json!({"decimalToken": text})
                } else {
                    json!({"integerToken": text})
                }
            }
        }
    }

    fn expr(&self, expr: &Expr) -> Res<Json> {
        Ok(match expr {
            Expr::Field { record, name } => {
                json!({"op": "field", "field": self.field_ref(record, name)?})
            }
            Expr::Lit(lit) => json!({"op": "literal", "value": Self::literal(lit)}),
            Expr::Cmp(op, left, right) => {
                let name = match op.as_str() {
                    "==" => "eq",
                    "!=" => "ne",
                    "<" => "lt",
                    "<=" => "le",
                    ">" => "gt",
                    _ => "ge",
                };
                json!({"op": name, "left": self.expr(left)?, "right": self.expr(right)?})
            }
            Expr::And(args) | Expr::Or(args) => {
                let name = if matches!(expr, Expr::And(_)) {
                    "and"
                } else {
                    "or"
                };
                let args: Vec<Json> = args.iter().map(|arg| self.expr(arg)).collect::<Res<_>>()?;
                if args.len() == 1 {
                    args[0].clone()
                } else {
                    json!({"op": name, "args": args})
                }
            }
            Expr::Not(arg) => json!({"op": "not", "arg": self.expr(arg)?}),
            Expr::Present(arg) => {
                json!({"op": "not", "arg": {"op": "isNull", "arg": self.expr(arg)?}})
            }
            Expr::In(arg, values) => json!({
                "op": "in",
                "arg": self.expr(arg)?,
                "values": values.iter().map(Self::literal).collect::<Vec<_>>(),
            }),
            Expr::UserKey
            | Expr::Opaque
            | Expr::Input(_)
            | Expr::Entity { .. }
            | Expr::Related { .. } => {
                return Err("The condition reads the caller, which a row rule cannot".into())
            }
        })
    }
}

fn is_stored(expr: &Expr) -> bool {
    matches!(expr, Expr::Entity { .. } | Expr::Related { .. })
}

fn literal_value(lit: &Lit) -> Json {
    match lit {
        Lit::Null => Json::Null,
        Lit::Bool(flag) => json!(flag),
        Lit::Text(text) => json!(text),
        Lit::Number(number) => {
            let text = number.to_string();
            match text.parse::<i64>() {
                Ok(whole) if (-(1 << 53)..(1 << 53)).contains(&whole) => json!(whole),
                _ => json!(text),
            }
        }
    }
}

fn operand_value(expr: &Expr) -> Option<Json> {
    match expr {
        Expr::Lit(lit) => Some(literal_value(lit)),
        Expr::Input(name) => Some(json!({"input": name})),
        Expr::UserKey => Some(json!({"input": "$user.key"})),
        _ => None,
    }
}

fn flip(op: &str) -> &str {
    match op {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        other => other,
    }
}

fn is_same(a: &Node, b: &Node) -> bool {
    a.path() == b.path() && format!("{a:?}") == format!("{b:?}")
}

fn owner_of(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Entity { param, .. } | Expr::Related { param, .. } => Some(param),
        _ => None,
    }
}
