# SPDX-License-Identifier: MIT OR Apache-2.0
"""Apply approved, prepared PostgreSQL migrations without UMF authoring dependencies."""

from .prepared import (
    CatalogError,
    apply_prepared_table_migration,
    describe_prepared_table_migration,
    inspect_prepared_table_history,
)

__all__ = [
    "CatalogError",
    "apply_prepared_table_migration",
    "describe_prepared_table_migration",
    "inspect_prepared_table_history",
]
