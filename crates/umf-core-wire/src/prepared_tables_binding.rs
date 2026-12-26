// SPDX-License-Identifier: MIT OR Apache-2.0
//! `preparedTables/admit` (CONTRACT-918, SD-040 3.1): a pure function that admits a
//! `umf.prepared-tables/1` artifact against a pinned digest and the host's references.
use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};
use umf_core::{
    canonical_json::canonical_sha256,
    serialization::{read_json_value, stringify_compact, Format},
    Context, EngineError, Utf16, Value,
};

use crate::{encode, fail, field};

pub const ADMIT_OPERATION: &str = "preparedTables/admit";

const ARTIFACT_VERSION: &str = "umf.prepared-tables/1";
const OPERATION_PROFILES: &[&str] = &["weft.table-operation-module/0.2"];
const PROGRAM_VERSION: &str = "weft.table-operation/0.1";
const DEPLOYMENT_VERSIONS: &[&str] = &["umf.table-deployment/0.1", "umf.table-deployment/0.2"];
const SHAPE_NAMES: &[&str] = &[
    "fixed",
    "single",
    "single+after",
    "batch",
    "batch+after",
    "matrix",
    "item",
];
const MAX_ARTIFACT_BYTES: usize = 32 * 1024 * 1024;

const TOP_MEMBERS: &[&str] = &[
    "version",
    "target",
    "issuer",
    "operationProfile",
    "modules",
    "artifactDigest",
];
const MODULE_MEMBERS: &[&str] = &[
    "deployment",
    "binding",
    "lifecycle",
    "operations",
    "readSets",
];
const OPERATION_MEMBERS: &[&str] = &["kind", "declaration", "shapes", "entryDigest"];
const READ_SET_MEMBERS: &[&str] = &["declaration", "nodes", "sourceDigest", "entryDigest"];
const PROGRAM_MEMBERS: &[&str] = &[
    "dbapiSql",
    "nativeDescriptionSql",
    "dbapiParameterOrder",
    "parameterSources",
    "outputs",
    "result",
    "obligations",
    "transport",
    "version",
    "programDigest",
];

struct Refusal {
    code: &'static str,
    path: String,
    message: String,
}

fn refuse(code: &'static str, path: &str, message: impl Into<String>) -> Refusal {
    Refusal {
        code,
        path: path.to_owned(),
        message: message.into(),
    }
}

impl Refusal {
    fn into_error(self) -> EngineError {
        EngineError::new(self.code, Utf16::from(self.path.as_str()), self.message)
    }
}

/// Strict JSON text, read by the core reader (which refuses duplicate members), as a navigable tree.
fn parse(text: &str) -> Result<Json, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let value = read_json_value(&units, Format::Json, &mut Context::ordinary())
        .map_err(|error| error.code.clone())?;
    let compact = stringify_compact(&value)
        .and_then(|units| units.to_utf8().map_err(|_| unreachable_text()))
        .map_err(|error| error.code.clone())?;
    serde_json::from_str(&compact).map_err(|error| error.to_string())
}

fn unreachable_text() -> EngineError {
    EngineError::new("TEXT", Utf16::default(), "text is not well-formed UTF-16")
}

/// SHA-256 over the one core canonical JSON (RFC 8785).
fn canonical_digest(value: &Json) -> Result<String, String> {
    let units: Vec<u16> = value.to_string().encode_utf16().collect();
    let mut context = Context::ordinary();
    let value = read_json_value(&units, Format::Json, &mut context)
        .map_err(|error| error.code.clone())?;
    canonical_sha256(&value, &mut context)
        .map(|digest| hex(&digest))
        .map_err(|error| error.code.clone())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 over the canonical JSON of the object without the named member.
fn digest_without(value: &Json, member: &str, path: &str) -> Result<String, Refusal> {
    let Json::Object(members) = value else {
        return Err(refuse(
            "PREPARED_TABLES_SHAPE",
            path,
            "an object is required",
        ));
    };
    let mut rest = members.clone();
    rest.remove(member);
    canonical_digest(&Json::Object(rest))
        .map_err(|message| refuse("PREPARED_TABLES_SHAPE", path, message))
}

fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn object<'a>(value: &'a Json, path: &str) -> Result<&'a Map<String, Json>, Refusal> {
    value
        .as_object()
        .ok_or_else(|| refuse("PREPARED_TABLES_SHAPE", path, "an object is required"))
}

