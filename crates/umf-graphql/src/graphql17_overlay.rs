//! Bounded lexical compatibility overlay for GraphQL.js 17 additions that
//! Apollo Compiler 1.33.1 does not model. It never interprets strings/comments.
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Token {
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub depth: usize,
    pub paren_depth: usize,
    pub bracket_depth: usize,
}
#[derive(Clone, Copy, Debug)]
pub enum OverlayKind {
    DirectiveExtension,
    DirectiveDefinitionApplications,
}
#[derive(Clone, Debug)]
pub struct Overlay {
    pub kind: OverlayKind,
    pub start: usize,
    pub end: usize,
    pub raw: String,
    pub anchor: usize,
    pub name: String,
}
#[derive(Clone, Debug)]
pub struct Scan {
    pub masked: String,
    pub overlays: Vec<Overlay>,
    pub tokens: Vec<Token>,
}

pub fn scan_and_mask(source: &str, max_tokens: usize) -> Result<Scan, String> {
    scan_and_mask_metered(source, max_tokens, 128)
}
pub fn scan_and_mask_with_limits(
    source: &str,
    max_tokens: usize,
    max_depth: usize,
) -> Result<Scan, String> {
    scan_and_mask_metered(source, max_tokens, max_depth)
}
fn scan_and_mask_metered(
    source: &str,
    max_tokens: usize,
    max_depth: usize,
) -> Result<Scan, String> {
    let tokens = lex(source, max_tokens, max_depth)?;
    let mut replacements = Vec::<(usize, usize, Overlay)>::new();
    let mut i = 0;
    while i < tokens.len() {
        if top_level(&tokens[i]) && seq(&tokens, i, &["extend", "directive", "@"]) {
            let start = i;
            let end = statement_end(&tokens, i, source.len());
            let at = tokens
                .get(i + 3)
                .ok_or("missing directive extension name")?;
            let overlay = Overlay {
                kind: OverlayKind::DirectiveExtension,
                start: tokens[start].start,
                end,
                raw: source[tokens[start].start..end].to_owned(),
                anchor: tokens[start].start,
                name: tokens[i + 3].text.clone(),
            };
            if at.text.is_empty() {
                return Err("invalid directive extension".into());
            }
            replacements.push((overlay.start, overlay.end, overlay));
            i = next_token(&tokens, end);
            continue;
        }
        if top_level(&tokens[i])
            && tokens[i].text == "directive"
            && tokens.get(i + 1).is_some_and(|t| t.text == "@")
        {
            let boundary = declaration_boundary(&tokens, i + 2);
            if let Some(on) =
                ((i + 2)..boundary).find(|&j| top_level(&tokens[j]) && tokens[j].text == "on")
            {
                if let Some(app) =
                    ((on + 1)..boundary).find(|&j| top_level(&tokens[j]) && tokens[j].text == "@")
                {
                    let end = directive_apps_end(&tokens, app, source.len());
                    let overlay = Overlay {
                        kind: OverlayKind::DirectiveDefinitionApplications,
                        start: tokens[app].start,
                        end,
                        raw: source[tokens[app].start..end].to_owned(),
                        anchor: tokens[i].start,
                        name: tokens[i + 2].text.clone(),
                    };
                    replacements.push((overlay.start, overlay.end, overlay));
                    i = next_token(&tokens, end);
                    continue;
                }
            }
        }
        i += 1;
    }
    let mut bytes = source.as_bytes().to_vec();
    let overlays = replacements.iter().map(|x| x.2.clone()).collect::<Vec<_>>();
    for (start, end, _) in replacements {
        for b in &mut bytes[start..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    let masked = String::from_utf8(bytes).map_err(|_| "masking changed UTF-8 validity")?;
    Ok(Scan {
        masked,
        overlays,
        tokens,
    })
}
fn top_level(t: &Token) -> bool {
    t.depth == 0 && t.paren_depth == 0 && t.bracket_depth == 0
}
fn seq(t: &[Token], i: usize, w: &[&str]) -> bool {
    w.iter()
        .enumerate()
        .all(|(n, s)| t.get(i + n).is_some_and(|x| x.text == *s))
}
fn next_token(t: &[Token], end: usize) -> usize {
    t.iter().position(|x| x.start >= end).unwrap_or(t.len())
}
fn statement_end(t: &[Token], i: usize, _source_len: usize) -> usize {
    let mut j = i + 1;
    let mut parens = 0i32;
    while j < t.len() {
        let x = t[j].text.as_str();
        if top_level(&t[j]) && j > i + 1 && parens == 0 && top_start(t, j) {
            break;
        }
        if x == "(" {
            parens += 1
        } else if x == ")" {
            parens -= 1
        }
        j += 1;
    }
    t.get(j.saturating_sub(1))
        .map(|token| token.end)
        .unwrap_or(0)
}
fn top_start(t: &[Token], i: usize) -> bool {
    if i > 0
        && matches!(
            t[i - 1].text.as_str(),
            "@" | "extend"
                | "schema"
                | "scalar"
                | "type"
                | "interface"
                | "union"
                | "enum"
                | "input"
                | "directive"
        )
    {
        return false;
    }
    matches!(
        t[i].text.as_str(),
        "schema"
            | "scalar"
            | "type"
            | "interface"
            | "union"
            | "enum"
            | "input"
            | "directive"
            | "extend"
    )
}
fn directive_apps_end(t: &[Token], i: usize, _source_len: usize) -> usize {
    let mut j = i;
    let mut parens = 0i32;
    while j < t.len() {
        let x = t[j].text.as_str();
        if top_level(&t[j]) && j > i && parens == 0 && top_start(t, j) {
            break;
        }
        if x == "(" {
            parens += 1
        } else if x == ")" {
            parens -= 1
        }
        j += 1;
    }
    t.get(j.saturating_sub(1))
        .map(|token| token.end)
        .unwrap_or(0)
}
fn lex(s: &str, limit: usize, max_depth: usize) -> Result<Vec<Token>, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut brackets = 0usize;
    while i < b.len() {
        if b[i].is_ascii_whitespace() || b[i] == b',' {
            i += 1;
            continue;
        }
        if b[i] == b'#' {
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                i += 1
            }
            continue;
        }
        let start = i;
        if b[i] == b'"' {
            if s[i..].starts_with("\"\"\"") {
                i += 3;
                while i + 2 < b.len() {
                    if s[i..].starts_with("\\\"\"\"") {
                        i += 4;
                        continue;
                    }
                    if s[i..].starts_with("\"\"\"") {
                        break;
                    }
                    i += s[i..].chars().next().unwrap().len_utf8()
                }
                if i + 2 >= b.len() {
                    return Err("unterminated block string".into());
                }
                i += 3
            } else {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 1;
                        if i < b.len() {
                            i += s[i..].chars().next().unwrap().len_utf8()
                        }
                    } else if b[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += s[i..].chars().next().unwrap().len_utf8()
                    }
                }
            }
        } else if b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 128 {
            i += s[i..].chars().next().unwrap().len_utf8();
            while i < b.len() {
                let c = s[i..].chars().next().unwrap();
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8()
                } else {
                    break;
                }
            }
        } else {
            i += 1
        }
        let text = s[start..i].to_owned();
        if text == "}" {
            depth = depth.saturating_sub(1)
        }
        if text == ")" {
            parens = parens.saturating_sub(1)
        }
        if text == "]" {
            brackets = brackets.saturating_sub(1)
        }
        out.push(Token {
            text,
            start,
            end: i,
            depth,
            paren_depth: parens,
            bracket_depth: brackets,
        });
        if out.len() > limit {
            return Err("GraphQL token limit exceeded".into());
        }
        match out.last().unwrap().text.as_str() {
            "{" => depth += 1,
            "(" => parens += 1,
            "[" => brackets += 1,
            _ => {}
        }
        if depth.saturating_add(parens).saturating_add(brackets) > max_depth {
            return Err("GraphQL nesting depth limit exceeded".into());
        }
    }
    Ok(out)
}
fn declaration_boundary(tokens: &[Token], from: usize) -> usize {
    (from..tokens.len())
        .find(|&j| top_level(&tokens[j]) && top_start(tokens, j))
        .unwrap_or(tokens.len())
}

