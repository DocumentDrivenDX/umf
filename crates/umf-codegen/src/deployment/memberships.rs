// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{
    add_step, column_name, expression_sql, native_type_sql, quote_ident, refs_equal, u8ext, Refusal,
};
use crate::value::{array_items, member, object_members};
use umf_core::{Context, Utf16, Value};

pub(super) const READ_POLICY: &str = "umf_rule_read";

pub(super) fn function_name(id: &str) -> String {
    format!("umf_member_{id}")
}

pub(super) fn find<'a>(payload: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let id = id?;
    array_items(member(payload, "memberships")?)?
        .iter()
        .find(|membership| u8ext(membership, "id").as_deref() == Some(id))
}

pub(super) fn declared(payload: &Value) -> &[Value] {
    member(payload, "memberships")
        .and_then(array_items)
        .unwrap_or(&[])
}

fn table_of<'a>(payload: &'a Value, membership: &Value) -> Option<&'a Value> {
    let record = member(membership, "record")?;
    array_items(member(payload, "tables")?)?
        .iter()
        .find(|table| member(table, "record").is_some_and(|r| refs_equal(r, record)))
}

fn key_fields(membership: &Value) -> &[Value] {
    member(membership, "keys")
        .and_then(array_items)
        .unwrap_or(&[])
}

pub(super) fn policy_sql(
    rule: &Value,
    table: &Value,
    payload: &Value,
    schema: &str,
    principal: &str,
    signed: bool,
    path: &Utf16,
    alias: Option<&str>,
) -> Result<String, Refusal> {
    let membership = find(payload, u8ext(rule, "membership").as_deref())
        .ok_or_else(|| Refusal::unsupported(path, "A memberIn rule names a declared membership"))?;
    let id = u8ext(membership, "id").unwrap_or_default();
    let matches = member(rule, "matches")
        .and_then(array_items)
        .unwrap_or(&[]);
    let prefix = alias
        .map(|a| format!("{}.", quote_ident(a)))
        .unwrap_or_default();
    let mut sources = Vec::new();
    let mut returned = Vec::new();
    for (position, key) in key_fields(membership).iter().enumerate() {
        let pair = matches
            .iter()
            .find(|pair| member(pair, "target").is_some_and(|t| refs_equal(t, key)))
            .ok_or_else(|| Refusal::unsupported(path, "A memberIn rule matches every key"))?;
        let column = column_name(table, member(pair, "source").unwrap_or(&Value::Null))
            .ok_or_else(|| Refusal::unsupported(path, "Missing exact column mapping"))?;
        sources.push(format!("{prefix}{}", quote_ident(&column)));
        returned.push(format!("k{}", position + 1));
    }
    let argument = if signed { String::new() } else { principal.to_string() };
    let left = if sources.len() == 1 {
        sources.remove(0)
    } else {
        format!("({})", sources.join(", "))
    };
    Ok(format!(
        "({left} IN (SELECT {} FROM {}.{}({argument})))",
        returned.join(", "),
        quote_ident(schema),
        quote_ident(&function_name(&id)),
    ))
}

pub(super) struct Install<'a> {
    pub payload: &'a Value,
    pub schema: &'a str,
    pub person: &'a str,
    pub rule_role: &'a str,
    pub signed: bool,
    pub rounding_columns: bool,
}