fn exact<'a>(
    value: &'a Json,
    path: &str,
    names: &[&str],
) -> Result<&'a Map<String, Json>, Refusal> {
    let members = object(value, path)?;
    for name in names {
        if !members.contains_key(*name) {
            return Err(refuse(
                "PREPARED_TABLES_SHAPE",
                &format!("{path}/{name}"),
                "a required member is missing",
            ));
        }
    }
    if let Some(extra) = members.keys().find(|key| !names.contains(&key.as_str())) {
        return Err(refuse(
            "PREPARED_TABLES_SHAPE",
            &format!("{path}/{extra}"),
            "an unknown member is not allowed",
        ));
    }
    Ok(members)
}

fn text<'a>(members: &'a Map<String, Json>, name: &str, path: &str) -> Result<&'a str, Refusal> {
    members.get(name).and_then(Json::as_str).ok_or_else(|| {
        refuse(
            "PREPARED_TABLES_SHAPE",
            &format!("{path}/{name}"),
            "a string is required",
        )
    })
}

fn digest_member<'a>(
    members: &'a Map<String, Json>,
    name: &str,
    path: &str,
) -> Result<&'a str, Refusal> {
    let value = text(members, name, path)?;
    if is_digest(value) {
        Ok(value)
    } else {
        Err(refuse(
            "PREPARED_TABLES_SHAPE",
            &format!("{path}/{name}"),
            "a lowercase SHA-256 hex digest is required",
        ))
    }
}

fn pointer(base: &str, segment: &str) -> String {
    format!("{base}/{}", segment.replace('~', "~0").replace('/', "~1"))
}

fn check_program(program: &Json, path: &str) -> Result<(), Refusal> {
    let members = exact(program, path, PROGRAM_MEMBERS)?;
    let version = text(members, "version", path)?;
    if version != PROGRAM_VERSION {
        return Err(refuse(
            "PREPARED_TABLES_VERSION",
            &format!("{path}/version"),
            "unsupported program version",
        ));
    }
    let stated = digest_member(members, "programDigest", path)?;
    if digest_without(program, "programDigest", path)? != stated {
        return Err(refuse(
            "PREPARED_TABLES_DIGEST",
            &format!("{path}/programDigest"),
            "the program digest differs from recomputation",
        ));
    }
    Ok(())
}

fn check_programs(programs: &Json, path: &str, names: Option<&[&str]>) -> Result<(), Refusal> {
    for (name, program) in object(programs, path)? {
        let here = pointer(path, name);
        if names.is_some_and(|names| !names.contains(&name.as_str())) {
            return Err(refuse(
                "PREPARED_TABLES_SHAPE",
                &here,
                "an unknown call shape",
            ));
        }
        check_program(program, &here)?;
    }
    Ok(())
}

fn check_entry(
    entry: &Json,
    path: &str,
    names: &[&str],
    programs: &str,
    shapes: Option<&[&str]>,
) -> Result<(), Refusal> {
    let members = exact(entry, path, names)?;
    let stated = digest_member(members, "entryDigest", path)?;
    check_programs(&members[programs], &format!("{path}/{programs}"), shapes)?;
    if digest_without(entry, "entryDigest", path)? != stated {
        return Err(refuse(
            "PREPARED_TABLES_DIGEST",
            &format!("{path}/entryDigest"),
            "the entry digest differs from recomputation",
        ));
    }
    Ok(())
}

struct Admitted {
    bundle_digest: String,
    source_digest: String,
    configuration_digest: String,
    result: Json,
}

