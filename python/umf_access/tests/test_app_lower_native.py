# SPDX-License-Identifier: MIT OR Apache-2.0
"""`app.lower` select rules and read sets on PostgreSQL 18, against `app.preview` (SD-038, CONTRACT-092).

Each case deploys the lowered select rules as the row policies of a table deployment, inserts the case's
rows, and reads every read set as each person through the statement Weft compiles for it. The rows must be
the rows `app.preview` returns for the same person and rows. A record with no select rule must show nothing.

Weft 0.4.59 prepares no read for a table whose select rule has a `where`: it says only "native table lifecycle
payload or command meaning unsupported", and every `where` shape tried (eq, in, and, not, field against field)
is refused while the same tables with `allow`, `any`, `all`, `owner`, `memberOfRole` and `via` rules are not. A
case with such a rule reads with a plain `SELECT` of the same columns, ordered by key. That fallback tests the
row policies (RLS), not the read-set statement, and only for the literal `where` on a field that the corpus
holds. No `where` rule shape is compiled by Weft, so the Timesheets case has none. Lowered rules the deployment
compiler refuses never reach a database read; the tests pin the refusals instead. Orca item: "Weft: prepare
read-set reads for a table whose select rule has a where".
"""
from __future__ import annotations

import copy
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import uuid
from pathlib import Path

import psycopg
import pytest
from psycopg import sql
from umf import app
from umf_codegen import compile_table_deployment

weft = pytest.importorskip("weft")

ROOT = Path(__file__).resolve().parents[3]
PREVIEW_CORPUS = ROOT / "fixtures/app/preview/reads.cases.json"
PORT = "54719"
OWNER, PERSON, BATCH, RULES = "appt_owner", "appt_person", "appt_batch", "appt_rules"
NATIVE_TYPE = {"string": "text", "integer": "int4", "boolean": "boolean", "decimal": "numeric", "date": "date"}


def _binaries() -> Path:
    for candidate in (shutil.which("initdb"), "/opt/homebrew/opt/postgresql@18/bin/initdb"):
        if candidate and Path(candidate).exists():
            return Path(candidate).parent
    pytest.skip("PostgreSQL 18 binaries are not installed")


@pytest.fixture(scope="module")
def admin():
    dsn = os.environ.get("UMF_APP_LOWER_DSN")
    if dsn:
        with psycopg.connect(dsn, autocommit=True) as connection:
            yield connection
        return
    bindir = _binaries()
    work = Path(tempfile.mkdtemp(prefix="umf-app-lower-"))
    data, sockets = work / "data", work / "sock"
    sockets.mkdir()
    subprocess.run([bindir / "initdb", "-D", data, "-A", "trust", "-U", "umf_test", "-E", "UTF8", "--no-sync"],
                   check=True, capture_output=True)
    subprocess.run([bindir / "pg_ctl", "-D", data, "-w", "-l", work / "log", "-o",
                    f"-c listen_addresses='' -c port={PORT} -c unix_socket_directories='{sockets}' -c fsync=off", "start"],
                   check=True, capture_output=True)
    try:
        with psycopg.connect(host=str(sockets), port=PORT, dbname="postgres", user="umf_test", autocommit=True) as connection:
            yield connection
    finally:
        subprocess.run([bindir / "pg_ctl", "-D", data, "-m", "immediate", "stop"], capture_output=True)
        shutil.rmtree(work, ignore_errors=True)


@pytest.fixture(scope="module")
def world(admin):
    if admin.execute("SELECT current_setting('server_version_num')::int / 10000").fetchone() != (18,):
        pytest.skip("PostgreSQL 18 is required")
    for role in (OWNER, PERSON, BATCH, RULES):
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION")
                      .format(sql.Identifier(role)))
    admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT FALSE, SET TRUE").format(sql.Identifier(RULES), sql.Identifier(OWNER)))
    return admin