pub(super) fn emit(
    install: &Install<'_>,
    steps: &mut Vec<Value>,
    path: &Utf16,
    ctx: &mut Context<'_>,
) -> Result<(), Refusal> {
    let memberships = declared(install.payload);
    if memberships.is_empty() {
        return Ok(());
    }
    let schema = quote_ident(install.schema);
    let rule = quote_ident(install.rule_role);
    let person_role = quote_ident(install.person);
    let mut readable: Vec<(String, Vec<String>)> = Vec::new();
    for membership in memberships {
        let table = table_of(install.payload, membership)
            .ok_or_else(|| Refusal::unsupported(path, "A membership reads a native table"))?;
        let relation = u8ext(table, "name").unwrap_or_default();
        let mut columns = Vec::new();
        let mut fields = vec![member(membership, "person").unwrap_or(&Value::Null)];
        fields.extend(key_fields(membership).iter());
        let mut used = Vec::new();
        collect_where_fields(member(membership, "where"), &mut used);
        for field in fields.into_iter().chain(used.iter().copied()) {
            let name = column_name(table, field)
                .ok_or_else(|| Refusal::unsupported(path, "Missing exact column mapping"))?;
            if !columns.contains(&name) {
                columns.push(name);
            }
        }
        match readable.iter_mut().find(|(name, _)| *name == relation) {
            Some((_, existing)) => {
                for name in columns {
                    if !existing.contains(&name) {
                        existing.push(name);
                    }
                }
            }
            None => readable.push((relation, columns)),
        }
    }
    for (relation, columns) in &readable {
        let qualified = format!("{schema}.{}", quote_ident(relation));
        add_step(
            steps,
            "policy",
            path,
            &format!(
                "CREATE POLICY {} ON {qualified} AS PERMISSIVE FOR SELECT TO {rule} USING (TRUE)",
                quote_ident(READ_POLICY)
            ),
            ctx,
        )?;
        let listed = columns
            .iter()
            .map(|c| quote_ident(c))
            .collect::<Vec<_>>()
            .join(", ");
        add_step(
            steps,
            "grant",
            path,
            &format!("GRANT SELECT ({listed}) ON {qualified} TO {rule}"),
            ctx,
        )?;
    }
    add_step(
        steps,
        "grant",
        path,
        &format!("GRANT USAGE, CREATE ON SCHEMA {schema} TO {rule}"),
        ctx,
    )?;
    if install.signed {
        add_step(
            steps,
            "grant",
            path,
            &format!("GRANT EXECUTE ON FUNCTION {schema}.umf_identity_person() TO {rule}"),
            ctx,
        )?;
    }
    for membership in memberships {
        let table = table_of(install.payload, membership)
            .ok_or_else(|| Refusal::unsupported(path, "A membership reads a native table"))?;
        let id = u8ext(membership, "id").unwrap_or_default();
        let name = format!("{schema}.{}", quote_ident(&function_name(&id)));
        let signature = if install.signed { "" } else { "pg_catalog.text" };
        let mut returned = Vec::new();
        let mut selected = Vec::new();
        for (position, key) in key_fields(membership).iter().enumerate() {
            let column = column_name(table, key)
                .ok_or_else(|| Refusal::unsupported(path, "Missing exact column mapping"))?;
            let native = array_items(member(table, "columns").unwrap_or(&Value::Null))
                .unwrap_or(&[])
                .iter()
                .find(|c| member(c, "field").is_some_and(|r| refs_equal(r, key)))
                .and_then(|c| member(c, "nativeType"))
                .ok_or_else(|| Refusal::unsupported(path, "Missing key column type"))?;
            let ty = native_type_sql(native, install.rounding_columns)
                .map_err(|message| Refusal::unsupported(path, message))?;
            returned.push(format!("k{} {ty}", position + 1));
            selected.push(format!("m.{}", quote_ident(&column)));
        }
        let person_column = column_name(table, member(membership, "person").unwrap_or(&Value::Null))
            .ok_or_else(|| Refusal::unsupported(path, "Missing exact column mapping"))?;
        let person_column = format!("m.{}", quote_ident(&person_column));
        let subject = if install.signed {
            format!("(SELECT {schema}.umf_identity_person())")
        } else {
            "$1".to_string()
        };
        let mut conditions = vec![format!(
            "{person_column} COLLATE \"C\" = {subject} COLLATE \"C\""
        )];
        if !install.signed {
            conditions.push(
                "$1 COLLATE \"C\" = pg_catalog.current_setting('role') COLLATE \"C\"".into(),
            );
        }
        if let Some(condition) = member(membership, "where") {
            conditions.push(format!("({})", expression_sql(condition, table, ctx)?));
        }
        let relation = format!(
            "{schema}.{}",
            quote_ident(&u8ext(table, "name").unwrap_or_default())
        );
        let parameter = if install.signed { "" } else { "person pg_catalog.text" };
        add_step(
            steps,
            "lookup",
            path,
            &format!(
                "CREATE FUNCTION {name}({parameter}) RETURNS TABLE ({}) LANGUAGE sql STABLE PARALLEL RESTRICTED SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $umf$\nSELECT {} FROM {relation} AS m WHERE {}\n$umf$",
                returned.join(", "),
                selected.join(", "),
                conditions.join(" AND ")
            ),
            ctx,
        )?;
        add_step(
            steps,
            "grant",
            path,
            &format!("REVOKE ALL ON FUNCTION {name}({signature}) FROM PUBLIC"),
            ctx,
        )?;
        add_step(
            steps,
            "grant",
            path,
            &format!("GRANT EXECUTE ON FUNCTION {name}({signature}) TO {person_role}"),
            ctx,
        )?;
        add_step(
            steps,
            "grant",
            path,
            &format!("ALTER FUNCTION {name}({signature}) OWNER TO {rule}"),
            ctx,
        )?;
    }
    Ok(())
}

fn collect_where_fields<'a>(expr: Option<&'a Value>, out: &mut Vec<&'a Value>) {
    let Some(expr) = expr else { return };
    if u8ext(expr, "op").as_deref() == Some("field") {
        if let Some(field) = member(expr, "field") {
            out.push(field);
        }
        return;
    }
    match expr {
        Value::Array(items) => items.iter().for_each(|item| collect_where_fields(Some(item), out)),
        Value::Object(_) => {
            for (_, value) in object_members(expr).unwrap_or(&[]) {
                collect_where_fields(Some(value), out);
            }
        }
        _ => {}
    }
}
