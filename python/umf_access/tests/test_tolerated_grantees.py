# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated platform grantees, with fake catalogs (CONTRACT-081, #234)."""
from __future__ import annotations

import pytest
from test_tolerated_functions import configuration
from umf_access.lifecycle import privileges
from umf_access.lifecycle.catalog import CatalogError, _tolerated_grantees

NAMES = ["plat_reader_16408", "plat_super"]


def test_absent_list_tolerates_nobody_and_asks_no_query():
    assert _tolerated_grantees(configuration()) == []
    assert privileges._grantee_query(configuration(), ("somebody",)) is None


@pytest.mark.parametrize("bad", [[], "plat_super", [1], [""], NAMES[::-1], [NAMES[0]] * 2, ["plat_*"], ["plat_%"],
                                 ["plat\n"], ["plat\0"], ["public"], ["PUBLIC"], ["pg_monitor"], ["é" * 32],
                                 [f"plat_{i:02}" for i in range(33)]])
def test_malformed_lists_are_refused(bad):
    with pytest.raises(CatalogError, match="tolerated-grantee-invalid"):
        _tolerated_grantees(configuration(toleratedGrantees=bad))


def test_bounds_and_odd_names_are_accepted():
    for names in (["é" * 31], ['Odd role."name"'], [f"plat_{i:02}" for i in range(32)]):
        assert _tolerated_grantees(configuration(toleratedGrantees=names)) == names


@pytest.mark.parametrize("found,ok", [(2, True), (1, False), (0, False)])
def test_every_name_must_exist_and_reach_no_application_role(monkeypatch, found, ok):
    asked = []
    monkeypatch.setattr(privileges, "_one", lambda connection, *query: asked.append(query) or (found,))
    cfg = configuration(toleratedGrantees=NAMES)
    if ok:
        privileges._verify_tolerated_grantees(object(), cfg, ("alice",), "phase-x")
    else:
        with pytest.raises(CatalogError, match="phase-x"):
            privileges._verify_tolerated_grantees(object(), cfg, ("alice",), "phase-x")
    roles = ["note_owner", "note_person", "note_batch", "note_billing_admin", "alice"]
    assert asked == [(privileges._GRANTEES, (NAMES, roles))]