def tables_document(document: dict, lowered: dict) -> dict:
    """The app document as a tables deployment source whose select policies are the lowered rules."""
    document = copy.deepcopy(document)
    module = document["modules"][0]
    payload = document["extensions"].pop("umf.app")
    module["extensions"].pop("umf.actions", None)
    for name in ("umf.app", "umf.actions"):
        document["vocabularies"].pop(name, None)
    document["vocabularies"]["umf.tables"] = {"version": "0.1.0"}
    elements = {element["id"]: element for element in module["elements"]}
    for element in module["elements"]:
        for key in element.get("keys", []):
            key["id"] = key["name"] = "primary"
    relationships = {relationship["id"]: relationship for relationship in module.get("relationships", [])}
    for relationship in relationships.values():
        for target in relationship["target"]:
            target["key"] = "primary"
    select = {rule["record"]: rule["select"] for rule in lowered["rules"]}
    deny = {"kind": "deny"}
    tables, commands = [], []
    for record in (e for e in module["elements"] if e["kind"] == "record"):
        foreign_keys = []
        for link in payload.get("foreignKeys", []):
            relationship = relationships[link["relationship"]]
            if relationship["source"][0]["element"] == record["id"]:
                foreign_keys.append({
                    "id": f"fk_{relationship['id']}", "name": f"{record['name']}_fk_{relationship['id']}",
                    "relationship": {"module": module["id"], "id": relationship["id"]}, "fields": [link["field"]],
                    "target": {"record": {"module": module["id"], "element": relationship["target"][0]["element"]}, "key": "primary"},
                    "onUpdate": "noAction", "onDelete": "restrict", "deferrable": False,
                })
        tables.append({
            "id": record["id"], "record": {"module": module["id"], "element": record["id"]}, "name": record["name"],
            "columns": [{"field": member, "name": elements[member["element"]]["name"],
                         "nativeType": {"kind": NATIVE_TYPE[elements[member["element"]]["scalarType"]]}}
                        for member in record["members"]],
            "indexes": [], "checks": [], "foreignKeys": foreign_keys,
            "policy": {"mode": "native-rls",
                       "person": {"select": select.get(record["id"], deny), "insert": deny, "update": deny, "delete": deny},
                       "batch": {command: deny for command in ("select", "insert", "update", "delete")}},
        })
        commands.append({
            "version": "umf.table-operation/0.1", "id": f"read_{record['id']}", "parameters": [],
            "consistency": "statement", "replay": "none",
            "body": {"kind": "read", "table": record["id"], "fields": record["members"], "where": {"op": "all"},
                     "orderBy": [{"field": record["keys"][0]["fields"][0], "direction": "asc"}],
                     "result": "page", "maxRows": 100, "cursorKey": "primary"},
        })
    module["extensions"]["umf.tables"] = {"profile": "postgresql18/0.1", "tables": tables, "seedSets": [], "commands": commands}
    return document


class Refused(Exception):
    """The deployment compiler refuses the lowered rules: no database holds them, so nobody reads a row."""


def ensure_role(admin, name: str) -> None:
    if not admin.execute("SELECT 1 FROM pg_roles WHERE rolname = %s", (name,)).fetchone():
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION")
                      .format(sql.Identifier(name)))


