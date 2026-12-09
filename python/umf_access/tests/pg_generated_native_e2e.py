# SPDX-License-Identifier: MIT OR Apache-2.0
"""Isolated PG18 generated fixed-query execution; compiler only runs at build time."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from datetime import UTC, date, datetime
from decimal import Decimal
from pathlib import Path
from uuid import UUID

import fasteners
import psycopg
from pgserver.postgres_server import PostgresServer, get_server
from psycopg import sql
from umf_access.build.generated_native import (
    GeneratedArtifactContext,
    GeneratorBuildFacts,
    VerifiedBuildReceipt,
    finalize_generated_table_build,
    prepare_generated_table_build,
)
from umf_access.lifecycle import apply_table_migration
from umf_access_generated_executor import TargetBinding
from umf_access_generated_executor._canonical import canonical_json


def _command(*parts: object) -> str:
    import subprocess

    result = subprocess.run(
        list(map(str, parts)), text=True, capture_output=True, check=False
    )
    if result.returncode:
        raise RuntimeError(result.stdout + result.stderr)
    return result.stdout


def _deployment_source(
    *, fixed_query: bool = True, generated_v2: bool = False
) -> dict[str, object]:
    root = Path(__file__).resolve().parents[3]
    source = json.loads(
        (root / "tests/binding/fixtures/table-lifecycle-note.json").read_text()
    )
    module = source["modules"][0]
    ref = lambda element: {"module": "demo", "element": element}
    if fixed_query:
        module["elements"].extend(
            [
                {
                    "id": "query_filter",
                    "kind": "field",
                    "scalarType": "string",
                    "cardinality": "one",
                    "nullability": "absent-allowed",
                    "extensions": {},
                },
                {
                    "id": "computed_average",
                    "kind": "field",
                    "scalarType": "float",
                    "cardinality": "one",
                    "nullability": "absent-allowed",
                    "extensions": {},
                },
            ]
        )
        module["extensions"]["umf.tables"]["commands"].append(
            {
                "version": "umf.table-operation/0.1",
                "id": "analytics",
                "parameters": [{"id": "filter", "field": ref("query_filter")}],
                "body": {
                    "kind": "query",
                    "language": "weft.pg-select/0.1",
                    "sql": "SELECT AVG(LENGTH(owner))::float8 AS average FROM notes WHERE :filter IS NULL OR owner = :filter",
                    "outputs": [{"name": "average", "field": ref("computed_average")}],
                    "maxRows": 1,
                },
                "consistency": "statement",
                "replay": "none",
            },
        )
    if generated_v2:
        element_specs = (
            ("enabled", "boolean", None),
            ("attempts", "integer", None),
            ("amount", "decimal", {"precision": 8, "scale": 2}),
            ("day", "date", None),
            ("observed", "timestamp", None),
            ("guid", "uuid", None),
            ("payload", "string", None),
        )
        table = module["extensions"]["umf.tables"]["tables"][0]
        record = next(item for item in module["elements"] if item["id"] == "Note")
        native_types = {
            "enabled": {"kind": "boolean"},
            "attempts": {"kind": "int8"},
            "amount": {"kind": "numeric", "precision": 8, "scale": 2},
            "day": {"kind": "date"},
            "observed": {"kind": "timestamptz"},
            "guid": {"kind": "uuid"},
            "payload": {"kind": "text"},
        }
        for identity, scalar, facets in element_specs:
            field: dict[str, object] = {
                "id": identity,
                "kind": "field",
                "scalarType": scalar,
                "cardinality": "one",
                "nullability": "required",
                "extensions": {},
            }
            if facets is not None:
                field["facets"] = facets
            module["elements"].append(field)
            reference = {"module": "demo", "element": identity}
            record["members"].append(reference)
            table["columns"].append(
                {
                    "field": reference,
                    "name": identity,
                    "nativeType": native_types[identity],
                }
            )
        source["vocabularies"]["umf.access"] = {"version": "0.1.0"}
        module["extensions"]["umf.access"] = {
            "views": [
                {
                    "record": ref("Note"),
                    "selectedKey": {**ref("Note"), "key": "primary"},
                    "fields": [
                        {
                            "field": ref(field_id),
                            "row": {"missing": False, "null": False},
                            "create": {"missing": False, "null": False},
                            **(
                                {"temporal": "instant"}
                                if field_id == "observed"
                                else {}
                            ),
                            "mutable": False,
                            "generated": False,
                        }
                        for field_id in (
                            "id",
                            "owner",
                            "enabled",
                            "attempts",
                            "amount",
                            "day",
                            "observed",
                            "guid",
                            "payload",
                        )
                    ],
                }
            ],
            "columns": [],
            "search": [],
            "searchBindings": [],
        }
    return source


def _roles(admin, configuration, actor_role: str) -> None:
    names = (
        configuration["ownerRole"],
        configuration["personRole"],
        configuration["batchRole"],
        *configuration["groupRoles"].values(),
        actor_role,
    )
    for role in names:
        admin.execute(
            sql.SQL(
                "CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION"
            ).format(sql.Identifier(role))
        )
    admin.execute(
        sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
            sql.Identifier(configuration["personRole"]), sql.Identifier(actor_role)
        )
    )
    admin.execute(
        sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
            sql.Identifier(configuration["schema"]),
            sql.Identifier(configuration["ownerRole"]),
        )
    )


def main() -> None:
    read_algebra_v2 = os.environ.get("UMF_GENERATED_READ_ALGEBRA_V2") == "1"
    read_algebra_v4 = os.environ.get("UMF_GENERATED_READ_ALGEBRA_V4") == "1"
    read_algebra_v3 = os.environ.get("UMF_GENERATED_READ_ALGEBRA_V3") == "1"
    read_algebra = (
        read_algebra_v4
        or read_algebra_v3
        or read_algebra_v2
        or os.environ.get("UMF_GENERATED_READ_ALGEBRA") == "1"
    )

    lock_root = Path(
        tempfile.mkdtemp(prefix="umf-pgserver-runtime-", dir="/private/tmp")
    )
    PostgresServer.runtime_path = lock_root
    PostgresServer.lock_path = lock_root / ".lockfile"
    PostgresServer._lock = fasteners.InterProcessLock(PostgresServer.lock_path)

    candidate_weft_wheel = os.environ.get("UMF_GENERATED_WEFT_WHEEL")
    wheel = (
        Path(candidate_weft_wheel)
        if candidate_weft_wheel
        else Path(
            "/private/tmp/weft-generated-read-v4.63-wheels/"
            "weft_sql-0.4.63.dev1-cp39-abi3-macosx_11_0_arm64.whl"
            if read_algebra_v4
            else "/private/tmp/weft-generated-read-v3-wheels/"
            "weft_sql-0.4.60.dev1-cp39-abi3-macosx_11_0_arm64.whl"
            if read_algebra_v3
            else "/private/tmp/weft-generated-read-v2-0.4.59.dev1-wheel/"
            "weft_sql-0.4.59.dev1-cp39-abi3-macosx_11_0_arm64.whl"
            if read_algebra_v2
            else "/private/tmp/weft-generated-read-algebra-wheels/"
            "weft_sql-0.4.58.dev1-cp39-abi3-macosx_11_0_arm64.whl"
            if read_algebra
            else "/private/tmp/weft-generated-query-dev1-wheels/"
            "weft_sql-0.4.57.dev1-cp39-abi3-macosx_11_0_arm64.whl"
        )
    )
    if not wheel.is_file():
        raise RuntimeError("candidate executable Weft wheel is missing")
    wheel_root = Path(
        tempfile.mkdtemp(prefix="weft-generated-query-wheel-", dir="/private/tmp")
    )
    with zipfile.ZipFile(wheel) as archive:
        archive.extractall(wheel_root)
    sys.path.insert(0, str(wheel_root))

    import umf_codegen
    import weft

    expected_weft = os.environ.get(
        "UMF_GENERATED_WEFT_VERSION",
        "0.4.63.dev1"
        if read_algebra_v4
        else "0.4.60.dev1"
        if read_algebra_v3
        else "0.4.59.dev1"
        if read_algebra_v2
        else "0.4.58.dev1"
        if read_algebra
        else "0.4.57.dev1",
    )
    if weft.__version__ != expected_weft or not Path(
        weft.__file__
    ).resolve().is_relative_to(wheel_root):
        raise RuntimeError("Weft candidate wheel was not selected")
    if not read_algebra and not hasattr(weft, "prepare_table_operation_module_json"):
        raise RuntimeError("candidate Weft lacks table-operation export API")

    output = Path(
        tempfile.mkdtemp(prefix="umf-pg18-generated-native-", dir="/private/tmp")
    )
    data = output / "pgdata"
    server = get_server(data, cleanup_mode="stop")
    try:
        uri = server.get_uri()
        source = _deployment_source(
            fixed_query=not read_algebra,
            generated_v2=read_algebra_v2 or read_algebra_v3 or read_algebra_v4,
        )
        source_text = json.dumps(source, ensure_ascii=False, separators=(",", ":"))
        source_capture = os.environ.get("UMF_GENERATED_SOURCE_CAPTURE_DIR")
        if source_capture:
            capture_dir = Path(source_capture)
            capture_dir.mkdir(parents=True, exist_ok=True)
            (capture_dir / "source.json").write_text(source_text)
        configuration = {
            "module": "demo",
            "schema": "generated_fixture_schema",
            "ownerRole": "generated_fixture_owner",
            "personRole": "generated_fixture_person",
            "batchRole": "generated_fixture_batch",
            "groupRoles": {},
        }
        deployment = umf_codegen.compile_table_deployment(
            source_text, configuration=configuration
        )
        if deployment["status"] != "compiled":
            raise AssertionError(
                f"table deployment refused: {deployment.get('issues')}"
            )
        bundle = deployment["bundle"]
        migration = umf_codegen.compile_table_migration(
            migration_id="generated-fixture-001",
            predecessor=None,
            previous_bundle=None,
            next_bundle=bundle,
        )
        if migration["status"] != "compiled":
            raise AssertionError(f"table migration refused: {migration.get('issues')}")
        plan = migration["plan"]
        source_columns = [
            {"logical": "id", "native": "id", "carrier": "string", "nullable": False},
            {
                "logical": "owner",
                "native": "owner",
                "carrier": "string",
                "nullable": False,
            },
        ]
        if read_algebra_v2 or read_algebra_v3 or read_algebra_v4:
            source_columns.extend(
                [
                    {
                        "logical": "enabled",
                        "native": "enabled",
                        "carrier": "boolean",
                        "nullable": False,
                    },
                    {
                        "logical": "attempts",
                        "native": "attempts",
                        "carrier": "integer",
                        "nullable": False,
                    },
                    {
                        "logical": "amount",
                        "native": "amount",
                        "carrier": "decimal",
                        "nullable": False,
                    },
                    {
                        "logical": "day",
                        "native": "day",
                        "carrier": "date",
                        "nullable": False,
                    },
                    {
                        "logical": "observed",
                        "native": "observed",
                        "carrier": "timestamp",
                        "nullable": False,
                    },
                    {
                        "logical": "guid",
                        "native": "guid",
                        "carrier": "uuid",
                        "nullable": False,
                    },
                    {
                        "logical": "payload",
                        "native": "payload",
                        "carrier": "string",
                        "nullable": False,
                    },
                ]
            )
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": configuration["schema"],
            "tables": [
                {
                    "logical": ["demo", "Note"],
                    "native": "notes",
                    "columns": source_columns,
                    "key": ["id"],
                }
            ],
            "relationships": [],
            "modelJson": source_text,
            "modelSha256": bundle["sourceDigest"],
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": bundle["configurationDigest"],
                "deploymentDigest": bundle["bundleDigest"],
            },
        }
        target = TargetBinding(
            "postgresql18",
            "pg18/1",
            "18",
            hashlib.sha256(canonical_json(binding)).hexdigest(),
        )
        sdk_output = os.environ.get("UMF_GENERATED_SDK_OUTPUT")
        sdk_report = None
        if sdk_output:
            from emitted_sdk_helper import emit_sdk

            sdk_report = emit_sdk(
                source_text=source_text,
                configuration=configuration,
                binding=binding,
                target_id=target.id,
                output=Path(sdk_output),
                package=os.environ.get(
                    "UMF_GENERATED_SDK_PACKAGE", "generated_fixture"
                ),
            )
        if source_capture:
            (capture_dir / "binding.json").write_bytes(canonical_json(binding))
            (capture_dir / "target.json").write_bytes(
                canonical_json(
                    {
                        "id": target.id,
                        "profile": target.profile,
                        "version": target.version,
                        "bindingDigest": target.binding_digest,
                    }
                )
            )
        with psycopg.connect(uri, autocommit=True) as admin:
            postgres_version = admin.info.server_version
            if postgres_version // 10000 != 18:
                raise AssertionError("the generated fixture requires PostgreSQL 18")
            _roles(admin, configuration, "generated_fixture_actor")
            with admin.transaction():
                admin.execute(
                    sql.SQL("SET LOCAL ROLE {}").format(
                        sql.Identifier(configuration["ownerRole"])
                    )
                )
                admin.execute("SET LOCAL search_path=pg_catalog")
                installed = apply_table_migration(
                    admin,
                    plan,
                    approved_digest=plan["digest"],
                    expected_head=None,
                    person_roles=("generated_fixture_actor",),
                )
            if read_algebra_v2 or read_algebra_v3 or read_algebra_v4:
                admin.execute(
                    sql.SQL(
                        "INSERT INTO {}.notes (id, owner, enabled, attempts, amount, day, observed, guid, payload) "
                        "VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s)"
                    ).format(sql.Identifier(configuration["schema"])),
                    (
                        "fixture-note-1",
                        "generated_fixture_actor",
                        True,
                        7,
                        Decimal("12.34"),
                        date(2024, 1, 2),
                        datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=UTC),
                        UUID("b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"),
                        'control\\quote"line\nend\t',
                    ),
                )
                if read_algebra_v3 or read_algebra_v4:
                    overflow_rows = [
                        (
                            f"overflow-{index:04d}",
                            "generated_fixture_actor",
                            True,
                            7,
                            Decimal("12.34"),
                            date(2024, 1, 2),
                            datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=UTC),
                            UUID("b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"),
                            "bulk-row",
                        )
                        for index in range(1000 if read_algebra_v3 else 0)
                    ]
                    oversized = (
                        "fixture-note-oversize",
                        "generated_fixture_actor",
                        True,
                        7,
                        Decimal("12.34"),
                        date(2024, 1, 2),
                        datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=UTC),
                        UUID("b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"),
                        '\\"\n\t' * 1_100_000,
                    )
                    insert_sql = sql.SQL(
                        "INSERT INTO {}.notes (id, owner, enabled, attempts, amount, day, observed, guid, payload) "
                        "VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s)"
                    ).format(sql.Identifier(configuration["schema"]))
                    with admin.cursor() as cursor:
                        cursor.executemany(insert_sql, overflow_rows + [oversized])
            else:
                admin.execute(
                    sql.SQL("INSERT INTO {}.notes (id, owner) VALUES (%s, %s)").format(
                        sql.Identifier(configuration["schema"])
                    ),
                    ("fixture-note-1", "generated_fixture_actor"),
                )
        generated_context = GeneratedArtifactContext(
            "generated-fixture-artifact-1",
            GeneratorBuildFacts(
                "umf-core",
                "0.10.0",
                hashlib.sha256(Path(umf_codegen.__file__).read_bytes()).hexdigest(),
                "weft-sql",
                weft.__version__,
                hashlib.sha256(Path(weft.__file__).read_bytes()).hexdigest(),
            ),
            target,
        )
        unsigned = prepare_generated_table_build(bundle, binding, generated_context)
        export_paths = dict(unsigned.files)
        if read_algebra_v4:
            exported = json.loads(export_paths["algebra/read.json"])
            if exported["readiness"] != "weft.generated-read-executable/4":
                raise AssertionError(
                    "Weft has not issued the request-snapshot v4 profile"
                )
        elif read_algebra_v3:
            exported = json.loads(export_paths["algebra/read.json"])
            if exported["readiness"] != "weft.generated-read-executable/3":
                raise AssertionError(
                    "Weft has not issued the guarded v3 algebra profile"
                )
        elif read_algebra_v2:
            exported = json.loads(export_paths["algebra/read.json"])
            if exported["readiness"] != "weft.generated-read-executable/2":
                raise AssertionError(
                    "Weft has not issued the G3 executable algebra profile"
                )
        elif read_algebra:
            exported = json.loads(export_paths["algebra/read.json"])
            if exported["readiness"] != "weft.generated-read-executable/1":
                raise AssertionError(
                    "Weft has not issued the executable algebra profile"
                )
        else:
            export_name = next(
                path for path in export_paths if path.startswith("programs/")
            )
            exported = json.loads(export_paths[export_name])
            if exported["readiness"] != "weft.fixed-query-executable/1":
                raise AssertionError("Weft has not issued the executable profile")
            if exported["program"]["dbapiParameterOrder"] != ["filter", "filter"]:
                raise AssertionError(
                    "Rust Weft did not preserve repeated query parameters"
                )
        receipt = VerifiedBuildReceipt(
            "a" * 64,
            "isolated-local-fixture",
            "pg18-e2e-1",
            unsigned.payload_digest,
            unsigned.inventory,
        )
        final = finalize_generated_table_build(unsigned, receipt)
        package = output / "artifact"
        package.mkdir()
        (package / "manifest.json").write_bytes(final.manifest_json)
        (package / "receipt.json").write_text(
            json.dumps({"payloadDigest": unsigned.payload_digest})
        )
        for path, content in final.files:
            destination = package / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(content)
        manifest_value = json.loads(final.manifest_json)
        (package / "trusted-artifact.json").write_text(
            json.dumps(
                {
                    "artifactId": manifest_value["artifactId"],
                    "artifactDigest": manifest_value["artifactDigest"],
                    "receiptDigest": receipt.receipt_digest,
                    "sourceDigest": manifest_value["source"]["sha256"],
                    "targetBindingDigest": target.binding_digest,
                    "inventory": [list(item) for item in unsigned.inventory],
                    "issuer": receipt.issuer,
                    "buildId": receipt.build_id,
                }
            )
        )
        install_path = output / "installed"
        install_path.mkdir()
        (install_path / "installation-reference.json").write_text(
            json.dumps(installed["installationReference"])
        )
        runtime_python = os.environ.get("UMF_GENERATED_RUNTIME_PYTHON", sys.executable)
        child_env = dict(os.environ)
        if read_algebra_v2 or read_algebra_v3:
            child_env["UMF_GENERATED_READ_ALGEBRA_V2"] = "1"
        if read_algebra_v3:
            child_env["UMF_GENERATED_READ_ALGEBRA_V3"] = "1"
        if read_algebra_v4:
            child_env["UMF_GENERATED_READ_ALGEBRA_V4"] = "1"
        if sdk_output:
            child_env["UMF_GENERATED_SDK_ROOT"] = sdk_output
            child_env["UMF_GENERATED_SDK_PACKAGE"] = os.environ.get(
                "UMF_GENERATED_SDK_PACKAGE", "generated_fixture"
            )
        elif read_algebra:
            child_env["UMF_GENERATED_READ_ALGEBRA"] = "1"
        if "UMF_GENERATED_RUNTIME_PYTHON" in os.environ:
            child_env.pop("PYTHONPATH", None)
            runtime_python_path = os.environ.get("UMF_GENERATED_RUNTIME_PYTHONPATH")
            if runtime_python_path:
                child_env["PYTHONPATH"] = runtime_python_path
            child_env["UMF_GENERATED_REQUIRE_COMPILER_ABSENT"] = "1"
        worker = Path(__file__).with_name("pg_generated_native_runtime_worker.py")
        child = subprocess.run(
            [runtime_python, str(worker), str(package), str(install_path), uri],
            text=True,
            capture_output=True,
            check=False,
            env=child_env,
        )
        if child.returncode:
            raise RuntimeError(child.stdout + child.stderr)
        runtime_result = json.loads(child.stdout)
        report = {
            "evidenceVersion": "umf.generated-key-batch-pg18-evidence/1",
            "status": "pass",
            "profile": "weft.generated-read-algebra/4"
            if read_algebra_v4
            else None,
            "postgresVersion": postgres_version,
            "weftVersion": weft.__version__,
            "readiness": exported["readiness"],
            "operation": "generated-read-algebra-v4-request-snapshot"
            if read_algebra_v4
            else "generated-read-algebra-v3"
            if read_algebra_v3
            else "generated-read-algebra-v2"
            if read_algebra_v2
            else "generated-read-algebra"
            if read_algebra
            else "analytics",
            "sourceDigest": bundle["sourceDigest"],
            "result": runtime_result["result"],
            "typedRows": runtime_result.get("typedRows"),
            "selectedRows": runtime_result.get("selectedRows"),
            "guardChecks": runtime_result.get("guardChecks"),
            "compilerImportsBlocked": runtime_result["compilerImportsBlocked"],
            "runtime": runtime_result["runtime"],
            "executor": runtime_result["executor"],
            "separateRuntimeProcess": True,
            "battenHostUsed": runtime_result["battenHostUsed"],
            "readAlgebra": read_algebra,
            "readAlgebraV2": read_algebra_v2,
            "readAlgebraV3": read_algebra_v3,
            "readAlgebraV4": read_algebra_v4,
            "requestLeaseCounts": runtime_result.get("requestLeaseCounts"),
            "getManyNegativeCases": runtime_result.get("getManyNegativeCases"),
            "artifactPath": str(package),
            "installationReferencePath": str(
                install_path / "installation-reference.json"
            ),
            "targetBindingDigest": target.binding_digest,
            "runtimePython": runtime_python,
            "emittedSdk": sdk_report,
            "auditEvents": runtime_result["auditEvents"],
            "ownedServerCleanup": "complete",
            "weftWheel": str(wheel),
            "weftWheelSha256": hashlib.sha256(wheel.read_bytes()).hexdigest(),
            "limits": [
                "Local PostgreSQL 18.6 and Psycopg 3.3.6 fixture only.",
                "The local build receipt is synthetic and does not qualify an external receipt issuer.",
                "The native batch case uses a single text primary-Key component and selects two text fields.",
                "It covers duplicate keys, an absent key, a committed update after RR snapshot capture, an oversized server-guard refusal with zero streamed rows, and role revocation between data read and fresh guard.",
                "Cancellation/drain uses a controlled native-cursor barrier before statement dispatch; it verifies owner cancellation drains one active and one queued call and releases both leases.",
                "The runtime child imports the exact dev14/a6 wheel contents extracted into an isolated Python 3.11 environment; these wheels were not installed into site-packages, and compiler imports remain blocked.",
                "The test uses the UMF native API directly; Batten-host request integration is a separate qualification.",
            ]
            if read_algebra_v4
            else [],
        }
        for env_name, report_key in (
            ("UMF_GENERATED_RUNTIME_WHEEL", "runtimeWheelSha256"),
            ("UMF_GENERATED_EXECUTOR_WHEEL", "executorWheelSha256"),
        ):
            wheel_path = os.environ.get(env_name)
            if wheel_path:
                report[report_key.removesuffix("Sha256") + "Path"] = wheel_path
                report[report_key] = hashlib.sha256(
                    Path(wheel_path).read_bytes()
                ).hexdigest()
        report["command"] = (
            "UMF_GENERATED_READ_ALGEBRA_V4=1 "
            + "UMF_GENERATED_WEFT_WHEEL="
            + str(wheel)
            + " UMF_GENERATED_RUNTIME_PYTHON="
            + runtime_python
            + " "
            + sys.executable
            + " "
            + str(Path(__file__).resolve())
            if read_algebra_v4
            else None
        )
        report_json = json.dumps(report, sort_keys=True)
        evidence_path = os.environ.get("UMF_GENERATED_EVIDENCE_PATH")
        if evidence_path:
            destination = Path(evidence_path)
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text(report_json + "\n")
        print(report_json)
    finally:
        server.cleanup()


if __name__ == "__main__":
    main()
