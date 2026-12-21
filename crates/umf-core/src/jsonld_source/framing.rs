// SPDX-License-Identifier: MIT OR Apache-2.0
//! JSON-LD 1.1 framing (<https://www.w3.org/TR/json-ld11-framing/>) for CONTRACT-026.
//!
//! The pinned processor expands the source and compacts the result. This module supplies what it
//! lacks: frame expansion, node map generation, frame matching and embedding, blank label pruning,
//! null restoration and the `omitGraph` shape. Work and depth are charged on every traversal.

use std::collections::{BTreeMap, BTreeSet};

use json_ld::{
    compaction::CompactFragment,
    context_processing::{algorithm::{expand_iri_simple, Action}, Process},
    rdf_types::vocabulary::{BlankIdIndex, IriIndex, IriVocabularyMut},
    syntax::{Keyword, Object, Value as Json},
    ContainerKind, Nullable, Term, TryFromJson, Type,
};

use super::*;

/// A blocked proposal, as opposed to an exhausted budget.
const INVALID: &str = "JSONLD_FRAME_INVALID";
/// Stands for a `null` default until compaction is done. The result is compacted with each of the
/// two, and only the places where the outputs differ become `null`, so no input text can be
/// mistaken for a marker.
const NULL: [&str; 2] = ["_:umf-null-a-", "_:umf-null-b-"];
/// Member naming an embedded node; node maps never produce this key.
const SLOT: &str = "\u{0}";
/// Stands for a `null` default under an `@index` or `@type` container. Those container maps cannot
/// hold the reference processor's `@null`, which compacts to a bare value on the full IRI, so the
/// marker must take the literal form instead of moving through a map key.
const VALUE_SLOT: &str = "\u{1}";

/// Keywords that only frames use; the context processor does not know them.
const FRAMING_KEYWORDS: [&str; 5] = ["@default", "@embed", "@explicit", "@omitDefault", "@requireAll"];

type Active = json_ld::Context<IriIndex, BlankIdIndex>;

fn invalid(message: impl Into<String>) -> EngineError {
    error_owned(INVALID, message.into())
}

fn step(depth: usize, ctx: &mut Context<'_>) -> Result<usize, EngineError> {
    if depth >= ctx.limits().max_depth {
        return Err(EngineError::new("RESOURCE_LIMIT", Utf16::default(), "JSON-LD framing exceeds the depth limit"));
    }
    ctx.charge_work(1, Utf16::default())?;
    Ok(depth + 1)
}

fn object(entries: impl IntoIterator<Item = (String, Json)>) -> Json {
    let mut out = Object::new();
    for (key, value) in entries {
        out.push(key.into(), value);
    }
    Json::Object(out)
}

fn single(key: &str, value: Json) -> Json {
    object([(key.to_owned(), value)])
}

fn text(value: &str) -> Json {
    Json::String(value.into())
}

fn get<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.as_object()?.get(key).next()
}

fn items(value: &Json) -> &[Json] {
    match value {
        Json::Array(values) => values,
        other => std::slice::from_ref(other),
    }
}

fn entries(value: &Json) -> impl Iterator<Item = (&str, &Json)> {
    value.as_object().into_iter().flat_map(|o| o.iter().map(|e| (e.key.as_str(), &e.value)))
}

fn keys_are(value: &Json, key: &str) -> bool {
    value.as_object().is_some_and(|o| o.len() == 1) && get(value, key).is_some()
}

fn is_reference(value: &Json) -> bool {
    keys_are(value, "@id")
}

fn is_absolute(iri: &str) -> bool {
    iri.split_once(':').is_some_and(|(scheme, rest)| {
        !rest.chars().any(|c| c.is_ascii_whitespace())
            && (scheme == "_"
                || (scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                    && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))))
    })
}

/// Exact decimal identity of a JSON number token; negative zero stays distinct.
fn decimal(token: &str) -> (bool, String, String) {
    let (mantissa, exponent) = token.split_once(['e', 'E']).unwrap_or((token, "0"));
    let (negative, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, mantissa),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_start_matches('0');
    let trimmed = significant.trim_end_matches('0');
    if trimmed.is_empty() {
        return (negative, "0".into(), "0".into());
    }
    let scale = (significant.len() - trimmed.len()) as i128 - fraction.len() as i128;
    (negative, trimmed.into(), shift_exponent(exponent, scale))
}

fn shift_exponent(exponent: &str, scale: i128) -> String {
    let negative = exponent.starts_with('-');
    let digits = exponent.trim_start_matches(['-', '+']).trim_start_matches('0');
    if digits.len() <= 20 {
        let magnitude = digits.parse::<i128>().unwrap_or(0);
        return (if negative { -magnitude } else { magnitude } + scale).to_string();
    }
    // The scale is a difference of token lengths, so it cannot change the sign here.
    // Add it in decimal to keep work linear even for arbitrarily long exponents.
    let mut carry = if negative { -scale } else { scale };
    let mut reversed = Vec::with_capacity(digits.len() + 2);
    for digit in digits.bytes().rev() {
        let sum = i128::from(digit - b'0') + carry;
        reversed.push(b'0' + sum.rem_euclid(10) as u8);
        carry = sum.div_euclid(10);
    }
    if carry > 0 {
        reversed.push(b'0' + carry as u8);
    }
    while reversed.last() == Some(&b'0') {
        reversed.pop();
    }
    if negative {
        reversed.push(b'-');
    }
    reversed.into_iter().rev().map(char::from).collect()
}

/// Canonical spelling used for value equality and duplicate removal.
fn identity(value: &Json, out: &mut String, depth: usize, ctx: &mut Context<'_>) -> Result<(), EngineError> {
    let depth = step(depth, ctx)?;
    match value {
        Json::Null => out.push('n'),
        Json::Boolean(b) => out.push(if *b { 't' } else { 'f' }),
        Json::Number(n) => {
            ctx.charge_text(n.as_str().len(), Utf16::default())?;
            out.push_str(&format!("#{:?}", decimal(n.as_str())));
        }
        Json::String(s) => {
            ctx.charge_text(s.len(), Utf16::default())?;
            out.push_str(&format!("{:?}", s.as_str()));
        }
        Json::Array(values) => {
            out.push('[');
            for item in values {
                identity(item, out, depth, ctx)?;
                out.push(',');
            }
            out.push(']');
        }
        Json::Object(_) => {
            let mut members: Vec<_> = entries(value).collect();
            members.sort_by_key(|(key, _)| *key);
            out.push('{');
            for (key, item) in members {
                out.push_str(&format!("{key:?}:"));
                identity(item, out, depth, ctx)?;
                out.push(',');
            }
            out.push('}');
        }
    }
    Ok(())
}

fn same(a: &Json, b: &Json, ctx: &mut Context<'_>) -> Result<bool, EngineError> {
    let (mut left, mut right) = (String::new(), String::new());
    identity(a, &mut left, 0, ctx)?;
    identity(b, &mut right, 0, ctx)?;
    Ok(left == right)
}

// ---------------------------------------------------------------------------------------------
// Contexts and frame expansion

struct Processor<'a, 'c> {
    vocabulary: LexicalVocabulary,
    loader: &'a SuppliedContextLoader,
    mode: json_ld::ProcessingMode,
    base: IriIndex,
    warnings: ProcessorWarnings,
    /// Terms the frame's contexts declare for framing keywords.
    aliases: BTreeMap<String, &'static str>,
    /// Content the processor would drop without saying so.
    events: Vec<String>,
    ctx: &'a mut Context<'c>,
}

/// One expanded node or value pattern under construction.
type Members = BTreeMap<String, Json>;

fn append(members: &mut Members, key: &str, values: Vec<Json>) {
    let slot = members.entry(key.to_owned()).or_insert_with(|| Json::Array(Vec::new()));
    if let Json::Array(existing) = slot {
        existing.extend(values);
    }
}

impl Processor<'_, '_> {
    fn process(&mut self, active: &Active, local: &Json, base: Option<IriIndex>, override_protected: bool, propagate: bool) -> Result<Active, EngineError> {
        use json_ld::syntax::TryFromJson as _;
        self.ctx.charge_work(1, Utf16::default())?;
        for definitions in items(local) {
            for (term, definition) in entries(definitions) {
                let target = get(definition, "@id").unwrap_or(definition).as_str();
                if let Some(&keyword) = FRAMING_KEYWORDS.iter().find(|k| Some(**k) == target) {
                    self.aliases.insert(term.to_owned(), keyword);
                }
            }
        }
        let local = json_ld::syntax::Context::try_from_json(local.clone()).map_err(|e| invalid(e.to_string()))?;
        let options = json_ld::context_processing::Options {
            processing_mode: self.mode,
            override_protected,
            propagate,
            ..Default::default()
        };
        futures::executor::block_on(local.process_full(&mut self.vocabulary, active, self.loader, base, options, &mut self.warnings))
            .map(|processed| processed.into_processed())
            .map_err(|e| invalid(e.to_string()))
    }

    fn dropped(&mut self, key: &str) {
        self.events.push(format!("Dropping property `{key}` that did not expand into an absolute IRI or keyword"));
    }

    /// Expansion discards top-level and `@graph` nodes that only name themselves. Report them.
    fn free_floating(&mut self, active: &Active, value: &Json, depth: usize) -> Result<(), EngineError> {
        let depth = step(depth, self.ctx)?;
        if let Json::Array(values) = value {
            for item in values {
                self.free_floating(active, item, depth)?;
            }
            return Ok(());
        }
        if value.as_object().is_none() {
            return Ok(());
        }
        let mut active = active.clone();
        if let Some(local) = get(value, "@context") {
            let base = Some(self.base);
            active = self.process(&active, local, base, false, true)?;
        }
        let mut only_id = true;
        for (key, child) in entries(value).filter(|(key, _)| *key != "@context") {
            let expanded = self.iri(&active, key, false, true)?;
            if expanded.as_deref() == Some("@graph") {
                self.free_floating(&active, child, depth)?;
            }
            only_id &= expanded.as_deref() == Some("@id");
        }
        if only_id {
            self.events.push("Dropping free-floating object with at most an @id".into());
        }
        Ok(())
    }