class Deployed:
    """One case's tables on the server, and the statement Weft compiles to read each record."""

    def __init__(self, admin, document, lowered, rows):
        self.admin, self.lowered = admin, lowered
        self.schema = f"appt_{uuid.uuid4().hex[:12]}"
        self.tables = tables_document(document, lowered)
        module = self.tables["modules"][0]
        self.roles = sorted({role["id"] for role in document["extensions"]["umf.app"]["roles"]} | set(roles_of(lowered)))
        self.group = {role: f"appt_g_{role}" for role in self.roles}
        for role in self.group.values():
            ensure_role(admin, role)
        admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(sql.Identifier(self.schema), sql.Identifier(OWNER)))
        configuration = {"module": module["id"], "schema": self.schema, "ownerRole": OWNER, "personRole": PERSON,
                         "batchRole": BATCH, "ruleRole": RULES, "groupRoles": self.group}
        compiled = compile_table_deployment(json.dumps(self.tables), configuration=configuration)
        if compiled["status"] != "compiled":
            admin.execute(sql.SQL("DROP SCHEMA {}").format(sql.Identifier(self.schema)))
            raise Refused(sorted({d["code"] for d in compiled["diagnostics"] if d["severity"] == "error"}))
        bundle = compiled["bundle"]
        with admin.transaction():
            admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(OWNER)))
            admin.execute("SET LOCAL search_path = pg_catalog")
            for step in bundle["steps"]:
                admin.execute(step["sql"])
        self.insert(rows, module)
        try:
            self.prepared = weft.prepare_table_operation_module_json(json.dumps({
                "version": "weft.table-operation-module/0.1", "target": "postgresql18", "module": module["id"],
                "binding": self.binding(module, bundle)}))
        except ValueError as error:
            if str(error) != WEFT_WHERE_REFUSAL or not has_where(self.lowered):
                raise
            self.prepared = None

    def binding(self, module, bundle):
        text = json.dumps(self.tables)
        fields = {e["id"]: e for e in module["elements"] if e["kind"] == "field"}
        records = {e["id"]: e for e in module["elements"] if e["kind"] == "record"}
        return {
            "version": "umf.raw-read-binding/0.1", "schema": self.schema, "modelJson": text,
            "modelSha256": hashlib.sha256(text.encode()).hexdigest(), "relationships": [],
            "tables": [{
                "logical": [module["namespace"], records[t["id"]]["name"]], "native": t["name"],
                "key": [fields[k["element"]]["name"] for k in records[t["id"]]["keys"][0]["fields"]],
                "columns": [{"logical": fields[c["field"]["element"]]["name"], "native": c["name"],
                             "carrier": fields[c["field"]["element"]]["scalarType"], "nullable": False} for c in t["columns"]],
            } for t in module["extensions"]["umf.tables"]["tables"]],
            "nativeLifecycle": {"version": "umf.table-lifecycle/0.1", "module": module["id"],
                                "configurationDigest": bundle["configurationDigest"], "deploymentDigest": bundle["bundleDigest"]},
        }

    def insert(self, rows, module):
        names = {e["id"]: e["name"] for e in module["elements"]}
        with self.admin.transaction():
            self.admin.execute("SET LOCAL session_replication_role = replica")
            for record, body in rows.get("records", {}).items():
                for row in body["rows"]:
                    self.admin.execute(
                        sql.SQL("INSERT INTO {}.{} ({}) VALUES ({})").format(
                            sql.Identifier(self.schema), sql.Identifier(names[record]),
                            sql.SQL(", ").join(sql.Identifier(c) for c in row),
                            sql.SQL(", ").join(sql.Placeholder() for _ in row)),
                        list(row.values()))

    def read(self, person: dict, record: str) -> list[dict]:
        """The rows of a record as that person sees them, through Weft's compiled read."""
        key = person["key"]
        ensure_role(self.admin, key)
        self.admin.execute(sql.SQL("GRANT {} TO {}").format(sql.Identifier(PERSON), sql.Identifier(key)))
        for role, group in self.group.items():
            action = "GRANT {} TO {}" if role in person.get("roles", []) else "REVOKE {} FROM {}"
            self.admin.execute(sql.SQL(action).format(sql.Identifier(group), sql.Identifier(key)))
        table = next(t for t in self.tables["modules"][0]["extensions"]["umf.tables"]["tables"] if t["id"] == record)
        names = [c["name"] for c in table["columns"]]
        if self.prepared is None:
            statement = sql.SQL("SELECT {} FROM {}.{} ORDER BY {} LIMIT 100").format(
                sql.SQL(", ").join(sql.Identifier(n) for n in names), sql.Identifier(self.schema), sql.Identifier(table["name"]),
                sql.Identifier(names[0]))
        else:
            program = json.loads(self.prepared.prepare(f"read_{record}").bind_json(
                json.dumps({"call": {"kind": "single", "inputs": {}}})))
            assert program["status"] == "compiled", program
            statement = program["dbapiSql"]
        try:
            with self.admin.transaction(force_rollback=True):
                self.admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(key)))
                fetched = self.admin.execute(statement).fetchall()
        except psycopg.errors.InsufficientPrivilege:
            return []
        return [dict(zip(names, row, strict=True)) for row in fetched]

    def drop(self):
        self.admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(sql.Identifier(self.schema)))


WEFT_WHERE_REFUSAL = "native table lifecycle payload or command meaning unsupported"


def has_where(lowered: dict) -> bool:
    def walk(rule):
        return rule.get("kind") == "where" or any(walk(r) for r in rule.get("rules", [])) or ("rule" in rule and walk(rule["rule"]))

    return any(walk(entry["select"]) for entry in lowered["rules"])


def roles_of(lowered: dict) -> set[str]:
    found: set[str] = set()

    def walk(rule):
        if rule.get("kind") == "memberOfRole":
            found.add(rule["role"])
        for inner in rule.get("rules", []):
            walk(inner)
        if "rule" in rule:
            walk(rule["rule"])

    for entry in lowered["rules"]:
        walk(entry["select"])
    return found


def by_key(rows):
    return sorted(rows, key=lambda row: json.dumps(row, sort_keys=True))


def preview_items(document, lowered, person, record, rows):
    preview = app.preview({"document": document, "lowered": lowered, "identity": person, "read": record, "rows": rows})
    assert "response" in preview, preview
    return preview["response"]["data"][record]["items"], preview["errors"]


