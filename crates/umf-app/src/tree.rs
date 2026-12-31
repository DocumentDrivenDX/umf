// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tree of CONTRACT-091 "Encoding", and its validation: shape, arity, roots, literal paths and
//! the types the tree itself fixes.
use std::collections::BTreeSet;

use serde_json::Value as Json;

use crate::decimal::Decimal;
use crate::Diag;

pub const MAX_NODES: usize = 4096;
pub const MAX_DEPTH: usize = 64;
pub const ITEM_ROOTS: [&str; 3] = ["row", "item", "outer"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Bool,
    Number,
    Text,
    Date,
    Instant,
    List,
}

#[derive(Clone, Debug)]
pub enum Lit {
    Null,
    Bool(bool),
    Number(Decimal),
    Text(String),
}

#[derive(Clone, Debug)]
pub enum Node {
    Lit {
        value: Lit,
        path: String,
    },
    List {
        items: Vec<Node>,
        path: String,
    },
    Op {
        name: String,
        args: Vec<Node>,
        path: String,
    },
}

impl Node {
    pub fn path(&self) -> &str {
        match self {
            Node::Lit { path, .. } | Node::List { path, .. } | Node::Op { path, .. } => path,
        }
    }

    pub fn literal_text(&self) -> Option<&str> {
        match self {
            Node::Lit {
                value: Lit::Text(text),
                ..
            } => Some(text),
            _ => None,
        }
    }
}

struct Spec {
    name: &'static str,
    min: usize,
    max: Option<usize>,
}

const fn spec(name: &'static str, min: usize, max: Option<usize>) -> Spec {
    Spec { name, min, max }
}

const SPECS: &[Spec] = &[
    spec("var", 1, Some(2)),
    spec("rows", 1, Some(2)),
    spec("related", 1, Some(2)),
    spec("==", 2, Some(2)),
    spec("!=", 2, Some(2)),
    spec("<", 2, Some(2)),
    spec("<=", 2, Some(2)),
    spec(">", 2, Some(2)),
    spec(">=", 2, Some(2)),
    spec("and", 1, None),
    spec("or", 1, None),
    spec("not", 1, Some(1)),
    spec("if", 3, None),
    spec("in", 2, Some(2)),
    spec("present", 1, Some(1)),
    spec("+", 1, None),
    spec("*", 2, None),
    spec("-", 1, Some(2)),
    spec("/", 2, Some(2)),
    spec("round", 1, Some(2)),
    spec("number", 1, Some(1)),
    spec("duration-hours", 1, Some(1)),
    spec("filter", 2, Some(2)),
    spec("map", 2, Some(2)),
    spec("sum", 1, Some(2)),
    spec("count", 1, Some(2)),
    spec("min", 1, Some(2)),
    spec("max", 1, Some(2)),
    spec("some", 2, Some(2)),
    spec("all", 2, Some(2)),
    spec("first", 1, Some(1)),
    spec("last", 1, Some(1)),
    spec("distinct", 1, Some(1)),
    spec("join", 1, Some(2)),
    spec("split", 2, Some(2)),
    spec("cat", 1, None),
    spec("coalesce", 1, None),
    spec("lower", 1, Some(1)),
    spec("trim", 1, Some(1)),
    spec("today", 0, Some(0)),
    spec("now", 0, Some(0)),
    spec("date", 1, Some(1)),
    spec("month", 1, Some(1)),
    spec("start-of-month", 1, Some(1)),
    spec("start-of-week", 1, Some(1)),
    spec("add-days", 2, Some(2)),
    spec("hours", 2, Some(2)),
    spec("short-date", 1, Some(1)),
    spec("parse-date", 1, Some(2)),
];

fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

pub struct Parser<'a> {
    roots: &'a BTreeSet<String>,
    nodes: usize,
    pub diags: Vec<Diag>,
}

