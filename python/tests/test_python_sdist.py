from __future__ import annotations

import tomllib
import hashlib
import importlib.util
import json
import posixpath
import re
import subprocess
from pathlib import Path
from typing import Any

import pytest

_HELPER_PATH = Path(__file__).resolve().parents[2] / "tools/_python_sdist.py"
_HELPER_SPEC = importlib.util.spec_from_file_location(
    "umf_test_python_sdist", _HELPER_PATH
)
assert _HELPER_SPEC is not None and _HELPER_SPEC.loader is not None
sdist = importlib.util.module_from_spec(_HELPER_SPEC)
_HELPER_SPEC.loader.exec_module(sdist)

VERSION = "0.11.0"
PKG_INFO = (
    b"Metadata-Version: 2.1\nName: umf-core\nVersion: 0.11.0\n"
    b"Requires-Python: >=3.11\n\n"
)
ROOT_FILES = (
    "spec/extensions/access/package.json",
    'spec/core/cardinality-postgresql-projection.schema.json',
    'spec/core/cardinality-parquet-projection.schema.json',
    'spec/core/facets-parquet-projection.schema.json',
    'spec/core/key-parquet-projection.schema.json',
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    "spec/extensions/arrow/package.json",
    "spec/extensions/arrow/integration-schema.json",
    "spec/extensions/ddd/package.json",
    "spec/extensions/dashboard/package.json",
    "spec/extensions/binding-128/package.json",
    "spec/extensions/avro/package.json",
    "spec/extensions/parquet/package.json",
    "spec/extensions/parquet-nullability/package.json",
    "spec/extensions/parquet-keys/package.json",
    "spec/extensions/parquet-cardinality/package.json",
    "spec/extensions/parquet-facets/package.json",
    "spec/extensions/parquet/idl.json",
    "spec/extensions/dbt-manifest/package.json",
    "spec/extensions/dbt-artifact/package.json",
    "spec/extensions/dbt-semantic/package.json",
    "spec/extensions/dbt-manifest/native-schema.json",
    "spec/extensions/dbt-artifact/run-results-v6-schema.json",
    "spec/extensions/dbt-artifact/catalog-v1-schema.json",
    "spec/extensions/dbt-artifact/sources-v3-schema.json",
    "spec/extensions/dbt-semantic/native-schema.json",
    "spec/extensions/rdf/package.json",
    "spec/extensions/generalized-rdf/package.json",
    "spec/extensions/rdf/schema.json",
    "spec/extensions/generalized-rdf/dataset-schema.json",
    "spec/extensions/openapi/package.json",
    "spec/extensions/openapi/upstream/2.0-schema.json",
    "spec/extensions/openapi/upstream/3.0-schema.json",
    "spec/extensions/openapi/upstream/3.1-schema.json",
    "spec/extensions/openapi/upstream/3.2-schema.json",
    "spec/extensions/openapi/upstream/3.1-meta.json",
    "spec/extensions/openapi/upstream/3.2-meta.json",
    "spec/extensions/openapi/upstream/3.1-dialect.json",
    "spec/extensions/openapi/upstream/3.2-dialect.json",
    "spec/domain-packs/public-company-intelligence/sources/scoped-submissions-0000004962.json",
    "spec/domain-packs/public-company-intelligence/sources/scoped-companyfacts-0000004962.json",
    "spec/loader-companion/1.0.0/loader.schema.json",
    "spec/loader-companion/1.0.0/inventory.schema.json",
    "spec/extensions/json-schema/package.json",
    "spec/extensions/delta/package.json",
    "spec/extensions/delta/datatype-schema.json",
    "spec/extensions/delta-table/package.json",
    "spec/extensions/delta-table/context-schema.json",
    "spec/extensions/delta-definition/package.json",
    "spec/extensions/protobuf/package.json",
    "spec/extensions/arrow-ipc/package.json",
    "spec/core/cardinality-operation-v6.schema.json",
    "spec/core/cardinality-operation-v4.schema.json",
    "spec/core/cardinality-avro-projection.schema.json",
    "spec/core/cardinality-sqlserver-projection.schema.json",
    "spec/core/field-avro-projection.schema.json",
    "spec/core/field-sqlserver-projection.schema.json",
    "spec/core/field-postgresql-projection.schema.json",
    "spec/core/record-avro-projection.schema.json",
    "spec/core/field-parquet-projection.schema.json",
    "spec/core/record-parquet-projection.schema.json",
    "spec/core/field-classification-inspection.schema.json",
    "spec/core/field-projection-inspection.schema.json",
    "spec/core/record-postgresql-projection.schema.json",
    "spec/core/key-postgresql-projection.schema.json",
    "spec/core/facets-postgresql-projection.schema.json",
    "spec/core/record-projection-inspection.schema.json",
    "spec/core/structured-classification-inspection.schema.json",
    "spec/core/record-sqlserver-projection.schema.json",
    "spec/core/kind-operation-v8.schema.json",
    "spec/core/kind-operation-v6.schema.json",
    "spec/core/record-type-operation-v6.schema.json",
    "spec/core/avro-record-type-classification.schema.json",
    "spec/core/avro-cardinality-classification.schema.json",
    "spec/core/key-avro-projection.schema.json",
    "spec/core/key-sqlserver-projection.schema.json",
    "spec/core/avro-key-classification.schema.json",
    "spec/core/parquet-relationship-classification.schema.json",
    "spec/core/parquet-nullability-classification.schema.json",
    "spec/core/parquet-field-classification.schema.json",
    "spec/core/tablespec-field-classification.schema.json",
    "spec/core/tablespec-record-classification.schema.json",
    "spec/core/field-tablespec-projection.schema.json",
    "spec/core/record-tablespec-projection.schema.json",
    "spec/core/cardinality-tablespec-projection.schema.json",
    "spec/core/nullability-tablespec-projection.schema.json",
    "spec/core/tablespec-cardinality-classification.schema.json",
    "spec/core/tablespec-key-classification.schema.json",
    "spec/core/tablespec-facet-classification.schema.json",
    "spec/core/tablespec-nullability-classification.schema.json",
    "spec/core/tablespec-relationship-classification.schema.json",
    "spec/core/sqlserver-field-classification.schema.json",
    "spec/core/sqlserver-record-classification.schema.json",
    "spec/core/sqlserver-cardinality-classification.schema.json",
    "spec/core/sqlserver-relationship-classification.schema.json",
    "spec/extensions/sqlserver-relationships/package.json",
    "spec/extensions/sqlserver-facets/package.json",
    "spec/core/sqlserver-facet-classification.schema.json",
    "spec/core/sqlserver-key-classification.schema.json",
    "spec/core/sqlserver-nullability-classification.schema.json",
    "spec/extensions/sqlserver-keys/package.json",
    "spec/extensions/sqlserver-nullability/native.schema.json",
    "spec/extensions/sqlserver-nullability/package.json",
    "spec/extensions/sqlserver-cardinality/package.json",
    "spec/core/parquet-key-classification.schema.json",
    "spec/core/parquet-cardinality-classification.schema.json",
    "spec/core/parquet-facet-classification.schema.json",
    "spec/core/avro-relationship-classification.schema.json",
    "spec/core/avro-nullability-classification.schema.json",
    "spec/extensions/avro-nullability/package.json",
    "spec/core/avro-facet-classification.schema.json",
    "spec/core/facets-avro-projection.schema.json",
    "spec/core/facets-sqlserver-projection.schema.json",
    "spec/core/nullability-avro-projection.schema.json",
    "spec/core/nullability-sqlserver-projection.schema.json",
    "spec/extensions/security-v0.2/ontology.schema.json",
    "spec/core/native-json.schema.json",
    "spec/extensions/avro-facets/package.json",
    "spec/extensions/avro-cardinality/package.json",
    "spec/core/avro-record-classification.schema.json",
    "spec/core/avro-field-classification.schema.json",
    "spec/core/parquet-record-type-classification.schema.json",
    "spec/core/parquet-record-classification.schema.json",
    "spec/extensions/delta-log/package.json",
    "spec/extensions/delta-log/action-schema.json",
    "spec/extensions/security/schema.json",
    "spec/extensions/security/package.json",
    "spec/extensions/security/ontology.schema.json",
    "spec/extensions/security-v0.2/package.json",
    "spec/extensions/security-protection/package.json",
    "spec/extensions/security-protection/domain-resolution.schema.json",
    "spec/core/nullability-operation-v7.schema.json",
    "spec/core/nullability-operation-v5.schema.json",
    "spec/core/nullability-parquet-projection.schema.json",
    "spec/core/facet-operation-v3.schema.json",
    "spec/core/facet-operation-v5.schema.json",
    "spec/core/key-operation-v2.schema.json",
    "spec/core/key-operation-v4.schema.json",
    "spec/core/key-tuple-operation-v4.schema.json",
    "spec/core/scalar-type-inspection-v0.3.schema.json",
    "spec/core/record-members-inspection-v0.3.schema.json",
    "spec/core/reference-links-inspection-v0.3.schema.json",
    "spec/core/relationship-tablespec-projection.schema.json",
    "spec/core/relationship-sqlserver-projection.schema.json",
    "spec/core/relationship-parquet-projection.schema.json",
    "native/tablespec/sources/src/tablespec/schemas/umf.schema.json",
    "native/tablespec/relationship-runtime/domain-base-types.json",
    "spec/core/relationship-operation.schema.json",
    "spec/core/relationship-extras.schema.json",
    "spec/core/postgresql-relationship-classification.schema.json",
    "spec/extensions/postgresql-relationships/package.json",
    "spec/core/relationship-postgresql-projection.schema.json",
    "spec/projections/postgresql-relationship-layout-result.schema.json",
    "spec/core/relationship-avro-projection.schema.json",
    "spec/core/relationship-operation-v3.schema.json",
    "spec/core/evolution-operation.schema.json",
    "spec/core/dataset-value-operation.schema.json",
    "spec/core/dataset-value-compact-operation.schema.json",
    "spec/core/relationship-metadata-selection-v2.schema.json",
    "spec/extensions/semantic-types/package.json",
    "spec/core/semantic-types-operation.schema.json",
    "spec/metamodel/umf.yaml",
    "spec/extensions/iceberg/package.json",
    "spec/extensions/iceberg/datatype-schema.json",
    "spec/extensions/iceberg-table/package.json",
    "spec/extensions/iceberg-table/datatype-schema.json",
    "spec/extensions/spark/package.json",
    "spec/extensions/spark/datatype-schema.json",
    "spec/extensions/typespec/package.json",
    "spec/extensions/typespec/compiler-report.schema.json",
    "spec/extensions/typespec/semantic-graph.schema.json",
    "spec/extensions/typespec/json-schema-emission.schema.json",
    "spec/extensions/typespec/libraries.json",
    "spec/extensions/actions/plan.schema.json",
    "spec/extensions/actions/plan-model.schema.json",
    "spec/extensions/actions/plan-capabilities.schema.json",
    "spec/extensions/actions/plan-inspection.schema.json",
    "spec/extensions/actions/plan-assessment.schema.json",
    "spec/extensions/actions/executor-profile.schema.json",
    "spec/extensions/actions/manifest.schema.json",
    "spec/extensions/actions/manifest-inspection.schema.json",
    "spec/extensions/actions/tx-results.schema.json",
    "spec/extensions/actions/bulk.schema.json",
    "spec/extensions/actions/manifest.schema.json",
    "spec/extensions/actions/manifest-inspection.schema.json",
    "spec/extensions/actions/tx-results.schema.json",
    "spec/extensions/actions/bulk.schema.json",
    "spec/extensions/smithy/package.json",
    "spec/extensions/smithy/native-assembly.schema.json",
    "spec/extensions/smithy/assembly-result.schema.json",
    "spec/extensions/smithy/native-selection.schema.json",
    "spec/extensions/smithy/selection-result.schema.json",
    "spec/extensions/smithy/native-structure.schema.json",
    "spec/extensions/graphql/package.json",
    "spec/extensions/jsonld/package.json",
    "spec/extensions/shacl/package.json",
    "spec/extensions/owl/package.json",
    "spec/extensions/tablespec/package.json",
    "spec/extensions/saga/package.json",
    "spec/extensions/workflow/workflow-1.schema.json",
    "spec/extensions/workflow/evidence-1.schema.json",
    "spec/extensions/sqlserver/package.json",
    "spec/extensions/sqlserver/capture.schema.json",
    "spec/projections/sqlserver-relationship-layout.schema.json",
    "spec/projections/postgresql-relationship-layout.schema.json",
    "spec/projections/ddd-postgresql-policy.schema.json",
    "spec/projections/ddd-postgresql-projection.schema.json",
    "spec/projections/sqlserver-physical-binding.schema.json",
    "spec/extensions/postgresql-catalog/capture.schema.json",
    "spec/extensions/postgresql-catalog/package.json",
    "spec/extensions/postgresql-cardinality/package.json",
    "spec/core/postgresql-cardinality-classification.schema.json",
    "spec/extensions/postgresql-nullability/package.json",
    "spec/core/postgresql-nullability-classification.schema.json",
    "spec/core/nullability-postgresql-projection.schema.json",
    "spec/core/postgresql-field-classification.schema.json",
    "spec/core/postgresql-record-classification.schema.json",
    "spec/extensions/postgresql-catalog/facet-constraints-v1.schema.json",
    "spec/extensions/postgresql-catalog/cardinality-v1.schema.json",
    "spec/extensions/postgresql-catalog/key-observations-v1.schema.json",
    "spec/extensions/postgresql-keys/package.json",
    "spec/core/postgresql-key-classification.schema.json",
    "spec/core/postgresql-key-catalog-correlation.schema.json",
    "spec/extensions/postgresql-facets/package.json",
    "spec/core/postgresql-facet-classification.schema.json",
    "spec/extensions/postgresql/package.json",
    "spec/extensions/postgresql/native-ast.schema.json",
    "fixtures/sqlserver/catalog.json",
    "fixtures/validation/facets-sqlserver-discovery-native.json",
    "spec/extensions/linkml/package.json",
    "spec/extensions/linkml/native-schema.json",
    "spec/extensions/odcs/package.json",
    "spec/extensions/odcs/native-3.0.0.json",
    "spec/extensions/odcs/native-3.0.1.json",
    "spec/extensions/odcs/native-3.0.2.json",
    "spec/extensions/odcs/native-3.1.0.json",
    "spec/extensions/odcs/native-3.2.0.json",
    "spec/core/key-tablespec-projection.schema.json",
    "spec/core/facets-tablespec-projection.schema.json",
    "spec/core/postgresql-composite-classification.schema.json",
    "spec/core/postgresql-ddl-kinds.schema.json",
)
ROOT_TREES = (
    "crates",
    "bindings/core/python",
    "bindings/core/node",
    "bindings/core/wasm",
    "bindings/core/wasm-abi",
    "bindings/pack-tools/wasm",
)
RESOURCES = (
    ("actionsPackage.json", "spec/extensions/actions/package.json"),
    ("bindingPackage.json", "spec/extensions/binding/package.json"),
    ("constraints.json", "spec/metamodel/generated/core-constraints.json"),
    ("coreSchema.json", "spec/core/schema.json"),
    ("domainPolicy.json", "spec/metamodel/generated/domain-policy.json"),
    ("packageSchema.json", "spec/core/extension-package.schema.json"),
    ("referenceSchema.json", "spec/core/semantic-type-reference.schema.json"),
    ("sagaPackage.json", "spec/extensions/saga/package.json"),
    ("stableBindingPackage.json", "spec/extensions/binding-stable/package.json"),
    ("tablesPackage.json", "spec/extensions/tables/package.json"),
)
FORCE_INCLUDE = {
    '../spec/core/nullability-postgresql-projection.schema.json': 'spec/core/nullability-postgresql-projection.schema.json',
    '../spec/core/cardinality-postgresql-projection.schema.json': 'spec/core/cardinality-postgresql-projection.schema.json',
    '../spec/core/cardinality-parquet-projection.schema.json': 'spec/core/cardinality-parquet-projection.schema.json',
    '../spec/core/facets-parquet-projection.schema.json': 'spec/core/facets-parquet-projection.schema.json',
    '../spec/core/key-parquet-projection.schema.json': 'spec/core/key-parquet-projection.schema.json',
    "../spec/extensions/arrow/flatbuffer-inventory.json": "spec/extensions/arrow/flatbuffer-inventory.json",
    "../spec/extensions/arrow-flatbuffer/package.json": "spec/extensions/arrow-flatbuffer/package.json",
    "../spec/extensions/tables/operation.schema.json": "spec/extensions/tables/operation.schema.json",
    "../spec/extensions/tables/operation-0.2.schema.json": "spec/extensions/tables/operation-0.2.schema.json",
    "../spec/extensions/ddd/package.json": "spec/extensions/ddd/package.json",
    "../spec/extensions/dashboard/package.json": "spec/extensions/dashboard/package.json",
    "../spec/extensions/binding-128/package.json": "spec/extensions/binding-128/package.json",
    "../spec/extensions/json-schema/package.json": "spec/extensions/json-schema/package.json",
    "../spec/extensions/protobuf/package.json": "spec/extensions/protobuf/package.json",
    "../spec/extensions/arrow-ipc/package.json": "spec/extensions/arrow-ipc/package.json",
    "../spec/extensions/tables/package.json": "spec/extensions/tables/package.json",
    "../spec/extensions/actions/package.json": "spec/extensions/actions/package.json",
    "../spec/extensions/actions/executor-profile.schema.json": "spec/extensions/actions/executor-profile.schema.json",
    "../spec/extensions/actions/manifest.schema.json": "spec/extensions/actions/manifest.schema.json",
    "../spec/extensions/actions/manifest-inspection.schema.json": "spec/extensions/actions/manifest-inspection.schema.json",
    "../spec/extensions/actions/tx-results.schema.json": "spec/extensions/actions/tx-results.schema.json",
    "../spec/extensions/actions/bulk.schema.json": "spec/extensions/actions/bulk.schema.json",
    "../spec/extensions/binding/package.json": "spec/extensions/binding/package.json",
    "../spec/extensions/binding-stable/package.json": "spec/extensions/binding-stable/package.json",
    "../spec/core/schema.json": "spec/core/schema.json",
    "../spec/core/semantic-type-reference.schema.json": "spec/core/semantic-type-reference.schema.json",
    "../spec/core/extension-package.schema.json": "spec/core/extension-package.schema.json",
    "../spec/core/record-type-operation-v6.schema.json": "spec/core/record-type-operation-v6.schema.json",
    "../spec/core/avro-record-type-classification.schema.json": "spec/core/avro-record-type-classification.schema.json",
    "../spec/core/avro-cardinality-classification.schema.json": "spec/core/avro-cardinality-classification.schema.json",
    "../spec/core/nullability-avro-projection.schema.json": "spec/core/nullability-avro-projection.schema.json",
    "../spec/core/nullability-sqlserver-projection.schema.json": "spec/core/nullability-sqlserver-projection.schema.json",
    "../spec/core/facets-avro-projection.schema.json": "spec/core/facets-avro-projection.schema.json",
    "../spec/core/facets-sqlserver-projection.schema.json": "spec/core/facets-sqlserver-projection.schema.json",
    "../spec/core/key-avro-projection.schema.json": "spec/core/key-avro-projection.schema.json",
    "../spec/core/key-sqlserver-projection.schema.json": "spec/core/key-sqlserver-projection.schema.json",
    "../spec/core/avro-key-classification.schema.json": "spec/core/avro-key-classification.schema.json",
    "../spec/core/parquet-relationship-classification.schema.json": "spec/core/parquet-relationship-classification.schema.json",
    "../spec/core/parquet-nullability-classification.schema.json": "spec/core/parquet-nullability-classification.schema.json",
    "../spec/core/parquet-field-classification.schema.json": "spec/core/parquet-field-classification.schema.json",
    "../spec/core/tablespec-field-classification.schema.json": "spec/core/tablespec-field-classification.schema.json",
    "../spec/core/tablespec-record-classification.schema.json": "spec/core/tablespec-record-classification.schema.json",
    "../spec/core/field-tablespec-projection.schema.json": "spec/core/field-tablespec-projection.schema.json",
    "../spec/core/record-tablespec-projection.schema.json": "spec/core/record-tablespec-projection.schema.json",
    "../spec/core/cardinality-tablespec-projection.schema.json": "spec/core/cardinality-tablespec-projection.schema.json",
    "../spec/core/nullability-tablespec-projection.schema.json": "spec/core/nullability-tablespec-projection.schema.json",
    "../spec/core/tablespec-cardinality-classification.schema.json": "spec/core/tablespec-cardinality-classification.schema.json",
    "../spec/core/tablespec-key-classification.schema.json": "spec/core/tablespec-key-classification.schema.json",
    "../spec/core/tablespec-facet-classification.schema.json": "spec/core/tablespec-facet-classification.schema.json",
    "../spec/core/tablespec-nullability-classification.schema.json": "spec/core/tablespec-nullability-classification.schema.json",
    "../spec/core/tablespec-relationship-classification.schema.json": "spec/core/tablespec-relationship-classification.schema.json",
    "../spec/core/sqlserver-field-classification.schema.json": "spec/core/sqlserver-field-classification.schema.json",
    "../spec/core/sqlserver-record-classification.schema.json": "spec/core/sqlserver-record-classification.schema.json",
    "../spec/core/sqlserver-cardinality-classification.schema.json": "spec/core/sqlserver-cardinality-classification.schema.json",
    "../spec/core/sqlserver-relationship-classification.schema.json": "spec/core/sqlserver-relationship-classification.schema.json",
    "../spec/extensions/sqlserver-relationships/package.json": "spec/extensions/sqlserver-relationships/package.json",
    "../spec/extensions/sqlserver-facets/package.json": "spec/extensions/sqlserver-facets/package.json",
    "../spec/core/sqlserver-facet-classification.schema.json": "spec/core/sqlserver-facet-classification.schema.json",
    "../spec/core/sqlserver-key-classification.schema.json": "spec/core/sqlserver-key-classification.schema.json",
    "../spec/core/sqlserver-nullability-classification.schema.json": "spec/core/sqlserver-nullability-classification.schema.json",
    "../spec/extensions/sqlserver-keys/package.json": "spec/extensions/sqlserver-keys/package.json",
    "../spec/extensions/sqlserver-nullability/native.schema.json": "spec/extensions/sqlserver-nullability/native.schema.json",
    "../spec/extensions/sqlserver-nullability/package.json": "spec/extensions/sqlserver-nullability/package.json",
    "../spec/extensions/sqlserver-cardinality/package.json": "spec/extensions/sqlserver-cardinality/package.json",
    "../spec/core/parquet-key-classification.schema.json": "spec/core/parquet-key-classification.schema.json",
    "../spec/core/parquet-cardinality-classification.schema.json": "spec/core/parquet-cardinality-classification.schema.json",
    "../spec/core/parquet-facet-classification.schema.json": "spec/core/parquet-facet-classification.schema.json",
    "../spec/core/avro-relationship-classification.schema.json": "spec/core/avro-relationship-classification.schema.json",
    "../spec/core/avro-nullability-classification.schema.json": "spec/core/avro-nullability-classification.schema.json",
    "../spec/core/nullability-operation-v5.schema.json": "spec/core/nullability-operation-v5.schema.json",
    "../spec/core/nullability-parquet-projection.schema.json": "spec/core/nullability-parquet-projection.schema.json",
    "../spec/extensions/avro-nullability/package.json": "spec/extensions/avro-nullability/package.json",
    "../spec/core/avro-facet-classification.schema.json": "spec/core/avro-facet-classification.schema.json",
    "../spec/core/facet-operation-v3.schema.json": "spec/core/facet-operation-v3.schema.json",
    "../spec/core/native-json.schema.json": "spec/core/native-json.schema.json",
    "../spec/extensions/avro-facets/package.json": "spec/extensions/avro-facets/package.json",
    "../spec/extensions/avro-cardinality/package.json": "spec/extensions/avro-cardinality/package.json",
    "../spec/extensions/parquet-relationships/package.json": "spec/extensions/parquet-relationships/package.json",
    "../spec/extensions/parquet-nullability/package.json": "spec/extensions/parquet-nullability/package.json",
    "../spec/extensions/parquet-keys/package.json": "spec/extensions/parquet-keys/package.json",
    "../spec/extensions/parquet-cardinality/package.json": "spec/extensions/parquet-cardinality/package.json",
    "../spec/extensions/parquet-facets/package.json": "spec/extensions/parquet-facets/package.json",
    "../spec/extensions/dbt-manifest/package.json": "spec/extensions/dbt-manifest/package.json",
    "../spec/extensions/dbt-artifact/package.json": "spec/extensions/dbt-artifact/package.json",
    "../spec/extensions/dbt-semantic/package.json": "spec/extensions/dbt-semantic/package.json",
    "../spec/extensions/dbt-manifest/native-schema.json": "spec/extensions/dbt-manifest/native-schema.json",
    "../spec/extensions/dbt-artifact/run-results-v6-schema.json": "spec/extensions/dbt-artifact/run-results-v6-schema.json",
    "../spec/extensions/dbt-artifact/catalog-v1-schema.json": "spec/extensions/dbt-artifact/catalog-v1-schema.json",
    "../spec/extensions/dbt-artifact/sources-v3-schema.json": "spec/extensions/dbt-artifact/sources-v3-schema.json",
    "../spec/extensions/dbt-semantic/native-schema.json": "spec/extensions/dbt-semantic/native-schema.json",
    "../spec/extensions/rdf/package.json": "spec/extensions/rdf/package.json",
    "../spec/extensions/generalized-rdf/package.json": "spec/extensions/generalized-rdf/package.json",
    "../spec/extensions/rdf/schema.json": "spec/extensions/rdf/schema.json",
    "../spec/extensions/generalized-rdf/dataset-schema.json": "spec/extensions/generalized-rdf/dataset-schema.json",
    "../spec/extensions/openapi/package.json": "spec/extensions/openapi/package.json",
    "../spec/extensions/jsonld/package.json": "spec/extensions/jsonld/package.json",
    "../spec/extensions/shacl/package.json": "spec/extensions/shacl/package.json",
    "../spec/extensions/owl/package.json": "spec/extensions/owl/package.json",
    "../spec/extensions/tablespec/package.json": "spec/extensions/tablespec/package.json",
    "../spec/extensions/sqlserver/package.json": "spec/extensions/sqlserver/package.json",
    "../spec/extensions/sqlserver/capture.schema.json": "spec/extensions/sqlserver/capture.schema.json",
    "../spec/projections/sqlserver-relationship-layout.schema.json": "spec/projections/sqlserver-relationship-layout.schema.json",
    "../spec/projections/postgresql-relationship-layout.schema.json": "spec/projections/postgresql-relationship-layout.schema.json",
    "../spec/projections/ddd-postgresql-policy.schema.json": "spec/projections/ddd-postgresql-policy.schema.json",
    "../spec/projections/ddd-postgresql-projection.schema.json": "spec/projections/ddd-postgresql-projection.schema.json",
    "../spec/projections/sqlserver-physical-binding.schema.json": "spec/projections/sqlserver-physical-binding.schema.json",
    "../spec/extensions/postgresql-catalog/capture.schema.json": "spec/extensions/postgresql-catalog/capture.schema.json",
    "../spec/extensions/postgresql-catalog/package.json": "spec/extensions/postgresql-catalog/package.json",
    "../spec/extensions/postgresql-cardinality/package.json": "spec/extensions/postgresql-cardinality/package.json",
    "../spec/core/postgresql-cardinality-classification.schema.json": "spec/core/postgresql-cardinality-classification.schema.json",
    "../spec/extensions/postgresql-nullability/package.json": "spec/extensions/postgresql-nullability/package.json",
    "../spec/core/postgresql-nullability-classification.schema.json": "spec/core/postgresql-nullability-classification.schema.json",
    "../spec/core/cardinality-operation-v4.schema.json": "spec/core/cardinality-operation-v4.schema.json",
    "../spec/core/cardinality-avro-projection.schema.json": "spec/core/cardinality-avro-projection.schema.json",
    "../spec/core/cardinality-sqlserver-projection.schema.json": "spec/core/cardinality-sqlserver-projection.schema.json",
    "../spec/core/field-avro-projection.schema.json": "spec/core/field-avro-projection.schema.json",
    "../spec/core/field-sqlserver-projection.schema.json": "spec/core/field-sqlserver-projection.schema.json",
    "../spec/core/field-postgresql-projection.schema.json": "spec/core/field-postgresql-projection.schema.json",
    "../spec/core/record-avro-projection.schema.json": "spec/core/record-avro-projection.schema.json",
    "../spec/core/field-parquet-projection.schema.json": "spec/core/field-parquet-projection.schema.json",
    "../spec/core/record-parquet-projection.schema.json": "spec/core/record-parquet-projection.schema.json",
    "../spec/core/field-classification-inspection.schema.json": "spec/core/field-classification-inspection.schema.json",
    "../spec/core/field-projection-inspection.schema.json": "spec/core/field-projection-inspection.schema.json",
    "../spec/core/record-postgresql-projection.schema.json": "spec/core/record-postgresql-projection.schema.json",
    "../spec/core/key-postgresql-projection.schema.json": "spec/core/key-postgresql-projection.schema.json",
    "../spec/core/facets-postgresql-projection.schema.json": "spec/core/facets-postgresql-projection.schema.json",
    "../spec/core/record-projection-inspection.schema.json": "spec/core/record-projection-inspection.schema.json",
    "../spec/core/structured-classification-inspection.schema.json": "spec/core/structured-classification-inspection.schema.json",
    "../spec/core/record-sqlserver-projection.schema.json": "spec/core/record-sqlserver-projection.schema.json",
    "../spec/core/kind-operation-v6.schema.json": "spec/core/kind-operation-v6.schema.json",
    "../spec/core/postgresql-field-classification.schema.json": "spec/core/postgresql-field-classification.schema.json",
    "../spec/core/postgresql-composite-classification.schema.json": "spec/core/postgresql-composite-classification.schema.json",
    "../spec/core/postgresql-ddl-kinds.schema.json": "spec/core/postgresql-ddl-kinds.schema.json",
    "../spec/core/postgresql-record-classification.schema.json": "spec/core/postgresql-record-classification.schema.json",
    "../spec/extensions/postgresql-catalog/facet-constraints-v1.schema.json": "spec/extensions/postgresql-catalog/facet-constraints-v1.schema.json",
    "../spec/extensions/postgresql-catalog/cardinality-v1.schema.json": "spec/extensions/postgresql-catalog/cardinality-v1.schema.json",
    "../spec/extensions/postgresql-catalog/key-observations-v1.schema.json": "spec/extensions/postgresql-catalog/key-observations-v1.schema.json",
    "../spec/extensions/postgresql-keys/package.json": "spec/extensions/postgresql-keys/package.json",
    "../spec/core/postgresql-key-classification.schema.json": "spec/core/postgresql-key-classification.schema.json",
    "../spec/core/postgresql-key-catalog-correlation.schema.json": "spec/core/postgresql-key-catalog-correlation.schema.json",
    "../spec/extensions/postgresql-facets/package.json": "spec/extensions/postgresql-facets/package.json",
    "../spec/core/postgresql-facet-classification.schema.json": "spec/core/postgresql-facet-classification.schema.json",
    "../spec/extensions/postgresql/package.json": "spec/extensions/postgresql/package.json",
    "../spec/extensions/postgresql/native-ast.schema.json": "spec/extensions/postgresql/native-ast.schema.json",
    "../fixtures/sqlserver/catalog.json": "fixtures/sqlserver/catalog.json",
    "../fixtures/validation/facets-sqlserver-discovery-native.json": "fixtures/validation/facets-sqlserver-discovery-native.json",
    "../spec/extensions/openapi/upstream/2.0-schema.json": "spec/extensions/openapi/upstream/2.0-schema.json",
    "../spec/extensions/openapi/upstream/3.0-schema.json": "spec/extensions/openapi/upstream/3.0-schema.json",
    "../spec/extensions/openapi/upstream/3.1-schema.json": "spec/extensions/openapi/upstream/3.1-schema.json",
    "../spec/extensions/openapi/upstream/3.2-schema.json": "spec/extensions/openapi/upstream/3.2-schema.json",
    "../spec/extensions/openapi/upstream/3.1-meta.json": "spec/extensions/openapi/upstream/3.1-meta.json",
    "../spec/extensions/openapi/upstream/3.2-meta.json": "spec/extensions/openapi/upstream/3.2-meta.json",
    "../spec/extensions/openapi/upstream/3.1-dialect.json": "spec/extensions/openapi/upstream/3.1-dialect.json",
    "../spec/extensions/openapi/upstream/3.2-dialect.json": "spec/extensions/openapi/upstream/3.2-dialect.json",
    "../spec/core/avro-record-classification.schema.json": "spec/core/avro-record-classification.schema.json",
    "../spec/core/avro-field-classification.schema.json": "spec/core/avro-field-classification.schema.json",
    "../spec/core/parquet-record-type-classification.schema.json": "spec/core/parquet-record-type-classification.schema.json",
    "../spec/core/parquet-record-classification.schema.json": "spec/core/parquet-record-classification.schema.json",
    "../spec/extensions/delta-log/package.json": "spec/extensions/delta-log/package.json",
    "../spec/extensions/delta-log/action-schema.json": "spec/extensions/delta-log/action-schema.json",
    "../spec/extensions/security/schema.json": "spec/extensions/security/schema.json",
    "../spec/extensions/security/package.json": "spec/extensions/security/package.json",
    "../spec/extensions/security/ontology.schema.json": "spec/extensions/security/ontology.schema.json",
    "../spec/extensions/security-v0.2/package.json": "spec/extensions/security-v0.2/package.json",
    "../spec/extensions/security-v0.2/ontology.schema.json": "spec/extensions/security-v0.2/ontology.schema.json",
    "../spec/extensions/security-protection/package.json": "spec/extensions/security-protection/package.json",
    "../spec/extensions/security-protection/domain-resolution.schema.json": "spec/extensions/security-protection/domain-resolution.schema.json",
    "../spec/core/relationship-tablespec-projection.schema.json": "spec/core/relationship-tablespec-projection.schema.json",
    "../spec/core/relationship-sqlserver-projection.schema.json": "spec/core/relationship-sqlserver-projection.schema.json",
    "../spec/core/relationship-parquet-projection.schema.json": "spec/core/relationship-parquet-projection.schema.json",
    "../native/tablespec/sources/src/tablespec/schemas/umf.schema.json": "native/tablespec/sources/src/tablespec/schemas/umf.schema.json",
    "../native/tablespec/relationship-runtime/domain-base-types.json": "native/tablespec/relationship-runtime/domain-base-types.json",
    "../spec/core/relationship-operation.schema.json": "spec/core/relationship-operation.schema.json",
    "../spec/core/relationship-extras.schema.json": "spec/core/relationship-extras.schema.json",
    "../spec/core/postgresql-relationship-classification.schema.json": "spec/core/postgresql-relationship-classification.schema.json",
    "../spec/extensions/postgresql-relationships/package.json": "spec/extensions/postgresql-relationships/package.json",
    "../spec/core/relationship-postgresql-projection.schema.json": "spec/core/relationship-postgresql-projection.schema.json",
    "../spec/projections/postgresql-relationship-layout-result.schema.json": "spec/projections/postgresql-relationship-layout-result.schema.json",
    "../spec/core/relationship-avro-projection.schema.json": "spec/core/relationship-avro-projection.schema.json",
    "../spec/core/relationship-operation-v3.schema.json": "spec/core/relationship-operation-v3.schema.json",
    "../spec/core/dataset-value-operation.schema.json": "spec/core/dataset-value-operation.schema.json",
    "../spec/core/dataset-value-compact-operation.schema.json": "spec/core/dataset-value-compact-operation.schema.json",
    "../spec/core/relationship-metadata-selection-v2.schema.json": "spec/core/relationship-metadata-selection-v2.schema.json",
    "../spec/extensions/semantic-types/package.json": "spec/extensions/semantic-types/package.json",
    "../spec/core/semantic-types-operation.schema.json": "spec/core/semantic-types-operation.schema.json",
    "../spec/metamodel/generated": "spec/metamodel/generated",
    "../spec/extensions/domain-pack": "spec/extensions/domain-pack",
    "../spec/extensions/dataset-source": "spec/extensions/dataset-source",
    "../fixtures/metamodel/current-conformance.json": "fixtures/metamodel/current-conformance.json",
    "../fixtures/actions-binding": "fixtures/actions-binding",
    "../spec/core/key-tablespec-projection.schema.json": "spec/core/key-tablespec-projection.schema.json",
    "../spec/core/facets-tablespec-projection.schema.json": "spec/core/facets-tablespec-projection.schema.json",
    '../docs/helix/02-design/examples/saga/allocation.json': 'docs/helix/02-design/examples/saga/allocation.json',
    '../spec/extensions/actions/plan-assessment.schema.json': 'spec/extensions/actions/plan-assessment.schema.json',
    '../spec/extensions/actions/plan-capabilities.schema.json': 'spec/extensions/actions/plan-capabilities.schema.json',
    '../spec/extensions/actions/plan-inspection.schema.json': 'spec/extensions/actions/plan-inspection.schema.json',
    '../spec/extensions/actions/plan-model.schema.json': 'spec/extensions/actions/plan-model.schema.json',
    '../spec/extensions/actions/plan.schema.json': 'spec/extensions/actions/plan.schema.json',
    '../spec/extensions/delta-definition/package.json': 'spec/extensions/delta-definition/package.json',
    '../spec/extensions/iceberg-table/datatype-schema.json': 'spec/extensions/iceberg-table/datatype-schema.json',
    '../spec/extensions/iceberg-table/package.json': 'spec/extensions/iceberg-table/package.json',
    '../spec/extensions/saga': 'spec/extensions/saga',
    '../spec/extensions/workflow/workflow-1.schema.json': 'spec/extensions/workflow/workflow-1.schema.json',
    '../spec/extensions/workflow/evidence-1.schema.json': 'spec/extensions/workflow/evidence-1.schema.json',
    '../spec/extensions/smithy/assembly-result.schema.json': 'spec/extensions/smithy/assembly-result.schema.json',
    '../spec/extensions/smithy/native-assembly.schema.json': 'spec/extensions/smithy/native-assembly.schema.json',
    '../spec/extensions/smithy/native-selection.schema.json': 'spec/extensions/smithy/native-selection.schema.json',
    '../spec/extensions/smithy/native-structure.schema.json': 'spec/extensions/smithy/native-structure.schema.json',
    '../spec/extensions/smithy/package.json': 'spec/extensions/smithy/package.json',
    '../spec/extensions/smithy/selection-result.schema.json': 'spec/extensions/smithy/selection-result.schema.json',
    '../spec/extensions/spark/datatype-schema.json': 'spec/extensions/spark/datatype-schema.json',
    '../spec/extensions/spark/package.json': 'spec/extensions/spark/package.json',
    '../spec/extensions/typespec/compiler-report.schema.json': 'spec/extensions/typespec/compiler-report.schema.json',
    '../spec/extensions/typespec/json-schema-emission.schema.json': 'spec/extensions/typespec/json-schema-emission.schema.json',
    '../spec/extensions/typespec/libraries.json': 'spec/extensions/typespec/libraries.json',
    '../spec/extensions/typespec/package.json': 'spec/extensions/typespec/package.json',
    '../spec/extensions/typespec/semantic-graph.schema.json': 'spec/extensions/typespec/semantic-graph.schema.json',
    '../spec/release.json': 'spec/release.json',
}