def compare(admin, name, document, lowered, rows, people, through_weft=True, database_lowered=None):
    """Every record, every person: the database's rows against the preview's. Returns the mismatches."""
    mismatches = []
    try:
        deployed = Deployed(admin, document, database_lowered or lowered, rows)
    except Refused as refusal:
        for person in people:
            for read_set in lowered["readSets"]:
                shown, _ = preview_items(document, lowered, person, read_set["id"], rows)
                if shown:
                    mismatches.append((name, person["key"], read_set["id"], "deployment refused", refusal.args[0], "preview shows", shown))
        return mismatches + [("refused", name, refusal.args[0])]
    try:
        module = document["modules"][0]
        records = {e["id"]: e for e in module["elements"] if e["kind"] == "record"}
        read_sets = {read_set["id"]: read_set for read_set in lowered["readSets"]}
        ruled = {rule["record"] for rule in lowered["rules"]}
        elements = {e["id"]: e for e in module["elements"]}
        for person in people:
            for record in records:
                database = deployed.read(person, record)
                if record not in ruled:
                    if database:
                        mismatches.append((name, person["key"], record, "no select rule, yet rows", database))
                    continue
                if record not in read_sets:
                    continue
                items, errors = preview_items(document, lowered, person, record, rows)
                key = elements[records[record]["keys"][0]["fields"][0]["element"]]["name"]
                unevaluated = {error["key"] for error in errors if error["record"] == record}
                kept = [row for row in database if row[key] not in unevaluated]
                if by_key(items) != by_key(kept):
                    mismatches.append((name, person["key"], record, "preview", items, "database", database))
        assert (deployed.prepared is not None) == through_weft, f"{name}: Weft read statements expected: {through_weft}"
    finally:
        deployed.drop()
    return mismatches


REFUSED = {
    "via-row-of-a-record-without-a-select-rule-does-not-admit": ["TABLE_DEPLOYMENT_UNSUPPORTED"],
    "row-rules-that-read-each-other-are-listed-and-hide-the-row": ["TABLES_POLICY_CYCLE"],
    "where-that-fails-hides-the-row-and-is-listed": ["TABLES_EXPRESSION_TYPE", "TABLES_LITERAL"],
}


PLAIN_READS = {"where-rule-admits-rows-by-field"}


def samples_rows(document: dict) -> dict:
    samples = document["extensions"]["umf.app"]["samples"]["records"]
    return {"records": {entry["record"]["element"]: {"rows": entry["rows"]} for entry in samples}}


def preview_cases():
    corpus = json.loads(PREVIEW_CORPUS.read_text())
    cases = []
    for case in corpus["cases"]:
        if "result" in case["expect"] and "lowered" in case["input"]:
            cases.append(pytest.param({**case["input"], "id": case["id"]}, id=case["id"]))
    return cases


@pytest.mark.parametrize("request_", preview_cases())
def test_preview_corpus_rows_match_the_database(world, request_):
    identity = {"key": request_["identity"]["key"], "roles": request_["identity"].get("roles", [])}
    rows = request_.get("rows") or samples_rows(request_["document"])
    outcome = compare(world, request_["id"], request_["document"], request_["lowered"], rows, [identity],
                      through_weft=request_["id"] not in PLAIN_READS and request_["id"] not in REFUSED)
    assert outcome == ([("refused", request_["id"], REFUSED[request_["id"]])] if request_["id"] in REFUSED else [])