fn admit_module(module: &Json, path: &str) -> Result<Admitted, Refusal> {
    let members = exact(module, path, MODULE_MEMBERS)?;
    let deployment_path = format!("{path}/deployment");
    let deployment = object(&members["deployment"], &deployment_path)?;
    let version = text(deployment, "version", &deployment_path)?;
    if !DEPLOYMENT_VERSIONS.contains(&version) {
        return Err(refuse(
            "PREPARED_TABLES_VERSION",
            &format!("{deployment_path}/version"),
            "unsupported deployment version",
        ));
    }
    let bundle_digest = digest_member(deployment, "bundleDigest", &deployment_path)?;
    let source_digest = digest_member(deployment, "sourceDigest", &deployment_path)?;
    let configuration_digest = digest_member(deployment, "configurationDigest", &deployment_path)?;
    let source = deployment
        .get("source")
        .and_then(Json::as_object)
        .and_then(|source| source.get("utf8"))
        .and_then(Json::as_str)
        .ok_or_else(|| {
            refuse(
                "PREPARED_TABLES_SHAPE",
                &format!("{deployment_path}/source/utf8"),
                "a string is required",
            )
        })?;
    let configuration = deployment.get("configuration").ok_or_else(|| {
        refuse(
            "PREPARED_TABLES_SHAPE",
            &format!("{deployment_path}/configuration"),
            "a required member is missing",
        )
    })?;
    for (name, valid) in [
        (
            "bundleDigest",
            digest_without(&members["deployment"], "bundleDigest", &deployment_path)?
                == bundle_digest,
        ),
        ("sourceDigest", sha256(source.as_bytes()) == source_digest),
        (
            "configurationDigest",
            canonical_digest(configuration).map_err(|message| {
                refuse(
                    "PREPARED_TABLES_SHAPE",
                    &format!("{deployment_path}/configuration"),
                    message,
                )
            })? == configuration_digest,
        ),
    ] {
        if !valid {
            return Err(refuse(
                "PREPARED_TABLES_DIGEST",
                &format!("{deployment_path}/{name}"),
                "the digest differs from recomputation",
            ));
        }
    }
    let binding_path = format!("{path}/binding");
    let binding = object(&members["binding"], &binding_path)?;
    let module_id = deployment
        .get("module")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let lifecycle_agrees = binding.get("nativeLifecycle").is_some_and(|lifecycle| {
        lifecycle.get("version").and_then(Json::as_str) == Some("umf.table-lifecycle/0.1")
            && lifecycle.get("module").and_then(Json::as_str) == Some(module_id)
            && lifecycle.get("configurationDigest").and_then(Json::as_str)
                == Some(configuration_digest)
            && lifecycle.get("deploymentDigest").and_then(Json::as_str) == Some(bundle_digest)
    });
    if binding.get("modelJson").and_then(Json::as_str) != Some(source)
        || binding.get("modelSha256").and_then(Json::as_str) != Some(source_digest)
        || !lifecycle_agrees
    {
        return Err(refuse(
            "PREPARED_TABLES_DIGEST",
            &binding_path,
            "the binding disagrees with the deployment bundle",
        ));
    }
    let mut operations = Map::new();
    for (id, entry) in object(&members["operations"], &format!("{path}/operations"))? {
        let here = pointer(&format!("{path}/operations"), id);
        check_entry(entry, &here, OPERATION_MEMBERS, "shapes", Some(SHAPE_NAMES))?;
        let entry = &entry.as_object().expect("checked object");
        if !matches!(entry["kind"].as_str(), Some("query" | "read" | "write")) {
            return Err(refuse(
                "PREPARED_TABLES_SHAPE",
                &format!("{here}/kind"),
                "kind is query, read or write",
            ));
        }
        let mut admitted = Map::new();
        for name in ["kind", "entryDigest", "shapes"] {
            admitted.insert(name.to_owned(), entry[name].clone());
        }
        operations.insert(id.clone(), Json::Object(admitted));
    }
    let mut read_sets = Map::new();
    for (id, entry) in object(&members["readSets"], &format!("{path}/readSets"))? {
        let here = pointer(&format!("{path}/readSets"), id);
        check_entry(entry, &here, READ_SET_MEMBERS, "nodes", None)?;
        let mut admitted = Map::new();
        admitted.insert("entryDigest".to_owned(), entry["entryDigest"].clone());
        read_sets.insert(id.clone(), Json::Object(admitted));
    }
    let mut result = Map::new();
    for (name, value) in [
        ("bundle", members["deployment"].clone()),
        ("binding", members["binding"].clone()),
        ("lifecycle", members["lifecycle"].clone()),
        ("configuration", configuration.clone()),
        ("bundleDigest", Json::String(bundle_digest.to_owned())),
        ("sourceDigest", Json::String(source_digest.to_owned())),
        (
            "configurationDigest",
            Json::String(configuration_digest.to_owned()),
        ),
        ("operations", Json::Object(operations)),
        ("readSets", Json::Object(read_sets)),
    ] {
        result.insert(name.to_owned(), value);
    }
    Ok(Admitted {
        bundle_digest: bundle_digest.to_owned(),
        source_digest: source_digest.to_owned(),
        configuration_digest: configuration_digest.to_owned(),
        result: Json::Object(result),
    })
}

