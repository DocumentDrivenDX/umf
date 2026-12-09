# SPDX-License-Identifier: MIT OR Apache-2.0
"""Administrative table lifecycle and head observation; no implicit pool or driver."""

from .catalog import CatalogError, verify_native_catalog
from .correspondence import prepare_table_correspondence
from .generated_native import (
    prepare_generated_table_correspondence,
    prepare_generated_table_head,
)
from .head import prepare_table_head, read_table_head
from .ledger import apply_table_migration, inspect_table_history
from .prepared import apply_prepared_table_migration, inspect_prepared_table_history
from .privileges import verify_native_privileges
from .roles import verify_native_role_scope

__all__ = [
    "CatalogError",
    "apply_table_migration",
    "apply_prepared_table_migration",
    "inspect_prepared_table_history",
    "inspect_table_history",
    "prepare_generated_table_correspondence",
    "prepare_generated_table_head",
    "prepare_table_correspondence",
    "prepare_table_head",
    "read_table_head",
    "verify_native_catalog",
    "verify_native_privileges",
    "verify_native_role_scope",
]
