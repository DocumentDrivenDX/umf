// SPDX-License-Identifier: MIT OR Apache-2.0
//! Install-schema objects of the proposed `umf.signed-identity/0.1` profile (CONTRACT-087).
//!
//! The statements are the same, byte for byte, as `umf_access.lifecycle.identity_functions`
//! renders them; a native test compares the two. Each choice that waits for the owner's answer
//! (SD-034 section 12) is one constant here and one in the Python signer.

/// The configuration value that selects the profile.
pub(super) const PROFILE: &str = "umf.signed-identity/0.1";

/// The PostgreSQL setting that carries the signed value.
const SETTING: &str = "umf.identity";

/// SD-034 question 1 (answered by the owner: only its own transaction): the facts a value
/// is bound to. The verifier renders one check per member; empty renders none.
const TRANSACTION_MEMBERS: &[&str] = &["pid", "started", "vxid"];

/// SD-034 question 7 (answered by the owner: 60 seconds by default, never above 300, which an
/// operator cannot raise): the longest lifetime the verifier accepts, in seconds.
const MAX_LIFETIME_SECONDS: u32 = 300;

const MAX_VALUE_BYTES: u32 = 65536;

const KEYS: &str = "umf_identity_keys";

/// Members of the signed body, in the signer's order. SD-034 question 6 (answered by the owner:
/// the host signs the in-app roles): `roles` carries them, and the database maps no group to a role.
const MEMBERS: &[&str] = &[
    "kind", "subject", "roles", "groups", "schema", "pid", "started", "vxid", "expires",
];

const COMMON: &str =
    "STABLE PARALLEL RESTRICTED SECURITY DEFINER SET search_path = pg_catalog, pg_temp";

/// The function a person's rules call first, and the one batch rules call first.
/// SD-034 question 2 (answered by the owner: no access, never an error): they answer false
/// for a missing or bad value, so a rule shows nothing; only the session function raises.
pub(super) const PERSON_VERIFIED: &str = "umf_identity_person_verified";
pub(super) const PERSON_SUBJECT: &str = "umf_identity_person";
pub(super) const BATCH_VERIFIED: &str = "umf_identity_batch_verified";

/// SD-034 question 3 (answered by the owner: the built-in hash): HMAC-SHA-256 from the built-in `sha256` over the stored padded keys.
const SIGNATURE_SQL: &str = "pg_catalog.encode(pg_catalog.sha256(k.outer_pad OPERATOR(pg_catalog.||) pg_catalog.sha256(
  k.inner_pad OPERATOR(pg_catalog.||) pg_catalog.convert_to(
   'umf.signed-identity/0.1' OPERATOR(pg_catalog.||) pg_catalog.chr(10) OPERATOR(pg_catalog.||) key_id
   OPERATOR(pg_catalog.||) pg_catalog.chr(10) OPERATOR(pg_catalog.||) body, 'UTF8'))), 'hex')";

fn transaction_check(member: &str) -> &'static str {
    match member {
        "pid" => "j->>'pid' IS DISTINCT FROM pg_catalog.pg_backend_pid()::pg_catalog.text",
        "started" => "j->>'started' IS DISTINCT FROM EXTRACT(EPOCH FROM pg_catalog.transaction_timestamp())::pg_catalog.text",
        _ => "j->>'vxid' IS DISTINCT FROM (SELECT l.virtualtransaction FROM pg_catalog.pg_locks l
   WHERE l.pid = pg_catalog.pg_backend_pid() AND l.locktype = 'virtualxid' AND l.granted)",
    }
}

fn body_shape() -> String {
    let string = r#""(?:[^"\\]|\\.)*""#;
    let value = format!(r"(?:{string}|\[(?:{string}(?:,{string})*)?\])");
    format!(r"^\{{{string}:{value}(?:,{string}:{value})*\}}$")
}

fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Whether `schema` can hold the functions: their bodies are quoted with `$umf$`.
pub(super) fn usable_schema(schema: &str) -> bool {
    !schema.contains("$umf$")
}

/// The key table and the verifying functions, run as the owner role before any table.
/// The login each kind of value must be used on: the batch login for batch values when the
/// installation names one, otherwise the host's login.
fn login_check(host_login: &str, batch_login: Option<&str>) -> String {
    match batch_login {
        Some(batch) => format!(
            "SESSION_USER::pg_catalog.text IS DISTINCT FROM (CASE j->>'kind' WHEN 'batch' THEN {} ELSE {} END)",
            literal(batch),
            literal(host_login)
        ),
        None => format!("SESSION_USER::pg_catalog.text IS DISTINCT FROM {}", literal(host_login)),
    }
}