fn admit(
    artifact_text: &str,
    trusted: &str,
    expect: &Json,
    references: &Json,
) -> Result<Json, Refusal> {
    if artifact_text.len() > MAX_ARTIFACT_BYTES {
        return Err(refuse(
            "PREPARED_TABLES_SHAPE",
            "",
            "the artifact exceeds 32 MiB",
        ));
    }
    let artifact = parse(artifact_text).map_err(|message| {
        refuse(
            "PREPARED_TABLES_SHAPE",
            "",
            format!("the artifact is not strict JSON: {message}"),
        )
    })?;
    let top = object(&artifact, "")?;
    if top.get("version").and_then(Json::as_str) != Some(ARTIFACT_VERSION) {
        return Err(refuse(
            "PREPARED_TABLES_VERSION",
            "/version",
            "unsupported artifact version",
        ));
    }
    exact(&artifact, "", TOP_MEMBERS)?;
    let stated = digest_member(top, "artifactDigest", "")?;
    if stated != trusted {
        return Err(refuse(
            "PREPARED_TABLES_DIGEST",
            "/artifactDigest",
            "the artifact digest differs from the pin",
        ));
    }
    if digest_without(&artifact, "artifactDigest", "")? != stated {
        return Err(refuse(
            "PREPARED_TABLES_DIGEST",
            "/artifactDigest",
            "the artifact digest differs from recomputation",
        ));
    }
    let profile = text(top, "operationProfile", "")?;
    if !OPERATION_PROFILES.contains(&profile) {
        return Err(refuse(
            "PREPARED_TABLES_VERSION",
            "/operationProfile",
            "unsupported operation profile",
        ));
    }
    let mut admitted = BTreeMap::new();
    for (id, module) in object(&top["modules"], "/modules")? {
        admitted.insert(id.clone(), admit_module(module, &pointer("/modules", id))?);
    }
    if expect.get("target") != top.get("target")
        || expect.get("operationProfile").and_then(Json::as_str) != Some(profile)
    {
        return Err(refuse(
            "PREPARED_TABLES_PROFILE",
            "/target",
            "the target or operation profile differs from what the host expects",
        ));
    }
    for (id, reference) in object(references, "/references")? {
        let here = pointer("/references", id);
        let Some(module) = admitted.get(id) else {
            return Err(refuse(
                "PREPARED_TABLES_STALE",
                &here,
                "a deployed module is absent from the artifact",
            ));
        };
        for (name, current) in [
            ("bundleDigest", &module.bundle_digest),
            ("sourceDigest", &module.source_digest),
            ("configurationDigest", &module.configuration_digest),
        ] {
            if reference.get(name).and_then(Json::as_str) != Some(current.as_str()) {
                return Err(refuse(
                    "PREPARED_TABLES_STALE",
                    &format!("{here}/{name}"),
                    "the module differs from its installation reference",
                ));
            }
        }
    }
    let mut modules = Map::new();
    for (id, module) in admitted {
        modules.insert(id, module.result);
    }
    let mut result = Map::new();
    result.insert("artifactDigest".to_owned(), Json::String(stated.to_owned()));
    result.insert("modules".to_owned(), Json::Object(modules));
    Ok(Json::Object(result))
}

fn json_of(value: &Value, name: &str) -> Result<Json, EngineError> {
    let value = field(value, name).ok_or_else(|| fail("REQUEST", format!("{name} is required")))?;
    let text = stringify_compact(value)?
        .to_utf8()
        .map_err(|_| fail("REQUEST", "Text must contain well-formed UTF-16"))?;
    serde_json::from_str(&text).map_err(|_| fail("REQUEST", format!("{name} is not JSON")))
}

pub fn execute(request: &Value, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    let artifact = match field(request, "artifact") {
        Some(Value::String(text)) => text
            .to_utf8()
            .map_err(|_| fail("REQUEST", "artifact must be well-formed text"))?,
        _ => return Err(fail("REQUEST", "artifact must be UTF-8 JSON text")),
    };
    let trusted = match field(request, "trustedDigest") {
        Some(Value::String(text)) => text
            .to_utf8()
            .map_err(|_| fail("REQUEST", "trustedDigest must be text"))?,
        _ => return Err(fail("REQUEST", "trustedDigest must be text")),
    };
    let expect = json_of(request, "expect")?;
    let references = json_of(request, "references")?;
    let result = admit(&artifact, &trusted, &expect, &references).map_err(Refusal::into_error)?;
    let units: Vec<u16> = result.to_string().encode_utf16().collect();
    let value = read_json_value(&units, Format::Json, ctx)?;
    encode(&value, ctx)
}
