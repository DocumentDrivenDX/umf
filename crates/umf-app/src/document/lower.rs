// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::lowering::{Lowering, Rule, Target};
use super::{array, element_of, model, text, APP};
use crate::tree::{Node, Parser};
use crate::{rule_tree, Diag};

pub fn lower(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => crate::diagnostics(&diags),
    }
}

pub(super) fn node_name(record: &str, taken: &mut BTreeSet<String>) -> String {
    let mut name: String = record
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        name.insert_str(0, "r_");
    }
    name.truncate(59);
    let base = name.clone();
    let mut n = 2;
    while !taken.insert(name.clone()) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

fn run(request: &Json) -> Result<Json, Vec<Diag>> {
    let Some(doc) = request.get("document").filter(|doc| doc.is_object()) else {
        return Err(crate::invalid("/document", "A document is an object"));
    };
    let errors: Vec<Diag> = super::validate(doc)
        .into_iter()
        .filter(|finding| finding.severity == "error")
        .map(|finding| Diag {
            code: finding.code,
            path: finding.path,
            message: finding.message,
        })
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let payload = &doc["extensions"]["umf.app"];
    let model = model(doc);
    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut nodes: BTreeMap<usize, Node> = BTreeMap::new();
    let derived_roots: BTreeSet<String> = ["user", "app", "row"].map(String::from).into();
    for (i, value) in array(payload, "derived").iter().enumerate() {
        let record = element_of(&value["record"]).unwrap_or_default();
        index.insert((record.to_string(), text(value, "name").to_string()), i);
        let path = format!("{APP}/derived/{i}/expression");
        nodes.insert(
            i,
            Parser::parse(&rule_tree(&value["expression"], &path)?, &derived_roots)?,
        );
    }
    let no_params = BTreeMap::new();
    let lowering = Lowering {
        model: &model,
        derived: &index,
        nodes: &nodes,
        params: &no_params,
        target: Target::Access,
        action: None,
    };
    let when_roots: BTreeSet<String> = ["user", "row"].map(String::from).into();

    let mut by_record: BTreeMap<String, Vec<(usize, &Json)>> = BTreeMap::new();
    for (i, rule) in array(payload, "access").iter().enumerate() {
        let record = element_of(&rule["record"]).unwrap_or_default().to_string();
        by_record.entry(record).or_default().push((i, rule));
    }

    let mut rules = Vec::new();
    let mut not_lowered = Vec::new();
    let mut lowered_records = Vec::new();
    for (record, access) in &by_record {
        let mut parts: Vec<Rule> = Vec::new();
        let mut complete = true;
        for (i, rule) in access {
            let roles: Vec<Rule> = array(rule, "roles")
                .iter()
                .filter_map(|role| role.as_str().map(|role| Rule::Role(role.to_string())))
                .collect();
            let mut all = vec![Rule::Any(roles)];
            if let Some(when) = rule.get("when") {
                let path = format!("{APP}/access/{i}/when");
                let node = Parser::parse(&rule_tree(when, &path)?, &when_roots)?;
                match lowering.lower(&node, Some(record)) {
                    Ok(lowered) => all.push(lowered),
                    Err(reason) => {
                        complete = false;
                        not_lowered.push(json!({
                            "code": "APP_NOT_LOWERED",
                            "path": path,
                            "message": reason,
                        }));
                        continue;
                    }
                }
            }
            parts.push(Rule::All(all));
        }
        if !complete {
            continue;
        }
        match lowering.row_rule(&Rule::Any(parts)) {
            Ok(select) => {
                rules.push(json!({"record": record, "select": select}));
                lowered_records.push(record.clone());
            }
            Err(reason) => not_lowered.push(json!({
                "code": "APP_NOT_LOWERED",
                "path": format!("{APP}/access"),
                "message": reason,
            })),
        }
    }

    let cyclic = cyclic_records(&model, &rules);
    if !cyclic.is_empty() {
        let names = cyclic.iter().cloned().collect::<Vec<_>>().join(", ");
        for record in &cyclic {
            for (i, _) in by_record.get(record).into_iter().flatten() {
                not_lowered.push(json!({
                    "code": "APP_NOT_LOWERED",
                    "path": format!("{APP}/access/{i}"),
                    "message": format!(
                        "The row rules of {names} read each other through relationships in a cycle, which CONTRACT-081 refuses"
                    ),
                }));
            }
        }
        rules.retain(|rule| !cyclic.contains(text(rule, "record")));
        lowered_records.retain(|record| !cyclic.contains(record));
    }

    let mut taken = BTreeSet::new();
    let mut read_sets = Vec::new();
    for record in &lowered_records {
        let name = node_name(record, &mut taken);
        let mut nodes = Map::new();
        nodes.insert(name.clone(), json!({"record": record}));
        read_sets.push(json!({
            "id": name,
            "nodes": nodes,
            "declaration": {
                "id": name,
                "parameters": [],
                "nodes": [{"name": name, "page": 100, "more": "cursor"}],
            },
        }));
    }
    let lowered = super::actions::lower_actions(&super::actions::Context {
        doc,
        payload,
        model: &model,
        derived: &index,
        nodes: &nodes,
    });
    not_lowered.extend(lowered.not_lowered);
    Ok(json!({
        "rules": rules,
        "readSets": read_sets,
        "actions": lowered.actions,
        "notLowered": not_lowered,
    }))
}

fn cyclic_records(model: &super::Model, rules: &[Json]) -> BTreeSet<String> {
    fn walk(
        model: &super::Model,
        record: &str,
        rule: &Json,
        edges: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        match text(rule, "kind") {
            "via" => {
                let mut at = record.to_string();
                for step in array(rule, "path") {
                    let Some(found) = model
                        .relationships
                        .iter()
                        .find(|rel| rel.id == text(step, "id"))
                    else {
                        continue;
                    };
                    let next = if text(step, "direction") == "forward" {
                        &found.target
                    } else {
                        &found.source
                    };
                    edges.entry(at).or_default().insert(next.clone());
                    at = next.clone();
                }
                walk(model, &at, &rule["rule"], edges);
            }
            "any" | "all" => {
                for inner in array(rule, "rules") {
                    walk(model, record, inner, edges);
                }
            }
            _ => {}
        }
    }
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for rule in rules {
        walk(model, text(rule, "record"), &rule["select"], &mut edges);
    }
    let mut cyclic = BTreeSet::new();
    for start in edges.keys() {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&String> = edges[start].iter().collect();
        while let Some(next) = pending.pop() {
            if next == start {
                cyclic.insert(start.clone());
                break;
            }
            if seen.insert(next) {
                pending.extend(edges.get(next).into_iter().flatten());
            }
        }
    }
    cyclic
}

#[cfg(test)]
mod tests {
    use super::node_name;

    #[test]
    fn read_set_names_meet_the_node_pattern() {
        let mut taken = std::collections::BTreeSet::new();
        assert_eq!(node_name("Team-X", &mut taken), "team_x");
        assert_eq!(node_name("team_x", &mut taken), "team_x_2");
        assert_eq!(node_name("9lives", &mut taken), "r_9lives");
    }
}