    /// The context scoped to `term`, or `active` when it has none.
    fn scoped(&mut self, active: &Active, term: &str, propagate: bool) -> Result<Active, EngineError> {
        let Some(definition) = active.get(term) else { return Ok(active.clone()) };
        let Some(local) = definition.context() else { return Ok(active.clone()) };
        use json_ld::syntax::IntoJson;
        let local = IntoJson::into_json(local.clone());
        let base = definition.base_url().copied();
        self.process(active, &local, base, propagate, propagate)
    }

    fn iri(&mut self, active: &Active, value: &str, relative: bool, vocab: bool) -> Result<Option<String>, EngineError> {
        use json_ld::syntax::ExpandableRef;
        self.ctx.charge_text(value.len(), Utf16::default())?;
        if let Some(&keyword) = FRAMING_KEYWORDS.iter().find(|k| **k == value) {
            return Ok(Some(keyword.to_owned()));
        }
        if let Some(&keyword) = self.aliases.get(value) {
            return Ok(Some(keyword.to_owned()));
        }
        let expandable = match Keyword::try_from(value) {
            Ok(keyword) => ExpandableRef::Keyword(keyword),
            Err(_) => ExpandableRef::String(value),
        };
        let mut warnings = ProcessorWarnings::default();
        let mut environment = json_ld::Environment { vocabulary: &mut self.vocabulary, loader: self.loader, warnings: &mut warnings };
        let term = expand_iri_simple::<json_ld::context_processing::Warning, _, _, _>(
            &mut environment, active, Nullable::Some(expandable), relative, vocab.then_some(Action::Keep),
        ).map_err(|_| invalid("Forbidden @vocab"))?;
        Ok(match term {
            Some(Term::Keyword(keyword)) => Some(keyword.into_str().to_owned()),
            Some(Term::Id(id)) => {
                use contextual::WithContext;
                Some(id.with(&self.vocabulary).to_string())
            }
            _ => None,
        })
    }

    fn value(&mut self, active: &Active, property: Option<&str>, value: &Json) -> Result<Json, EngineError> {
        let definition = property.and_then(|p| active.get(p));
        let typ = definition.as_ref().and_then(|d| d.typ()).cloned();
        if let (Some(Type::Id | Type::Vocab), Json::String(s)) = (&typ, value) {
            let vocab = matches!(typ, Some(Type::Vocab));
            let id = self.iri(active, s.as_str(), true, vocab)?;
            return Ok(single("@id", id.map_or(Json::Null, |id| text(&id))));
        }
        let mut members = vec![("@value".to_owned(), value.clone())];
        if let Some(Type::Iri(iri)) = typ {
            use json_ld::rdf_types::vocabulary::IriVocabulary;
            let iri = self.vocabulary.iri(&iri).ok_or_else(|| invalid("Unknown datatype"))?;
            members.push(("@type".to_owned(), text(iri.as_str())));
        } else if matches!(value, Json::String(_)) {
            let language = match definition.as_ref().and_then(|d| d.language()) {
                Some(Nullable::Null) => None,
                Some(Nullable::Some(l)) => Some(l.as_str().to_owned()),
                None => active.default_language().map(|l| l.as_str().to_owned()),
            };
            let direction = match definition.as_ref().and_then(|d| d.direction()) {
                Some(Nullable::Null) => None,
                Some(Nullable::Some(d)) => Some(d),
                None => active.default_base_direction(),
            };
            if let Some(language) = language {
                members.push(("@language".to_owned(), text(&language.to_lowercase())));
            }
            if let Some(direction) = direction {
                members.push(("@direction".to_owned(), text(&direction.to_string())));
            }
        }
        Ok(object(members))
    }

    /// Frame expansion: expansion that keeps wildcards, framing keywords and free-floating
    /// patterns. `frame` is false inside `@default`, whose content is data.
    fn expand(&mut self, active: &Active, property: Option<&str>, element: &Json, frame: bool, depth: usize) -> Result<Vec<Json>, EngineError> {
        let depth = step(depth, self.ctx)?;
        match element {
            Json::Null => Ok(Vec::new()),
            Json::Array(values) => {
                let list = property.and_then(|p| active.get(p)).is_some_and(|d| d.container().contains(ContainerKind::List));
                let mut out = Vec::new();
                for item in values {
                    let expanded = self.expand(active, property, item, frame, depth)?;
                    if list && item.is_array() {
                        out.push(single("@list", Json::Array(expanded)));
                    } else {
                        out.extend(expanded);
                    }
                }
                Ok(out)
            }
            Json::Object(_) => self.expand_object(active, property, element, frame, depth),
            _ if property.is_none_or(|p| p == "@graph") => Ok(Vec::new()),
            _ => Ok(vec![self.value(active, property, element)?]),
        }
    }

