# SPDX-License-Identifier: MIT OR Apache-2.0
"""The prepared migration boundary checks custody before opening PostgreSQL."""

import hashlib
import json
from pathlib import Path

import pytest
from umf_access.lifecycle import CatalogError, apply_prepared_table_migration
from umf_access.lifecycle.ledger import _plan_verifier
from umf_access.lifecycle.prepared import _content_digest, describe_prepared_table_migration


def _pin(value):
    return _content_digest(value)


def artifact(**changes):
    plan = {
        "id": "first",
        "version": "umf.table-migration/0.1",
        "canonicalization": "RFC8785",
        "digest": "0" * 64,
        "previous": None,
        "predecessor": None,
        "fromBundleDigest": None,
        "next": {
            "canonicalization": "RFC8785",
            "bundleDigest": "0" * 64,
            "configuration": {},
        },
        "toBundleDigest": "0" * 64,
        "seedExecution": "none",
        "steps": [{"kind": "index", "transaction": "required", "sql": "test statement"}],
        **changes,
    }
    bundle = plan["next"]
    bundle["bundleDigest"] = _pin({key: item for key, item in bundle.items() if key != "bundleDigest"})
    plan["toBundleDigest"] = bundle["bundleDigest"]
    plan["digest"] = _pin({key: item for key, item in plan.items() if key != "digest"})
    return json.dumps({
        "version": "umf.prepared-table-migrations/2",
        "issuer": "umf-access-build",
        "buildVersion": "fixture",
        "target": {"profile": "postgresql18", "major": 18},
        "plans": [plan],
    }).encode()


@pytest.mark.parametrize(
    "changes, trust_bytes, reason",
    [
        ({}, False, "migration-artifact-refused"),
        ({"version": "umf.table-migration/0.3"}, True, "migration-artifact-refused"),
        ({"predecessor": {"id": "absent"}}, True, "migration-artifact-refused"),
        ({"seedExecution": {"sets": ["fixture"]}}, True, "prepared-migration-effects-unsupported"),
        ({"steps": [{"kind": "index", "transaction": "forbidden"}]}, True, "prepared-migration-effects-unsupported"),
    ],
)
def test_prepared_artifact_refuses_before_connection(changes, trust_bytes, reason):
    body = artifact(**changes)
    digest = hashlib.sha256(body).hexdigest() if trust_bytes else "0" * 64
    with pytest.raises(CatalogError, match=reason):
        apply_prepared_table_migration(
            None, body, trusted_artifact_digest=digest, approved_digest=json.loads(body)["plans"][0]["digest"],
            expected_head=None, person_roles=(),
        )


def test_prepared_history_requires_the_same_json_values():
    approved = json.loads(artifact())["plans"][0]
    approved["nativeQualified"] = False
    verify = _plan_verifier((approved,))
    assert verify(dict(reversed(tuple(approved.items())))) is approved
    with pytest.raises(CatalogError, match="migration-artifact-history-mismatch"):
        verify({**approved, "nativeQualified": 0})


def test_historical_v1_artifact_is_refused():
    old = json.loads(artifact())
    old["version"] = "umf.prepared-table-migrations/1"
    old["seedPrograms"] = [None]
    body = json.dumps(old).encode()
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        apply_prepared_table_migration(
            None, body, trusted_artifact_digest=hashlib.sha256(body).hexdigest(),
            approved_digest=old["plans"][0]["digest"], expected_head=None, person_roles=(),
        )


def test_edited_sql_cannot_keep_a_stale_plan_digest():
    body = json.loads(artifact())
    approved = body["plans"][0]["digest"]
    body["plans"][0]["steps"][0]["sql"] = "DROP SCHEMA public"
    payload = json.dumps(body).encode()
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        describe_prepared_table_migration(
            payload, trusted_artifact_digest=hashlib.sha256(payload).hexdigest(), approved_digest=approved,
        )


def test_prepared_description_requires_original_artifact_and_plan_pins():
    body = artifact()
    digest = hashlib.sha256(body).hexdigest()
    plan = json.loads(body)["plans"][0]
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        describe_prepared_table_migration(body, trusted_artifact_digest="0" * 64, approved_digest=plan["digest"])
    with pytest.raises(CatalogError, match="approval-digest-mismatch"):
        describe_prepared_table_migration(body, trusted_artifact_digest=digest, approved_digest="0" * 64)
    described = describe_prepared_table_migration(body, trusted_artifact_digest=digest, approved_digest=plan["digest"])
    assert described == {
        "migrationId": "first",
        "planDigest": plan["digest"],
        "fromBundleDigest": None,
        "bundle": plan["next"],
    }


def test_prepared_apply_rejects_a_malformed_file_digest_before_connection():
    body = artifact()
    plan = json.loads(body)["plans"][0]
    with pytest.raises(CatalogError, match="migration-file-digest-conflict"):
        apply_prepared_table_migration(
            None, body, trusted_artifact_digest=hashlib.sha256(body).hexdigest(),
            approved_digest=plan["digest"], expected_head=None, person_roles=(), file_digest="nope",
        )


