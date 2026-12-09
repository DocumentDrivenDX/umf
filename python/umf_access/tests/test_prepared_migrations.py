# SPDX-License-Identifier: MIT OR Apache-2.0
"""The prepared migration boundary checks custody before opening PostgreSQL."""

import hashlib
import json

import pytest
from umf_access.lifecycle import CatalogError, apply_prepared_table_migration
from umf_access.lifecycle.ledger import _plan_verifier
from umf_access.lifecycle.prepared import describe_prepared_table_migration


def artifact(**changes):
    plan = {
        "id": "first",
        "version": "umf.table-migration/0.1",
        "digest": "a" * 64,
        "previous": None,
        "predecessor": None,
        "fromBundleDigest": None,
        "next": {"bundleDigest": "b" * 64, "configuration": {}},
        "toBundleDigest": "b" * 64,
        "seedExecution": "none",
        "steps": [{"kind": "index", "transaction": "required", "sql": "test statement"}],
        **changes,
    }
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
            None, body, trusted_artifact_digest=digest, approved_digest="a" * 64,
            expected_head=None, person_roles=(),
        )


def test_prepared_history_requires_the_same_json_values():
    approved = json.loads(artifact())["plans"][0]
    approved["nativeQualified"] = False
    verify = _plan_verifier((approved,))
    assert verify(dict(reversed(tuple(approved.items())))) is approved
    with pytest.raises(CatalogError, match="migration-artifact-history-mismatch"):
        verify({**approved, "nativeQualified": 0})


@pytest.mark.parametrize("seeds", [[], [{}], [False], [None, None]])
def test_historical_artifact_refuses_seed_programs(seeds):
    old = json.loads(artifact())
    old.update(version="umf.prepared-table-migrations/1", seedPrograms=seeds)
    body = json.dumps(old).encode()
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        apply_prepared_table_migration(
            None, body, trusted_artifact_digest=hashlib.sha256(body).hexdigest(),
            approved_digest="a" * 64, expected_head=None, person_roles=(),
        )


def test_prepared_description_requires_original_artifact_and_plan_pins():
    body = artifact()
    digest = hashlib.sha256(body).hexdigest()
    with pytest.raises(CatalogError, match="migration-artifact-refused"):
        describe_prepared_table_migration(body, trusted_artifact_digest="0" * 64, approved_digest="a" * 64)
    with pytest.raises(CatalogError, match="approval-digest-mismatch"):
        describe_prepared_table_migration(body, trusted_artifact_digest=digest, approved_digest="0" * 64)
    described = describe_prepared_table_migration(body, trusted_artifact_digest=digest, approved_digest="a" * 64)
    assert described == {
        "migrationId": "first",
        "planDigest": "a" * 64,
        "fromBundleDigest": None,
        "bundle": json.loads(body)["plans"][0]["next"],
    }
