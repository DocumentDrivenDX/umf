# SPDX-License-Identifier: MIT OR Apache-2.0
"""Proposed `umf.signed-identity/0.1` signer and fixed examples (CONTRACT-087, SD-034 slice 1)."""
from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

import pytest
from umf_access.lifecycle.identity_functions import identity_statements
from umf_access.unified.signed_identity import (
    DEFAULT_LIFETIME_SECONDS,
    MAX_LIFETIME_SECONDS,
    MEMBERS,
    IdentityStatement,
    SignedIdentityError,
    TransactionFacts,
    expires_at,
    key_pads,
    message,
    sign_identity,
)

VECTORS = json.loads((Path(__file__).resolve().parents[3] / "fixtures/signed-identity/vectors-0.1.json").read_text())
FACTS = TransactionFacts(pid="4242", started="1781712000.123456", vxid="3/17")
KEY = bytes(range(32))


def _statement(case):
    s = case["statement"]
    return IdentityStatement(s["kind"], s["subject"], tuple(s["roles"]), tuple(s["groups"]))


@pytest.mark.parametrize("case", VECTORS["cases"], ids=[c["name"] for c in VECTORS["cases"]])
def test_signer_reproduces_every_fixed_example(case):
    value = sign_identity(case["keyId"], bytes.fromhex(case["keyHex"]), _statement(case),
                          schema=case["schema"], facts=TransactionFacts(**case["facts"]),
                          lifetime_seconds=case["lifetimeSeconds"])
    assert value == case["value"] == f'{case["keyId"]}.{case["signature"]}.{case["body"]}'


@pytest.mark.parametrize("case", VECTORS["cases"], ids=[c["name"] for c in VECTORS["cases"]])
def test_stored_pads_give_the_same_signature_as_the_key(case):
    # The database computes sha256(outer || sha256(inner || message)) from the stored pads.
    inner, outer = key_pads(bytes.fromhex(case["keyHex"]))
    data = message(case["keyId"], case["body"])
    assert hashlib.sha256(outer + hashlib.sha256(inner + data).digest()).hexdigest() == case["signature"]