/// Reparse an overlay directive list in a synthetic scalar declaration using
/// Apollo's standard grammar, then return only its location-free Directive nodes.
pub fn parse_overlay_directives(raw: &str) -> Result<Vec<Value>, String> {
    let source = format!("scalar __UmfOverlay {raw}");
    let ast = crate::apollo_mapper::parse_sdl(&source)?;
    let defs = ast
        .get("definitions")
        .and_then(Value::as_array)
        .ok_or("overlay parse returned no definitions")?;
    Ok(defs
        .first()
        .and_then(|x| x.get("directives"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

pub fn directive_extension_node(raw: &str) -> Result<Value, String> {
    let mut i = 0;
    let b = raw.as_bytes();
    while i < b.len() && !b[i].is_ascii_whitespace() {
        i += 1
    }
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1
    }
    if !raw[i..].starts_with("directive") {
        return Err("expected extend directive".into());
    }
    i += "directive".len();
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1
    }
    if b.get(i) != Some(&b'@') {
        return Err("expected @ directive name".into());
    }
    i += 1;
    let start = i;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
        i += 1
    }
    let name = &raw[start..i];
    let directives = parse_overlay_directives(&raw[i..])?;
    Ok(
        json!({"kind":"DirectiveExtension","name":{"kind":"Name","value":name},"directives":directives}),
    )
}

/// Parse the Apollo-compatible masked document, then reinsert extension nodes
/// and directive-definition applications in original declaration order.
pub fn parse_with_overlay(source: &str, max_tokens: usize) -> Result<(Value, Scan), String> {
    let scan = scan_and_mask(source, max_tokens)?;
    parse_scan(source, scan)
}
pub fn parse_with_overlay_limits(
    source: &str,
    max_tokens: usize,
    max_depth: usize,
) -> Result<(Value, Scan), String> {
    let scan = scan_and_mask_with_limits(source, max_tokens, max_depth)?;
    parse_scan(source, scan)
}
fn parse_scan(source: &str, scan: Scan) -> Result<(Value, Scan), String> {
    let mut doc = match crate::apollo_mapper::parse_sdl(&scan.masked) {
        Ok(doc) => doc,
        Err(first) => {
            // A document whose every declaration is a retained overlay statement
            // leaves no parseable declaration behind. Give Apollo a discardable
            // anchor instead; genuine syntax errors stay errors because the anchor
            // does not repair them.
            let anchored = format!("scalar __UmfOverlayDocumentAnchor\n{}", scan.masked);
            match crate::apollo_mapper::parse_sdl(&anchored) {
                Ok(mut anchored_doc) => {
                    let is_anchor = anchored_doc
                        .get("definitions")
                        .and_then(Value::as_array)
                        .is_some_and(|defs| {
                            defs.len() == 1
                                && defs[0].get("kind").and_then(Value::as_str)
                                    == Some("ScalarTypeDefinition")
                                && defs[0].pointer("/name/value").and_then(Value::as_str)
                                    == Some("__UmfOverlayDocumentAnchor")
                        });
                    // The retry may only rescue a document whose residual text
                    // declares nothing: any definition surviving beside the anchor
                    // belongs to the source and must not ship inside an anchored
                    // parse, so keep the original failure.
                    if !is_anchor {
                        return Err(first);
                    }
                    if let Some(defs) = anchored_doc
                        .get_mut("definitions")
                        .and_then(Value::as_array_mut)
                    {
                        defs.clear();
                    }
                    anchored_doc
                }
                Err(_) => return Err(first),
            }
        }
    };
    let base = doc
        .get_mut("definitions")
        .and_then(Value::as_array_mut)
        .ok_or("parsed document has no definitions")?;
    let mut defs = std::mem::take(base);
    // Locate declaration starts from the unmasked lexical stream. Native
    // directive-definition applications anchor to their owning definition even
    // though their byte range occurs later in that declaration.
    let starts = declaration_starts(&scan.tokens);
    let mut merged = Vec::new();
    let mut base_index = 0usize;
    for pos in starts {
        if let Some(extension) = scan
            .overlays
            .iter()
            .find(|o| matches!(o.kind, OverlayKind::DirectiveExtension) && o.anchor == pos)
        {
            merged.push(directive_extension_node(&extension.raw)?);
            continue;
        }
        let masked_out = scan.overlays.iter().any(|o| {
            matches!(o.kind, OverlayKind::DirectiveExtension) && o.start <= pos && pos < o.end
        });
        if masked_out {
            continue;
        }
        if base_index < defs.len() {
            let mut node = defs[base_index].clone();
            base_index += 1;
            if let Some(app) = scan.overlays.iter().find(|o| {
                matches!(o.kind, OverlayKind::DirectiveDefinitionApplications) && o.anchor == pos
            }) {
                let ds = parse_overlay_directives(&app.raw)?;
                let obj = node
                    .as_object_mut()
                    .ok_or("definition AST node is not object")?;
                let existing = obj.entry("directives").or_insert_with(|| json!([]));
                existing
                    .as_array_mut()
                    .ok_or("directive list is not array")?
                    .extend(ds);
            }
            merged.push(node);
        }
    }
    if base_index != defs.len() {
        return Err("Could not align SDL declaration tokens with Apollo AST".into());
    }
    if merged.is_empty() {
        return Err("SDL document must contain at least one definition".into());
    }
    *doc.get_mut("definitions")
        .and_then(Value::as_array_mut)
        .unwrap() = merged;
    Ok((doc, scan))
}
fn declaration_starts(tokens: &[Token]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if top_level(&tokens[i]) && top_start(tokens, i) {
            out.push(tokens[i].start);
            if tokens[i].text == "extend" {
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Schema-mode interpretation starts with Apollo's complete standards-based
/// validation of the normalized SDL, then applies OneOf's GraphQL 2025 rules to
/// the retained authored AST. Fragment mode intentionally skips composition.
pub fn validate_profile(source: &str, ast: &Value, mode: &str) -> Vec<String> {
    validate_profile_with_limits(source, ast, mode, 1_000_000, 128)
}
pub fn validate_profile_with_limit(
    source: &str,
    ast: &Value,
    mode: &str,
    max_tokens: usize,
) -> Vec<String> {
    validate_profile_with_limits(source, ast, mode, max_tokens, 128)
}
pub fn validate_profile_with_limits(
    source: &str,
    ast: &Value,
    mode: &str,
    max_tokens: usize,
    max_depth: usize,
) -> Vec<String> {
    if mode == "fragment" {
        return Vec::new();
    }
    let normalized = match scan_and_mask_with_limits(source, max_tokens, max_depth) {
        Ok(x) => x.masked,
        Err(e) => return vec![e],
    };
    if normalized.trim().is_empty() {
        // Every declaration was a retained overlay statement, so schema mode has
        // nothing to validate. Report that plainly instead of letting Apollo
        // surface an unexpected end of input from an empty validation source.
        return vec![
            "schema mode requires at least one SDL declaration; an overlay-only document imports in fragment mode".to_string(),
        ];
    }
    let validation_source = apollo_validation_source(&normalized, ast);
    let mut errors = crate::apollo_mapper::validate_schema(&validation_source)
        .err()
        .unwrap_or_default();
    errors.extend(default_value_issues(ast, max_depth));
    if let Some(defs) = ast.get("definitions").and_then(Value::as_array) {
        for d in defs {
            if d.get("kind").and_then(Value::as_str) != Some("InputObjectTypeDefinition") {
                continue;
            }
            let one_of = d
                .get("directives")
                .and_then(Value::as_array)
                .is_some_and(|ds| {
                    ds.iter().any(|x| {
                        x.get("name")
                            .and_then(|n| n.get("value"))
                            .and_then(Value::as_str)
                            == Some("oneOf")
                    })
                });
            if !one_of {
                continue;
            }
            if let Some(fields) = d.get("fields").and_then(Value::as_array) {
                for f in fields {
                    let name = f
                        .get("name")
                        .and_then(|n| n.get("value"))
                        .and_then(Value::as_str)
                        .unwrap_or("<unknown>");
                    let non_null = f
                        .get("type")
                        .and_then(|value| value.get("kind"))
                        .and_then(Value::as_str)
                        == Some("NonNullType");
                    if non_null {
                        errors.push(format!("@oneOf input field {name} must be nullable"));
                    }
                    if !f.get("defaultValue").is_none() {
                        errors.push(format!(
                            "@oneOf input field {name} must not define a default value"
                        ));
                    }
                }
            }
        }
    }
    errors
}

/// Validate every retained `defaultValue` literal against its declared input
/// type. Apollo Compiler parses SDL without enforcing the specification's
/// "Values Type" rules for default literals, so a string default on a built-in
/// `Int` argument would otherwise import successfully. This pass mirrors the
/// GraphQL.js 17 schema validation Apollo predates: nulls under non-null types
/// at any depth, missing required input-object fields, OneOf shapes, signed
/// 32-bit `Int` range and circular input-object defaults are refused when the
/// target type is declared in this document. Custom and undeclared scalars stay
/// opaque because their literals carry source meaning the adapter must
/// preserve. Literal recursion stops at the document nesting limit so a deeply
/// nested default cannot exhaust the stack.
pub fn default_value_issues(ast: &Value, max_depth: usize) -> Vec<String> {
    let ctx = DefaultCheckContext::collect(ast, max_depth);
    let mut out = Vec::new();
    if let Some(defs) = ast.get("definitions").and_then(Value::as_array) {
        for (index, definition) in defs.iter().enumerate() {
            ctx.check_input_values(definition, &format!("/definitions/{index}"), &mut out);
        }
    }
    out.extend(ctx.circular_reference_issues());
    out
}

const INT_MIN: i64 = -2_147_483_648;
const INT_MAX: i64 = 2_147_483_647;

#[derive(Clone)]
struct InputFieldDef {
    name: String,
    ty: Value,
    default: Option<Value>,
}

#[derive(Default)]
struct DefaultCheckContext {
    enums: std::collections::HashMap<String, Vec<String>>,
    inputs: std::collections::HashMap<String, Vec<InputFieldDef>>,
    one_ofs: std::collections::HashSet<String>,
    max_depth: usize,
}

fn type_name(ty: &Value) -> Option<&str> {
    match ty.get("kind").and_then(Value::as_str)? {
        "NamedType" => ty.pointer("/name/value").and_then(Value::as_str),
        _ => None,
    }
}

impl DefaultCheckContext {
    fn collect(ast: &Value, max_depth: usize) -> Self {
        let mut ctx = Self {
            max_depth,
            ..Self::default()
        };
        if let Some(defs) = ast.get("definitions").and_then(Value::as_array) {
            for d in defs {
                match d.get("kind").and_then(Value::as_str) {
                    Some("EnumTypeDefinition") | Some("EnumTypeExtension") => {
                        if let (Some(name), Some(values)) = (
                            d.pointer("/name/value").and_then(Value::as_str),
                            d.get("values").and_then(Value::as_array),
                        ) {
                            let entry = ctx.enums.entry(name.to_owned()).or_default();
                            for v in values {
                                if let Some(vn) = v.pointer("/name/value").and_then(Value::as_str) {
                                    entry.push(vn.to_owned());
                                }
                            }
                        }
                    }
                    Some("InputObjectTypeDefinition") | Some("InputObjectTypeExtension") => {
                        if let (Some(name), Some(fields)) = (
                            d.pointer("/name/value").and_then(Value::as_str),
                            d.get("fields").and_then(Value::as_array),
                        ) {
                            // `@oneOf` is a definition-level property in GraphQL.js;
                            // extensions merge fields but never introduce the constraint.
                            if d.get("kind").and_then(Value::as_str)
                                == Some("InputObjectTypeDefinition")
                                && d.get("directives")
                                    .and_then(Value::as_array)
                                    .is_some_and(|ds| {
                                        ds.iter().any(|x| {
                                            x.pointer("/name/value").and_then(Value::as_str)
                                                == Some("oneOf")
                                        })
                                    })
                            {
                                ctx.one_ofs.insert(name.to_owned());
                            }
                            let entry = ctx.inputs.entry(name.to_owned()).or_default();
                            for f in fields {
                                if let Some(fn_) = f.pointer("/name/value").and_then(Value::as_str)
                                {
                                    entry.push(InputFieldDef {
                                        name: fn_.to_owned(),
                                        ty: f.get("type").cloned().unwrap_or(Value::Null),
                                        default: f
                                            .get("defaultValue")
                                            .filter(|v| !v.is_null())
                                            .cloned(),
                                    });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        ctx
    }

    /// Walk any node looking for `InputValueDefinition` entries and validate
    /// their default literals. Field arguments, directive-definition arguments
    /// and input-object fields all share this shape.
    fn check_input_values(&self, node: &Value, path: &str, out: &mut Vec<String>) {
        match node {
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    self.check_input_values(item, &format!("{path}/{i}"), out);
                }
            }
            Value::Object(m) => {
                if node.get("kind").and_then(Value::as_str) == Some("InputValueDefinition") {
                    if let Some(default) = node.get("defaultValue").filter(|v| !v.is_null()) {
                        let ty = node.get("type").cloned().unwrap_or(Value::Null);
                        let name = node
                            .pointer("/name/value")
                            .and_then(Value::as_str)
                            .unwrap_or("<unknown>");
                        if let Some(error) = self.check_literal(default, &ty, 0) {
                            out.push(format!(
                                "default value for {name} at {path} is invalid: {error}"
                            ));
                        }
                    }
                }
                for (k, v) in m {
                    self.check_input_values(v, &format!("{path}/{k}"), out);
                }
            }
            _ => {}
        }
    }

    /// Returns `None` when the literal matches the type, otherwise the reason.
    /// Mirrors GraphQL.js 17 `validateInputLiteral`: a null under a non-null
    /// type fails at any depth, lists accept a bare value as single-element
    /// coercion, input objects must carry every required field, and OneOf
    /// objects carry exactly one non-null field. `depth` counts literal
    /// nestings and stops at the document nesting limit.
    fn check_literal(&self, value: &Value, ty: &Value, depth: usize) -> Option<String> {
        if depth > self.max_depth {
            return Some(format!(
                "default value nesting exceeds the depth limit of {}",
                self.max_depth
            ));
        }
        match ty.get("kind").and_then(Value::as_str)? {
            "NonNullType" => {
                if value.get("kind").and_then(Value::as_str) == Some("NullValue") {
                    return Some("a non-null type cannot declare a null default value".into());
                }
                self.check_literal(value, ty.get("type").unwrap_or(&Value::Null), depth)
            }
            "ListType" => {
                let inner = ty.get("type").unwrap_or(&Value::Null);
                if value.get("kind").and_then(Value::as_str) == Some("NullValue") {
                    // A nullable list accepts null without inspecting elements.
                    return None;
                }
                if value.get("kind").and_then(Value::as_str) == Some("ListValue") {
                    if let Some(items) = value.get("values").and_then(Value::as_array) {
                        for (i, item) in items.iter().enumerate() {
                            if let Some(error) = self.check_literal(item, inner, depth + 1) {
                                return Some(format!("list element {i}: {error}"));
                            }
                        }
                    }
                    None
                } else {
                    // A bare value coerces to a single-element list.
                    self.check_literal(value, inner, depth + 1)
                }
            }
            "NamedType" => {
                let name = type_name(ty)?;
                if value.get("kind").and_then(Value::as_str) == Some("NullValue") {
                    return None;
                }
                match name {
                    "Int" => {
                        if value.get("kind").and_then(Value::as_str) != Some("IntValue") {
                            return Some(format!("expected an integer value for `{name}`"));
                        }
                        let raw = value.get("value").and_then(Value::as_str).unwrap_or("");
                        match raw.parse::<i64>() {
                            Ok(n) if (INT_MIN..=INT_MAX).contains(&n) => {}
                            _ => {
                                return Some(format!(
                                    "Int cannot represent non 32-bit signed integer value: {raw}"
                                ))
                            }
                        }
                    }
                    "Float" => {
                        if !matches!(
                            value.get("kind").and_then(Value::as_str),
                            Some("IntValue") | Some("FloatValue")
                        ) {
                            return Some(format!("expected a numeric value for `{name}`"));
                        }
                    }
                    "String" | "ID" => {
                        let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
                        let ok = kind == "StringValue" || (name == "ID" && kind == "IntValue");
                        if !ok {
                            return Some(format!("expected a string value for `{name}`"));
                        }
                    }
                    "Boolean" => {
                        if value.get("kind").and_then(Value::as_str) != Some("BooleanValue") {
                            return Some(format!("expected a boolean value for `{name}`"));
                        }
                    }
                    other => {
                        if let Some(members) = self.enums.get(other) {
                            let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
                            let member = value.get("value").and_then(Value::as_str).unwrap_or("");
                            if kind != "EnumValue" || !members.iter().any(|m| m == member) {
                                return Some(format!(
                                    "expected an enum value of `{other}` for `{other}`"
                                ));
                            }
                        } else if let Some(fields) = self.inputs.get(other) {
                            if value.get("kind").and_then(Value::as_str) != Some("ObjectValue") {
                                return Some(format!("expected an object value for `{other}`"));
                            }
                            let object_fields = value.get("fields").and_then(Value::as_array);
                            // A required input field is non-null without its own
                            // default (GraphQL.js `isRequiredInputField`); every
                            // other field may be omitted from the literal.
                            for field in fields {
                                let required = field.ty.get("kind").and_then(Value::as_str)
                                    == Some("NonNullType")
                                    && field.default.is_none();
                                if required
                                    && !object_fields.is_some_and(|fs| {
                                        fs.iter().any(|f| {
                                            f.pointer("/name/value").and_then(Value::as_str)
                                                == Some(field.name.as_str())
                                        })
                                    })
                                {
                                    return Some(format!(
                                        "expected value of type `{other}` to include required field `{}`",
                                        field.name
                                    ));
                                }
                            }
                            let one_of = self.one_ofs.contains(other);
                            let mut known_fields = 0usize;
                            let mut one_of_null_field = false;
                            if let Some(object_fields) = object_fields {
                                for f in object_fields {
                                    let fname = f
                                        .pointer("/name/value")
                                        .and_then(Value::as_str)
                                        .unwrap_or("");
                                    let Some(field_def) = fields.iter().find(|fd| fd.name == fname)
                                    else {
                                        return Some(format!(
                                            "field `{fname}` is not defined by input type `{other}`"
                                        ));
                                    };
                                    known_fields += 1;
                                    let fvalue = f.get("value").unwrap_or(&Value::Null);
                                    if one_of
                                        && fvalue.get("kind").and_then(Value::as_str)
                                            == Some("NullValue")
                                    {
                                        one_of_null_field = true;
                                    }
                                    if let Some(error) =
                                        self.check_literal(fvalue, &field_def.ty, depth + 1)
                                    {
                                        return Some(format!("field `{fname}`: {error}"));
                                    }
                                }
                            }
                            if one_of && (known_fields != 1 || one_of_null_field) {
                                return Some(format!(
                                    "within OneOf input object type `{other}`, exactly one field must be specified, and the value for that field must be non-null"
                                ));
                            }
                        }
                        // Custom or undeclared scalars keep their literal untouched.
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Mirror GraphQL.js 17's input-object default-value circular-reference
    /// detection: expanding a field's default literal follows nested object
    /// literals directly, but a field of input-object type missing from the
    /// literal falls back to that field's own default, and reaching a field
    /// already on the expansion path is a circular reference.
    fn circular_reference_issues(&self) -> Vec<String> {
        let mut state = CycleState::default();
        let mut out = Vec::new();
        let mut names: Vec<&String> = self.inputs.keys().collect();
        names.sort();
        for name in names {
            self.cycle_walk(name, None, &mut state, &mut out);
        }
        out
    }

    // `default_repr` is `None` for the empty-object entry value GraphQL.js uses
    // per input object type, otherwise the retained literal being expanded.
    fn cycle_walk(
        &self,
        input_type: &str,
        default_repr: Option<&Value>,
        state: &mut CycleState,
        out: &mut Vec<String>,
    ) {
        match default_repr {
            None => {}
            Some(value) => match value.get("kind").and_then(Value::as_str) {
                Some("ListValue") => {
                    if let Some(items) = value.get("values").and_then(Value::as_array) {
                        for item in items {
                            self.cycle_walk(input_type, Some(item), state, out);
                        }
                    }
                    return;
                }
                Some("ObjectValue") => {}
                _ => return,
            },
        }
        let Some(fields) = self.inputs.get(input_type) else {
            return;
        };
        for field in fields {
            let mut named = &field.ty;
            while matches!(
                named.get("kind").and_then(Value::as_str),
                Some("NonNullType") | Some("ListType")
            ) {
                named = named.get("type").unwrap_or(&Value::Null);
            }
            let Some(named_name) = type_name(named) else {
                continue;
            };
            if !self.inputs.contains_key(named_name) {
                continue;
            }
            let present = match default_repr {
                Some(value) if value.get("kind").and_then(Value::as_str) == Some("ObjectValue") => {
                    value
                        .get("fields")
                        .and_then(Value::as_array)
                        .and_then(|fs| {
                            fs.iter().find(|f| {
                                f.pointer("/name/value").and_then(Value::as_str)
                                    == Some(field.name.as_str())
                            })
                        })
                        .and_then(|f| f.get("value"))
                }
                _ => None,
            };
            match present {
                Some(field_value) => self.cycle_walk(named_name, Some(field_value), state, out),
                None => self.cycle_field(
                    named_name,
                    &format!("{input_type}.{}", field.name),
                    field,
                    state,
                    out,
                ),
            }
        }
    }

    fn cycle_field(
        &self,
        input_type: &str,
        field_str: &str,
        field: &InputFieldDef,
        state: &mut CycleState,
        out: &mut Vec<String>,
    ) {
        let Some(default) = field.default.as_ref() else {
            return;
        };
        if let Some(&cycle_index) = state.path_index.get(field_str) {
            let mut message = format!(
                "Invalid circular reference. The default value of Input Object field {field_str} references itself"
            );
            if cycle_index < state.path.len() {
                message.push_str(&format!(
                    " via the default values of: {}",
                    state.path[cycle_index..].join(", ")
                ));
            }
            out.push(format!("{message}."));
            return;
        }
        if !state.visited.insert(field_str.to_owned()) {
            return;
        }
        state.path.push(field_str.to_owned());
        state
            .path_index
            .insert(field_str.to_owned(), state.path.len());
        self.cycle_walk(input_type, Some(default), state, out);
        state.path.pop();
        state.path_index.remove(field_str);
    }
}

#[derive(Default)]
struct CycleState {
    visited: std::collections::HashSet<String>,
    path: Vec<String>,
    path_index: std::collections::HashMap<String, usize>,
}
/// Apollo Compiler predates GraphQL.js 17's built-in `@oneOf` directive.
/// Define it only in the temporary validation SDL when the retained AST uses
/// the built-in and the source does not supply its own directive definition.
/// The returned source is never stored in the UMF document or exported.
pub fn apollo_validation_source(source: &str, ast: &Value) -> String {
    let definitions = ast.get("definitions").and_then(Value::as_array);
    let has_application = definitions.is_some_and(|definitions| {
        definitions.iter().any(|definition| {
            definition.get("kind").and_then(Value::as_str) == Some("InputObjectTypeDefinition")
                && definition
                    .get("directives")
                    .and_then(Value::as_array)
                    .is_some_and(|directives| {
                        directives.iter().any(|directive| {
                            directive
                                .get("name")
                                .and_then(|name| name.get("value"))
                                .and_then(Value::as_str)
                                == Some("oneOf")
                        })
                    })
        })
    });
    let has_definition = definitions.is_some_and(|definitions| {
        definitions.iter().any(|definition| {
            definition.get("kind").and_then(Value::as_str) == Some("DirectiveDefinition")
                && definition
                    .get("name")
                    .and_then(|name| name.get("value"))
                    .and_then(Value::as_str)
                    == Some("oneOf")
        })
    });
    if has_application && !has_definition {
        format!("directive @oneOf on INPUT_OBJECT\n{source}")
    } else {
        source.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directive_definition_apps_stop_before_following_type_definition() {
        let src = "directive @flag on FIELD_DEFINITION\ntype Query { x: String @flag }";
        let scan = scan_and_mask(src, 1000).unwrap();
        assert_eq!(scan.overlays.len(), 0);
        assert!(scan.masked.contains("type Query { x: String @flag }"));
        let (ast, _) = parse_with_overlay(src, 1000).unwrap();
        let defs = ast["definitions"].as_array().unwrap();
        assert_eq!(defs.len(), 2);
        assert_eq!(
            defs[1]["fields"][0]["directives"][0]["name"]["value"],
            "flag"
        );
        let with_extension =
            "directive @flag on FIELD_DEFINITION @tag\ntype Query { x: String @flag }";
        let scan = scan_and_mask(with_extension, 1000).unwrap();
        assert_eq!(scan.overlays.len(), 1);
        assert_eq!(scan.overlays[0].raw, "@tag");
        assert!(scan.masked.contains("type Query { x: String @flag }"));
        let (ast, _) = parse_with_overlay(with_extension, 1000).unwrap();
        assert_eq!(
            ast["definitions"][0]["directives"][0]["name"]["value"],
            "tag"
        );
        assert_eq!(
            ast["definitions"][1]["fields"][0]["directives"][0]["name"]["value"],
            "flag"
        );
    }

    #[test]
    fn anchored_retry_keeps_only_the_discardable_anchor() {
        // Overlay-only document: the anchor rescues the masked text and is
        // cleared; the retained extension statement is reinserted instead.
        let source = "extend directive @foo @bar\n";
        let scan = scan_and_mask_with_limits(source, 1000, 128).unwrap();
        let (ast, _) = parse_scan(source, scan).unwrap();
        let defs = ast["definitions"].as_array().unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0]["kind"], "DirectiveExtension");
        // Garbage residue fails both parses; the original error survives verbatim.
        let broken = "type Query {\n";
        let scan = scan_and_mask_with_limits(broken, 1000, 128).unwrap();
        let error = parse_scan(broken, scan).unwrap_err();
        assert!(!error.is_empty());
    }

    #[test]
    fn declaration_keywords_are_not_reclassified_inside_names() {
        let source = "type type { x: String }\ndirective @type on FIELD_DEFINITION\nextend directive @type @tag\ntype Query { y: String }";
        let (ast, scan) = parse_with_overlay(source, 1000).unwrap();
        assert_eq!(scan.overlays.len(), 1);
        assert_eq!(scan.overlays[0].raw, "extend directive @type @tag");
        let definitions = ast["definitions"].as_array().unwrap();
        assert_eq!(definitions.len(), 4);
        assert_eq!(definitions[0]["name"]["value"], "type");
        assert_eq!(definitions[1]["name"]["value"], "type");
        assert_eq!(definitions[2]["kind"], "DirectiveExtension");
        assert_eq!(definitions[2]["name"]["value"], "type");
        assert_eq!(definitions[3]["name"]["value"], "Query");
    }
}
