# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated extensions, with fake catalogs (CONTRACT-081, #234)."""
from __future__ import annotations

import pytest
from test_tolerated_functions import configuration
from umf_access.lifecycle import privileges
from umf_access.lifecycle.catalog import CatalogError

NAMES = ["pg_trgm", "vector"]
ROLES = ["note_owner", "note_person", "note_batch", "note_billing_admin"]


@pytest.mark.parametrize("bad", [[], "vector", [1], [""], NAMES[::-1], ["vector"] * 2, ["*"], ["vec%"], ["v\n"],
                                 ["é" * 32], [f"ext_{i:02}" for i in range(33)]])
def test_malformed_lists_are_refused(bad):
    with pytest.raises(CatalogError, match="tolerated-extension-invalid"):
        privileges._tolerated_extensions(configuration(toleratedExtensions=bad))


def test_absent_list_tolerates_nothing_and_asks_no_query():
    assert privileges._tolerated_extensions(configuration()) == []
    assert privileges._extension_query(configuration(), ()) is None


def test_the_list_reaches_only_the_function_clause():
    cfg = configuration(toleratedExtensions=NAMES)
    parameters = privileges._external_parameters(7, cfg, ("alice",))
    statement = privileges._EXTERNAL
    assert len(parameters) == statement.count("%s")
    assert parameters[13:18] == ("note_inventory", NAMES, [*ROLES, "alice"], [*ROLES, "alice"], ROLES)
    clause = statement[statement.index("pg_catalog.pg_proc p JOIN"):statement.index("pg_foreign_server")]
    assert privileges._MEMBER in clause and statement.count(privileges._MEMBER) == 1


@pytest.mark.parametrize("found,ok", [(2, True), (1, False)])
def test_every_listed_extension_must_qualify(monkeypatch, found, ok):
    asked = []
    monkeypatch.setattr(privileges, "_one", lambda connection, *query: asked.append(query) or (found,))
    cfg = configuration(toleratedExtensions=NAMES)
    if ok:
        privileges._verify_tolerated_extensions(object(), cfg, ("alice",), "phase-x")
    else:
        with pytest.raises(CatalogError, match="phase-x"):
            privileges._verify_tolerated_extensions(object(), cfg, ("alice",), "phase-x")
    assert asked == [(privileges._EXTENSIONS, (NAMES, [*ROLES, "alice"]))]