    fn expand_object(&mut self, active: &Active, property: Option<&str>, element: &Json, frame: bool, depth: usize) -> Result<Vec<Json>, EngineError> {
        let mut active = active.clone();
        if let Some(previous) = active.previous_context().cloned() {
            let mut revert = true;
            let count = element.as_object().map_or(0, Object::len);
            for (key, _) in entries(element) {
                let expanded = self.iri(&active, key, false, true)?;
                if expanded.as_deref() == Some("@value") || (count == 1 && expanded.as_deref() == Some("@id")) {
                    revert = false;
                }
            }
            if revert {
                active = previous;
            }
        }
        if let Some(local) = get(element, "@context") {
            let base = Some(self.base);
            active = self.process(&active, local, base, false, true)?;
        }
        let type_scoped = active.clone();
        let mut sorted: Vec<(&str, &Json)> = entries(element).filter(|(k, _)| *k != "@context").collect();
        sorted.sort_by_key(|(key, _)| *key);
        for (key, value) in &sorted {
            if self.iri(&type_scoped, key, false, true)?.as_deref() == Some("@type") {
                let mut terms: Vec<&str> = items(value).iter().filter_map(Json::as_str).collect();
                terms.sort_unstable();
                for term in terms {
                    if type_scoped.get(term).is_some_and(|d| d.context().is_some()) {
                        let definition = type_scoped.get(term).expect("checked");
                        use json_ld::syntax::IntoJson;
                        let local = IntoJson::into_json(definition.context().expect("checked").clone());
                        let base = definition.base_url().copied();
                        active = self.process(&active, &local, base, false, false)?;
                    }
                }
            }
        }
        let mut members = Members::new();
        let mut reverse = Members::new();
        self.expand_members(&active, &type_scoped, property, &sorted, frame, depth, &mut members, &mut reverse)?;
        if !reverse.is_empty() {
            members.insert("@reverse".into(), object(reverse));
        }
        if let Some(set) = members.remove("@set") {
            return Ok(items(&set).to_vec());
        }
        if !frame && matches!(members.get("@value"), Some(Json::Null)) {
            return Ok(Vec::new());
        }
        // A value object's datatype is one string, except in a frame's value pattern.
        if !frame && members.contains_key("@value") {
            if let Some([one]) = members.get("@type").map(items) {
                let one = one.clone();
                members.insert("@type".into(), one);
            }
        }
        if members.len() == 1 && members.contains_key("@language") {
            return Ok(Vec::new());
        }
        Ok(vec![object(members)])
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_members(&mut self, active: &Active, type_scoped: &Active, property: Option<&str>, element: &[(&str, &Json)], frame: bool, depth: usize, members: &mut Members, reverse: &mut Members) -> Result<(), EngineError> {
        let json_literal = element.iter().any(|(_, v)| v.as_str() == Some("@json"));
        for &(key, value) in element {
            let Some(expanded) = self.iri(active, key, false, true)? else {
                self.dropped(key);
                continue;
            };
            let arrayed = || Json::Array(items(value).to_vec());
            match expanded.as_str() {
                "@id" => {
                    let mut ids = Vec::new();
                    for item in items(value) {
                        match item {
                            Json::String(s) => ids.push(self.iri(active, s.as_str(), true, false)?.map_or(Json::Null, |i| text(&i))),
                            Json::Object(o) if frame && o.is_empty() => ids.push(item.clone()),
                            _ => return Err(invalid("Invalid @id value")),
                        }
                    }
                    let id = if frame { Json::Array(ids) } else { ids.pop().unwrap_or(Json::Null) };
                    members.insert(expanded, id);
                }
                "@type" => {
                    let mut types = Vec::new();
                    for item in items(value) {
                        match item {
                            Json::String(s) => types.push(self.iri(type_scoped, s.as_str(), true, true)?.map_or(Json::Null, |i| text(&i))),
                            Json::Object(o) if frame && o.is_empty() => types.push(item.clone()),
                            Json::Object(_) if frame => {
                                let mut defaults = Vec::new();
                                for (name, chosen) in entries(item) {
                                    if self.iri(type_scoped, name, false, true)?.as_deref() != Some("@default") {
                                        return Err(invalid("Invalid @type value"));
                                    }
                                    for one in items(chosen) {
                                        let one = one.as_str().ok_or_else(|| invalid("Invalid @type default"))?;
                                        defaults.extend(self.iri(type_scoped, one, true, true)?.map(|i| text(&i)));
                                    }
                                }
                                types.push(single("@default", Json::Array(defaults)));
                            }
                            _ => return Err(invalid("Invalid @type value")),
                        }
                    }
                    append(members, "@type", types);
                }
                "@value" => {
                    let value = if frame && !json_literal { arrayed() } else { value.clone() };
                    members.insert(expanded, value);
                }
                "@language" | "@direction" => {
                    let lower = |v: &Json| match v.as_str() {
                        Some(s) if expanded == "@language" => text(&s.to_lowercase()),
                        _ => v.clone(),
                    };
                    if value.is_null() {
                        continue;
                    }
                    let value = if frame { Json::Array(items(value).iter().map(lower).collect()) } else { lower(value) };
                    members.insert(expanded, value);
                }
                "@index" => { members.insert(expanded, value.clone()); }
                "@embed" | "@explicit" | "@omitDefault" | "@requireAll" => {
                    let values = items(value);
                    let valid = values.len() == 1 && (values[0].is_boolean() || (expanded == "@embed" && values[0].is_string()));
                    if frame && !valid {
                        return Err(invalid(format!("Invalid value of {expanded}")));
                    }
                    members.insert(expanded, arrayed());
                }
                "@list" => {
                    let list = self.expand(active, property, value, frame, depth)?;
                    members.insert(expanded, Json::Array(list));
                }
                "@set" => {
                    let set = self.expand(active, property, value, frame, depth)?;
                    append(members, "@set", set);
                }
                "@graph" => {
                    let graph = self.expand(active, Some("@graph"), value, frame, depth)?;
                    append(members, "@graph", graph);
                }
                "@included" => {
                    let included = self.expand(active, None, value, frame, depth)?;
                    append(members, "@included", included);
                }
                "@default" => {
                    // A default is data, expanded as a value of the property it belongs to.
                    let default = self.expand(active, property, value, false, depth)?;
                    append(members, "@default", default);
                }
                "@reverse" => {
                    let mut inner = Members::new();
                    let mut back = Members::new();
                    let mut sorted: Vec<(&str, &Json)> = entries(value).collect();
                    sorted.sort_by_key(|(k, _)| *k);
                    let depth = step(depth, self.ctx)?;
                    self.expand_members(active, type_scoped, property, &sorted, frame, depth, &mut inner, &mut back)?;
                    for (name, value) in inner {
                        append(reverse, &name, items(&value).to_vec());
                    }
                    for (name, value) in back {
                        append(members, &name, items(&value).to_vec());
                    }
                }
                "@nest" => {
                    let nested = self.scoped(active, key, true)?;
                    for one in items(value) {
                        if !one.is_object() {
                            return Err(invalid("Invalid @nest value"));
                        }
                        let mut sorted: Vec<(&str, &Json)> = entries(one).collect();
                        sorted.sort_by_key(|(k, _)| *k);
                        let depth = step(depth, self.ctx)?;
                        self.expand_members(&nested, type_scoped, property, &sorted, frame, depth, members, reverse)?;
                    }
                }
                name if name.starts_with('@') => {}
                name if !name.contains(':') => self.dropped(key),
                name => {
                    let name = name.to_owned();
                    let values = self.expand_property(active, key, value, frame, depth)?;
                    if active.get(key).is_some_and(|d| d.reverse_property()) {
                        append(reverse, &name, values);
                    } else {
                        append(members, &name, values);
                    }
                }
            }
        }
        Ok(())
    }

    fn expand_property(&mut self, active: &Active, key: &str, value: &Json, frame: bool, depth: usize) -> Result<Vec<Json>, EngineError> {
        let (container, json, index) = match active.get(key) {
            Some(d) => (
                Some(d.container()),
                matches!(d.typ(), Some(Type::Json)),
                d.index().map(|i| i.as_str().to_owned()),
            ),
            None => (None, false, None),
        };
        let has = |kind| container.is_some_and(|c| c.contains(kind));
        if json {
            return Ok(vec![object([("@type".to_owned(), text("@json")), ("@value".to_owned(), value.clone())])]);
        }
        let scoped = self.scoped(active, key, true)?;
        // A wildcard or pattern object is not a container map, even under a map container.
        let map = value.as_object().is_some() && entries(value).any(|(k, _)| !k.starts_with('@') || k == "@none");
        let mut values = if map && has(ContainerKind::Language) {
            let mut out = Vec::new();
            for (language, entry) in entries(value) {
                for one in items(entry) {
                    let mut members = vec![("@value".to_owned(), one.clone())];
                    if self.iri(&scoped, language, false, true)?.as_deref() != Some("@none") {
                        members.push(("@language".to_owned(), text(&language.to_lowercase())));
                    }
                    out.push(object(members));
                }
            }
            out
        } else if map && (has(ContainerKind::Index) || has(ContainerKind::Id) || has(ContainerKind::Type)) {
            let mut out = Vec::new();
            for (name, entry) in entries(value) {
                let none = self.iri(&scoped, name, false, true)?.as_deref() == Some("@none");
                let typed = if has(ContainerKind::Type) { self.scoped(&scoped, name, false)? } else { scoped.clone() };
                for mut one in self.expand(&typed, Some(key), entry, frame, depth)? {
                    if has(ContainerKind::Graph) && get(&one, "@graph").is_none() {
                        one = single("@graph", Json::Array(vec![one]));
                    }
                    let mut members: Members = entries(&one).map(|(k, v)| (k.to_owned(), v.clone())).collect();
                    if !none && has(ContainerKind::Id) {
                        let id = self.iri(&scoped, name, true, false)?.map_or(Json::Null, |i| text(&i));
                        members.entry("@id".into()).or_insert(if frame { Json::Array(vec![id]) } else { id });
                    } else if !none && has(ContainerKind::Type) {
                        let typ = self.iri(&scoped, name, true, true)?.map_or(Json::Null, |i| text(&i));
                        let mut types = vec![typ];
                        types.extend(members.get("@type").map(|t| items(t).to_vec()).unwrap_or_default());
                        members.insert("@type".into(), Json::Array(types));
                    } else if !none {
                        match index.as_deref() {
                            None | Some("@index") => { members.entry("@index".into()).or_insert(text(name)); }
                            Some(property) => {
                                let value = self.value(&scoped, Some(property), &text(name))?;
                                let property = self.iri(&scoped, property, false, true)?.ok_or_else(|| invalid("Invalid @index"))?;
                                append(&mut members, &property, vec![value]);
                            }
                        }
                    }
                    out.push(object(members));
                }
            }
            out
        } else {
            self.expand(&scoped, Some(key), value, frame, depth)?
        };
        if has(ContainerKind::List) && !(values.len() == 1 && get(&values[0], "@list").is_some()) && !value.is_null() {
            values = vec![single("@list", Json::Array(values))];
        }
        if has(ContainerKind::Graph) && !has(ContainerKind::Id) && !has(ContainerKind::Index) {
            values = values.into_iter().map(|v| single("@graph", Json::Array(vec![v]))).collect();
        }
        Ok(values)
    }
}

/// Frame flags and identifier/type patterns are checked before any subject is matched.
/// `@default` and `@value` hold data and are not entered.
fn validate_frame(value: &Json, options: &FramingOptions, depth: usize, ctx: &mut Context<'_>) -> Result<(), EngineError> {
    let depth = step(depth, ctx)?;
    if let Json::Array(values) = value {
        for item in values {
            validate_frame(item, options, depth, ctx)?;
        }
        return Ok(());
    }
    if value.as_object().is_none() {
        return Ok(());
    }
    for (key, wildcard_or) in [("@id", None), ("@type", Some("@json"))] {
        for item in get(value, key).map(items).unwrap_or_default() {
            let valid = item.is_object()
                || item.as_str().is_some_and(|s| Some(s) == wildcard_or || (is_absolute(s) && !s.starts_with("_:")));
            if !valid {
                return Err(invalid(format!("Invalid {key} in frame")));
            }
        }
    }
    for key in ["@explicit", "@requireAll", "@omitDefault"] {
        if get(value, key).is_some_and(|v| !matches!(items(v), [Json::Boolean(_)])) {
            return Err(invalid(format!("Invalid value of {key}")));
        }
    }
    let embed = options.flag_embed(value)?;
    if options.is_11 && matches!(embed, Embed::First | Embed::Last) {
        return Err(invalid("Invalid value of @embed for processing mode"));
    }
    for (key, child) in entries(value) {
        if !["@value", "@default", "@id", "@type", "@language", "@direction"].contains(&key) {
            validate_frame(child, options, depth, ctx)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Node map generation

#[derive(Default)]
struct Property {
    values: Vec<Json>,
    seen: BTreeSet<String>,
}

impl Property {
    /// Append `value` unless an equal value is present. Lists always repeat.
    fn add(&mut self, value: Json, ctx: &mut Context<'_>) -> Result<(), EngineError> {
        let mut key = String::new();
        if get(&value, "@list").is_none() {
            identity(&value, &mut key, 0, ctx)?;
            if !self.seen.insert(key) {
                return Ok(());
            }
        }
        self.values.push(value);
        Ok(())
    }
}

type Node = BTreeMap<String, Property>;
type Graph = BTreeMap<String, Node>;

#[derive(Default)]
struct NodeMap {
    graphs: BTreeMap<String, Graph>,
    labels: BTreeMap<String, String>,
    next: usize,
}

impl NodeMap {
    fn label(&mut self, old: Option<&str>) -> String {
        if let Some(found) = old.and_then(|o| self.labels.get(o)) {
            return found.clone();
        }
        let label = format!("_:b{}", self.next);
        self.next += 1;
        if let Some(old) = old {
            self.labels.insert(old.to_owned(), label.clone());
        }
        label
    }

    /// The node map label of an expanded node object.
    fn name(&mut self, node: &Json) -> String {
        match get(node, "@id").and_then(Json::as_str) {
            Some(id) if !id.starts_with("_:") => id.to_owned(),
            id => self.label(id),
        }
    }

    fn property(&mut self, graph: &str, subject: &str, property: &str) -> &mut Property {
        self.graphs.entry(graph.to_owned()).or_default()
            .entry(subject.to_owned()).or_default()
            .entry(property.to_owned()).or_default()
    }

    fn relabel(&mut self, iri: &str) -> String {
        if iri.starts_with("_:") { self.label(Some(iri)) } else { iri.to_owned() }
    }

    /// Add the node object `input`, known as `name`, to `graph`.
    fn node(&mut self, input: &Json, graph: &str, name: &str, depth: usize, ctx: &mut Context<'_>) -> Result<(), EngineError> {
        let depth = step(depth, ctx)?;
        ctx.charge_text(name.len(), Utf16::default())?;
        self.graphs.entry(graph.to_owned()).or_default().entry(name.to_owned()).or_default();
        let mut sorted: Vec<(&str, &Json)> = entries(input).filter(|(k, _)| *k != "@id").collect();
        sorted.sort_by_key(|(key, _)| *key);
        for (property, value) in sorted {
            match property {
                "@type" => {
                    for item in items(value) {
                        let Some(iri) = item.as_str() else { continue };
                        let iri = self.relabel(iri);
                        self.property(graph, name, "@type").add(text(&iri), ctx)?;
                    }
                }
                "@reverse" => {
                    for (reverse, values) in entries(value) {
                        for item in items(values) {
                            let other = self.name(item);
                            self.node(item, graph, &other, depth, ctx)?;
                            self.property(graph, &other, reverse).add(single("@id", text(name)), ctx)?;
                        }
                    }
                }
                "@graph" => {
                    self.graphs.entry(name.to_owned()).or_default();
                    for item in items(value) {
                        self.top(item, name, depth, ctx)?;
                    }
                }
                "@included" => {
                    for item in items(value) {
                        self.top(item, graph, depth, ctx)?;
                    }
                }
                "@index" => {
                    let index = self.property(graph, name, "@index");
                    if index.values.first().is_some_and(|existing| existing.as_str() != value.as_str()) {
                        return Err(invalid("Conflicting @index"));
                    }
                    index.values = vec![value.clone()];
                }
                keyword if keyword.starts_with('@') => {}
                _ => {
                    let property = self.relabel(property);
                    self.property(graph, name, &property);
                    for item in items(value) {
                        if let Some(item) = self.object(item, graph, depth, ctx)? {
                            self.property(graph, name, &property).add(item, ctx)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn top(&mut self, input: &Json, graph: &str, depth: usize, ctx: &mut Context<'_>) -> Result<(), EngineError> {
        if get(input, "@value").is_none() && get(input, "@list").is_none() && input.is_object() {
            let name = self.name(input);
            self.node(input, graph, &name, depth, ctx)?;
        } else if let Some(list) = get(input, "@list") {
            for item in items(list) {
                self.object(item, graph, depth, ctx)?;
            }
        }
        Ok(())
    }

    /// The node map form of a property value: node objects become references.
    fn object(&mut self, item: &Json, graph: &str, depth: usize, ctx: &mut Context<'_>) -> Result<Option<Json>, EngineError> {
        let depth = step(depth, ctx)?;
        if get(item, "@value").is_some() {
            let blank = get(item, "@type").and_then(Json::as_str).filter(|t| t.starts_with("_:"));
            return Ok(Some(match blank {
                Some(blank) => {
                    let label = self.label(Some(blank));
                    object(entries(item).map(|(k, v)| (k.to_owned(), if k == "@type" { text(&label) } else { v.clone() })))
                }
                // Language tags compare case-insensitively; use one spelling.
                None => object(entries(item).map(|(k, v)| {
                    let v = match v.as_str() {
                        Some(tag) if k == "@language" => text(&tag.to_lowercase()),
                        _ => v.clone(),
                    };
                    (k.to_owned(), v)
                })),
            }));
        }
        if let Some(list) = get(item, "@list") {
            let mut out = Vec::new();
            for one in items(list) {
                out.extend(self.object(one, graph, depth, ctx)?);
            }
            return Ok(Some(single("@list", Json::Array(out))));
        }
        if get(item, "@id").is_some_and(|id| id.as_str().is_none_or(str::is_empty)) {
            return Ok(None);
        }
        let name = self.name(item);
        self.node(item, graph, &name, depth, ctx)?;
        Ok(Some(single("@id", text(&name))))
    }

    /// The union of every graph, used unless the frame addresses the default graph.
    fn merged(&self, ctx: &mut Context<'_>) -> Result<Graph, EngineError> {
        let mut merged = Graph::new();
        for graph in self.graphs.values() {
            for (id, node) in graph {
                ctx.charge_work(1, Utf16::default())?;
                let target = merged.entry(id.clone()).or_default();
                for (property, values) in node {
                    let slot = target.entry(property.clone()).or_default();
                    if property == "@index" {
                        slot.values = values.values.clone();
                        continue;
                    }
                    for value in &values.values {
                        slot.add(value.clone(), ctx)?;
                    }
                }
            }
        }
        Ok(merged)
    }
}

// ---------------------------------------------------------------------------------------------
// Framing

#[derive(Clone, Copy, PartialEq, Eq)]
enum Embed {
    Once,
    Always,
    Never,
    First,
    Last,
}

impl Embed {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "@once" => Self::Once,
            "@always" => Self::Always,
            "@never" => Self::Never,
            "@first" => Self::First,
            "@last" => Self::Last,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Once => "@once",
            Self::Always => "@always",
            Self::Never => "@never",
            Self::First => "@first",
            Self::Last => "@last",
        }
    }
}

#[derive(Clone, Copy)]
struct FramingOptions {
    embed: Embed,
    explicit: bool,
    require_all: bool,
    omit_default: bool,
    is_11: bool,
}

impl FramingOptions {
    fn flag(frame: &Json, name: &str, default: bool) -> bool {
        match get(frame, name).map(items) {
            Some([Json::Boolean(value), ..]) => *value,
            _ => default,
        }
    }

    fn flag_embed(&self, frame: &Json) -> Result<Embed, EngineError> {
        match get(frame, "@embed").map(items) {
            None => Ok(self.embed),
            Some([Json::Boolean(true)]) => Ok(Embed::Once),
            Some([Json::Boolean(false)]) => Ok(Embed::Never),
            Some([Json::String(s)]) => Embed::parse(s.as_str()).ok_or_else(|| invalid("Invalid value of @embed")),
            _ => Err(invalid("Invalid value of @embed")),
        }
    }
}

#[derive(Clone, Copy)]
struct State<'a> {
    graph: &'a str,
    embedded: bool,
    top: bool,
    parent: Option<usize>,
    depth: usize,
}

struct Framer<'a, 'c> {
    graphs: &'a BTreeMap<String, Graph>,
    options: FramingOptions,
    /// Output node objects; parents hold placeholders so `@last` can replace an embed.
    arena: Vec<Members>,
    /// Per graph: embedded subject to its arena slot and its parent's.
    unique: BTreeMap<String, BTreeMap<String, (usize, Option<usize>)>>,
    stack: Vec<(String, String)>,
    /// Values visited. An ordinary context meters work without capping it, and `@always` can
    /// embed exponentially, so framing enforces its own ceiling.
    spent: usize,
    /// IRIs whose term definition maps them into an `@index` or `@type` container.
    value_containers: &'a BTreeSet<String>,
    ctx: &'a mut Context<'c>,
}

fn node_values<'a>(node: &'a Node, property: &str) -> &'a [Json] {
    node.get(property).map_or(&[], |p| &p.values)
}

/// The single frame object of an expanded frame.
fn frame_object(frame: &[Json]) -> Result<&Json, EngineError> {
    match frame {
        [one] if one.is_object() => Ok(one),
        _ => Err(invalid("A JSON-LD frame must be a single object")),
    }
}

/// A node pattern that is more than a wildcard: it names an identifier, type or property.
fn constrains_node(pattern: &Json) -> bool {
    entries(pattern).any(|(key, _)| key == "@id" || key == "@type" || !key.starts_with('@'))
}

fn is_wildcard(value: &Json) -> bool {
    value.as_object().is_some_and(Object::is_empty)
}

impl Framer<'_, '_> {
    fn spend(&mut self, amount: usize) -> Result<(), EngineError> {
        self.spent = self.spent.saturating_add(amount);
        if self.spent > self.ctx.limits().max_constraint_steps || self.arena.len() > self.ctx.limits().max_values {
            return Err(EngineError::new("RESOURCE_LIMIT", Utf16::default(), "JSON-LD framing exceeds the work limit"));
        }
        self.ctx.charge_work(amount, Utf16::default())
    }

    /// Charge for copying or comparing a whole value.
    fn weigh(&mut self, value: &Json) -> Result<(), EngineError> {
        match value {
            Json::String(s) => self.spend(1 + s.len() / 16),
            Json::Number(n) => self.spend(1 + n.as_str().len() / 16),
            Json::Array(values) => {
                self.spend(1)?;
                values.iter().try_for_each(|v| self.weigh(v))
            }
            Json::Object(_) => {
                self.spend(1)?;
                entries(value).try_for_each(|(key, v)| {
                    self.spend(key.len() / 16)?;
                    self.weigh(v)
                })
            }
            _ => self.spend(1),
        }
    }

    fn value_match(&mut self, pattern: &Json, value: &Json) -> Result<bool, EngineError> {
        let alternatives = |key: &str| get(pattern, key).map(items).unwrap_or_default();
        let json_pattern = get(pattern, "@type").is_some_and(|t| items(t).iter().any(|t| t.as_str() == Some("@json")));
        let values: &[Json] = match get(pattern, "@value") {
            Some(v) if json_pattern => std::slice::from_ref(v),
            Some(v) => items(v),
            None => &[],
        };
        let (types, languages) = (alternatives("@type"), alternatives("@language"));
        self.spend(1 + values.len() + types.len() + languages.len())?;
        if values.is_empty() && types.is_empty() && languages.is_empty() {
            return Ok(true);
        }
        let Some(actual) = get(value, "@value") else { return Ok(false) };
        let mut found = values.first().is_some_and(is_wildcard);
        for expected in values {
            if !found {
                self.weigh(actual)?;
                self.weigh(expected)?;
                found = same(actual, expected, self.ctx)?;
            }
        }
        let tag = |key: &str, expected: &[Json]| match get(value, key).and_then(Json::as_str) {
            None => expected.is_empty(),
            Some(actual) => expected.first().is_some_and(is_wildcard) || expected.iter().any(|e| e.as_str() == Some(actual)),
        };
        Ok(found && tag("@type", types) && tag("@language", languages))
    }

    fn node_match(&mut self, graph: &str, pattern: &Json, value: &Json, require_all: bool, depth: usize) -> Result<bool, EngineError> {
        let graphs = self.graphs;
        self.spend(1)?;
        let Some(id) = get(value, "@id").and_then(Json::as_str) else { return Ok(false) };
        match graphs.get(graph).and_then(|g| g.get(id)) {
            Some(node) => self.matches(graph, id, node, pattern, require_all, depth),
            None => Ok(false),
        }
    }

    /// Frame matching (framing algorithm, "node pattern" rules).
    fn matches(&mut self, graph: &str, id: &str, node: &Node, frame: &Json, require_all: bool, depth: usize) -> Result<bool, EngineError> {
        let depth = step(depth, self.ctx)?;
        self.spend(node.len() + 1 + frame.as_object().map_or(0, Object::len))?;
        let mut wildcard = true;
        let mut matches_some = false;
        let mut keys: Vec<(&str, &Json)> = entries(frame).collect();
        keys.sort_by_key(|(key, _)| *key);
        for (key, pattern) in keys {
            let patterns = items(pattern);
            // `@id` and `@type` compare every pattern with every value.
            self.spend(patterns.len().saturating_mul(1 + if key == "@type" { node_values(node, key).len() } else { 0 }))?;
            let matched;
            if key == "@id" {
                matched = patterns.first().is_none_or(is_wildcard) || patterns.iter().any(|p| p.as_str() == Some(id));
                if !require_all {
                    return Ok(matched);
                }
            } else if key == "@type" {
                wildcard = false;
                let types = node_values(node, "@type");
                matched = match patterns {
                    [] if !types.is_empty() => return Ok(false),
                    [] => true,
                    [one] if is_wildcard(one) => !types.is_empty(),
                    _ => patterns.iter().any(|p| get(p, "@default").is_some() || types.iter().any(|t| t.as_str() == p.as_str())),
                };
                if !require_all {
                    return Ok(matched);
                }
            } else if key.starts_with('@') {
                continue;
            } else {
                wildcard = false;
                let values = node_values(node, key);
                let first = patterns.first();
                if let Some(first) = first {
                    frame_object(std::slice::from_ref(first))?;
                }
                if values.is_empty() && first.is_some_and(|f| get(f, "@default").is_some()) {
                    continue;
                }
                if !values.is_empty() && patterns.is_empty() {
                    return Ok(false);
                }
                matched = match first {
                    None => true,
                    Some(this) => {
                        if let Some(list) = get(this, "@list") {
                            let pattern = items(list).first();
                            let actual = values.first().and_then(|v| get(v, "@list")).map(items);
                            let mut any = false;
                            if let (Some(pattern), Some(actual)) = (pattern, actual) {
                                for item in actual {
                                    any = any || if get(pattern, "@value").is_some() {
                                        self.value_match(pattern, item)?
                                    } else {
                                        self.node_match(graph, pattern, item, require_all, depth)?
                                    };
                                }
                            }
                            any
                        } else if get(this, "@value").is_some() {
                            let mut any = false;
                            for value in values {
                                any = any || self.value_match(this, value)?;
                            }
                            any
                        } else if constrains_node(this) {
                            let mut any = false;
                            for value in values {
                                any = any || self.node_match(graph, this, value, require_all, depth)?;
                            }
                            any
                        } else {
                            !values.is_empty()
                        }
                    }
                };
            }
            if !matched && require_all {
                return Ok(false);
            }
            matches_some = matches_some || matched;
        }
        Ok(wildcard || matches_some)
    }

    fn slot(index: usize) -> Json {
        single(SLOT, Json::Number(json_ld::syntax::NumberBuf::try_from(index as u64).expect("integer")))
    }

    fn emit(&mut self, members: Members) -> Json {
        self.arena.push(members);
        Self::slot(self.arena.len() - 1)
    }

    /// `@last`: turn an earlier embed back into a reference and forget what it contained.
    fn remove_embed(&mut self, graph: &str, id: &str) -> Result<(), EngineError> {
        self.spend(self.unique.get(graph).map_or(0, BTreeMap::len))?;
        let Some(unique) = self.unique.get(graph) else { return Ok(()) };
        let Some(&(index, _)) = unique.get(id) else { return Ok(()) };
        self.arena[index].retain(|key, _| key == "@id");
        let mut removed = vec![index];
        while let Some(parent) = removed.pop() {
            self.spend(self.unique[graph].len())?;
            self.unique.get_mut(graph).expect("embedding graph").retain(|_, (child, of)| {
                let dependent = *of == Some(parent);
                if dependent {
                    removed.push(*child);
                }
                !dependent
            });
        }
        Ok(())
    }

    /// An implicit frame inherits the flags of the frame above it.
    fn implicit(flags: FramingOptions) -> Vec<Json> {
        vec![object([
            ("@embed".to_owned(), Json::Array(vec![text(flags.embed.name())])),
            ("@explicit".to_owned(), Json::Array(vec![Json::Boolean(flags.explicit)])),
            ("@requireAll".to_owned(), Json::Array(vec![Json::Boolean(flags.require_all)])),
        ])]
    }

    fn frame(&mut self, state: State<'_>, subjects: &[&str], frame: &[Json]) -> Result<Vec<Json>, EngineError> {
        let depth = step(state.depth, self.ctx)?;
        let graphs = self.graphs;
        let frame = frame_object(frame)?;
        let flags = FramingOptions {
            embed: self.options.flag_embed(frame)?,
            explicit: FramingOptions::flag(frame, "@explicit", self.options.explicit),
            require_all: FramingOptions::flag(frame, "@requireAll", self.options.require_all),
            ..self.options
        };
        let Some(nodes) = graphs.get(state.graph) else { return Ok(Vec::new()) };
        let mut matches = BTreeMap::new();
        for &id in subjects {
            if let Some(node) = nodes.get(id) {
                if self.matches(state.graph, id, node, frame, flags.require_all, depth)? {
                    matches.insert(id, node);
                }
            }
        }
        let mut output = Vec::new();
        for (id, node) in matches {
            self.spend(1 + node.values().map(|p| p.values.len()).sum::<usize>())?;
            self.ctx.charge_text(id.len(), Utf16::default())?;
            // Each top-level match is its own embedding scope.
            if state.top {
                self.unique.clear();
            }
            let unique = self.unique.entry(state.graph.to_owned()).or_default();
            let embedded_before = unique.contains_key(id);
            if !state.embedded && embedded_before {
                continue;
            }
            let reference = Members::from([("@id".to_owned(), text(id))]);
            let circular = self.stack.iter().any(|(g, s)| g == state.graph && s == id);
            if state.embedded
                && (flags.embed == Embed::Never || circular || (matches!(flags.embed, Embed::First | Embed::Once) && embedded_before))
            {
                output.push(self.emit(reference));
                continue;
            }
            if flags.embed == Embed::Last && embedded_before {
                self.remove_embed(state.graph, id)?;
            }
            let index = self.arena.len();
            self.arena.push(reference);
            self.unique.entry(state.graph.to_owned()).or_default().insert(id.to_owned(), (index, state.parent));
            self.stack.push((state.graph.to_owned(), id.to_owned()));
            let child = State { graph: state.graph, embedded: true, top: false, parent: Some(index), depth };
            let nested = State { embedded: false, ..child };
            let mut members = Members::new();

            // The subject names a graph.
            if let Some(graph_nodes) = graphs.get(id) {
                let subframe = match get(frame, "@graph") {
                    None => (state.graph != "@merged").then(|| object([])),
                    Some(graph) => (id != "@merged" && id != "@default")
                        .then(|| items(graph).first().filter(|g| g.is_object()).cloned().unwrap_or_else(|| object([]))),
                };
                if let Some(subframe) = subframe {
                    let ids: Vec<&str> = graph_nodes.keys().map(String::as_str).collect();
                    let framed = self.frame(State { graph: id, ..nested }, &ids, std::slice::from_ref(&subframe))?;
                    if !framed.is_empty() {
                        append(&mut members, "@graph", framed);
                    }
                }
            }
            if let Some(included) = get(frame, "@included") {
                let framed = self.frame(nested, subjects, items(included))?;
                if !framed.is_empty() {
                    append(&mut members, "@included", framed);
                }
            }

            for (property, values) in node {
                if property == "@index" || property == "@type" {
                    values.values.iter().try_for_each(|v| self.weigh(v))?;
                }
                if property == "@index" {
                    if let Some(value) = values.values.first() {
                        members.insert(property.clone(), value.clone());
                    }
                    continue;
                }
                if property == "@type" {
                    append(&mut members, property, values.values.clone());
                    continue;
                }
                let pattern = get(frame, property).map(items);
                if flags.explicit && pattern.is_none() {
                    continue;
                }
                let implicit = Self::implicit(flags);
                for value in &values.values {
                    let subframe = pattern.unwrap_or(&implicit);
                    if let Some(list) = get(value, "@list") {
                        let list_frame = pattern
                            .and_then(<[Json]>::first)
                            .and_then(|p| get(p, "@list"))
                            .map_or(implicit.as_slice(), items);
                        let mut framed = Vec::new();
                        for item in items(list) {
                            self.ctx.charge_work(1, Utf16::default())?;
                            match get(item, "@id").and_then(Json::as_str).filter(|_| is_reference(item)) {
                                Some(id) => framed.extend(self.frame(child, &[id], list_frame)?),
                                None => {
                                    self.weigh(item)?;
                                    framed.push(item.clone());
                                }
                            }
                        }
                        append(&mut members, property, vec![single("@list", Json::Array(framed))]);
                    } else if let Some(id) = get(value, "@id").and_then(Json::as_str).filter(|_| is_reference(value)) {
                        let framed = self.frame(child, &[id], subframe)?;
                        if !framed.is_empty() {
                            append(&mut members, property, framed);
                        }
                    } else if let Some(first) = subframe.first() {
                        if self.value_match(first, value)? {
                            self.weigh(value)?;
                            append(&mut members, property, vec![value.clone()]);
                        }
                    }
                }
            }

            self.defaults(frame, &mut members)?;

            // Reverse properties: nodes referring to this subject.
            if let Some(patterns) = get(frame, "@reverse") {
                let mut reverse = Members::new();
                for (property, subframe) in entries(patterns) {
                    for (other, candidate) in nodes {
                        self.spend(1 + node_values(candidate, property).len())?;
                        if node_values(candidate, property).iter().any(|v| get(v, "@id").and_then(Json::as_str) == Some(id)) {
                            let framed = self.frame(child, &[other], items(subframe))?;
                            append(&mut reverse, property, framed);
                        }
                    }
                }
                if !reverse.is_empty() {
                    members.insert("@reverse".into(), object(reverse));
                }
            }

            self.arena[index].extend(members);
            output.push(Self::slot(index));
            self.stack.pop();
        }
        Ok(output)
    }

    /// Absent properties named by the frame take `@default`, or `null`.
    fn defaults(&mut self, frame: &Json, members: &mut Members) -> Result<(), EngineError> {
        for (property, pattern) in entries(frame) {
            self.spend(1)?;
            let next = items(pattern).first();
            let default = next.and_then(|n| get(n, "@default"));
            if (property.starts_with('@') && !(property == "@type" && default.is_some())) || members.contains_key(property) {
                continue;
            }
            let omit = next.map_or(self.options.omit_default, |n| FramingOptions::flag(n, "@omitDefault", self.options.omit_default));
            if omit {
                continue;
            }
            if let Some(default) = default {
                self.weigh(default)?;
            }
            // Under an `@index` or `@type` container the null keeps the literal marker form.
            let literal = self.value_containers.contains(property);
            let null = || single(if literal { VALUE_SLOT } else { SLOT }, Json::Null);
            let values = match default {
                Some(default) => items(default)
                    .iter()
                    .map(|d| if keys_are(d, "@value") && get(d, "@value").and_then(Json::as_str) == Some("@null") { null() } else { d.clone() })
                    .collect(),
                // A wildcard pattern for an absent property: `null` marks that it was asked for.
                None => vec![null()],
            };
            append(members, property, values);
        }
        Ok(())
    }

    /// Replace placeholders with their nodes.
    fn materialize(&mut self, value: &Json, depth: usize) -> Result<Json, EngineError> {
        let depth = step(depth, self.ctx)?;
        Ok(match value {
            Json::Array(values) => Json::Array(values.iter().map(|v| self.materialize(v, depth)).collect::<Result<_, _>>()?),
            Json::Object(_) => {
                if let Some(Json::Number(index)) = get(value, SLOT) {
                    let index: usize = index.as_str().parse().map_err(|_| invalid("Invalid embed"))?;
                    // Each slot has one placeholder, so its members can be moved out.
                    let members = std::mem::take(&mut self.arena[index]);
                    let mut out = Object::new();
                    for (key, value) in &members {
                        out.push(key.as_str().into(), self.materialize(value, depth)?);
                    }
                    Json::Object(out)
                } else if get(value, "@value").is_some() {
                    value.clone()
                } else {
                    let mut out = Object::new();
                    for (key, value) in entries(value) {
                        out.push(key.into(), self.materialize(value, depth)?);
                    }
                    Json::Object(out)
                }
            }
            Json::String(s) => {
                self.ctx.charge_text(s.len(), Utf16::default())?;
                value.clone()
            }
            _ => value.clone(),
        })
    }
}

fn count_blank_labels(value: &Json, counts: &mut BTreeMap<String, usize>) {
    match value {
        Json::Array(values) => values.iter().for_each(|v| count_blank_labels(v, counts)),
        Json::Object(_) if get(value, "@value").is_none() => {
            for (key, child) in entries(value) {
                if key == "@id" || key == "@type" {
                    for label in items(child).iter().filter_map(Json::as_str).filter(|s| s.starts_with("_:")) {
                        *counts.entry(label.to_owned()).or_default() += 1;
                    }
                } else {
                    count_blank_labels(child, counts);
                }
            }
        }
        _ => {}
    }
}

/// Drop `@id` blank labels that occur once.
fn prune(value: &Json, counts: &BTreeMap<String, usize>) -> Json {
    match value {
        Json::Array(values) => Json::Array(values.iter().map(|v| prune(v, counts)).collect()),
        Json::Object(_) if get(value, "@value").is_none() => object(
            entries(value)
                .filter(|(key, child)| !(*key == "@id" && child.as_str().is_some_and(|id| counts.get(id) == Some(&1))))
                .map(|(key, child)| (key.to_owned(), prune(child, counts))),
        ),
        _ => value.clone(),
    }
}

/// Where `defaults` wants a `null`: an object keyed by `SLOT`, which no expanded input can hold
/// outside a literal. Each compaction writes its own marker there.
fn mark_nulls(value: &Json, marker: &str, next: &mut usize, literals: &BTreeSet<usize>) -> Json {
    match value {
        Json::Array(values) => Json::Array(values.iter().map(|v| mark_nulls(v, marker, next, literals)).collect()),
        Json::Object(_) if get(value, SLOT) == Some(&Json::Null) || get(value, VALUE_SLOT) == Some(&Json::Null) => {
            let index = *next;
            *next += 1;
            let literal = literals.contains(&index) || get(value, VALUE_SLOT).is_some();
            single(if literal { "@value" } else { "@id" }, text(&format!("{marker}{index}")))
        }
        Json::Object(_) if get(value, "@value").is_none() => {
            object(entries(value).map(|(key, child)| (key.to_owned(), mark_nulls(child, marker, next, literals))))
        }
        _ => value.clone(),
    }
}

/// ID containers move a reference's blank label to a map key. Find the affected
/// defaults in the compacted output, including those under scoped contexts.
fn map_nulls(first: &Json, second: &Json, literals: &mut BTreeSet<usize>) {
    match (first, second) {
        (Json::Array(left), Json::Array(right)) => {
            for (left, right) in left.iter().zip(right) {
                map_nulls(left, right, literals);
            }
        }
        (Json::Object(_), Json::Object(_)) => {
            for ((left_key, left), (right_key, right)) in entries(first).zip(entries(second)) {
                if left_key == right_key {
                    map_nulls(left, right, literals);
                } else if let Some(index) = null_marker_index(left_key, right_key) {
                    literals.insert(index);
                }
            }
        }
        _ => {}
    }
}

fn null_marker_index(first: &str, second: &str) -> Option<usize> {
    let index = first.strip_prefix(NULL[0])?;
    if second.strip_prefix(NULL[1])? != index {
        return None;
    }
    index.parse().ok()
}

/// Number the placeholders in marking order and keep the ones under an `@index` or `@type`
/// container, whose compaction output lifts back onto the full IRI.
fn lifted_slots(value: &Json, lifted: &mut BTreeSet<usize>, next: &mut usize) {
    match value {
        Json::Array(values) => values.iter().for_each(|v| lifted_slots(v, lifted, next)),
        Json::Object(_) if get(value, SLOT) == Some(&Json::Null) || get(value, VALUE_SLOT) == Some(&Json::Null) => {
            if get(value, VALUE_SLOT) == Some(&Json::Null) {
                lifted.insert(*next);
            }
            *next += 1;
        }
        Json::Object(_) if get(value, "@value").is_none() => {
            for (_, child) in entries(value) {
                lifted_slots(child, lifted, next);
            }
        }
        _ => {}
    }
}

/// One of these markers, restored as the reference's bare `null` rather than an `@none` entry.
fn lifted_marker(value: &str, lifted: &BTreeSet<usize>) -> bool {
    let Some(rest) = value.strip_prefix(NULL[0]).or_else(|| value.strip_prefix(NULL[1])) else {
        return false;
    };
    rest.parse::<usize>().is_ok_and(|index| lifted.contains(&index))
}

/// An `@index` or `@type` container cannot hold the reference's `@null`, so compaction folds
/// its marker into a single-entry `@none` map. Undo that fold: the value returns bare on the
/// property's full IRI, empty when arrays stay expanded.
fn lift_container_nulls(value: &Json, lifted: &BTreeSet<usize>, none_alias: &str, aliases: &BTreeMap<String, String>) -> Json {
    match value {
        Json::Array(values) => Json::Array(values.iter().map(|v| lift_container_nulls(v, lifted, none_alias, aliases)).collect()),
        Json::Object(_) => {
            let mut out = Object::new();
            for (key, child) in entries(value) {
                let replacement = match child {
                    Json::Object(map) if map.len() == 1 => entries(child).find_map(|(alias, inner)| {
                        (alias == none_alias).then_some(()).and_then(|()| match inner {
                            Json::String(marker) if lifted_marker(marker, lifted) => Some(Json::Null),
                            Json::Array(items)
                                if !items.is_empty()
                                    && items.iter().all(|v| matches!(v, Json::String(s) if lifted_marker(s, lifted))) =>
                            {
                                Some(Json::Array(Vec::new()))
                            }
                            _ => None,
                        })
                    }),
                    _ => None,
                };
                if let Some(replacement) = replacement {
                    out.push((aliases.get(key).cloned().unwrap_or_else(|| key.to_owned())).into(), replacement);
                } else {
                    out.push(key.into(), lift_container_nulls(child, lifted, none_alias, aliases));
                }
            }
            Json::Object(out)
        }
        _ => value.clone(),
    }
}

/// With array compaction disabled, a marker string under an ordinary property
/// is in an array. A bare marker in a singleton object therefore identifies an
/// @id or @value wrapper, using whichever keyword alias compaction selected.
fn wrapped_nulls(first: &Json, second: &Json, wrapped: &mut BTreeSet<usize>) {
    if first == second {
        return;
    }
    match (first, second) {
        (Json::Array(left), Json::Array(right)) => {
            for (left, right) in left.iter().zip(right) {
                wrapped_nulls(left, right, wrapped);
            }
        }
        (Json::Object(left), Json::Object(right)) => {
            for (left_entry, right_entry) in left.iter().zip(right.iter()) {
                if left_entry.key != right_entry.key {
                    continue;
                }
                if left.len() == 1 && right.len() == 1 {
                    if let (Some(a), Some(b)) = (left_entry.value.as_str(), right_entry.value.as_str()) {
                        if let Some(index) = null_marker_index(a, b) {
                            wrapped.insert(index);
                        }
                    }
                }
                wrapped_nulls(&left_entry.value, &right_entry.value, wrapped);
            }
        }
        _ => {}
    }
}

/// Merge the two compactions: what differs between them came from a marker and is `null`, dropped
/// from arrays. Everything equal is kept as it is.
fn restore_nulls(first: Json, second: &Json, wrapped: &BTreeSet<usize>) -> Result<Json, EngineError> {
    if first == *second {
        return Ok(first);
    }
    let unrepresentable = || invalid("A null default cannot be represented under this context");
    Ok(match (first, second) {
        (Json::String(_), Json::String(_)) => Json::Null,
        (Json::Array(values), Json::Array(others)) if values.len() == others.len() => {
            let mut out = Vec::new();
            for (value, other) in values.into_iter().zip(others) {
                let marked = value != *other;
                let restored = restore_nulls(value, other, wrapped)?;
                if !(marked && restored.is_null()) {
                    out.push(restored);
                }
            }
            Json::Array(out)
        }
        (first @ Json::Object(_), second @ Json::Object(_)) => {
            let (left, right): (Vec<_>, Vec<_>) = (entries(&first).collect(), entries(second).collect());
            if left.len() != right.len() || left.iter().zip(&right).any(|(l, r)| l.0 != r.0) {
                return Err(unrepresentable());
            }
            if let ([(_, Json::String(a))], [(_, Json::String(b))]) = (left.as_slice(), right.as_slice()) {
                if null_marker_index(a.as_str(), b.as_str()).is_some_and(|index| wrapped.contains(&index)) {
                    return Ok(Json::Null);
                }
            }
            let mut out = Vec::new();
            for ((key, value), (_, other)) in left.into_iter().zip(right) {
                out.push((key.to_owned(), restore_nulls(value.clone(), other, wrapped)?));
            }
            object(out)
        }
        _ => return Err(unrepresentable()),
    })
}

/// The shortest, lexically least alias of a keyword, as compaction would choose it.
fn keyword_alias(active: &Active, keyword: Keyword) -> String {
    use json_ld::context::BindingRef;
    active.definitions().iter()
        .filter_map(|binding| match binding {
            BindingRef::Normal(key, definition) if definition.value == Some(Term::Keyword(keyword)) => Some(key.as_str()),
            _ => None,
        })
        .min_by_key(|key| (key.len(), *key))
        .map_or_else(|| keyword.into_str().to_owned(), str::to_owned)
}

fn parse_json(source: &Utf16, ctx: &mut Context<'_>) -> Result<Json, EngineError> {
    ctx.charge_text(source.len(), Utf16::default())?;
    let source = source.to_utf8().map_err(|_| error("JSONLD_SOURCE", "JSON is not well-formed UTF-16"))?;
    Ok(Json::parse_str(&source).map_err(|e| error_owned("JSONLD_SOURCE", e.to_string()))?.0)
}

/// A tag of JSON-LD's `alnum{1,8}` subtags that the processor's stricter BCP47 check refused.
fn is_accepted_language_warning(message: &str) -> bool {
    message.strip_prefix("invalid language tag `")
        .and_then(|rest| rest.split_once('`'))
        .is_some_and(|(tag, _)| {
            tag.split('-').enumerate().all(|(i, part)| {
                (1..=8).contains(&part.len())
                    && part.chars().all(|c| c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
            })
        })
}

struct Request<'a> {
    source: &'a Json,
    frame: &'a Json,
    options: FramingOptions,
    frame_default: bool,
    omit_graph: bool,
    prune: bool,
    ordered: bool,
    compact_arrays: bool,
    compact_to_relative: bool,
}

fn expanded_document(processor: &mut Processor<'_, '_>, value: Json) -> Result<json_ld::ExpandedDocument<IriIndex, BlankIdIndex>, EngineError> {
    json_ld::ExpandedDocument::try_from_json_in(&mut processor.vocabulary, value)
        .map_err(|_| invalid("The framed result is not expanded JSON-LD"))
}

/// Frame the expanded source and compact the result with the frame's context.
fn run(processor: &mut Processor<'_, '_>, expanded: &Json, request: &Request<'_>) -> Result<Json, EngineError> {
    let root = Active::new(Some(processor.base));
    let context = get(request.frame, "@context").cloned().unwrap_or_else(|| object([]));
    let base = Some(processor.base);
    let mut active = processor.process(&Active::new(None), &context, base, false, true)?;
    processor.free_floating(&root, request.source, 0)?;
    let mut addresses_default = false;
    for (key, _) in entries(request.frame) {
        addresses_default |= processor.iri(&active, key, false, true)?.as_deref() == Some("@graph");
    }
    let mut frame = processor.expand(&root, None, request.frame, true, 0)?;
    if let [only] = frame.as_slice() {
        if let Some(graph) = get(only, "@graph").filter(|_| keys_are(only, "@graph")) {
            frame = items(graph).to_vec();
        }
    }
    let options = request.options;
    for pattern in &frame {
        validate_frame(pattern, &options, 0, processor.ctx)?;
    }

    let mut map = NodeMap::default();
    map.graphs.insert("@default".into(), Graph::new());
    for item in items(expanded) {
        map.top(item, "@default", 0, processor.ctx)?;
    }
    let graph = if request.frame_default || addresses_default { "@default" } else { "@merged" };
    if graph == "@merged" {
        let merged = map.merged(processor.ctx)?;
        map.graphs.insert(graph.into(), merged);
    }
    let subjects: Vec<&str> = map.graphs[graph].keys().map(String::as_str).collect();
    // A null default under an `@index` or `@type` container must compact like the pinned
    // processor's `@null`: a bare value on the full IRI, never an `@none` entry of the map.
    let mut value_containers = BTreeSet::new();
    let mut aliases = BTreeMap::new();
    for binding in active.definitions() {
        let json_ld::context::BindingRef::Normal(key, definition) = binding else { continue };
        let Some(Term::Id(id)) = definition.value.as_ref() else { continue };
        use contextual::WithContext;
        let iri = id.with(&processor.vocabulary).to_string();
        if definition.container.contains(ContainerKind::Index) || definition.container.contains(ContainerKind::Type) {
            value_containers.insert(iri.clone());
        }
        aliases.insert(key.to_string(), iri);
    }
    let mut framer = Framer {
        graphs: &map.graphs,
        options,
        arena: Vec::new(),
        unique: BTreeMap::new(),
        stack: Vec::new(),
        spent: 0,
        value_containers: &value_containers,
        ctx: processor.ctx,
    };
    let framed = framer.frame(State { graph, embedded: false, top: true, parent: None, depth: 0 }, &subjects, &frame)?;
    let mut framed = framer.materialize(&Json::Array(framed), 0)?;
    if request.prune {
        let mut counts = BTreeMap::new();
        count_blank_labels(&framed, &mut counts);
        framed = prune(&framed, &counts);
    }

    let mut lifted = BTreeSet::new();
    lifted_slots(&framed, &mut lifted, &mut 0);

    let mut literals = BTreeSet::new();
    let mut null_count = 0;
    let marked = mark_nulls(&framed, NULL[0], &mut null_count, &literals);
    let document = expanded_document(processor, marked)?;
    if request.compact_to_relative && active.base_iri().is_none() {
        active.set_base_iri(Some(processor.base));
    }
    let compaction = json_ld::compaction::Options {
        processing_mode: processor.mode,
        compact_to_relative: request.compact_to_relative,
        compact_arrays: request.compact_arrays,
        ordered: request.ordered,
    };
    let compact = |processor: &mut Processor<'_, '_>, document: &json_ld::ExpandedDocument<IriIndex, BlankIdIndex>, options| {
        futures::executor::block_on(document.objects().compact_fragment_full(
            &mut processor.vocabulary, &active, &active, None, processor.loader, options,
        ))
        .map_err(|e| invalid(e.to_string()))
    };
    let mut compacted = compact(processor, &document, compaction)?;
    if null_count > 0 {
        let compact_marked = |processor: &mut Processor<'_, '_>, marker: &str, literals: &BTreeSet<usize>, options| {
            let marked = mark_nulls(&framed, marker, &mut 0, literals);
            let document = expanded_document(processor, marked)?;
            compact(processor, &document, options)
        };
        let mut other = compact_marked(processor, NULL[1], &literals, compaction)?;
        map_nulls(&compacted, &other, &mut literals);
        if !literals.is_empty() {
            // Only the defaults consumed as map keys need a literal marker.
            compacted = compact_marked(processor, NULL[0], &literals, compaction)?;
            other = compact_marked(processor, NULL[1], &literals, compaction)?;
        }
        let mut wrapped = BTreeSet::new();
        if compaction.compact_arrays {
            let options = json_ld::compaction::Options { compact_arrays: false, ..compaction };
            let first = compact_marked(processor, NULL[0], &literals, options)?;
            let second = compact_marked(processor, NULL[1], &literals, options)?;
            wrapped_nulls(&first, &second, &mut wrapped);
        } else {
            wrapped_nulls(&compacted, &other, &mut wrapped);
        }
        if !lifted.is_empty() {
            let none_alias = keyword_alias(&active, Keyword::None);
            compacted = lift_container_nulls(&compacted, &lifted, &none_alias, &aliases);
            other = lift_container_nulls(&other, &lifted, &none_alias, &aliases);
        }
        compacted = restore_nulls(compacted, &other, &wrapped)?;
    }

    let graph_alias = keyword_alias(&active, Keyword::Graph);
    let mut result = match compacted {
        Json::Array(mut values) if request.omit_graph && request.compact_arrays && values.len() == 1 => values.remove(0),
        Json::Array(values) => single(&graph_alias, Json::Array(values)),
        value if !request.omit_graph => single(&graph_alias, Json::Array(vec![value])),
        value => value,
    };
    let has_context = !matches!(&context, Json::Null)
        && !is_wildcard(&context)
        && !context.as_array().is_some_and(|a| a.is_empty());
    if let (true, Json::Object(object)) = (has_context, &mut result) {
        object.insert_front("@context".into(), context);
    }
    Ok(result)
}

/// Propose a framed view of the source. The source and contexts stay archived in the candidate.
#[allow(clippy::too_many_arguments)]
pub fn propose_jsonld_framing(
    document: &Value,
    frame_source: &Utf16,
    loss_policy: &Utf16,
    explicit: bool,
    require_all: bool,
    omit_default: bool,
    ordered: bool,
    omit_graph: Option<bool>,
    prune_blank_node_identifiers: Option<bool>,
    frame_default: bool,
    compact_arrays: bool,
    compact_to_relative: bool,
    embed: &Utf16,
    runtime: &JsonLdRuntime,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    if loss_policy != &Utf16::from("report") && loss_policy != &Utf16::from("reject") {
        return Err(error("JSONLD_OPTIONS", "Invalid framing loss policy"));
    }
    let embed = embed.to_utf8().ok().and_then(|e| Embed::parse(&e))
        .ok_or_else(|| error("JSONLD_OPTIONS", "Invalid @embed option"))?;
    let frame_tree = NativeJsonTree::parse_json(frame_source.units(), ctx)?;
    if !matches!(frame_tree.root(), NativeJsonNode::Object(_)) {
        return Err(error("JSONLD_OPTIONS", "A JSON-LD frame must be an object"));
    }
    let frame = parse_json(frame_source, ctx)?;
    // Rejection is decided below, over the warnings framing reports.
    let expanded = propose_jsonld_expansion(document, &Utf16::from("report"), runtime, ctx)?;

    let mut framing_options = vec![
        ("embed", Value::string_utf8(embed.name())),
        ("explicit", Value::Bool(explicit)),
        ("requireAll", Value::Bool(require_all)),
        ("omitDefault", Value::Bool(omit_default)),
        ("frameDefault", Value::Bool(frame_default)),
        ("ordered", Value::Bool(ordered)),
        ("compactArrays", Value::Bool(compact_arrays)),
        ("compactToRelative", Value::Bool(compact_to_relative)),
    ];
    framing_options.extend(omit_graph.map(|v| ("omitGraph", Value::Bool(v))));
    framing_options.extend(prune_blank_node_identifiers.map(|v| ("pruneBlankNodeIdentifiers", Value::Bool(v))));

    let mut resources = Vec::new();
    if let Some(Value::Array(used)) = field(&expanded, "resourcesUsed") {
        for url in used {
            resources.push(copy_json(url, ctx)?);
        }
    }
    let mut diagnostics = Vec::new();
    let mut warnings = BTreeSet::new();
    if let Some(Value::Array(found)) = field(&expanded, "diagnostics") {
        for item in found {
            let code = string(field(item, "code")).and_then(|c| c.to_utf8().ok()).unwrap_or_default();
            match code.as_str() {
                "JSONLD_EXPANSION" => {}
                "JSONLD_EXPANSION_BLOCKED" => {
                    let message = string(field(item, "message")).and_then(|c| c.to_utf8().ok()).unwrap_or_default();
                    diagnostics.push(report_diagnostic("JSONLD_FRAMING_BLOCKED", &message, "error"));
                }
                "JSONLD_EVENT" => {
                    let message = string(field(item, "message")).and_then(|c| c.to_utf8().ok()).unwrap_or_default();
                    // The processor repeats some warnings, and warns about short language
                    // tags that JSON-LD accepts and framing preserves.
                    if !is_accepted_language_warning(&message) && warnings.insert(message) {
                        diagnostics.push(copy_json(item, ctx)?);
                    }
                }
                _ => diagnostics.push(copy_json(item, ctx)?),
            }
        }
    }

    let mut candidate = None;
    if let Some(expanded_candidate) = field(&expanded, "candidate") {
        let source = payload_from_valid_document(expanded_candidate, ctx)?.root.render_compact(ctx)?;
        let expanded_root = parse_json(&source, ctx)?;
        let payload = payload_from_valid_document(document, ctx)?;
        let (_, loader, base, processor_options) = processor_input(&payload, ctx)?;
        let mode = processor_options.processing_mode;
        let is_11 = mode != json_ld::ProcessingMode::JsonLd1_0;
        let mut vocabulary = LexicalVocabulary::new();
        let base = vocabulary.insert(base.as_iri());
        let source_text = if NativeJsonTree::parse_json(payload.original_source.units(), ctx)? == payload.root {
            clone_text(&payload.original_source, ctx)?
        } else {
            payload.root.render_compact(ctx)?
        };
        let source = parse_json(&source_text, ctx)?;
        let request = Request {
            source: &source,
            frame: &frame,
            options: FramingOptions { embed, explicit, require_all, omit_default, is_11 },
            frame_default,
            omit_graph: omit_graph.unwrap_or(is_11),
            prune: prune_blank_node_identifiers.unwrap_or(is_11),
            ordered,
            compact_arrays,
            compact_to_relative,
        };
        let mut processor = Processor {
            vocabulary,
            loader: &loader,
            mode,
            base,
            warnings: ProcessorWarnings::default(),
            aliases: BTreeMap::new(),
            events: Vec::new(),
            ctx: &mut *ctx,
        };
        let outcome = run(&mut processor, &expanded_root, &request);
        // The frame's contexts report their own warnings. The processor cannot know framing
        // keywords, so aliasing one is not a warning.
        let context_warnings = std::mem::take(&mut processor.warnings.messages).into_iter().filter(|message| {
            !is_accepted_language_warning(message)
                && !FRAMING_KEYWORDS.iter().any(|k| *message == format!("keyword-like value `{k}`"))
        });
        for event in context_warnings.chain(std::mem::take(&mut processor.events)) {
            if warnings.insert(event.clone()) {
                diagnostics.push(report_diagnostic("JSONLD_EVENT", &event, "warning"));
            }
        }
        for url in used_context_urls(&loader, ctx)? {
            let url = Value::String(url);
            if !resources.contains(&url) {
                resources.push(url);
            }
        }
        match outcome {
            Ok(_) if loss_policy == &Utf16::from("reject") && !warnings.is_empty() => {
                diagnostics.push(report_diagnostic("JSONLD_FRAMING_BLOCKED", "A processor warning was rejected by lossPolicy", "error"));
            }
            Ok(result) => {
                let printed = print_json_bounded(&result, ctx)?;
                let root = NativeJsonTree::parse_json(printed.units(), ctx)?;
                let mut framed = copy_json(document, ctx)?;
                set_field(find_payload_mut(&mut framed)?, "root", root.tagged_value_preserving_extras(ctx)?)?;
                if !runtime.inspect_document(&framed, ctx)?.valid {
                    return Err(error("JSONLD_FRAME", "Framed candidate failed core validation"));
                }
                diagnostics.push(report_diagnostic(
                    "JSONLD_FRAMING",
                    "Framed candidate is a selected view with full source/context archives retained. Framing may merge named graphs, omit properties, introduce defaults and change embedding. This is not a lossless replacement or RDF equivalence proof.",
                    "warning",
                ));
                candidate = Some(framed);
            }
            Err(failure) if failure.code == INVALID => {
                for url in loader.missing.borrow().iter() {
                    let message = format!("No supplied context for {}", url.to_utf8().unwrap_or_default());
                    diagnostics.push(report_diagnostic("JSONLD_CONTEXT_MISSING", &message, "error"));
                }
                diagnostics.push(report_diagnostic("JSONLD_FRAMING_BLOCKED", &failure.message.to_utf8().unwrap_or_default(), "error"));
            }
            Err(failure) => return Err(failure),
        }
    }

    let mut report = vec![
        ("source", copy_json(document, ctx)?),
        ("frame", frame_tree.tagged_value_preserving_extras(ctx)?),
        ("framingOptions", Value::Object(framing_options.into_iter().map(|(k, v)| (Utf16::from(k), v)).collect())),
        ("lossPolicy", Value::String(clone_text(loss_policy, ctx)?)),
        ("status", Value::string_utf8(if candidate.is_some() { "candidate" } else { "blocked" })),
        ("complete", Value::Bool(false)),
        ("resourcesUsed", Value::Array(resources)),
        ("diagnostics", Value::Array(diagnostics)),
    ];
    report.extend(candidate.map(|c| ("candidate", c)));
    Ok(Value::Object(report.into_iter().map(|(k, v)| (Utf16::from(k), v)).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{Limits, ResourceProfile};

    #[test]
    fn last_embed_charges_each_dependent_scan_before_mutating() {
        let limits = Limits { max_constraint_steps: 6, ..Limits::ordinary() };
        let mut ctx = Context::with_limits(ResourceProfile::Cooperative, limits).unwrap();
        let value_containers = BTreeSet::new();
        let mut framer = Framer {
            graphs: &BTreeMap::new(),
            options: FramingOptions {
                embed: Embed::Last, explicit: false, require_all: false, omit_default: false, is_11: false,
            },
            arena: vec![Members::new()],
            unique: BTreeMap::from([("@default".into(), BTreeMap::from([
                ("urn:root".into(), (0, None)),
                ("urn:child".into(), (1, Some(0))),
                ("urn:grandchild".into(), (2, Some(1))),
            ]))]),
            stack: Vec::new(),
            spent: 0,
            value_containers: &value_containers,
            ctx: &mut ctx,
        };

        assert_eq!(framer.remove_embed("@default", "urn:root").unwrap_err().code, "RESOURCE_LIMIT");
        let unique = &framer.unique["@default"];
        assert!(!unique.contains_key("urn:child"));
        assert!(unique.contains_key("urn:grandchild"));
    }
}
