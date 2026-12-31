// SPDX-License-Identifier: MIT OR Apache-2.0
//! Evaluation of a validated tree: CONTRACT-091 "Operators", one pure function of tree, scope,
//! data and clock.
use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::dates::{Date, Instant};
use crate::decimal::Decimal;
use crate::tree::{Lit, Node};
use crate::value::Value;
use crate::{written, Diag, MAX_LIST_ITEMS, MAX_OPERATIONS, MAX_TEXT_BYTES};

pub struct Relationship {
    pub id: String,
    pub name: Option<String>,
    pub reverse_name: Option<String>,
    pub source: String,
    pub field: String,
    pub target: String,
}

pub struct Record {
    pub rows: Vec<Value>,
}

#[derive(Default)]
pub struct Data {
    pub records: BTreeMap<String, Record>,
    pub relationships: Vec<Relationship>,
}

#[derive(Clone)]
struct Env<'a> {
    roots: &'a BTreeMap<String, Value>,
    item: Option<(Value, Value)>,
}

impl Env<'_> {
    fn row(&self) -> Value {
        match &self.item {
            Some((row, _)) => row.clone(),
            None => self.roots.get("row").cloned().unwrap_or(Value::Null),
        }
    }

    fn lookup(&self, root: &str) -> Option<Value> {
        match (&self.item, root) {
            (Some((row, _)), "row" | "item") => Some(row.clone()),
            (Some((_, outer)), "outer") => Some(outer.clone()),
            _ => self.roots.get(root).cloned(),
        }
    }

    fn enter(&self, item: &Value) -> Self {
        Self {
            roots: self.roots,
            item: Some((item.clone(), self.row())),
        }
    }
}

pub struct Evaluator<'a> {
    pub data: Option<&'a Data>,
    pub clock: Option<&'a Instant>,
    pub applications: usize,
}

type Res<T> = Result<T, Diag>;

fn err<T>(code: &str, node: &Node, message: &str) -> Res<T> {
    Err(Diag::new(code, node.path(), message))
}

fn plain(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some(String::new()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Text(text) => Some(text.clone()),
        Value::Date(date) => Some(date.to_string()),
        Value::Instant(instant) => Some(instant.text.clone()),
        Value::List(_) | Value::Row(_) => None,
    }
}

fn comparable_order(left: &Value, right: &Value) -> Option<Ordering> {
    Some(match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.cmp(b),
        (Value::Text(a), Value::Text(b)) => a.cmp(b),
        (Value::Date(a), Value::Date(b)) => a.cmp(b),
        (Value::Instant(a), Value::Instant(b)) => a.compare(b),
        _ => return None,
    })
}

fn same_type_equal(left: &Value, right: &Value) -> Option<bool> {
    match (left, right) {
        (Value::Bool(a), Value::Bool(b)) => Some(a == b),
        _ => comparable_order(left, right).map(|order| order == Ordering::Equal),
    }
}

fn number(text: &str) -> Value {
    Decimal::parse(text).map_or(Value::Null, Value::Number)
}