def test_recomputed_digest_matches_a_frozen_compiler_plan():
    plan = json.loads(
        Path("tests/binding/fixtures/legacy-policy-migration-v0.1.json").read_text()
    )["plan"]
    assert _content_digest({key: item for key, item in plan.items() if key != "digest"}) == plan["digest"]
    bundle = plan["next"]
    assert _content_digest({key: item for key, item in bundle.items() if key != "bundleDigest"}) == bundle["bundleDigest"]


def _chain(*, configuration, version="umf.table-migration/0.8", options=None, steps=()):
    """An artifact whose second plan moves from one tolerated name to another, with every digest recomputed."""
    body = json.loads(artifact(next={"canonicalization": "RFC8785", "source": "one", "configuration": {
        "ownerRole": "owner", "toleratedFunctions": ["public.a()"]}}))
    first = body["plans"][0]
    bundle = {"canonicalization": "RFC8785", "source": "one", "configuration": configuration}
    bundle["bundleDigest"] = _pin(bundle)
    second = {
        "id": "second", "version": version, "canonicalization": "RFC8785",
        "previous": first["next"], "next": bundle,
        "predecessor": {"id": first["id"], "digest": first["digest"]},
        "fromBundleDigest": first["toBundleDigest"], "toBundleDigest": bundle["bundleDigest"],
        "seedExecution": "none", "steps": list(steps),
        "options": options or {"version": "umf.table-migration-options/0.8",
                               "toleratedFunctions": {"add": ["public.b()"], "remove": ["public.a()"]}},
    }
    second["digest"] = _pin(second)
    body["plans"].append(second)
    return json.dumps(body).encode(), second["digest"]


OTHER_LIST = {"ownerRole": "owner", "toleratedFunctions": ["public.b()"]}


def _describe(payload, approved):
    return describe_prepared_table_migration(
        payload, trusted_artifact_digest=hashlib.sha256(payload).hexdigest(), approved_digest=approved)


def _options(**lists):
    return {"version": "umf.table-migration-options/0.8",
            **{key: {"add": add, "remove": remove} for key, (add, remove) in lists.items()}}


GRANTEES = {"ownerRole": "owner", "toleratedFunctions": ["public.a()"], "toleratedGrantees": ["plat_a", "plat_b"]}


@pytest.mark.parametrize("changes", [
    {"configuration": OTHER_LIST},
    {"configuration": GRANTEES, "options": _options(toleratedGrantees=(["plat_a", "plat_b"], []))},
    {"configuration": {**GRANTEES, **OTHER_LIST}, "options": _options(
        toleratedFunctions=(["public.b()"], ["public.a()"]), toleratedGrantees=(["plat_a", "plat_b"], []))},
    {"configuration": {"ownerRole": "owner", "toleratedFunctions": ["public.a()"], "toleratedExtensions": ["vector"]},
     "options": _options(toleratedExtensions=(["vector"], []))},
], ids=["functions", "grantees", "both", "extensions"])
def test_a_prepared_chain_accepts_an_explicit_tolerated_list_change(changes):
    assert _describe(*_chain(**changes))["migrationId"] == "second"


@pytest.mark.parametrize("changes", [
    {"version": "umf.table-migration/0.1"},
    {"configuration": {**OTHER_LIST, "ownerRole": "another"}},
    {"configuration": {"ownerRole": "owner", "toleratedFunctions": ["public.a()"]}},
    {"configuration": {"ownerRole": "owner", "toleratedFunctions": ["public.b()", "public.c()"]}},
    {"options": {"version": "umf.table-migration-options/0.8", "toleratedFunctions": {"add": ["public.b()"], "remove": []}}},
    {"steps": [{"kind": "index", "transaction": "required", "sql": "test statement"}]},
    {"configuration": {**OTHER_LIST, "toleratedGrantees": ["plat_a"]}},
    {"options": _options(toleratedFunctions=(["public.b()"], ["public.a()"]), toleratedGrantees=([], []))},
    {"configuration": {"ownerRole": "owner", "toleratedFunctions": ["public.c()", "public.b()"]},
     "options": _options(toleratedFunctions=(["public.c()", "public.b()"], ["public.a()"]))},
    {"configuration": {**GRANTEES, "toleratedGrantees": ["plat_b", "plat_a"]},
     "options": _options(toleratedGrantees=(["plat_b", "plat_a"], []))},
    {"configuration": {**GRANTEES, "toleratedGrantees": ["PUBLIC"]}, "options": _options(toleratedGrantees=(["PUBLIC"], []))},
], ids=["ordinary-plan", "another-role", "unchanged", "undeclared-name", "undeclared-removal", "with-effects",
        "undeclared-list", "unchanged-list-declared", "unsorted-functions", "unsorted-grantees", "public-grantee"])
def test_a_prepared_chain_refuses_any_other_configuration_change(changes):
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        _describe(*_chain(**{"configuration": OTHER_LIST, **changes}))