def timesheets() -> tuple[dict, dict, list[dict]]:
    """A timesheets app: own entries, a manager's view through projects, a role test and a record with no rules."""
    def ref(element):
        return {"module": "app", "element": element}

    def expression(value):
        return {"language": "umf.app.expr", "version": "2", "expression": json.dumps(value), "references": []}

    shapes = {
        "employee": ["id", "name"], "project": ["id", "name", "lead_id"], "time_entry": ["id", "employee_id", "project_id", "hours"],
        "rate_card": ["id", "rate"],
    }
    elements = []
    for record, names in shapes.items():
        elements.append({"id": record, "name": record, "kind": "record", "members": [ref(f"{record}__{n}") for n in names],
                         "keys": [{"id": "pk", "name": "primary", "primary": True, "fields": [ref(f"{record}__id")]}], "extensions": {}})
        elements.extend({"id": f"{record}__{n}", "name": n, "kind": "field", "scalarType": "string", "nullability": "required",
                         "cardinality": "one", "extensions": {}} for n in names)
    link = lambda name, source, target: {  # noqa: E731 -- a table of two rows
        "id": name, "name": name, "source": [ref(source)], "target": [{**ref(target), "key": "pk"}],
        "sourceMultiplicity": {"min": 0, "max": "*"}, "targetMultiplicity": {"min": 0, "max": 1},
        "targetLifecycle": "independent", "directed": True}
    mine = {"==": [{"var": "row.employee_id"}, {"var": "user.key"}]}
    has_project = {">=": [{"count": [{"related": "entry_project"}]}, 1]}
    document = {
        "umf": "0.10.0", "id": "app.timesheets",
        "vocabularies": {"umf.app": {"version": "0.2.0"}, "umf.actions": {"version": "0.1.0"}},
        "modules": [{"id": "app", "namespace": "app.timesheets", "title": "Timesheets", "elements": elements,
                     "relationships": [link("entry_employee", "time_entry", "employee"), link("entry_project", "time_entry", "project")],
                     "extensions": {"umf.actions": {"actions": []}}}],
        "extensions": {"umf.app": {
            "name": "Timesheets", "version": "0.2.0",
            "roles": [{"id": "member", "name": "Member"}, {"id": "manager", "name": "Manager"}, {"id": "finance", "name": "Finance"}],
            "identity": {"record": ref("employee")},
            "foreignKeys": [{"relationship": "entry_employee", "field": ref("time_entry__employee_id")},
                            {"relationship": "entry_project", "field": ref("time_entry__project_id")}],
            "derived": [],
            "access": [
                {"id": "employee-own", "record": ref("employee"), "roles": ["member"],
                 "when": expression({"==": [{"var": "row.id"}, {"var": "user.key"}]})},
                {"id": "employee-managed", "record": ref("employee"), "roles": ["manager"]},
                {"id": "project-led", "record": ref("project"), "roles": ["manager"],
                 "when": expression({"==": [{"var": "row.lead_id"}, {"var": "user.key"}]})},
                {"id": "entry-own", "record": ref("time_entry"), "roles": ["member"], "when": expression(mine)},
                {"id": "entry-by-project", "record": ref("time_entry"), "roles": ["manager"], "when": expression(has_project)},
                {"id": "entry-finance", "record": ref("time_entry"), "roles": ["member"],
                 "when": expression({"in": ["finance", {"var": "user.roles"}]})},
            ],
            "samples": {"identities": [], "records": []}, "checks": [],
        }},
    }
    rows = {"records": {
        "employee": {"rows": [{"id": key, "name": key.title()} for key in ("alex", "bo", "mira", "sam")]},
        "project": {"rows": [{"id": "p1", "name": "Apollo", "lead_id": "mira"}, {"id": "p2", "name": "Secret", "lead_id": "zoe"},
                             {"id": "p3", "name": "Closed", "lead_id": "sam"}]},
        "time_entry": {"rows": [
            {"id": "e1", "employee_id": "alex", "project_id": "p1", "hours": "8"},
            {"id": "e2", "employee_id": "alex", "project_id": "p2", "hours": "4"},
            {"id": "e3", "employee_id": "bo", "project_id": "p1", "hours": "6"},
            {"id": "e4", "employee_id": "mira", "project_id": "p3", "hours": "2"},
            {"id": "e5", "employee_id": "sam", "project_id": "p2", "hours": "5"}]},
        "rate_card": {"rows": [{"id": "r1", "rate": "120"}, {"id": "r2", "rate": "80"}]},
    }}
    people = [
        {"key": "alex", "roles": ["member"]}, {"key": "bo", "roles": ["member", "finance"]},
        {"key": "mira", "roles": ["manager"]}, {"key": "sam", "roles": ["member", "manager"]},
        {"key": "ghost", "roles": []}, {"key": "finn", "roles": ["finance"]},
    ]
    return document, rows, people


def test_timesheets_lowered_by_app_lower_match_the_preview_for_every_person(world):
    document, rows, people = timesheets()
    lowered = app.lower({"document": document})
    assert lowered.get("notLowered") == [], lowered
    assert {rule["record"] for rule in lowered["rules"]} == {"employee", "project", "time_entry"}
    assert compare(world, "timesheets", document, lowered, rows, people) == []


def test_a_rule_the_database_does_not_hold_is_a_mismatch(world):
    document, rows, people = timesheets()
    lowered = app.lower({"document": document})
    weakened = copy.deepcopy(lowered)
    next(rule for rule in weakened["rules"] if rule["record"] == "employee")["select"] = {"kind": "allow"}
    found = compare(world, "weakened", document, lowered, rows, people, database_lowered=weakened)
    assert {mismatch[1:3] for mismatch in found} == {("alex", "employee"), ("bo", "employee"), ("ghost", "employee"), ("finn", "employee")}