impl Evaluator<'_> {
    pub fn run(&mut self, node: &Node, roots: &BTreeMap<String, Value>) -> Res<Value> {
        self.eval(node, &Env { roots, item: None })
    }

    fn eval(&mut self, node: &Node, env: &Env) -> Res<Value> {
        match node {
            Node::Lit { value, .. } => Ok(match value {
                Lit::Null => Value::Null,
                Lit::Bool(flag) => Value::Bool(*flag),
                Lit::Number(decimal) => Value::Number(decimal.clone()),
                Lit::Text(text) => Value::Text(text.clone()),
            }),
            Node::List { items, .. } => Ok(Value::List(
                items
                    .iter()
                    .map(|item| self.eval(item, env))
                    .collect::<Res<_>>()?,
            )),
            Node::Op { name, args, .. } => {
                self.applications += 1;
                if self.applications > MAX_OPERATIONS {
                    return err(
                        "EXPR_LIMIT",
                        node,
                        "An evaluation applies at most 1000000 operators",
                    );
                }
                self.apply(node, name, args, env)
            }
        }
    }

    fn truth(&mut self, node: &Node, env: &Env) -> Res<Option<bool>> {
        match self.eval(node, env)? {
            Value::Bool(flag) => Ok(Some(flag)),
            Value::Null => Ok(None),
            _ => err("EXPR_TYPE", node, "A boolean or null is required"),
        }
    }

    fn holds(&mut self, node: &Node, env: &Env) -> Res<bool> {
        Ok(self.truth(node, env)? == Some(true))
    }

    fn number(&mut self, node: &Node, env: &Env) -> Res<Option<Decimal>> {
        match self.eval(node, env)? {
            Value::Number(number) => Ok(Some(number)),
            Value::Null => Ok(None),
            _ => err("EXPR_TYPE", node, "A number is required"),
        }
    }

    fn text(&mut self, node: &Node, env: &Env) -> Res<Option<String>> {
        match self.eval(node, env)? {
            Value::Text(text) => Ok(Some(text)),
            Value::Null => Ok(None),
            _ => err("EXPR_TYPE", node, "A text is required"),
        }
    }

    fn list(&mut self, node: &Node, env: &Env) -> Res<Vec<Value>> {
        match self.eval(node, env)? {
            Value::List(items) => Ok(items),
            Value::Null => Ok(Vec::new()),
            _ => err("EXPR_TYPE", node, "A list is required"),
        }
    }

    fn limit_list(&self, node: &Node, items: Vec<Value>) -> Res<Value> {
        if items.len() > MAX_LIST_ITEMS {
            return err("EXPR_LIMIT", node, "A list has at most 100000 items");
        }
        Ok(Value::List(items))
    }

    fn limit_text(&self, node: &Node, text: String) -> Res<Value> {
        if text.len() > MAX_TEXT_BYTES {
            return err("EXPR_LIMIT", node, "A text value is at most 1 MiB");
        }
        Ok(Value::Text(text))
    }

    fn limit_number(&self, node: &Node, number: Decimal) -> Res<Value> {
        if !number.within_limit() {
            return err(
                "EXPR_LIMIT",
                node,
                "A number has at most 38 significant digits",
            );
        }
        Ok(Value::Number(number))
    }

    fn date(&mut self, node: &Node, env: &Env) -> Res<Option<Date>> {
        match self.eval(node, env)? {
            Value::Null => Ok(None),
            Value::Date(date) => Ok(Some(date)),
            Value::Instant(instant) => Ok(Some(instant.date())),
            Value::Text(text) => match Date::parse(&text) {
                Some(date) => Ok(Some(date)),
                None => match Instant::parse(&text) {
                    Some(instant) => Ok(Some(instant.date())),
                    None => err("EXPR_TYPE", node, "Not a date or instant"),
                },
            },
            _ => err("EXPR_TYPE", node, "A date or instant is required"),
        }
    }

    fn instant(&mut self, node: &Node, env: &Env) -> Res<Option<Instant>> {
        match self.eval(node, env)? {
            Value::Null => Ok(None),
            Value::Instant(instant) => Ok(Some(instant)),
            Value::Text(text) => match Instant::parse(&text) {
                Some(instant) => Ok(Some(instant)),
                None => err("EXPR_TYPE", node, "Not an instant"),
            },
            _ => err("EXPR_TYPE", node, "An instant is required"),
        }
    }

    fn clock(&self, node: &Node) -> Res<&Instant> {
        match self.clock {
            Some(clock) => Ok(clock),
            None => err("EXPR_SCOPE", node, "The context gives no clock"),
        }
    }

    fn data(&self, node: &Node) -> Res<&Data> {
        match self.data {
            Some(data) => Ok(data),
            None => err("EXPR_SCOPE", node, "The context gives no data"),
        }
    }

    fn projected(&mut self, items: &[Value], arg: Option<&Node>, env: &Env) -> Res<Vec<Value>> {
        let Some(arg) = arg else {
            return Ok(items.to_vec());
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(match arg.literal_text() {
                Some(path) => read_path(item.clone(), path.split('.')),
                None => self.eval(arg, &env.enter(item))?,
            });
        }
        Ok(out)
    }

    fn filtered(&mut self, items: Vec<Value>, cond: Option<&Node>, env: &Env) -> Res<Vec<Value>> {
        let Some(cond) = cond else { return Ok(items) };
        let mut kept = Vec::new();
        for item in items {
            if self.holds(cond, &env.enter(&item))? {
                kept.push(item);
            }
        }
        Ok(kept)
    }

    fn compare(&mut self, node: &Node, args: &[Node], env: &Env, op: &str) -> Res<Value> {
        let left = self.eval(&args[0], env)?;
        let right = self.eval(&args[1], env)?;
        if left.is_null() || right.is_null() {
            return Ok(Value::Null);
        }
        let ordered = !matches!(op, "==" | "!=");
        let order = if ordered {
            comparable_order(&left, &right)
        } else {
            same_type_equal(&left, &right).map(|equal| {
                if equal {
                    Ordering::Equal
                } else {
                    Ordering::Less
                }
            })
        };
        let Some(order) = order else {
            return err(
                "EXPR_TYPE",
                node,
                "Operands are of different or unsupported types",
            );
        };
        Ok(Value::Bool(match op {
            "==" => order == Ordering::Equal,
            "!=" => order != Ordering::Equal,
            "<" => order == Ordering::Less,
            "<=" => order != Ordering::Greater,
            ">" => order == Ordering::Greater,
            _ => order != Ordering::Less,
        }))
    }

    fn apply(&mut self, node: &Node, name: &str, args: &[Node], env: &Env) -> Res<Value> {
        match name {
            "var" => {
                let path = args[0].literal_text().unwrap_or_default();
                let mut parts = path.split('.');
                let root = parts.next().unwrap_or_default();
                let found = read_path(env.lookup(root).unwrap_or(Value::Null), parts);
                if found.is_null() && args.len() == 2 {
                    return self.eval(&args[1], env);
                }
                Ok(found)
            }
            "rows" => {
                let record = args[0].literal_text().unwrap_or_default();
                let data = self.data(node)?;
                let Some(found) = data.records.get(record) else {
                    return err("EXPR_INVALID", &args[0], "Unknown record");
                };
                let rows = found.rows.clone();
                let kept = self.filtered(rows, args.get(1), env)?;
                self.limit_list(node, kept)
            }
            "related" => {
                let name = args[0].literal_text().unwrap_or_default();
                let data = self.data(node)?;
                let rows = self.related_rows(node, data, name, &env.row())?;
                let kept = self.filtered(rows, args.get(1), env)?;
                self.limit_list(node, kept)
            }
            "==" | "!=" | "<" | "<=" | ">" | ">=" => self.compare(node, args, env, name),
            "and" | "or" => {
                let decisive = name == "or";
                let mut undecided = false;
                for arg in args {
                    match self.truth(arg, env)? {
                        Some(flag) if flag == decisive => return Ok(Value::Bool(decisive)),
                        Some(_) => {}
                        None => undecided = true,
                    }
                }
                Ok(if undecided {
                    Value::Null
                } else {
                    Value::Bool(!decisive)
                })
            }
            "not" => Ok(match self.truth(&args[0], env)? {
                Some(flag) => Value::Bool(!flag),
                None => Value::Null,
            }),
            "if" => {
                for pair in args[..args.len() - 1].chunks(2) {
                    if self.holds(&pair[0], env)? {
                        return self.eval(&pair[1], env);
                    }
                }
                self.eval(&args[args.len() - 1], env)
            }
            "in" => {
                let needle = self.eval(&args[0], env)?;
                let haystack = self.eval(&args[1], env)?;
                match (&needle, &haystack) {
                    (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
                    (_, Value::List(items)) => Ok(Value::Bool(
                        items
                            .iter()
                            .any(|item| same_type_equal(&needle, item) == Some(true)),
                    )),
                    (Value::Text(needle), Value::Text(haystack)) => {
                        Ok(Value::Bool(haystack.contains(needle.as_str())))
                    }
                    _ => err(
                        "EXPR_TYPE",
                        node,
                        "in takes a value and a list, or two texts",
                    ),
                }
            }
            "present" => Ok(Value::Bool(match self.eval(&args[0], env)? {
                Value::Null => false,
                Value::Text(text) => !text.is_empty(),
                Value::List(items) => !items.is_empty(),
                _ => true,
            })),
            "+" | "*" => {
                let mut total: Option<Decimal> = None;
                let mut null = false;
                for arg in args {
                    match self.number(arg, env)? {
                        None => null = true,
                        Some(value) => {
                            total = Some(match total {
                                None => value,
                                Some(sofar) if name == "+" => sofar.add(&value),
                                Some(sofar) => sofar.mul(&value),
                            })
                        }
                    }
                }
                match (null, total) {
                    (false, Some(total)) => self.limit_number(node, total),
                    _ => Ok(Value::Null),
                }
            }
            "-" => {
                let first = self.number(&args[0], env)?;
                let second = match args.get(1) {
                    Some(arg) => Some(self.number(arg, env)?),
                    None => None,
                };
                match (first, second) {
                    (Some(a), None) => self.limit_number(node, a.neg()),
                    (Some(a), Some(Some(b))) => self.limit_number(node, a.sub(&b)),
                    _ => Ok(Value::Null),
                }
            }
            "/" => {
                let (a, b) = (self.number(&args[0], env)?, self.number(&args[1], env)?);
                match (a, b) {
                    (Some(a), Some(b)) => match a.div(&b) {
                        Some(quotient) => self.limit_number(node, quotient),
                        None => Ok(Value::Null),
                    },
                    _ => Ok(Value::Null),
                }
            }
            "round" => {
                let value = self.number(&args[0], env)?;
                let places = match args.get(1) {
                    Some(arg) => match self.number(arg, env)? {
                        Some(places) => match places.to_i64() {
                            Some(places) if places.abs() <= 64 => Some(places),
                            _ => return err("EXPR_TYPE", arg, "The places are a whole number"),
                        },
                        None => None,
                    },
                    None => Some(0),
                };
                match (value, places) {
                    (Some(value), Some(places)) => self.limit_number(node, value.round(places)),
                    _ => Ok(Value::Null),
                }
            }
            "number" => match self.eval(&args[0], env)? {
                Value::Null => Ok(Value::Null),
                Value::Number(number) => Ok(Value::Number(number)),
                Value::Text(text) => Ok(written::number(&text).map_or(Value::Null, Value::Number)),
                _ => err("EXPR_TYPE", node, "A text or number is required"),
            },
            "duration-hours" => match self.eval(&args[0], env)? {
                Value::Null => Ok(Value::Null),
                Value::Number(number) => Ok(Value::Number(number.round(4))),
                Value::Text(text) => {
                    Ok(written::duration_hours(&text).map_or(Value::Null, Value::Number))
                }
                _ => err("EXPR_TYPE", node, "A text or number is required"),
            },
            "filter" => {
                let items = self.list(&args[0], env)?;
                let kept = self.filtered(items, Some(&args[1]), env)?;
                self.limit_list(node, kept)
            }
            "map" => {
                let items = self.list(&args[0], env)?;
                let mapped = self.projected(&items, Some(&args[1]), env)?;
                self.limit_list(node, mapped)
            }
            "sum" => {
                let items = self.list(&args[0], env)?;
                let mut total = Decimal::from_i64(0);
                for value in self.projected(&items, args.get(1), env)? {
                    match value {
                        Value::Null => {}
                        Value::Number(number) => total = total.add(&number),
                        _ => return err("EXPR_TYPE", node, "sum takes numbers"),
                    }
                }
                self.limit_number(node, total)
            }
            "count" => {
                let items = self.list(&args[0], env)?;
                let kept = self.filtered(items, args.get(1), env)?;
                Ok(Value::Number(Decimal::from_i64(kept.len() as i64)))
            }
            "min" | "max" => {
                let items = self.list(&args[0], env)?;
                let mut best: Option<Value> = None;
                for value in self.projected(&items, args.get(1), env)? {
                    if value.is_null() || matches!(&value, Value::Text(text) if text.is_empty()) {
                        continue;
                    }
                    best = Some(match best {
                        None => {
                            if comparable_order(&value, &value).is_none() {
                                return err("EXPR_TYPE", node, "The values are not comparable");
                            }
                            value
                        }
                        Some(current) => {
                            let Some(order) = comparable_order(&value, &current) else {
                                return err(
                                    "EXPR_TYPE",
                                    node,
                                    "The values are not of one comparable type",
                                );
                            };
                            let replace = if name == "min" {
                                order == Ordering::Less
                            } else {
                                order == Ordering::Greater
                            };
                            if replace {
                                value
                            } else {
                                current
                            }
                        }
                    });
                }
                Ok(best.unwrap_or(Value::Null))
            }
            "some" | "all" => {
                let items = self.list(&args[0], env)?;
                for item in items {
                    let holds = self.holds(&args[1], &env.enter(&item))?;
                    if name == "some" && holds {
                        return Ok(Value::Bool(true));
                    }
                    if name == "all" && !holds {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(name == "all"))
            }
            "first" | "last" => {
                let items = self.list(&args[0], env)?;
                let picked = if name == "first" {
                    items.into_iter().next()
                } else {
                    items.into_iter().next_back()
                };
                Ok(picked.unwrap_or(Value::Null))
            }
            "distinct" => {
                let items = self.list(&args[0], env)?;
                let mut seen = std::collections::BTreeSet::new();
                let kept: Vec<Value> = items
                    .into_iter()
                    .filter(|item| seen.insert(item.canonical()))
                    .collect();
                self.limit_list(node, kept)
            }
            "join" => {
                let items = self.list(&args[0], env)?;
                let separator = match args.get(1) {
                    Some(arg) => self.text(arg, env)?.unwrap_or_else(|| ", ".to_string()),
                    None => ", ".to_string(),
                };
                let mut parts = Vec::new();
                for item in &items {
                    match plain(item) {
                        Some(text) if !text.is_empty() => parts.push(text),
                        Some(_) => {}
                        None => return err("EXPR_TYPE", node, "A list or row has no text"),
                    }
                }
                self.limit_text(node, parts.join(&separator))
            }
            "split" => {
                let text = self.text(&args[0], env)?;
                let separator = self.text(&args[1], env)?.unwrap_or_default();
                let parts: Vec<Value> = match text.as_deref() {
                    None | Some("") => Vec::new(),
                    Some(text) if separator.is_empty() => {
                        vec![Value::Text(text.trim().to_string())]
                    }
                    Some(text) => text
                        .split(separator.as_str())
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .map(|part| Value::Text(part.to_string()))
                        .collect(),
                };
                self.limit_list(node, parts)
            }
            "cat" => {
                let mut out = String::new();
                for arg in args {
                    match plain(&self.eval(arg, env)?) {
                        Some(text) => out.push_str(&text),
                        None => return err("EXPR_TYPE", arg, "A list or row has no text"),
                    }
                }
                self.limit_text(node, out)
            }
            "coalesce" => {
                for arg in args {
                    let value = self.eval(arg, env)?;
                    if !(value.is_null() || matches!(&value, Value::Text(text) if text.is_empty()))
                    {
                        return Ok(value);
                    }
                }
                Ok(Value::Null)
            }
            "lower" => Ok(match self.text(&args[0], env)? {
                Some(text) => Value::Text(text.to_lowercase()),
                None => Value::Null,
            }),
            "trim" => Ok(match self.text(&args[0], env)? {
                Some(text) => Value::Text(text.trim().to_string()),
                None => Value::Null,
            }),
            "today" => Ok(Value::Date(self.clock(node)?.date())),
            "now" => Ok(Value::Instant(self.clock(node)?.clone())),
            "date" => Ok(self.date(&args[0], env)?.map_or(Value::Null, Value::Date)),
            "month" => Ok(self
                .date(&args[0], env)?
                .map_or(Value::Null, |date| Value::Text(date.month_text()))),
            "start-of-month" => Ok(self
                .date(&args[0], env)?
                .map_or(Value::Null, |date| Value::Date(date.start_of_month()))),
            "start-of-week" => Ok(self
                .date(&args[0], env)?
                .map_or(Value::Null, |date| Value::Date(date.start_of_week()))),
            "add-days" => {
                let date = self.date(&args[0], env)?;
                let days = self.number(&args[1], env)?;
                match (date, days) {
                    (Some(date), Some(days)) => {
                        match days.to_i64().and_then(|days| date.add_days(days)) {
                            Some(moved) => Ok(Value::Date(moved)),
                            None => err(
                                "EXPR_TYPE",
                                &args[1],
                                "A whole number of days within the calendar",
                            ),
                        }
                    }
                    _ => Ok(Value::Null),
                }
            }
            "hours" => {
                let (from, to) = (self.instant(&args[0], env)?, self.instant(&args[1], env)?);
                match (from, to) {
                    (Some(from), Some(to)) => {
                        let seconds = number(&from.seconds_until(&to));
                        let Value::Number(seconds) = seconds else {
                            return Ok(Value::Null);
                        };
                        let quotient = seconds
                            .div(&Decimal::from_i64(3600))
                            .unwrap_or_else(|| Decimal::from_i64(0));
                        Ok(Value::Number(quotient.round(2)))
                    }
                    _ => Ok(Value::Null),
                }
            }
            "short-date" => match self.date(&args[0], env)? {
                Some(date) => {
                    let year = self.clock(node)?.date().ymd().0;
                    Ok(Value::Text(date.short(year)))
                }
                None => Ok(Value::Null),
            },
            "parse-date" => {
                let text = match self.eval(&args[0], env)? {
                    Value::Null => return Ok(Value::Null),
                    Value::Text(text) => text,
                    Value::Date(date) => return Ok(Value::Date(date)),
                    _ => return err("EXPR_TYPE", node, "A text is required"),
                };
                let order = match args.get(1) {
                    Some(arg) => self.text(arg, env)?.unwrap_or_else(|| "MDY".to_string()),
                    None => "MDY".to_string(),
                };
                if !matches!(order.as_str(), "MDY" | "DMY" | "YMD") {
                    return err("EXPR_TYPE", node, "The order is MDY, DMY or YMD");
                }
                Ok(written::parse_date(&text, &order).map_or(Value::Null, Value::Date))
            }
            _ => err("EXPR_INVALID", node, "Unknown operator"),
        }
    }

    fn related_rows(&self, node: &Node, data: &Data, name: &str, row: &Value) -> Res<Vec<Value>> {
        let relationship = data.relationships.iter().find(|found| {
            found.id == name
                || found.name.as_deref() == Some(name)
                || found.reverse_name.as_deref() == Some(name)
        });
        let Some(found) = relationship else {
            return err("EXPR_INVALID", node, "Unknown relationship");
        };
        let Value::Row(fields) = row else {
            return Ok(Vec::new());
        };
        let record = match fields.get("$record") {
            Some(Value::Text(record)) => record.as_str(),
            _ => return Ok(Vec::new()),
        };
        let forward = if found.id == name {
            record == found.source
        } else {
            found.name.as_deref() == Some(name)
        };
        if !forward && record != found.target {
            return Ok(Vec::new());
        }
        let (own, other) = if forward {
            (found.field.as_str(), &found.target)
        } else {
            ("$key", &found.source)
        };
        let Some(own_text) = fields
            .get(own)
            .and_then(plain)
            .filter(|text| !text.is_empty())
        else {
            return Ok(Vec::new());
        };
        let other_field = if forward {
            "$key"
        } else {
            found.field.as_str()
        };
        let Some(other_record) = data.records.get(other) else {
            return Ok(Vec::new());
        };
        Ok(other_record
            .rows
            .iter()
            .filter(|candidate| {
                matches!(candidate, Value::Row(fields) if fields.get(other_field).and_then(plain).as_deref() == Some(own_text.as_str()))
            })
            .cloned()
            .collect())
    }
}

fn read_path<'a>(start: Value, parts: impl Iterator<Item = &'a str>) -> Value {
    let mut current = start;
    for part in parts {
        current = match current {
            Value::Row(fields) => fields.get(part).cloned().unwrap_or(Value::Null),
            Value::List(items) => part
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get(index).cloned())
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
    }
    current
}