def _write(root: Path, relative: str, data: bytes) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def _hook() -> bytes:
    return (
        "SDIST_SOURCE_FILES = "
        + repr(ROOT_FILES)
        + "\nSDIST_SOURCE_TREES = "
        + repr(ROOT_TREES)
        + "\nSDIST_EXCLUDED_DIRS = {'.git', '.venv', '__pycache__', 'node_modules', 'pkg', 'target', '.pytest_cache'}"
        + "\nSDIST_EXCLUDED_SUFFIXES = {'.a', '.dylib', '.dll', '.node', '.o', '.pyc', '.pyo', '.rmeta', '.rlib', '.so', '.wasm'}"
        + "\nACTION_RUNTIME_RESOURCES = "
        + repr(RESOURCES)
        + "\n"
    ).encode()


def _make_checkout(root: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for name in ROOT_FILES:
        files[name] = f"root:{name}\n".encode()
    files[".gitignore"] = b"node_modules/\n"
    files.update(
        {
            "Cargo.toml": b"root:Cargo.toml\n",
            "Cargo.lock": b"root:Cargo.lock\n",
            "rust-toolchain.toml": b"root:rust-toolchain.toml\n",
            ".cargo/config.toml": b"root:.cargo/config.toml\n",
        }
    )
    project = (
        '[build-system]\nrequires = ["hatchling>=1.27,<2"]\n'
        'build-backend = "hatchling.build"\n[project]\n'
        'name="umf-core"\nversion="0.11.0"\n'
        "[tool.hatch.build.targets.sdist.force-include]\n"
        + "".join(
            f'"{source}" = "{target}"\n' for source, target in FORCE_INCLUDE.items()
        )
    )
    files["python/pyproject.toml"] = project.encode()
    files["python/hatch_build.py"] = _hook()
    files["python/README.md"] = b"python project\n"
    for name in ("LICENSE.md", "LICENSE-MIT", "LICENSE-APACHE"):
        files[f"python/{name}"] = f"license:{name}\n".encode()
    files["python/src/umf/__init__.py"] = b""
    files["python/src/umf/_rust.py"] = b"native helper\n"
    files["python/src/umf/rust_rdf.py"] = b"rdf facade\n"
    files["python/src/umf/rust_dbt.py"] = b"dbt facade\n"
    files["python/src/umf/action_runtime.py"] = b"runtime\n"
    helper_rows = tuple(
        (Path(filename).stem, filename, source) for filename, source in RESOURCES
    )
    files["python/src/umf/_action_runtime_manifest.py"] = (
        f"RESOURCES = {helper_rows!r}\n".encode()
    )
    for source, target in FORCE_INCLUDE.items():
        source_path = posixpath.normpath((Path("python") / source).as_posix())
        if Path(target).suffix:
            files.setdefault(source_path, f"force:{source}\n".encode())
        else:
            marker = f"{source_path}/fixture.json"
            files.setdefault(marker, f"force:{source}\n".encode())
    files["python/src/umf/py.typed"] = b""
    manifest: dict[str, Any] = {
        "format": "umf.action-runtime-resources/1",
        "resources": {},
    }
    for filename, source in RESOURCES:
        content = f"resource:{source}\n".encode()
        files[source] = content
        manifest["resources"][Path(filename).stem] = {
            "file": filename,
            "sha256": hashlib.sha256(content).hexdigest(),
            "source": source,
        }
    files["python/src/umf/action_runtime_resource_manifest.json"] = (
        json.dumps(manifest, sort_keys=True, indent=2).encode() + b"\n"
    )
    files["fixtures/actions-binding/vector.json"] = b'{"fixture":true}\n'
    files["fixtures/metamodel/current-conformance.json"] = b'{"conformance":true}\n'
    files["spec/extensions/tables/operation.schema.json"] = b'{"operation":true}\n'
    files["spec/extensions/tables/operation-0.2.schema.json"] = b'{"operation02":true}\n'
    files["spec/metamodel/generated/core.json"] = b'{"generated":true}\n'
    files["spec/extensions/domain-pack/domain.json"] = b'{"domain":true}\n'
    files["spec/extensions/dataset-source/source.json"] = b'{"dataset":true}\n'
    files["crates/umf-core/Cargo.toml"] = b"[package]\nname='umf-core'\n"
    files["crates/umf-core/src/lib.rs"] = b"pub fn source() {}\n"
    files["crates/umf-cli/Cargo.toml"] = b"[package]\nname='umf-cli'\n"
    files["crates/umf-cli/src/main.rs"] = b"fn main() {}\n"
    files["bindings/core/python/Cargo.toml"] = b"[package]\nname='umf-core-python'\n"
    files["bindings/core/python/build.rs"] = b"fn main() {}\n"
    files["bindings/core/python/src/lib.rs"] = b"#[pymodule]\n"
    for name in ROOT_TREES:
        marker = f"{name}/source.txt"
        files.setdefault(marker, f"tree:{name}\n".encode())
    for relative, content in files.items():
        _write(root, relative, content)
    return files


def _target_map(checkout: Path, files: dict[str, bytes]) -> dict[str, bytes]:
    expected: dict[str, bytes] = {}
    for relative, content in files.items():
        if relative.startswith("python/"):
            target = relative.removeprefix("python/")
        elif (
            relative in ROOT_FILES
            or relative == ".gitignore"
            or any(
                relative == root or relative.startswith(root + "/")
                for root in ROOT_TREES
            )
            or relative.startswith(
                (
                    "spec/core/",
                    "spec/metamodel/generated/",
                    "spec/extensions/",
                    "fixtures/actions-binding/",
                    "fixtures/metamodel/",
                )
            )
        ):
            target = relative
        else:
            continue
        prior = expected.get(target)
        if prior is not None and prior != content:
            raise AssertionError(f"fixture mapping collision for {target}")
        expected[target] = content
    for source, target in FORCE_INCLUDE.items():
        source_path = posixpath.normpath((Path("python") / source).as_posix())
        if Path(target).suffix:
            expected[target] = files[source_path]
        else:
            prefix = source_path.rstrip("/") + "/"
            for relative, content in files.items():
                if relative.startswith(prefix):
                    expected[posixpath.join(target, relative[len(prefix):])] = content
    expected["PKG-INFO"] = PKG_INFO
    for filename, source in RESOURCES:
        expected[source] = files[source]
        expected[f"src/umf/action_runtime_resources/{filename}"] = files[source]
    return expected


def _make_archive(checkout: Path, files: dict[str, bytes], archive: Path) -> None:
    for relative, content in _target_map(checkout, files).items():
        _write(archive, relative, content)


def _fixture(tmp_path: Path) -> tuple[Path, Path, dict[str, bytes]]:
    checkout = tmp_path / "checkout"
    archive = tmp_path / f"umf_core-{VERSION}"
    checkout.mkdir(parents=True)
    archive.mkdir()
    files = _make_checkout(checkout)
    _make_archive(checkout, files, archive)
    return checkout, archive, files


def test_exact_source_and_archive_inventory_returns_canonical_manifest(
    tmp_path: Path,
) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    result = sdist.verify_sdist_inputs(
        archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
    )
    assert result["schema"] == "umf.python-sdist-build-inputs/1"
    assert result["file_count"] == len(result["files"])
    assert (
        result["files"]["crates/umf-core/src/lib.rs"]
        == hashlib.sha256(b"pub fn source() {}\n").hexdigest()
    )
    assert result["files"]["spec/core/evolution-operation.schema.json"] == (
        hashlib.sha256(b"root:spec/core/evolution-operation.schema.json\n").hexdigest()
    )
    assert result["files"]["PKG-INFO"] == hashlib.sha256(PKG_INFO).hexdigest()
    canonical = json.dumps(
        result["files"], sort_keys=True, separators=(",", ":")
    ).encode()
    assert result["sha256"] == hashlib.sha256(canonical).hexdigest()


def test_current_sdist_build_hook_includes_pack_tools_wasm_tree() -> None:
    repository = Path(__file__).resolve().parents[2]
    hook_values = sdist._literal_assignments(
        repository / "python/hatch_build.py", {"SDIST_SOURCE_TREES"}
    )
    assert set(hook_values["SDIST_SOURCE_TREES"]) == sdist._EXPECTED_ROOT_TREES
    assert "bindings/pack-tools/wasm" in hook_values["SDIST_SOURCE_TREES"]
    assert (repository / "bindings/pack-tools/wasm/Cargo.toml").is_file()


def test_current_sdist_build_hook_declares_no_duplicate_source_files() -> None:
    repository = Path(__file__).resolve().parents[2]
    hook_values = sdist._literal_assignments(
        repository / "python/hatch_build.py", {"SDIST_SOURCE_FILES"}
    )
    declared = hook_values["SDIST_SOURCE_FILES"]
    duplicates = sorted({name for name in declared if list(declared).count(name) > 1})
    assert not duplicates, f"SDIST_SOURCE_FILES declares duplicate entries: {duplicates}"


def test_sdist_build_hook_rejects_unreviewed_tree_before_walking(
    tmp_path: Path,
) -> None:
    repository = Path(__file__).resolve().parents[2]
    names = {
        "SDIST_SOURCE_FILES",
        "SDIST_SOURCE_TREES",
        "SDIST_EXCLUDED_DIRS",
        "SDIST_EXCLUDED_SUFFIXES",
        "ACTION_RUNTIME_RESOURCES",
    }
    values = sdist._literal_assignments(repository / "python/hatch_build.py", names)
    values["SDIST_SOURCE_TREES"] = (
        *values["SDIST_SOURCE_TREES"],
        "unreviewed/wasm",
    )
    python_root = tmp_path / "python"
    python_root.mkdir()
    hook = python_root / "hatch_build.py"
    hook.write_text(
        "\n".join(f"{name} = {values[name]!r}" for name in sorted(names)) + "\n",
        encoding="utf-8",
    )

    with pytest.raises(sdist.SdistInputError, match="build-hook-closure-differs"):
        sdist._source_inventory(tmp_path)


def test_nested_python_distribution_outputs_are_excluded(tmp_path: Path) -> None:
    checkout, _archive, _files = _fixture(tmp_path)
    before = sdist._source_inventory(checkout)
    _write(
        checkout,
        "python/umf_codegen/dist/umf_codegen-0.2.0.tar.gz",
        b"generated package distribution\n",
    )
    after = sdist._source_inventory(checkout)
    assert after == before


def test_action_runtime_helper_map_must_match_build_declarations(
    tmp_path: Path,
) -> None:
    checkout, _archive, _files = _fixture(tmp_path)
    helper = checkout / "python/src/umf/_action_runtime_manifest.py"
    helper.write_text("RESOURCES = ()\n", encoding="utf-8")

    with pytest.raises(
        sdist.SdistInputError, match="action-resource-helper-map-differs"
    ):
        sdist._source_inventory(checkout)


def test_rust_include_authorities_are_in_sdist_closure() -> None:
    """Ensure production Rust spec assets exist and enter the archive hook closure."""
    repository = Path(__file__).resolve().parents[2]
    source_files = set(ROOT_FILES)
    source_trees = tuple(repository / name for name in ROOT_TREES)
    include_pattern = re.compile(r'include_(?:str|bytes)!\s*\(\s*"([^"]+)"')
    separately_forced = {source for _name, source in RESOURCES}
    # The sdist also force-includes these through pyproject.toml.
    separately_forced.update(
        tomllib.loads((repository / "python/pyproject.toml").read_text())["tool"]["hatch"]["build"][
            "targets"
        ]["sdist"]["force-include"].values()
    )
    separately_forced.add("spec/extensions/tables/operation.schema.json")
    separately_forced.add("spec/extensions/tables/operation-0.2.schema.json")
    separately_forced_directories = (
        "spec/metamodel/generated/",
        "spec/extensions/domain-pack/",
        "spec/extensions/dataset-source/",
    )
    missing: list[str] = []
    for tree in source_trees:
        for rust_source in tree.rglob("*.rs"):
            if any(
                component in {"tests", "examples", "benches"}
                for component in rust_source.relative_to(repository).parts
            ):
                continue
            text = rust_source.read_text(encoding="utf-8")
            for include in include_pattern.findall(text):
                authority = (rust_source.parent / include).resolve()
                if not authority.is_file():
                    missing.append(f"{rust_source.relative_to(repository)} -> missing {include}")
                    continue
                relative = authority.relative_to(repository).as_posix()
                if relative.startswith("spec/") and not (
                    relative in source_files
                    or relative in separately_forced
                    or relative.startswith(separately_forced_directories)
                ) and not any(
                    authority == tree.resolve() or tree.resolve() in authority.parents
                    for tree in source_trees
                ) and relative not in source_files:
                    missing.append(f"{rust_source.relative_to(repository)} -> {relative} escapes the source archive closure")
    assert not missing, "Rust include_str! authorities escape the source closure:\n" + "\n".join(missing)


@pytest.mark.parametrize(
    ("relative", "replacement"),
    [
        ("Cargo.lock", b"changed lock\n"),
        ("spec/core/evolution-operation.schema.json", b"changed evolution schema\n"),
        ("crates/umf-core/src/lib.rs", b"changed Rust\n"),
        ("hatch_build.py", b"changed hook\n"),
        ("src/umf/_action_runtime_manifest.py", b"RESOURCES = ()\n"),
    ],
)
def test_source_mutations_refuse_byte_parity_before_any_build(
    tmp_path: Path, relative: str, replacement: bytes, monkeypatch: pytest.MonkeyPatch
) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    (archive / relative).write_bytes(replacement)

    def forbidden(*_args: object, **_kwargs: object) -> None:
        pytest.fail("custody verification must not launch build or archive commands")

    monkeypatch.setattr(subprocess, "run", forbidden)
    monkeypatch.setattr(subprocess, "Popen", forbidden)
    with pytest.raises(sdist.SdistInputError):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )


def test_reverification_detects_source_drift_after_initial_manifest(
    tmp_path: Path,
) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    initial = sdist.verify_sdist_inputs(
        archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
    )
    (checkout / "crates/umf-core/src/lib.rs").write_bytes(b"changed after snapshot\n")
    with pytest.raises(sdist.SdistInputError, match="sdist-source-bytes-differ"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )
    assert (
        initial["files"]["crates/umf-core/src/lib.rs"]
        != hashlib.sha256(b"changed after snapshot\n").hexdigest()
    )


def test_missing_required_source_and_unmapped_archive_extra_refuse(
    tmp_path: Path,
) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    (archive / "bindings/core/python/src/lib.rs").unlink()
    with pytest.raises(sdist.SdistInputError, match="sdist-file-inventory-differs"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )

    checkout, archive, _files = _fixture(tmp_path / "next")
    _write(archive, "unapproved/extra.json", b"extra\n")
    with pytest.raises(sdist.SdistInputError, match="sdist-file-inventory-differs"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )


def test_archive_symlink_and_pkg_info_drift_refuse(tmp_path: Path) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    target = archive / "crates/umf-core/src/lib.rs"
    target.unlink()
    target.symlink_to("../../../../Cargo.toml")
    with pytest.raises(sdist.SdistInputError):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )

    checkout, archive, _files = _fixture(tmp_path / "next")
    (archive / "PKG-INFO").write_bytes(PKG_INFO.replace(b"0.11.0", b"0.10.2"))
    with pytest.raises(sdist.SdistInputError, match="sdist-source-bytes-differ"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )


def test_action_resource_manifest_and_package_copies_are_exact(tmp_path: Path) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    _write(archive, "src/umf/action_runtime_resources/coreSchema.json", b"tampered\n")
    with pytest.raises(sdist.SdistInputError, match="sdist-source-bytes-differ"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )
    checkout, archive, _files = _fixture(tmp_path / "next")
    _write(checkout, "python/src/umf/action_runtime_resources/extra.json", b"extra\n")
    with pytest.raises(sdist.SdistInputError):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )


def test_python_dist_output_is_excluded_without_excluding_nested_source_packages(
    tmp_path: Path,
) -> None:
    checkout, archive, _files = _fixture(tmp_path)
    output = checkout / "python/dist"
    output.mkdir(parents=True)
    (output / "umf_core-0.11.0.tar.gz").write_bytes(b"generated archive")
    (output / "umf_core-0.11.0-cp311-linux.whl").write_bytes(b"generated wheel")

    nested_build = checkout / "python/src/umf_access/build"
    nested_build.mkdir(parents=True)
    (nested_build / "__init__.py").write_bytes(b"legitimate build package\n")
    nested_dist = checkout / "python/src/umf_access/dist"
    nested_dist.mkdir(parents=True)
    (nested_dist / "manifest.py").write_bytes(b"legitimate dist package\n")
    _write(archive, "src/umf_access/build/__init__.py", b"legitimate build package\n")
    _write(archive, "src/umf_access/dist/manifest.py", b"legitimate dist package\n")

    result = sdist.verify_sdist_inputs(
        archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
    )
    assert "dist/umf_core-0.11.0.tar.gz" not in result["files"]
    assert "dist/umf_core-0.11.0-cp311-linux.whl" not in result["files"]
    assert "src/umf_access/build/__init__.py" in result["files"]
    assert "src/umf_access/dist/manifest.py" in result["files"]

    _write(archive, "dist/unapproved.whl", b"archive output must not be hidden")
    with pytest.raises(sdist.SdistInputError, match="sdist-file-inventory-differs"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )

    checkout, archive, _files = _fixture(tmp_path / "symlink")
    (checkout / "python/dist").symlink_to(tmp_path, target_is_directory=True)
    with pytest.raises(sdist.SdistInputError, match="approved-source-symlink"):
        sdist.verify_sdist_inputs(
            archive, checkout, expected_version=VERSION, expected_pkg_info=PKG_INFO
        )
