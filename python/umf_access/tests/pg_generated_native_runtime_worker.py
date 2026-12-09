# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compiler-free installed runtime child for pg_generated_native_e2e.py."""

from __future__ import annotations

import asyncio
import contextlib
import importlib
import importlib.abc
import importlib.machinery
import importlib.util
import json
import os
import sys
from contextlib import asynccontextmanager
from datetime import UTC, date, datetime
from decimal import Decimal
from pathlib import Path
from typing import ClassVar, cast
from uuid import UUID


class _NoCompilerImports(importlib.abc.MetaPathFinder):
    def find_spec(self, fullname, path=None, target=None):
        if fullname.split(".", 1)[0] in {"umf", "umf_codegen", "weft"}:
            raise RuntimeError("compiler import attempted during generated runtime")


def main() -> None:
    if os.environ.get("UMF_GENERATED_REQUIRE_COMPILER_ABSENT") == "1":
        for module in ("umf", "umf_codegen", "weft"):
            if importlib.machinery.PathFinder.find_spec(module, sys.path) is not None:
                raise RuntimeError("clean runtime contains compiler module " + module)

        runtime_spec = importlib.machinery.PathFinder.find_spec("umf_access", sys.path)
        if (
            runtime_spec is not None
            and runtime_spec.submodule_search_locations is not None
            and importlib.machinery.PathFinder.find_spec(
                "umf_access.build", runtime_spec.submodule_search_locations
            )
            is not None
        ):
            raise RuntimeError("clean runtime contains the separate build package")

    sys.meta_path.insert(0, _NoCompilerImports())

    import psycopg
    from pydantic import BaseModel
    from umf_access.dsl._nodes import FieldRef
    from umf_access.generated import (
        GeneratedClient,
        GeneratedFieldBinding,
        GeneratedNativeError,
        GeneratedNativeTableBinding,
    )
    from umf_access.generated_native_port import GeneratedNativeExecutionPort
    from umf_access.unified import AsyncSession, SessionIdentity, SessionPolicy
    from umf_access_generated_executor import (
        ExecutionScope,
        GeneratedFiles,
        GeneratedGetManyCall,
        GeneratedManifest,
        GeneratedReadCallV2,
        TargetBinding,
        TrustedArtifactRef,
        prepare_generated,
    )

    artifact_path = Path(sys.argv[1])
    install_path = Path(sys.argv[2])
    uri = sys.argv[3]
    manifest = GeneratedManifest.from_json(
        (artifact_path / "manifest.json").read_bytes()
    )
    files = GeneratedFiles.from_mapping(
        {
            str(path.relative_to(artifact_path)): path.read_bytes()
            for path in artifact_path.rglob("*")
            if path.is_file()
            and path.name
            not in {"manifest.json", "receipt.json", "trusted-artifact.json"}
        }
    )
    value = manifest.value
    receipt = json.loads((artifact_path / "receipt.json").read_text())
    trust = json.loads((artifact_path / "trusted-artifact.json").read_text())
    target_value = value["target"]
    target = TargetBinding(
        target_value["id"],
        target_value["profile"],
        target_value["version"],
        target_value["bindingDigest"],
    )
    trusted = TrustedArtifactRef(
        trust["artifactId"],
        trust["artifactDigest"],
        trust["receiptDigest"],
        receipt["payloadDigest"],
        trust["sourceDigest"],
        trust["targetBindingDigest"],
        tuple((path, digest) for path, digest in trust["inventory"]),
        trust["issuer"],
        trust["buildId"],
    )
    executor = prepare_generated(manifest, files, trusted, target)
    reference = json.loads((install_path / "installation-reference.json").read_text())

    lease_counts = {"opened": 0, "closed": 0}

    @asynccontextmanager
    async def connect(_identity):
        connection = await psycopg.AsyncConnection.connect(uri)
        lease_counts["opened"] += 1
        try:
            yield connection
        finally:
            await connection.close()
            lease_counts["closed"] += 1

    identity = SessionIdentity("person", "fixture-user")
    policy = SessionPolicy(
        {"fixture-user": "generated_fixture_actor"},
        {},
        "generated_fixture_schema",
        catalog_only=True,
    )
    session = AsyncSession(connect, policy)
    input_values = {"filter": {"string": "generated_fixture_actor"}}
    audit_events: list[str] = []
    used_batten_host = os.environ.get("UMF_GENERATED_BATTEN_HOST") == "1"

    async def invoke():
        binding = GeneratedNativeTableBinding.from_generated(
            session,
            executor.native_table,
            reference,
            executor,
            cursor_secret=b"c" * 32,
            outcome_secret=b"o" * 32,
            target=target,
        )
        read_v3 = os.environ.get("UMF_GENERATED_READ_ALGEBRA_V3") == "1"
        read_v4 = os.environ.get("UMF_GENERATED_READ_ALGEBRA_V4") == "1"
        if read_v4:
            algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
            root = algebra["roots"]["demo/Note"]
            scope = ExecutionScope(
                "generated-fixture",
                identity,
                "generated-sdk-read-v4-request-1",
                asyncio.get_running_loop().time() + 30,
                "pg18-generated-sdk-read-v4-lease-1",
                consistency="request-snapshot/1",
            )
            call = GeneratedGetManyCall(
                "demo",
                "Note",
                root["primaryKeyId"],
                (
                    ({"string": "fixture-note-1"},),
                    ({"string": "missing-note"},),
                    ({"string": "fixture-note-1"},),
                ),
                ("demo/id", "demo/owner"),
            )
            data_session = AsyncSession(connect, policy)
            admin = await psycopg.AsyncConnection.connect(uri, autocommit=True)
            try:
                async with binding.open_request(
                    identity, scope, data_session=data_session
                ) as request:
                    await admin.execute(
                        'UPDATE "generated_fixture_schema"."notes" '
                        "SET owner = %s WHERE id = %s",
                        ("snapshot_changed", "fixture-note-1"),
                    )
                    frame = await request.execute_get_many(call)
                expected_item = {
                    "key": [{"string": "fixture-note-1"}],
                    "values": [
                        {"string": "fixture-note-1"},
                        {"string": "generated_fixture_actor"},
                    ],
                }
                if (
                    frame["version"] != "umf.generated-key-batch-result/1"
                    or frame["sourceDigest"] != executor.native_table.source_digest
                    or frame["record"] != "Note"
                    or frame["keyId"] != root["primaryKeyId"]
                    or frame["items"] != [expected_item, None, expected_item]
                ):
                    raise AssertionError(
                        f"generated request snapshot batch differs: {frame}"
                    )
                if admin.info.transaction_status != 0:
                    raise AssertionError("batch admin connection did not autocommit")
                if lease_counts != {"opened": 2, "closed": 2}:
                    raise AssertionError(
                        f"request opened hidden or leaked native leases: {lease_counts}"
                    )

                oversize_call = GeneratedGetManyCall(
                    "demo",
                    "Note",
                    root["primaryKeyId"],
                    (({"string": "fixture-note-oversize"},),),
                    ("demo/payload",),
                )
                oversize_scope = ExecutionScope(
                    "generated-fixture",
                    identity,
                    "generated-sdk-get-many-oversize-1",
                    asyncio.get_running_loop().time() + 30,
                    "pg18-generated-sdk-get-many-oversize-1",
                    consistency="request-snapshot/1",
                )
                oversize_bound = executor.bind_get_many(oversize_call, oversize_scope)
                streamed_rows = []
                stream_sqlstate = None
                try:
                    async with (
                        session.open(identity, read_only=True) as native,
                        session.control_cursor(native) as cursor,
                    ):
                        async for row in cursor.stream(
                            oversize_bound.sql, oversize_bound.parameters
                        ):
                            streamed_rows.append(row)
                except psycopg.Error as error:
                    stream_sqlstate = error.sqlstate
                if stream_sqlstate != "22012" or streamed_rows:
                    raise AssertionError(
                        "getMany byte guard emitted a partial row or wrong SQLSTATE"
                    )

                before_oversize = dict(lease_counts)
                oversize_code = None
                oversize_caught_inside = None
                oversize_has_diagnostic_context = False
                try:
                    async with binding.open_request(
                        identity,
                        oversize_scope,
                        data_session=AsyncSession(connect, policy),
                    ) as request:
                        try:
                            await request.execute_get_many(oversize_call)
                        except GeneratedNativeError as error:
                            oversize_caught_inside = error.code
                except GeneratedNativeError as error:
                    oversize_code = error.code
                    oversize_has_diagnostic_context = (
                        error.__context__ is not None or error.__cause__ is not None
                    )
                if (
                    oversize_code != "LIMIT_EXCEEDED"
                    or oversize_caught_inside != "LIMIT_EXCEEDED"
                    or oversize_has_diagnostic_context
                ):
                    raise AssertionError(
                        "getMany byte guard/context exposed native detail or lost "
                        "LIMIT_EXCEEDED"
                    )
                if (
                    lease_counts["opened"] - before_oversize["opened"] != 2
                    or lease_counts["closed"] - before_oversize["closed"] != 2
                ):
                    raise AssertionError(
                        "oversized getMany failed without releasing both leases"
                    )

                role_call = GeneratedGetManyCall(
                    "demo",
                    "Note",
                    root["primaryKeyId"],
                    (({"string": "fixture-note-1"},),),
                    ("demo/id",),
                )
                role_scope = ExecutionScope(
                    "generated-fixture",
                    identity,
                    "generated-sdk-get-many-revocation-1",
                    asyncio.get_running_loop().time() + 30,
                    "pg18-generated-sdk-get-many-revocation-1",
                    consistency="request-snapshot/1",
                )
                role_data_session = AsyncSession(connect, policy)
                original_request_settings = GeneratedNativeExecutionPort.request_settings
                data_settings_checks = 0
                role_code = None
                role_frame = None
                try:
                    async with binding.open_request(
                        identity, role_scope, data_session=role_data_session
                    ) as request:
                        async def revoke_after_data_read(
                            current_session, native, current_identity, expected=None
                        ):
                            nonlocal data_settings_checks
                            result = await original_request_settings(
                                current_session, native, current_identity, expected
                            )
                            if current_session is role_data_session and expected is not None:
                                data_settings_checks += 1
                                if data_settings_checks == 2:
                                    await admin.execute(
                                        "REVOKE generated_fixture_person "
                                        "FROM generated_fixture_actor"
                                    )
                            return result

                        GeneratedNativeExecutionPort.request_settings = staticmethod(
                            revoke_after_data_read
                        )
                        try:
                            role_frame = await request.execute_get_many(role_call)
                        finally:
                            GeneratedNativeExecutionPort.request_settings = staticmethod(
                                original_request_settings
                            )
                except GeneratedNativeError as error:
                    role_code = error.code
                finally:
                    GeneratedNativeExecutionPort.request_settings = staticmethod(
                        original_request_settings
                    )
                    await admin.execute(
                        "GRANT generated_fixture_person TO generated_fixture_actor "
                        "WITH INHERIT TRUE, SET FALSE"
                    )
                if (
                    role_code != "DENIED"
                    or data_settings_checks != 2
                    or role_frame is not None
                ):
                    raise AssertionError(
                        "revoked audience role was not detected by the fresh guard "
                        f"(code={role_code!r}, data checks={data_settings_checks}, "
                        f"frame={role_frame is not None})"
                    )

                cancel_call = role_call
                cancel_scope = ExecutionScope(
                    "generated-fixture",
                    identity,
                    "generated-sdk-get-many-cancel-1",
                    asyncio.get_running_loop().time() + 30,
                    "pg18-generated-sdk-get-many-cancel-1",
                    consistency="request-snapshot/1",
                )
                cancel_bound = executor.bind_get_many(cancel_call, cancel_scope)
                ready_to_cancel = asyncio.Event()
                native_query_entered = asyncio.Event()
                release_native_query = asyncio.Event()
                cancellation_tasks: list[asyncio.Task[object]] = []
                cancel_data_session = AsyncSession(connect, policy)
                original_control_cursor = cancel_data_session.control_cursor

                class _CursorBarrier:
                    def __init__(self, cursor):
                        self._cursor = cursor

                    async def execute(self, statement, *args, **kwargs):
                        if statement == cancel_bound.sql:
                            native_query_entered.set()
                            await release_native_query.wait()
                        return await self._cursor.execute(statement, *args, **kwargs)

                    def __getattr__(self, name):
                        return getattr(self._cursor, name)

                @contextlib.asynccontextmanager
                async def instrumented_control_cursor(native):
                    async with original_control_cursor(native) as cursor:
                        yield _CursorBarrier(cursor)

                cancel_data_session.control_cursor = instrumented_control_cursor

                async def cancellation_owner() -> None:
                    async with binding.open_request(
                        identity, cancel_scope, data_session=cancel_data_session
                    ) as request:
                        first = asyncio.create_task(request.execute_get_many(cancel_call))
                        cancellation_tasks.append(cast(asyncio.Task[object], first))
                        try:
                            await asyncio.wait_for(
                                native_query_entered.wait(), timeout=8
                            )
                        except TimeoutError:
                            raise AssertionError(
                                "getMany did not reach the instrumented native cursor"
                            ) from None
                        second_started = asyncio.Event()

                        async def queued_call() -> object:
                            second_started.set()
                            return await request.execute_get_many(cancel_call)

                        second = asyncio.create_task(queued_call())
                        cancellation_tasks.append(cast(asyncio.Task[object], second))
                        await second_started.wait()
                        await asyncio.sleep(0)
                        ready_to_cancel.set()
                        await asyncio.Event().wait()

                before_cancel = dict(lease_counts)
                owner_task = asyncio.create_task(cancellation_owner())
                try:
                    try:
                        await asyncio.wait_for(ready_to_cancel.wait(), timeout=10)
                    except TimeoutError:
                        if owner_task.done() and not owner_task.cancelled():
                            failure = owner_task.exception()
                            cause = failure.__cause__ if failure is not None else None
                            raise AssertionError(
                                "cancellation request failed before starting "
                                f"({type(failure).__name__}, "
                                f"cause={type(cause).__name__}:{cause}, "
                                f"sqlstate={getattr(cause, 'sqlstate', None)!r})"
                            ) from None
                        raise
                    owner_task.cancel()
                    try:
                        await owner_task
                    except asyncio.CancelledError:
                        pass
                    else:
                        raise AssertionError(
                            "request owner cancellation was suppressed"
                        )
                finally:
                    if not owner_task.done():
                        owner_task.cancel()
                        await asyncio.gather(owner_task, return_exceptions=True)
                await asyncio.gather(*cancellation_tasks, return_exceptions=True)
                if (
                    len(cancellation_tasks) != 2
                    or any(not task.done() for task in cancellation_tasks)
                    or lease_counts["opened"] - before_cancel["opened"] != 2
                    or lease_counts["closed"] - before_cancel["closed"] != 2
                ):
                    raise AssertionError(
                        "cancellation did not drain queued calls and both leases"
                    )
            finally:
                await admin.execute(
                    'UPDATE "generated_fixture_schema"."notes" '
                    "SET owner = %s WHERE id = %s",
                    ("generated_fixture_actor", "fixture-note-1"),
                )
                await admin.close()
            return {
                "schema": binding.schema,
                "table": frame,
                "requestLeaseCounts": dict(lease_counts),
                "getManyNegativeCases": {
                    "oversizeStreamSqlstate": stream_sqlstate,
                    "oversizeStreamedRows": len(streamed_rows),
                    "oversizeCode": oversize_code,
                    "swallowedOversizeCode": oversize_caught_inside,
                    "oversizeHasDiagnosticContext": oversize_has_diagnostic_context,
                    "roleRevocationCode": role_code,
                    "roleRevocationDataChecks": data_settings_checks,
                    "cancelledAndDrainedTasks": len(cancellation_tasks),
                    "allRequestLeasesReleased": lease_counts["opened"]
                    == lease_counts["closed"],
                },
            }
        if read_v3 or os.environ.get("UMF_GENERATED_READ_ALGEBRA_V2") == "1":
            algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
            root = algebra["roots"]["demo/Note"]

            sdk_root = os.environ.get("UMF_GENERATED_SDK_ROOT")
            if sdk_root:
                sys.path.insert(0, sdk_root)
                package_name = os.environ.get(
                    "UMF_GENERATED_SDK_PACKAGE", "generated_fixture"
                )
                generated_models = importlib.import_module(
                    package_name + ".generated_models"
                )
                keys = importlib.import_module(package_name + ".keys")

                last_response: dict[str, object] | None = None

                async def host_read_v2(call):
                    nonlocal last_response
                    call = GeneratedReadCallV2.from_mapping(call)
                    scope = ExecutionScope(
                        "generated-fixture",
                        identity,
                        "generated-sdk-read-v3-e2e-1"
                        if read_v3
                        else "generated-sdk-read-v2-e2e-1",
                        asyncio.get_running_loop().time() + 30,
                        "pg18-generated-sdk-read-v3-lease-1"
                        if read_v3
                        else "pg18-generated-sdk-read-v2-lease-1",
                    )
                    response = (
                        await binding.execute_read_v3(
                            call, identity=identity, scope=scope
                        )
                        if read_v3
                        else await binding.execute_read_v2(
                            call, identity=identity, scope=scope
                        )
                    )
                    if "error" in response:
                        raise AssertionError(
                            f"emitted SDK read callback failed: {response}"
                        )
                    last_response = response
                    return response

                client = generated_models.make_generated_client(binding, host_read_v2)
                record = client.models.Note
                selection = record.objects.filter(
                    (record.c.owner == "generated_fixture_actor")
                    & (record.c.id == "fixture-note-1")
                )
                typed_rows = await client.run(selection.all())
                selected_rows = await client.run(
                    record.objects.select(record.c.owner, record.c.id)
                    .order_by(record.c.id.asc())
                    .limit(1)
                    .all()
                )
                first = await client.run(selection.first())
                one = await client.run(selection.one())
                count = await client.run(selection.count())
                exists = await client.run(selection.exists())
                keyed = await client.run(
                    record.objects.get(keys.NoteKey(id="fixture-note-1"))
                )
                expected_row = {
                    "id": "fixture-note-1",
                    "owner": "generated_fixture_actor",
                    "enabled": True,
                    "attempts": 7,
                    "amount": Decimal("12.34"),
                    "day": date(2024, 1, 2),
                    "observed": datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=UTC),
                    "guid": UUID("b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"),
                    "payload": 'control\\quote"line\nend\t',
                }
                if [row.model_dump() for row in typed_rows] != [expected_row]:
                    raise AssertionError("emitted SDK Record materialization differs")
                if (
                    first.model_dump() != expected_row
                    or one.model_dump() != expected_row
                ):
                    raise AssertionError("emitted SDK first/one terminal differs")
                if (
                    keyed.model_dump() != expected_row
                    or count != 1
                    or exists is not True
                ):
                    raise AssertionError("emitted SDK key/count/exists differs")
                if selected_rows != [("generated_fixture_actor", "fixture-note-1")]:
                    raise AssertionError("emitted SDK selected tuple differs")
                if read_v3:
                    row_overflow = await binding.execute_read_v3(
                        record.objects.filter(
                            (record.c.owner == "generated_fixture_actor")
                            & (record.c.id != "fixture-note-oversize")
                        )
                        .select(record.c.id)
                        .all()
                        .node.args[1],
                        identity=identity,
                        scope=ExecutionScope(
                            "generated-fixture",
                            identity,
                            "generated-sdk-overflow-e2e-1",
                            asyncio.get_running_loop().time() + 30,
                            "pg18-generated-sdk-overflow-lease-1",
                        ),
                    )
                    if row_overflow != {
                        "schema": executor.native_table.source_digest,
                        "error": {"code": "LIMIT_EXCEEDED"},
                    }:
                        raise AssertionError(
                            "implicit all did not refuse its lookahead row"
                        )
                    explicit = await client.run(
                        record.objects.filter(
                            (record.c.owner == "generated_fixture_actor")
                            & (record.c.id != "fixture-note-oversize")
                        )
                        .select(record.c.id)
                        .order_by(record.c.id.asc())
                        .limit(1)
                        .all()
                    )
                    if explicit != [("fixture-note-1",)]:
                        raise AssertionError(
                            "explicit all limit did not return its prefix"
                        )
                    descending = await client.run(
                        record.objects.select(record.c.id)
                        .order_by(record.c.id.desc())
                        .limit(1)
                        .all()
                    )
                    if descending != [("overflow-0999",)]:
                        raise AssertionError("issued descending order differs")
                    explicit_ten = await client.run(
                        record.objects.filter(
                            (record.c.owner == "generated_fixture_actor")
                            & (record.c.id != "fixture-note-oversize")
                        )
                        .select(record.c.id)
                        .order_by(record.c.id.asc())
                        .limit(10)
                        .all()
                    )
                    expected_prefix = [("fixture-note-1",)] + [
                        (f"overflow-{index:04d}",) for index in range(9)
                    ]
                    if explicit_ten != expected_prefix:
                        raise AssertionError("explicit all limit 10 prefix differs")
                    duplicate = await binding.execute_read_v3(
                        record.objects.filter(
                            (record.c.owner == "generated_fixture_actor")
                            & (record.c.id != "fixture-note-oversize")
                        )
                        .select(record.c.id)
                        .one()
                        .node.args[1],
                        identity=identity,
                        scope=ExecutionScope(
                            "generated-fixture",
                            identity,
                            "generated-sdk-duplicate-e2e-1",
                            asyncio.get_running_loop().time() + 30,
                            "pg18-generated-sdk-duplicate-lease-1",
                        ),
                    )
                    if duplicate.get("error") != {"code": "PRECONDITION_FAILED"}:
                        raise AssertionError("one() did not refuse duplicate rows")
                    oversized_query = (
                        record.objects.filter(record.c.id == "fixture-note-oversize")
                        .select(record.c.payload)
                        .all()
                    )
                    oversized_call = oversized_query.node.args[1]
                    oversized_scope = ExecutionScope(
                        "generated-fixture",
                        identity,
                        "generated-sdk-oversize-e2e-1",
                        asyncio.get_running_loop().time() + 30,
                        "pg18-generated-sdk-oversize-lease-1",
                    )
                    oversized = await binding.execute_read_v3(
                        oversized_call,
                        identity=identity,
                        scope=oversized_scope,
                    )
                    if oversized != {
                        "schema": executor.native_table.source_digest,
                        "error": {"code": "LIMIT_EXCEEDED"},
                    }:
                        raise AssertionError(
                            f"server byte guard did not refuse TOAST row: {oversized}"
                        )
                    oversized_bound = executor.bind_read_v3(
                        oversized_call,
                        ExecutionScope(
                            "generated-fixture",
                            identity,
                            "generated-sdk-oversize-sqlstate-e2e-1",
                            asyncio.get_running_loop().time() + 30,
                            "pg18-generated-sdk-oversize-sqlstate-lease-1",
                        ),
                    )
                    streamed_rows = []
                    byte_guard_sqlstate = None
                    async with (
                        session.open(identity, read_only=True) as native,
                        session.control_cursor(native) as cursor,
                    ):
                        await cursor.execute("SAVEPOINT generated_guard_probe")
                        try:
                            async for row in cursor.stream(
                                oversized_bound.sql,
                                oversized_bound.parameters,
                            ):
                                streamed_rows.append(row)
                        except psycopg.Error as error:
                            byte_guard_sqlstate = error.sqlstate
                            if error.sqlstate != "22012":
                                raise AssertionError(
                                    "native byte guard did not raise SQLSTATE 22012"
                                ) from None
                            await cursor.execute(
                                "ROLLBACK TO SAVEPOINT generated_guard_probe"
                            )
                            await cursor.execute(
                                "RELEASE SAVEPOINT generated_guard_probe"
                            )
                        else:
                            raise AssertionError(
                                "oversize guarded query unexpectedly returned"
                            )
                    if streamed_rows:
                        raise AssertionError("guard streamed partial native rows")
                return {
                    "schema": executor.native_table.source_digest,
                    "sdkExecution": True,
                    "table": None if last_response is None else last_response["table"],
                    "typedRows": [row.model_dump(mode="json") for row in typed_rows],
                    "selectedRows": [list(row) for row in selected_rows],
                    "first": first.model_dump(mode="json"),
                    "one": one.model_dump(mode="json"),
                    "keyed": keyed.model_dump(mode="json"),
                    "count": count,
                    "exists": exists,
                    **(
                        {
                            "guardChecks": {
                                "implicitOverflowCode": row_overflow["error"]["code"],
                                "explicitLimit10Rows": len(explicit_ten),
                                "descendingFirst": descending[0][0],
                                "duplicateOneCode": duplicate["error"]["code"],
                                "byteGuardSqlstate": byte_guard_sqlstate,
                                "byteGuardStreamedRows": len(streamed_rows),
                            }
                        }
                        if read_v3
                        else {}
                    ),
                }

            class Note(BaseModel):
                UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (
                    ("demo", "id", "id"),
                    ("demo", "owner", "owner"),
                    ("demo", "enabled", "enabled"),
                    ("demo", "attempts", "attempts"),
                    ("demo", "amount", "amount"),
                    ("demo", "day", "day"),
                    ("demo", "observed", "observed"),
                    ("demo", "guid", "guid"),
                    ("demo", "payload", "payload"),
                )

                id: str
                owner: str
                enabled: bool
                attempts: int
                amount: Decimal
                day: date
                observed: datetime
                guid: UUID
                payload: str

            class NoteKey(BaseModel):
                UMF_KEY: ClassVar[bool] = True
                KEY_IDENTITY: ClassVar[dict[str, str]] = {
                    "module": "demo",
                    "element": "Note",
                    "key": "primary",
                }
                UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (
                    ("demo", "id", "id"),
                )
                id: str

            field_bindings = []
            for field_id in root["defaultSelection"]:
                source_field = root["fields"][field_id]["sourceField"]
                ref = FieldRef(
                    root["module"],
                    root["record"],
                    source_field["element"],
                    field_module=source_field["module"],
                )
                predicates = {
                    item["operator"]: predicate_id
                    for predicate_id, item in root["predicates"].items()
                    if item["fieldId"] == field_id
                }
                orders = {
                    item["direction"]: order_id
                    for order_id, item in root["orders"].items()
                    if item["fieldId"] == field_id
                }
                field_bindings.append(
                    GeneratedFieldBinding(
                        ref,
                        source_field["element"],
                        root["fields"][field_id]["output"]["carrier"],
                        root["fields"][field_id]["output"],
                        predicates,
                        orders,
                    )
                )

            async def host_read_v2(call):
                call = GeneratedReadCallV2.from_mapping(call)
                scope = ExecutionScope(
                    "generated-fixture",
                    identity,
                    "native-read-algebra-v2-e2e-1",
                    asyncio.get_running_loop().time() + 30,
                    "pg18-read-algebra-v2-lease-1",
                )
                response = await binding.execute_read_v2(
                    call, identity=identity, scope=scope
                )
                if "error" in response:
                    raise AssertionError(
                        f"generated v2 read callback failed: {response}"
                    )
                return response

            client = GeneratedClient.from_host(binding, host_read_v2)
            record = client.model(
                "demo",
                "Note",
                Note,
                tuple(field_bindings),
                tuple(binding.field for binding in field_bindings),
                root["maxRows"],
                executor.native_table.source_digest,
                target.binding_digest,
                binding.algebra_digest,
                key_type=NoteKey,
                key_id="primary",
            )
            selection = record.objects.filter(
                (record.c.owner == "generated_fixture_actor")
                & (
                    ~(record.c.id == "does-not-match")
                    | (record.c.id == "fixture-note-1")
                )
            )
            typed_rows = await client.run(selection.all())
            selected_rows = await client.run(
                record.objects.select(record.c.owner, record.c.id).all()
            )
            first = await client.run(selection.first())
            one = await client.run(selection.one())
            count = await client.run(selection.count())
            exists = await client.run(selection.exists())
            keyed = await client.run(record.objects.get(NoteKey(id="fixture-note-1")))
            expected_row = {
                "id": "fixture-note-1",
                "owner": "generated_fixture_actor",
                "enabled": True,
                "attempts": 7,
                "amount": Decimal("12.34"),
                "day": date(2024, 1, 2),
                "observed": datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=UTC),
                "guid": UUID("b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"),
            }
            if [row.model_dump() for row in typed_rows] != [expected_row]:
                raise AssertionError("G3 all Record materialization differs")
            if first.model_dump() != expected_row or one.model_dump() != expected_row:
                raise AssertionError("G3 first/one cardinality differs")
            if keyed.model_dump() != expected_row or count != 1 or exists is not True:
                raise AssertionError("G3 get/count/exists results differ")
            if selected_rows != [("generated_fixture_actor", "fixture-note-1")]:
                raise AssertionError("G3 selected tuple result differs")
            expected_tags = [
                {"string": "fixture-note-1"},
                {"string": "generated_fixture_actor"},
                {"boolean": True},
                {"integerToken": "7"},
                {"decimalToken": "12.34"},
                {"date": "2024-01-02"},
                {"timestamp": "2024-01-02T03:04:05.123456Z"},
                {"uuid": "b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"},
            ]
            return {
                "schema": executor.native_table.source_digest,
                "table": {
                    "version": "umf.generated-read-result/2",
                    "kind": "rows",
                    "terminal": "all",
                    "sourceDigest": executor.native_table.source_digest,
                    "module": "demo",
                    "record": "Note",
                    "columns": [
                        {
                            "field": {
                                "module": item.field.field_module,
                                "element": item.field.field,
                            },
                            "output": dict(item.output),
                        }
                        for item in field_bindings
                    ],
                    "rows": [expected_tags],
                    "cursor": None,
                },
                "typedRows": [row.model_dump(mode="json") for row in typed_rows],
                "selectedRows": [list(row) for row in selected_rows],
                "first": first.model_dump(mode="json"),
                "one": one.model_dump(mode="json"),
                "keyed": keyed.model_dump(mode="json"),
                "count": count,
                "exists": exists,
            }

        if os.environ.get("UMF_GENERATED_READ_ALGEBRA") == "1":
            algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
            root = algebra["roots"]["demo/Note"]

            class Note(BaseModel):
                UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (
                    ("demo", "id", "id"),
                    ("demo", "owner", "owner"),
                )

                id: str
                owner: str

            field_bindings = []
            for field_id in root["defaultSelection"]:
                source_field = root["fields"][field_id]["sourceField"]
                ref = FieldRef(
                    root["module"],
                    root["record"],
                    source_field["element"],
                    field_module=source_field["module"],
                )
                predicates = {
                    item["operator"]: predicate_id
                    for predicate_id, item in root["predicates"].items()
                    if item["fieldId"] == field_id
                }
                orders = {
                    item["direction"]: order_id
                    for order_id, item in root["orders"].items()
                    if item["fieldId"] == field_id
                }
                field_bindings.append(
                    GeneratedFieldBinding(
                        ref,
                        source_field["element"],
                        root["fields"][field_id]["output"]["carrier"],
                        root["fields"][field_id]["output"],
                        predicates,
                        orders,
                    )
                )

            async def host_read(call):
                scope = ExecutionScope(
                    "generated-fixture",
                    identity,
                    "native-read-algebra-e2e-1",
                    asyncio.get_running_loop().time() + 30,
                    "pg18-read-algebra-lease-1",
                )
                response = await binding.execute_read(
                    call, identity=identity, scope=scope
                )
                if "error" in response:
                    raise AssertionError(f"generated read callback failed: {response}")
                return response

            client = GeneratedClient.from_host(binding, host_read)
            record = client.model(
                "demo",
                "Note",
                Note,
                tuple(field_bindings),
                tuple(binding.field for binding in field_bindings),
                root["maxRows"],
                executor.native_table.source_digest,
                target.binding_digest,
                binding.algebra_digest,
            )
            terminal = record.objects.filter(
                record.c.owner == "generated_fixture_actor"
            ).all()
            typed_rows = await client.run(terminal)
            selected = (
                record.objects.filter(record.c.owner == "generated_fixture_actor")
                .select(record.c.owner, record.c.id)
                .order_by(record.c.owner.asc())
                .limit(10)
                .all()
            )
            selected_rows = await client.run(selected)
            if [row.model_dump() for row in typed_rows] != [
                {"id": "fixture-note-1", "owner": "generated_fixture_actor"}
            ]:
                raise AssertionError("generated default Record materialization differs")
            if selected_rows != [("generated_fixture_actor", "fixture-note-1")]:
                raise AssertionError("generated selected tuple materialization differs")
            return {
                "schema": executor.native_table.source_digest,
                "table": {
                    "version": "umf.generated-read-result/1",
                    "kind": "many",
                    "sourceDigest": executor.native_table.source_digest,
                    "module": "demo",
                    "record": "Note",
                    "columns": [
                        {
                            "field": {
                                "module": item.field.field_module,
                                "element": item.field.field,
                            },
                            "output": dict(item.output),
                        }
                        for item in field_bindings
                    ],
                    "rows": [
                        [{"string": row.id}, {"string": row.owner}]
                        for row in typed_rows
                    ],
                    "cursor": None,
                },
                "typedRows": [row.model_dump() for row in typed_rows],
                "selectedRows": [list(row) for row in selected_rows],
            }
        if not used_batten_host:
            scope = ExecutionScope(
                "generated-fixture",
                identity,
                "native-e2e-1",
                asyncio.get_running_loop().time() + 30,
                "pg18-lease-1",
            )
            return await binding.execute(
                {
                    "contract": "umf.access/1",
                    "schema": executor.native_table.source_digest,
                    "kind": "table",
                    "module": "demo",
                    "operation": "analytics",
                    "call": {"kind": "single", "inputs": input_values},
                    "phase": "invoke",
                    "mutation": False,
                    "idempotency_key": None,
                },
                identity=identity,
                scope=scope,
            )

        from contextlib import asynccontextmanager

        from batten.contracts import (
            Actor,
            ArtifactRef,
            HostConfig,
            HostServices,
            Operation,
            OperationCall,
        )
        from batten.runtime import create_host
        from batten.umf_postgres.generated import GeneratedUmfExecution

        class Authority:
            async def check(self, actor, operation):
                return (
                    actor.subject == "fixture-user"
                    and actor.kind == "person"
                    and actor.delegation is None
                    and operation == "analytics"
                )

        class Audit:
            @asynccontextmanager
            async def scope(self, actor, operation, invocation):
                yield

            async def capture(self, actor, operation, invocation, status, mutation):
                audit_events.append(status)

        async def native_factory():
            return binding

        execution = GeneratedUmfExecution(native_factory, Authority())
        artifact = ArtifactRef(value["artifactId"], value["artifactDigest"])
        host = create_host(
            HostConfig(artifact, (Operation("analytics", False),), 1, 30),
            HostServices(Authority(), Audit(), execution, ownership="owned"),
        )
        async with host:
            if not await host.admit(artifact):
                raise AssertionError(
                    "generated host admission refused fixture artifact"
                )
            actor = Actor("fixture-user")
            scope = await host.open_scope(actor, "native-host-e2e-1")
            outcome = await host.invoke(
                OperationCall("analytics", input_values, actor, scope=scope)
            )
            if outcome.status != "succeeded":
                raise AssertionError(
                    f"Batten generated provider refused query: {outcome.code}"
                )
            await host.close_scope(scope)
            return {"schema": binding.schema, "table": outcome.result["table"]}

    result = asyncio.run(invoke())
    if "error" in result:
        raise AssertionError(f"generated query failed: {result['error']}")
    if os.environ.get("UMF_GENERATED_READ_ALGEBRA_V4") == "1":
        algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
        root = algebra["roots"]["demo/Note"]
        expected = {
            "version": "umf.generated-key-batch-result/1",
            "sourceDigest": executor.native_table.source_digest,
            "bindingDigest": executor.target.binding_digest,
            "module": "demo",
            "record": "Note",
            "keyId": root["primaryKeyId"],
            "fields": [
                {"module": "demo", "element": "id"},
                {"module": "demo", "element": "owner"},
            ],
            "items": [
                {
                    "key": [{"string": "fixture-note-1"}],
                    "values": [
                        {"string": "fixture-note-1"},
                        {"string": "generated_fixture_actor"},
                    ],
                },
                None,
                {
                    "key": [{"string": "fixture-note-1"}],
                    "values": [
                        {"string": "fixture-note-1"},
                        {"string": "generated_fixture_actor"},
                    ],
                },
            ],
        }
    elif os.environ.get("UMF_GENERATED_READ_ALGEBRA_V3") == "1":
        algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
        root = algebra["roots"]["demo/Note"]
        expected = {
            "version": "umf.generated-read-result/2",
            "kind": "rows",
            "terminal": "all",
            "sourceDigest": executor.native_table.source_digest,
            "module": "demo",
            "record": "Note",
            "columns": [
                {
                    "field": root["fields"][identity]["sourceField"],
                    "output": root["fields"][identity]["output"],
                }
                for identity in ("demo/id",)
            ],
            "rows": [
                [{"string": identity}]
                for identity in ["fixture-note-1"]
                + [f"overflow-{index:04d}" for index in range(9)]
            ],
            "cursor": None,
        }
    elif os.environ.get("UMF_GENERATED_READ_ALGEBRA_V2") == "1":
        algebra = json.loads((artifact_path / "algebra/read.json").read_bytes())
        root = algebra["roots"]["demo/Note"]
        expected = {
            "version": "umf.generated-read-result/2",
            "kind": "rows",
            "terminal": "all",
            "sourceDigest": executor.native_table.source_digest,
            "module": "demo",
            "record": "Note",
            "columns": [
                {
                    "field": root["fields"][identity]["sourceField"],
                    "output": root["fields"][identity]["output"],
                }
                for identity in root["defaultSelection"]
            ],
            "rows": [
                [
                    {"string": "fixture-note-1"},
                    {"string": "generated_fixture_actor"},
                    {"boolean": True},
                    {"integerToken": "7"},
                    {"decimalToken": "12.34"},
                    {"date": "2024-01-02"},
                    {"timestamp": "2024-01-02T03:04:05.123456Z"},
                    {"uuid": "b09a0e2c-0749-4fa9-ae5c-7a4ce88cc70a"},
                ]
            ],
            "cursor": None,
        }
    elif os.environ.get("UMF_GENERATED_READ_ALGEBRA") == "1":
        expected = {
            "version": "umf.generated-read-result/1",
            "kind": "many",
            "sourceDigest": executor.native_table.source_digest,
            "module": "demo",
            "record": "Note",
            "columns": [
                {
                    "field": {"module": "demo", "element": "id"},
                    "output": {
                        "carrier": "string",
                        "name": "__weft_field_0",
                        "nullable": False,
                    },
                },
                {
                    "field": {"module": "demo", "element": "owner"},
                    "output": {
                        "carrier": "string",
                        "name": "__weft_field_1",
                        "nullable": False,
                    },
                },
            ],
            "rows": [
                [{"string": "fixture-note-1"}, {"string": "generated_fixture_actor"}]
            ],
            "cursor": None,
        }
    else:
        expected = {
            "kind": "many",
            "rows": [{"computed_average": {"floatToken": "23.0"}}],
            "cursor": None,
            "version": "umf.table-read-result/0.1",
            "module": "demo",
            "operation": "analytics",
            "sourceDigest": executor.native_table.source_digest,
        }
    if result["table"] != expected:
        raise AssertionError(f"generated result differs: {result['table']!r}")
    if {"umf", "umf_codegen", "weft"}.intersection(
        name.split(".", 1)[0] for name in sys.modules
    ):
        raise AssertionError("compiler module became loaded during generated runtime")
    print(
        json.dumps(
            {
                "status": "pass",
                "runtime": str(Path(__import__("umf_access").__file__).resolve()),
                "executor": str(
                    Path(__import__("umf_access_generated_executor").__file__).resolve()
                ),
                "operation": "generated-read-algebra-v4-request-snapshot"
                if os.environ.get("UMF_GENERATED_READ_ALGEBRA_V4") == "1"
                else "generated-read-algebra-v3"
                if os.environ.get("UMF_GENERATED_READ_ALGEBRA_V3") == "1"
                else "generated-read-algebra-v2"
                if os.environ.get("UMF_GENERATED_READ_ALGEBRA_V2") == "1"
                else "generated-read-algebra"
                if os.environ.get("UMF_GENERATED_READ_ALGEBRA") == "1"
                else "analytics",
                "result": result["table"],
                "typedRows": result.get("typedRows"),
                "selectedRows": result.get("selectedRows"),
                "guardChecks": result.get("guardChecks"),
                "compilerImportsBlocked": True,
                "rustOrCompilerDistributionsImported": False,
                "battenHostUsed": used_batten_host,
                "auditEvents": audit_events,
                "requestLeaseCounts": result.get("requestLeaseCounts"),
                "getManyNegativeCases": result.get("getManyNegativeCases"),
            },
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
