# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated platform functions, with fake catalogs (CONTRACT-081, #201)."""
from __future__ import annotations

from pathlib import Path

import pytest

from umf_access.lifecycle import privileges
from umf_access.lifecycle.catalog import CatalogError
from umf_access.lifecycle.correspondence import HEAD, HISTORY, _schema_privileges

NAMES = ["public.grant_all_on_new_sequences()", "public.grant_usage_on_new_schema()"]


def configuration(**extra):
    return {"schema": "note_inventory", "ownerRole": "note_owner", "personRole": "note_person",
            "batchRole": "note_batch", "groupRoles": {"billing_admin": "note_billing_admin"}, **extra}


def test_absent_list_tolerates_nothing():
    assert privileges._tolerated_functions(configuration()) == []
    assert privileges._tolerated_query(configuration(), ()) is None


@pytest.mark.parametrize("bad", [[NAMES[1], NAMES[0]], [NAMES[0], NAMES[0]], [1], "public.f()", ["a"] * 65,
                                 [], [""], ["public.f(" + "x" * 512 + ")"],
                                 ["public.f"], ["f()"], ["Public.f()"], ["public..f()"], ['"".f()'], ["public.*()"],
                                 ["public.f%()"], ["public.f()\n"], ["public.f()x"]])
def test_malformed_lists_are_refused(bad):
    with pytest.raises(CatalogError, match="tolerated-function-invalid"):
        privileges._tolerated_functions(configuration(toleratedFunctions=bad))


def test_external_parameters_line_up_with_the_statement_and_scope_the_list_to_functions():
    parameters = privileges._external_parameters(7, configuration(toleratedFunctions=NAMES), ("alice",))
    assert len(parameters) == privileges._EXTERNAL.count("%s")
    roles = ["note_owner", "note_person", "note_batch", "note_billing_admin"]
    assert parameters[9:13] == (NAMES, "note_inventory", [*roles, "alice"], roles)
    statement = privileges._EXTERNAL
    function_clause = statement[statement.index("pg_catalog.pg_proc"):statement.index("pg_foreign_server")]
    assert privileges._TOLERABLE in function_clause
    assert statement.count(privileges._TOLERABLE) == 1


def test_query_covers_install_roles_and_schema():
    statement, parameters = privileges._tolerated_query(configuration(toleratedFunctions=NAMES), ("alice",))
    assert statement is privileges._TOLERATED
    roles = ["note_owner", "note_person", "note_batch", "note_billing_admin"]
    assert parameters == (NAMES, "note_inventory", [*roles, "alice"], roles)


@pytest.mark.parametrize("found,ok", [(2, True), (1, False), (0, False)])
def test_privilege_check_refuses_unless_every_name_qualifies(monkeypatch, found, ok):
    monkeypatch.setattr(privileges, "_one", lambda connection, statement, parameters=(): (found,))
    cfg = configuration(toleratedFunctions=NAMES)
    if ok:
        privileges._verify_tolerated_functions(object(), cfg, (), "tolerated-function-invalid")
    else:
        with pytest.raises(CatalogError, match="phase-x"):
            privileges._verify_tolerated_functions(object(), cfg, (), "phase-x")


def drive(cfg, qualifying, external=False):
    """Run the correspondence generator against a scripted catalog; return the statements asked."""
    source = {"configuration": cfg, "expectedCatalog": {"tables": [{"name": "notes"}]}}
    expected = {"nativeWitness": {"schema": (10, 1)}, "version": "umf.table-installation/0.2"}
    roles = {"identities": {cfg["personRole"]: 2, cfg["batchRole"]: 3, cfg["ownerRole"]: 1}}
    steps = _schema_privileges(source, expected, roles, "somebody")
    asked = []
    answers = iter([[(1, 2, "USAGE", False), (1, 3, "USAGE", False)], [],
                    sorted([("notes",), (HEAD,), (HISTORY,)])])
    query = next(steps)
    try:
        while True:
            asked.append(query)
            if query.statement is privileges._TOLERATED:
                value = (qualifying,)
            elif query.statement is privileges._EXTERNAL:
                value = (external,)
            else:
                value = next(answers)
            query = steps.send(value)
    except StopIteration:
        return asked


def test_correspondence_applies_the_same_list():
    cfg = configuration(toleratedFunctions=NAMES)
    asked = drive(cfg, qualifying=2)
    external = [q for q in asked if q.statement is privileges._EXTERNAL]
    assert len(external) == 3 and all(q.parameters[9] == NAMES and q.parameters[11] == [*q.parameters[12], "somebody"] for q in external)
    assert sum(q.statement is privileges._TOLERATED for q in asked) == 1


def test_correspondence_refuses_a_stale_name_and_still_refuses_other_authority():
    with pytest.raises(CatalogError, match="tolerated-function-invalid"):
        drive(configuration(toleratedFunctions=NAMES), qualifying=1)
    with pytest.raises(CatalogError, match="external-authority-present"):
        drive(configuration(toleratedFunctions=NAMES), qualifying=2, external=True)
    with pytest.raises(CatalogError, match="external-authority-present"):
        drive(configuration(), qualifying=0, external=True)


def test_without_a_list_correspondence_asks_no_extra_query():
    asked = drive(configuration(), qualifying=0)
    assert not any(q.statement is privileges._TOLERATED for q in asked)
    assert all(q.parameters[9] == [] for q in asked if q.statement is privileges._EXTERNAL)


def test_a_name_of_512_characters_is_accepted_and_the_limit_counts_characters():
    name = "public.f(\"" + "é" * (512 - len("public.f(\"\")")) + "\")"
    assert len(name) == 512 and len(name.encode()) > 512
    assert privileges._tolerated_functions(configuration(toleratedFunctions=[name])) == [name]


def test_the_exemption_and_the_check_that_every_name_qualifies_share_one_predicate():
    for fragment in ("p.prokind='f'", "event_trigger", "lanname='plpgsql'", "p.proconfig", "pg_has_role(r.oid,p.proowner,'MEMBER')",
                     "pg_has_role(r.oid,x.grantee,'MEMBER')", "x.grantee=0"):
        assert fragment in privileges._TOLERABLE
    assert privileges._TOLERABLE in privileges._EXTERNAL and privileges._TOLERABLE in privileges._TOLERATED


def test_quoted_identifiers_are_accepted_and_the_executor_carries_the_same_name_check():
    odd = ['"a""b".f(integer)', '"review(test"."Odd.Name"()']
    assert privileges._tolerated_functions(configuration(toleratedFunctions=sorted(odd))) == sorted(odd)
    packages = Path(__file__).resolve().parents[2]
    ours = packages / "umf_access/src/umf_access/lifecycle/tolerated_names.py"
    copy = packages / "umf_access_generated_executor/src/umf_access_generated_executor/_tolerated_names.py"
    assert ours.read_bytes() == copy.read_bytes()