pub(super) fn statements(
    schema: &str,
    person_role: &str,
    batch_role: &str,
    host_login: &str,
    batch_login: Option<&str>,
) -> Vec<String> {
    let s = quote(schema);
    let login = login_check(host_login, batch_login);
    let mut sorted = MEMBERS.to_vec();
    sorted.sort_unstable();
    let members = format!(
        "ARRAY[{}]::pg_catalog.text[]",
        sorted
            .iter()
            .map(|m| literal(m))
            .collect::<Vec<_>>()
            .join(",")
    );
    let transaction = if TRANSACTION_MEMBERS.is_empty() {
        "false".to_string()
    } else {
        TRANSACTION_MEMBERS
            .iter()
            .map(|m| transaction_check(m))
            .collect::<Vec<_>>()
            .join("\n   OR ")
    };
    let lifetime = if TRANSACTION_MEMBERS.contains(&"started") {
        format!(
            "(j->>'expires')::pg_catalog.numeric OPERATOR(pg_catalog.-) (j->>'started')::pg_catalog.numeric >= {}",
            MAX_LIFETIME_SECONDS + 1
        )
    } else {
        "false".to_string()
    };
    let strings = MEMBERS
        .iter()
        .filter(|m| !matches!(**m, "roles" | "groups"))
        .map(|m| format!("pg_catalog.jsonb_typeof(j->{}) = 'string'", literal(m)))
        .collect::<Vec<_>>()
        .join(" AND ");
    let setting = literal(SETTING);
    let shape = literal(&body_shape());
    let schema_literal = literal(schema);
    let mut out = vec![
        format!(
            "CREATE TABLE {s}.{KEYS} (
 key_id pg_catalog.text COLLATE pg_catalog.\"C\" PRIMARY KEY CHECK (key_id ~ '^[a-z0-9_-]{{1,32}}$'),
 inner_pad pg_catalog.bytea NOT NULL CHECK (pg_catalog.octet_length(inner_pad) = 64),
 outer_pad pg_catalog.bytea NOT NULL CHECK (pg_catalog.octet_length(outer_pad) = 64))"
        ),
        format!("REVOKE ALL PRIVILEGES ON TABLE {s}.{KEYS} FROM PUBLIC"),
        format!(
            "DO $umf$
DECLARE g pg_catalog.oid;
BEGIN
 FOR g IN SELECT DISTINCT x.grantee FROM pg_catalog.pg_class c, pg_catalog.aclexplode(c.relacl) x
  WHERE c.oid = {keys}::pg_catalog.regclass AND x.grantee <> c.relowner AND x.grantee <> 0 LOOP
  EXECUTE pg_catalog.format('REVOKE ALL PRIVILEGES ON TABLE %s FROM %s',
   {keys}, g::pg_catalog.regrole::pg_catalog.text);
 END LOOP;
END
$umf$",
            keys = literal(&format!("{s}.{KEYS}"))
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_signature(key_id pg_catalog.text, body pg_catalog.text)
RETURNS pg_catalog.text LANGUAGE sql {COMMON} AS $umf$
SELECT {SIGNATURE_SQL} FROM {s}.{KEYS} k WHERE k.key_id = $1
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_check(expected pg_catalog.text,
 OUT cause pg_catalog.text, OUT body pg_catalog.jsonb)
LANGUAGE plpgsql {COMMON} AS $umf$
DECLARE
 v pg_catalog.text := pg_catalog.current_setting({setting}, true);
 key_id pg_catalog.text; given pg_catalog.text; raw pg_catalog.text; computed pg_catalog.text;
 j pg_catalog.jsonb;
BEGIN
 IF v IS NULL OR v = '' THEN cause := 'not-stated'; RETURN; END IF;
 IF pg_catalog.octet_length(v) > {MAX_VALUE_BYTES}
    OR v !~ '^[a-z0-9_-]{{1,32}}[.][0-9a-f]{{64}}[.]' THEN cause := 'malformed'; RETURN; END IF;
 key_id := pg_catalog.split_part(v, '.', 1);
 given := pg_catalog.split_part(v, '.', 2);
 raw := pg_catalog.substr(v, pg_catalog.length(key_id) + 67);
 computed := {s}.umf_identity_signature(key_id, raw);
 -- Compare digests of both sides, so an ordinary comparison reveals nothing about the signature.
 IF computed IS NULL OR pg_catalog.sha256(pg_catalog.convert_to(computed, 'UTF8'))
    IS DISTINCT FROM pg_catalog.sha256(pg_catalog.convert_to(given, 'UTF8')) THEN
  cause := 'not-signed'; RETURN;
 END IF;
 IF raw !~ {shape} OR NOT (raw IS JSON OBJECT WITH UNIQUE KEYS) THEN
  cause := 'malformed'; RETURN;
 END IF;
 j := raw::pg_catalog.jsonb;
 IF (SELECT pg_catalog.array_agg(k ORDER BY k COLLATE \"C\") FROM pg_catalog.jsonb_object_keys(j) AS k)
    IS DISTINCT FROM {members}
    OR NOT ({strings})
    OR pg_catalog.jsonb_typeof(j->'roles') IS DISTINCT FROM 'array'
    OR pg_catalog.jsonb_typeof(j->'groups') IS DISTINCT FROM 'array' THEN
  cause := 'malformed'; RETURN;
 END IF;
 -- Separate statement: the array functions below raise on a non-array.
 IF EXISTS (SELECT FROM pg_catalog.jsonb_array_elements(j->'roles') AS r(x) WHERE pg_catalog.jsonb_typeof(r.x) <> 'string')
    OR EXISTS (SELECT FROM pg_catalog.jsonb_array_elements(j->'groups') AS g(x) WHERE pg_catalog.jsonb_typeof(g.x) <> 'string')
    OR j->>'kind' NOT IN ('person', 'batch')
    OR j->>'expires' !~ '^[0-9]{{1,12}}$' THEN
  cause := 'malformed'; RETURN;
 END IF;
 IF j->>'schema' IS DISTINCT FROM {schema_literal} THEN cause := 'wrong-schema'; RETURN; END IF;
 IF {transaction} THEN
  cause := 'wrong-transaction'; RETURN;
 END IF;
 IF {lifetime} OR (j->>'expires')::pg_catalog.numeric <= EXTRACT(EPOCH FROM pg_catalog.clock_timestamp()) THEN
  cause := 'expired'; RETURN;
 END IF;
 IF j->>'kind' IS DISTINCT FROM expected THEN cause := 'wrong-kind'; RETURN; END IF;
 IF {login} THEN cause := 'wrong-login'; RETURN; END IF;
 body := j;
END
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_person() RETURNS pg_catalog.text LANGUAGE sql {COMMON} AS $umf$
SELECT c.body->>'subject' FROM {s}.umf_identity_check('person') c
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_person_verified() RETURNS pg_catalog.bool LANGUAGE sql {COMMON} AS $umf$
SELECT c.cause IS NULL FROM {s}.umf_identity_check('person') c
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_roles() RETURNS pg_catalog.text[] LANGUAGE sql {COMMON} AS $umf$
SELECT COALESCE((SELECT pg_catalog.array_agg(r.x ORDER BY r.n) FROM {s}.umf_identity_check('person') c,
 pg_catalog.jsonb_array_elements_text(c.body->'roles') WITH ORDINALITY AS r(x, n)), '{{}}')
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_groups() RETURNS pg_catalog.text[] LANGUAGE sql {COMMON} AS $umf$
SELECT COALESCE((SELECT pg_catalog.array_agg(g.x ORDER BY g.n) FROM {s}.umf_identity_check('person') c,
 pg_catalog.jsonb_array_elements_text(c.body->'groups') WITH ORDINALITY AS g(x, n)), '{{}}')
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_batch_verified() RETURNS pg_catalog.bool LANGUAGE sql {COMMON} AS $umf$
SELECT c.cause IS NULL FROM {s}.umf_identity_check('batch') c
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_batch() RETURNS pg_catalog.text LANGUAGE sql {COMMON} AS $umf$
SELECT c.body->>'subject' FROM {s}.umf_identity_check('batch') c
$umf$"
        ),
        format!(
            "CREATE FUNCTION {s}.umf_identity_session(expected pg_catalog.text) RETURNS pg_catalog.jsonb
LANGUAGE plpgsql {COMMON} AS $umf$
DECLARE c record;
BEGIN
 SELECT * INTO c FROM {s}.umf_identity_check(expected);
 IF c.cause IS NOT NULL THEN
  RAISE EXCEPTION 'umf identity refused: %', c.cause USING ERRCODE = '28000';
 END IF;
 RETURN pg_catalog.jsonb_build_object('kind', c.body->'kind', 'subject', c.body->'subject',
  'roles', c.body->'roles', 'groups', c.body->'groups');
END
$umf$"
        ),
    ];
    for function in [
        "umf_identity_signature(pg_catalog.text, pg_catalog.text)",
        "umf_identity_check(pg_catalog.text)",
        "umf_identity_person()",
        "umf_identity_person_verified()",
        "umf_identity_roles()",
        "umf_identity_groups()",
        "umf_identity_batch_verified()",
        "umf_identity_batch()",
        "umf_identity_session(pg_catalog.text)",
    ] {
        out.push(format!("REVOKE ALL ON FUNCTION {s}.{function} FROM PUBLIC"));
    }
    let (person, batch) = (quote(person_role), quote(batch_role));
    out.push(format!(
        "GRANT EXECUTE ON FUNCTION {s}.umf_identity_person(), {s}.umf_identity_person_verified(), \
{s}.umf_identity_roles(), {s}.umf_identity_groups(), {s}.umf_identity_session(pg_catalog.text) TO {person}"
    ));
    out.push(format!(
        "GRANT EXECUTE ON FUNCTION {s}.umf_identity_batch_verified(), {s}.umf_identity_batch(), \
{s}.umf_identity_session(pg_catalog.text) TO {batch}"
    ));
    out
}

/// `(SELECT "schema".function())`: an uncorrelated scalar subquery, so PostgreSQL verifies once
/// per rule and query rather than once per row.
pub(super) fn call(schema: &str, function: &str) -> String {
    format!("(SELECT {}.{function}())", quote(schema))
}