def test_body_is_exact_rfc8785_with_every_member_and_names_unchanged():
    case = VECTORS["cases"][2]
    body = json.loads(case["body"])
    assert sorted(body) == sorted(MEMBERS) and list(body) == sorted(body)
    assert body["subject"] == 'p,"\\Ωμέγα-東京' and body["roles"] == ["ré́le"]
    assert body["groups"] == ['g "x"', "gruppe-ä"]
    assert case["body"] == json.dumps(body, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def test_roles_and_groups_are_sorted_by_utf8_bytes():
    body = json.loads(VECTORS["cases"][1]["body"])
    assert body["roles"] == ["editor", "reviewer"] and body["groups"] == ["100", "200", "a,200"]
    value = sign_identity("k1", KEY, IdentityStatement("person", "p", (), ("é", "z", "Z")), schema="s", facts=FACTS)
    assert json.loads(value.split(".", 2)[2])["groups"] == ["Z", "z", "é"]


def test_key_name_is_signed():
    statement = IdentityStatement("person", "p-0001")
    one = sign_identity("k1", KEY, statement, schema="s", facts=FACTS)
    two = sign_identity("k2", KEY, statement, schema="s", facts=FACTS)
    assert one.split(".", 2)[2] == two.split(".", 2)[2] and one.split(".")[1] != two.split(".")[1]


def test_expiry_counts_from_the_database_start_and_rounds_up():
    assert expires_at("1781712000.000000", 60) == "1781712060"
    assert expires_at("1781712000.000001", 60) == "1781712061"
    assert DEFAULT_LIFETIME_SECONDS == 60 and MAX_LIFETIME_SECONDS == 300
    for lifetime in (0, 301, True, 1.5):
        with pytest.raises(SignedIdentityError):
            expires_at("1781712000", lifetime)


@pytest.mark.parametrize("statement", [
    IdentityStatement("person", ""),
    IdentityStatement("person", "x" * 257),
    IdentityStatement("person", "tab\there"),
    IdentityStatement("person", "nul\0"),
    IdentityStatement("person", "\ud800"),
    IdentityStatement("person", "p", roles=("editor", "editor")),
    IdentityStatement("person", "p", roles=tuple(f"r{n:02}" for n in range(65))),
    IdentityStatement("person", "p", roles=("r" * 64,)),
    IdentityStatement("person", "p", groups=tuple(f"g{n:04}" for n in range(1025))),
    IdentityStatement("person", "p", groups=("",)),
    IdentityStatement("person", "p", groups="abc"),
    IdentityStatement("batch", "batch:application", roles=("editor",)),
    IdentityStatement("batch", "batch:application", groups=("100",)),
    IdentityStatement("admin", "p"),
], ids=lambda s: repr(s)[:60])
def test_signer_refuses_input_it_would_have_to_change(statement):
    with pytest.raises(SignedIdentityError):
        sign_identity("k1", KEY, statement, schema="s", facts=FACTS)


@pytest.mark.parametrize("arguments", [
    {"key_id": "K1"}, {"key_id": "k.1"}, {"key_id": "k" * 33}, {"key": b"short"}, {"key": "text" * 10},
    {"schema": ""}, {"schema": "s" * 64}, {"facts": TransactionFacts("0", "1", "3/1")},
    {"facts": TransactionFacts("1", "now", "3/1")}, {"facts": TransactionFacts("1", "1", "3")},
])
def test_signer_refuses_bad_keys_schemas_and_facts(arguments):
    call = {"key_id": "k1", "key": KEY, "schema": "s", "facts": FACTS, **arguments}
    with pytest.raises(SignedIdentityError):
        sign_identity(call["key_id"], call["key"], IdentityStatement("person", "p"),
                      schema=call["schema"], facts=call["facts"])


def test_value_size_is_bounded():
    groups = tuple(f"{n:04d}" + "g" * 251 for n in range(300))
    with pytest.raises(SignedIdentityError):
        sign_identity("k1", KEY, IdentityStatement("person", "p", groups=groups), schema="s", facts=FACTS)


def test_functions_are_parallel_restricted_definer_with_a_fixed_search_path():
    statements = identity_statements("app schema", person_role="app_person", batch_role="app_batch", host_login="app_host")
    functions = [s for s in statements if s.startswith("CREATE FUNCTION")]
    assert len(functions) == 9
    assert all("STABLE PARALLEL RESTRICTED SECURITY DEFINER SET search_path = pg_catalog, pg_temp" in f
               for f in functions)
    assert not any(re.search(r"\bEXCEPTION\s+WHEN", f) for f in functions)  # no subtransactions
    assert any(s.startswith('REVOKE ALL PRIVILEGES ON TABLE "app schema".umf_identity_keys FROM PUBLIC')
               for s in statements)


def test_no_transaction_members_renders_no_transaction_check(monkeypatch):
    # SD-034 question 1's alternative: the verifier follows TRANSACTION_MEMBERS, and an empty
    # tuple still renders valid SQL (the signer's expiry base is the other half of that change).
    from umf_access.lifecycle import identity_functions

    monkeypatch.setattr(identity_functions, "TRANSACTION_MEMBERS", ())
    monkeypatch.setattr(identity_functions, "MEMBERS", ("kind", "subject", "roles", "groups", "schema", "expires"))
    check = next(s for s in identity_functions.identity_statements("app", person_role="p", batch_role="b", host_login="h")
                 if "umf_identity_check(" in s and s.startswith("CREATE FUNCTION"))
    assert "IF false THEN\n  cause := 'wrong-transaction'" in check
    assert "pg_backend_pid" not in check and "'started'" not in check
    assert not re.search(r"\bIF\s+THEN", check)


def test_identifier_that_would_end_a_function_body_is_refused():
    with pytest.raises(ValueError, match=r"\$umf\$"):
        identity_statements("app$umf$x", person_role="p", batch_role="b", host_login="h")