impl<'a> Parser<'a> {
    pub fn parse(json: &Json, roots: &'a BTreeSet<String>) -> Result<Node, Vec<Diag>> {
        let mut parser = Parser {
            roots,
            nodes: 0,
            diags: Vec::new(),
        };
        let node = parser.node(json, "", 1, false);
        match node {
            Some(node) if parser.diags.is_empty() => Ok(node),
            _ => Err(parser.diags),
        }
    }

    fn fail(&mut self, code: &str, path: &str, message: &str) -> Option<Node> {
        self.diags.push(Diag::new(code, path, message));
        None
    }

    fn node(&mut self, json: &Json, path: &str, depth: usize, in_item: bool) -> Option<Node> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            if self.nodes == MAX_NODES + 1 {
                self.fail("EXPR_LIMIT", path, "A tree has at most 4096 nodes");
            }
            return None;
        }
        if depth > MAX_DEPTH {
            return self.fail("EXPR_LIMIT", path, "A tree nests at most 64 levels");
        }
        let path_string = path.to_string();
        match json {
            Json::Null => Some(Node::Lit {
                value: Lit::Null,
                path: path_string,
            }),
            Json::Bool(flag) => Some(Node::Lit {
                value: Lit::Bool(*flag),
                path: path_string,
            }),
            Json::String(text) => {
                if text.len() > crate::MAX_TEXT_BYTES {
                    return self.fail("EXPR_LIMIT", path, "A text value is at most 1 MiB");
                }
                Some(Node::Lit {
                    value: Lit::Text(text.clone()),
                    path: path_string,
                })
            }
            Json::Number(number) => match Decimal::parse(&number.to_string()) {
                Some(decimal) if decimal.within_limit() => Some(Node::Lit {
                    value: Lit::Number(decimal),
                    path: path_string,
                }),
                Some(_) => self.fail(
                    "EXPR_LIMIT",
                    path,
                    "A number has at most 38 significant digits",
                ),
                None => self.fail("EXPR_INVALID", path, "Not a decimal number"),
            },
            Json::Array(items) => {
                if items.len() > crate::MAX_LIST_ITEMS {
                    return self.fail("EXPR_LIMIT", path, "A list has at most 100000 items");
                }
                let mut parsed = Vec::with_capacity(items.len());
                let mut ok = true;
                for (index, item) in items.iter().enumerate() {
                    let child = format!("{path}/{index}");
                    match self.node(item, &child, depth + 1, in_item) {
                        Some(node) => parsed.push(node),
                        None => ok = false,
                    }
                }
                ok.then_some(Node::List {
                    items: parsed,
                    path: path_string,
                })
            }
            Json::Object(members) => {
                if members.len() != 1 {
                    return self.fail(
                        "EXPR_INVALID",
                        path,
                        "An operator object has exactly one member",
                    );
                }
                let (name, value) = members.iter().next()?;
                self.operation(name, value, path, depth, in_item)
            }
        }
    }

    fn operation(
        &mut self,
        name: &str,
        value: &Json,
        path: &str,
        depth: usize,
        in_item: bool,
    ) -> Option<Node> {
        let Some(spec) = SPECS.iter().find(|spec| spec.name == name) else {
            return self.fail("EXPR_INVALID", path, "Unknown operator");
        };
        let base = format!("{path}/{}", escape(name));
        let (raw, spread): (Vec<&Json>, bool) = match value {
            Json::Array(items) => (items.iter().collect(), true),
            Json::Null => (Vec::new(), true),
            other => (vec![other], false),
        };
        let count = raw.len();
        if count < spec.min || spec.max.is_some_and(|max| count > max) {
            return self.fail("EXPR_INVALID", path, "Wrong number of arguments");
        }
        if name == "if" && count % 2 == 0 {
            return self.fail(
                "EXPR_INVALID",
                path,
                "if takes condition and value pairs and an else value",
            );
        }
        let child_path = |index: usize| {
            if spread {
                format!("{base}/{index}")
            } else {
                base.clone()
            }
        };
        let mut args = Vec::with_capacity(count);
        let mut ok = true;
        for (index, item) in raw.iter().enumerate() {
            let inner = in_item
                || match name {
                    "rows" | "related" | "filter" | "map" | "count" | "some" | "all" => index == 1,
                    "sum" | "min" | "max" => index == 1 && !matches!(item, Json::String(_)),
                    _ => false,
                };
            match self.node(item, &child_path(index), depth + 1, inner) {
                Some(node) => args.push(node),
                None => ok = false,
            }
        }
        if !ok {
            return None;
        }
        let node = Node::Op {
            name: name.to_string(),
            args,
            path: path.to_string(),
        };
        if !self.check(&node, in_item) {
            return None;
        }
        Some(node)
    }

    fn check(&mut self, node: &Node, in_item: bool) -> bool {
        let Node::Op { name, args, path } = node else {
            return true;
        };
        match name.as_str() {
            "var" => {
                let Some(text) = args[0].literal_text() else {
                    self.fail("EXPR_INVALID", args[0].path(), "A path is a literal text");
                    return false;
                };
                let root = text.split('.').next().unwrap_or_default();
                if !(self.roots.contains(root) || (in_item && ITEM_ROOTS.contains(&root))) {
                    self.fail("EXPR_INVALID", args[0].path(), "Not a root of this context");
                    return false;
                }
            }
            "rows" | "related" if args[0].literal_text().is_none() => {
                self.fail(
                    "EXPR_INVALID",
                    args[0].path(),
                    "A record or relationship is named by a literal text",
                );
                return false;
            }
            "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                let (left, right) = (infer(&args[0]), infer(&args[1]));
                let ordered = !matches!(name.as_str(), "==" | "!=");
                let bad_side = |ty: Option<Ty>| match ty {
                    Some(Ty::List) => true,
                    Some(Ty::Bool) => ordered,
                    _ => false,
                };
                if (left.is_some() && right.is_some() && left != right)
                    || bad_side(left)
                    || bad_side(right)
                {
                    self.fail(
                        "EXPR_TYPE",
                        path,
                        "Operands are of different or unsupported types",
                    );
                    return false;
                }
            }
            "and" | "or" | "not" => {
                for arg in args {
                    if matches!(infer(arg), Some(ty) if ty != Ty::Bool) {
                        self.fail("EXPR_TYPE", arg.path(), "A boolean or null is required");
                        return false;
                    }
                }
            }
            "if" => {
                for pair in args[..args.len() - 1].chunks(2) {
                    if matches!(infer(&pair[0]), Some(ty) if ty != Ty::Bool) {
                        self.fail(
                            "EXPR_TYPE",
                            pair[0].path(),
                            "A condition is a boolean or null",
                        );
                        return false;
                    }
                }
            }
            "+" | "*" | "-" | "/" | "round" => {
                for arg in args {
                    if matches!(infer(arg), Some(ty) if ty != Ty::Number) {
                        self.fail("EXPR_TYPE", arg.path(), "A number is required");
                        return false;
                    }
                }
            }
            _ => {}
        }
        true
    }
}

pub fn infer(node: &Node) -> Option<Ty> {
    match node {
        Node::Lit { value, .. } => match value {
            Lit::Null => None,
            Lit::Bool(_) => Some(Ty::Bool),
            Lit::Number(_) => Some(Ty::Number),
            Lit::Text(_) => Some(Ty::Text),
        },
        Node::List { .. } => Some(Ty::List),
        Node::Op { name, .. } => match name.as_str() {
            "==" | "!=" | "<" | "<=" | ">" | ">=" | "and" | "or" | "not" | "in" | "present"
            | "some" | "all" => Some(Ty::Bool),
            "+" | "*" | "-" | "/" | "round" | "number" | "duration-hours" | "sum" | "count"
            | "hours" => Some(Ty::Number),
            "cat" | "lower" | "trim" | "join" | "month" | "short-date" => Some(Ty::Text),
            "today" | "date" | "start-of-month" | "start-of-week" | "add-days" | "parse-date" => {
                Some(Ty::Date)
            }
            "now" => Some(Ty::Instant),
            "rows" | "related" | "filter" | "map" | "distinct" | "split" => Some(Ty::List),
            _ => None,
        },
    }
}
