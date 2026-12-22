# SPDX-License-Identifier: MIT OR Apache-2.0
"""Saved results on the `umf.signed-identity/0.1` profile belong to a signed kind and subject (CONTRACT-087)."""
import hashlib
import hmac
import json
from types import SimpleNamespace

import pytest
from umf_access.lifecycle.catalog import CatalogError
from umf_access.lifecycle.outcome_schema import _outcome_steps
from umf_access.unified import SessionError, table_writes
from umf_access.unified.operation_values import canonical
from umf_access.unified.outcome_values import (
    outcome_from_record,
    outcome_invocation,
    outcome_record,
    outcome_slot,
)
from umf_access.unified.shared_session import SharedRolePolicy
from umf_access.unified.signed_identity import IdentitySigner, IdentityStatement

SECRET = b"saved-results-test-secret-32-bytes"
SCOPE = {"schema": "plugin", "module": "demo"}
METADATA = {"module": "demo", "operation": "create", "sourceDigest": "1" * 64, "configurationDigest": "2" * 64,
            "bundleDigest": "3" * 64, "headDigest": "4" * 64, "invocationDigest": "5" * 64, "scopeDigest": "6" * 64}
ALICE = IdentityStatement("person", "u:1001", roles=("reviewer",))
BOB = IdentityStatement("person", "u:1002")


def _owner(identity):
    return (identity.kind, identity.subject)


def _stored(row):
    return tuple(row[key] for key in ("invocationDigest", "scopeDigest", "payload", "signature"))


def test_the_slot_belongs_to_the_subject_not_the_role():
    alice = outcome_slot(ALICE, _owner(ALICE), SCOPE, "create", "client-key")
    assert alice != outcome_slot(BOB, _owner(BOB), SCOPE, "create", "client-key")
    assert alice != outcome_slot(ALICE, 73, SCOPE, "create", "client-key")
    assert alice == outcome_slot(IdentityStatement("person", "u:1001"), ("person", "u:1001"), SCOPE, "create",
                                 "client-key")
    with pytest.raises(SessionError, match="owner differs"):
        outcome_slot(ALICE, _owner(BOB), SCOPE, "create", "client-key")


def test_a_receipt_is_authenticated_only_for_its_subject():
    slot = outcome_slot(ALICE, _owner(ALICE), SCOPE, "create", "client-key")
    row = outcome_record(SECRET, _owner(ALICE), slot, METADATA, [1], {"rows": []})
    receipt = outcome_from_record(SECRET, _owner(ALICE), slot, _stored(row), METADATA, items=1, max_rows=10)
    assert receipt["version"] == "umf.table-outcome/0.2"
    for other in (_owner(BOB), ("batch", ALICE.subject), 73):
        with pytest.raises(SessionError, match="cannot be authenticated"):
            outcome_from_record(SECRET, other, slot, _stored(row), METADATA, items=1, max_rows=10)


def test_storage_refuses_an_owner_that_is_neither_a_role_nor_a_subject():
    for owner in (0, ("group", "x"), ("person", ""), ("person", "a\0b"), ["person", "x"]):
        with pytest.raises(CatalogError, match="outcome-slot-invalid"):
            next(_outcome_steps("plugin", owner, "a" * 64, "read"))
    statement = next(_outcome_steps("plugin", ("person", "u:1001"), "a" * 64, "read"))
    assert "subject_kind=%s AND subject=%s" in statement.statement
    assert statement.parameters == ("person", "u:1001", "a" * 64)


class _Probe:
    def __init__(self):
        self.owners = []

    def operation_steps(self):
        yield "operation"
        return {"principalOid": 73, "roleScopeDigest": "7" * 64}

    def outcome_steps(self, stage, owner, *args):
        self.owners.append(owner)
        yield stage


def test_a_write_on_the_shared_role_keeps_its_result_under_the_signed_subject():
    policy = SharedRolePolicy(person_role="p", batch_role="b", schema="plugin",
                              signer=IdentitySigner("k1", bytes(32)), host_login="h")
    probe = _Probe()
    writer = object.__new__(table_writes.SyncTableWriter)
    writer._secret = SECRET
    writer._session = SimpleNamespace(policy=policy, transaction_owner="caller")
    writer._before = lambda *args: None
    program = {"idempotencyKey": "client-key", "operation": "create", "declarationDigest": "5" * 64,
               "callKind": "write", "nativeInputs": [{}], "result": {"maxRows": 10}}
    scope = {**SCOPE, "operation": "create", "sourceDigest": "1" * 64, "configurationDigest": "2" * 64,
             "bundleDigest": "3" * 64, "headDigest": "4" * 64, "inputsDigest": "8" * 64}
    steps = writer._steps(ALICE, (probe, program, scope, None, None), True)
    assert next(steps) == "operation"
    assert steps.send(None) == "lock"
    assert steps.send(None) == "read"
    with pytest.raises(StopIteration):
        steps.send(None)
    assert probe.owners == [_owner(ALICE), _owner(ALICE)]


def test_every_digest_of_a_subjects_receipt_is_labelled_with_its_version():
    value = {"inputs": {"status": "open"}}
    raw = canonical(value).encode()
    assert outcome_invocation(SECRET, value, _owner(ALICE)) == hmac.new(
        SECRET, b"umf.table-outcome/0.2\0invocation\0" + raw, hashlib.sha256).hexdigest()
    assert outcome_invocation(SECRET, value, 73) == hmac.new(
        SECRET, b"umf.table-outcome/0.1\0invocation\0" + raw, hashlib.sha256).hexdigest()
    slot = outcome_slot(ALICE, _owner(ALICE), SCOPE, "create", "client-key")
    payload = json.loads(outcome_record(SECRET, _owner(ALICE), slot, METADATA, [1], {"rows": []})["payload"])
    assert payload["responseDigest"] == hmac.new(
        SECRET, b"umf.table-outcome/0.2\0response\0" + canonical({"rows": []}).encode(), hashlib.sha256).hexdigest()
