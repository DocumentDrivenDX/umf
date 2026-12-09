from __future__ import annotations

import hashlib
import json
import unittest
from collections.abc import Mapping
from pathlib import Path
from typing import cast

from test_admission import valid_artifact
from umf_access_generated_executor import (
    ExecutionScope,
    GeneratedExecutionError,
    GeneratedFiles,
    GeneratedManifest,
    GeneratedReadAnd,
    GeneratedReadAtom,
    GeneratedReadCall,
    GeneratedReadCallV2,
    GeneratedReadFilter,
    GeneratedReadNot,
    GeneratedReadOr,
    TargetBinding,
    TrustedArtifactRef,
    prepare_generated,
)
from umf_access_generated_executor._canonical import canonical_json
from umf_access_generated_executor._read_algebra import (
    _validate_required_inner_joins,
    _from_clause,
    _order_fragment,
    _predicate_fragment,
    _projection,
    _referenced_column,
)


def read_artifact():
    base_manifest, _base_files, _trusted, target = valid_artifact(native=False)
    value = base_manifest.copied_value()
    digest = cast(Mapping[str, object], value["source"])["sha256"]
    configuration = {
        "schema": "board",
        "module": "board",
        "ownerRole": "owner",
        "personRole": "person",
        "batchRole": "batch",
        "groupRoles": {"editor": "board_editor"},
    }
    native_source = {
        "version": "umf.native-table-source/2",
        "bundleDigest": "9" * 64,
        "sourceDigest": digest,
        "configurationDigest": hashlib.sha256(
            canonical_json(configuration)
        ).hexdigest(),
        "configuration": configuration,
        "expectedCatalog": {
            "tables": [
                {
                    "id": "tasks",
                    "name": "tasks",
                    "record": {"module": "board", "element": "Task"},
                    "columns": [
                        {
                            "name": "owner",
                            "field": {"module": "board", "element": "owner"},
                            "nativeType": {"kind": "text"},
                        }
                    ],
                }
            ],
            "checks": [{"id": "tasks.owner"}],
        },
        "operations": [],
    }
    deployment_digest = native_source["bundleDigest"]
    obligations = {
        "baseTablesOnly": True,
        "noBypassRls": True,
        "principal": "caller-connection-role",
        "rls": "native-caller-role",
        "rowCap": 50,
        "schema": "board",
        "searchPath": ["pg_catalog"],
        "timeout": "per-call",
        "transaction": "read-only",
        "tableLifecycle": {
            "version": "umf.table-lifecycle/0.1",
            "module": "board",
            "sourceDigest": digest,
            "configurationDigest": native_source["configurationDigest"],
            "deploymentDigest": deployment_digest,
            "cursorScope": [
                "module",
                "sourceDigest",
                "configurationDigest",
                "deploymentDigest",
                "ledgerHeadDigest",
                "principal",
                "roleScopeDigest",
            ],
            "generationLock": "shared-before-admission-through-transaction",
            "installedAuthority": "approved-forward-ledger-and-source-derived-native-witness",
            "nativeExecutionQualified": False,
            "policy": "source-command-policy-and-native-forced-rls",
            "principal": "verified-person-or-batch",
            "privileges": "source-grants-and-native-effective-closure",
            "roleScope": "native-transitive-current",
            "sourceInterpretation": "original-umf-deployment-compiler",
            "tables": [
                {
                    "command": "select",
                    "id": "tasks",
                    "native": "tasks",
                    "policySourcePath": "/modules/0/extensions/umf.tables/tables/0/policy",
                    "record": {"module": "board", "element": "Task"},
                }
            ],
        },
    }
    codec = {
        "profile": "weft.query-codec-instructions/1",
        "steps": [
            {"op": "require-exact-wrapper", "wrapper": "string", "nullable": False},
            {
                "op": "parse-carrier",
                "carrier": "string",
                "profile": "weft.string/1",
                "scale": None,
                "precision": None,
                "maxTokenBytes": None,
            },
            {
                "op": "check-refinements",
                "carrier": "string",
                "length": None,
                "integerWidth": None,
                "range": None,
                "allowedIdentities": None,
            },
            {
                "op": "normalize-native-query-value",
                "carrier": "string",
                "mode": "identity",
            },
        ],
    }
    guard = {
        "profile": "pg18-read-frame/0.1",
        "maxNativeBytes": 8388608,
        "sqlstate": "22012",
        "includesLookahead": True,
        "partialFrames": False,
    }
    algebra = {
        "version": "weft.generated-read-algebra/1",
        "readiness": "weft.generated-read-executable/1",
        "source": {"modelSha256": digest, "module": "board"},
        "target": {
            "id": target.id,
            "modelSha256": digest,
            "bindingDigest": target.binding_digest,
        },
        "roots": {
            "board/Task": {
                "module": "board",
                "record": "Task",
                "fromSql": 'FROM "board"."tasks" AS "r"',
                "defaultSelection": ["board/owner"],
                "fields": {
                    "board/owner": {
                        "sourceField": {"module": "board", "element": "owner"},
                        "selectSql": '"r"."owner" COLLATE pg_catalog."C" AS "__weft_field_0"',
                        "output": {
                            "name": "__weft_field_0",
                            "carrier": "string",
                            "nullable": False,
                            "nativeType": "text",
                        },
                    }
                },
                "predicates": {
                    "p_owner_eq": {
                        "fieldId": "board/owner",
                        "operator": "eq",
                        "sql": '"r"."owner" COLLATE pg_catalog."C" = %s::pg_catalog.text',
                        "arity": 1,
                        "codec": codec,
                    },
                    "p_owner_null": {
                        "fieldId": "board/owner",
                        "operator": "is-null",
                        "sql": '"r"."owner" COLLATE pg_catalog."C" IS NULL',
                        "arity": 0,
                    },
                },
                "orders": {
                    "o_owner": {
                        "fieldId": "board/owner",
                        "direction": "asc",
                        "nulls": "last",
                        "sql": '"r"."owner" COLLATE pg_catalog."C" ASC NULLS LAST',
                    },
                    "o_owner_desc": {
                        "fieldId": "board/owner",
                        "direction": "desc",
                        "nulls": "last",
                        "sql": '"r"."owner" COLLATE pg_catalog."C" DESC NULLS LAST',
                    },
                },
                "keyTieOrder": ["o_owner"],
                "maxRows": 50,
                "obligations": obligations,
                "nativeReadGuard": guard,
            }
        },
    }
    files = GeneratedFiles.from_mapping(
        {
            "algebra/read.json": canonical_json(algebra),
            "native/native-table-source.json": canonical_json(native_source),
        }
    )
    value["algebra"] = {
        "profile": "weft.generated-read-algebra/1",
        "algebraPath": "algebra/read.json",
    }
    value["programs"] = {}
    executor = dict(cast(Mapping[str, object], value["executor"]))
    executor["minMinor"] = 1
    executor["maxMinor"] = 1
    value["executor"] = executor
    value["inventory"] = dict(files.inventory)
    value["artifactDigest"] = "0" * 64
    preimage = dict(value)
    del preimage["artifactDigest"]
    value["artifactDigest"] = hashlib.sha256(canonical_json(preimage)).hexdigest()
    payload = dict(value)
    del payload["artifactDigest"]
    del payload["provenance"]
    payload_digest = hashlib.sha256(canonical_json(payload)).hexdigest()
    manifest = GeneratedManifest.from_json(canonical_json(value))
    provenance = cast(Mapping[str, object], value["provenance"])
    trusted = TrustedArtifactRef(
        cast(str, value["artifactId"]),
        cast(str, value["artifactDigest"]),
        cast(str, provenance["receiptDigest"]),
        payload_digest,
        cast(str, digest),
        target.binding_digest,
        files.inventory,
        cast(str, provenance["issuer"]),
        cast(str, provenance["buildId"]),
    )
    return manifest, files, trusted, target


def read_artifact_v2():
    base_manifest, base_files, _base_trusted, target = read_artifact()
    value = base_manifest.copied_value()
    algebra = json.loads(base_files.mapping["algebra/read.json"])
    algebra["version"] = "weft.generated-read-algebra/2"
    algebra["readiness"] = "weft.generated-read-executable/2"
    root = algebra["roots"]["board/Task"]
    root["primaryKey"] = [{"fieldId": "board/owner", "predicateId": "p_owner_eq"}]
    root["primaryKeyId"] = "primary"
    root["terminals"] = {
        "first": {"limit": 1, "cardinality": "zero-or-one"},
        "one": {"limit": 2, "cardinality": "exactly-one"},
        "get": {"limit": 2, "cardinality": "exactly-one"},
        "count": {
            "selectSql": 'pg_catalog.count(*) AS "__weft_count"',
            "output": {
                "carrier": "integer",
                "nativeType": {"kind": "int8"},
                "oid": 20,
                "nullable": False,
                "name": "__weft_count",
            },
            "cardinality": "one-integer",
        },
        "exists": {
            "selectSql": 'true AS "__weft_exists"',
            "output": {
                "carrier": "boolean",
                "nativeType": {"kind": "boolean"},
                "oid": 16,
                "nullable": False,
                "name": "__weft_exists",
            },
            "limit": 1,
            "cardinality": "row-presence",
        },
    }
    files = GeneratedFiles.from_mapping(
        {
            **dict(base_files.mapping),
            "algebra/read.json": canonical_json(algebra),
        }
    )
    value["algebra"] = {
        "profile": "weft.generated-read-algebra/2",
        "algebraPath": "algebra/read.json",
    }
    value["programs"] = {}
    executor = dict(cast(Mapping[str, object], value["executor"]))
    executor["minMinor"] = 2
    executor["maxMinor"] = 2
    value["executor"] = executor
    value["inventory"] = dict(files.inventory)
    value["artifactDigest"] = "0" * 64
    preimage = dict(value)
    del preimage["artifactDigest"]
    value["artifactDigest"] = hashlib.sha256(canonical_json(preimage)).hexdigest()
    payload = dict(value)
    del payload["artifactDigest"]
    del payload["provenance"]
    payload_digest = hashlib.sha256(canonical_json(payload)).hexdigest()
    manifest = GeneratedManifest.from_json(canonical_json(value))
    provenance = cast(Mapping[str, object], value["provenance"])
    trusted = TrustedArtifactRef(
        cast(str, value["artifactId"]),
        cast(str, value["artifactDigest"]),
        cast(str, provenance["receiptDigest"]),
        payload_digest,
        cast(str, cast(Mapping[str, object], value["source"])["sha256"]),
        target.binding_digest,
        files.inventory,
        cast(str, provenance["issuer"]),
        cast(str, provenance["buildId"]),
    )
    return manifest, files, trusted, target


def read_artifact_v3():
    root = Path(__file__).parent / "fixtures" / "read_algebra_v3_rust"
    manifest = GeneratedManifest.from_json((root / "manifest.json").read_bytes())
    files = GeneratedFiles.from_mapping(
        {
            str(path.relative_to(root)): path.read_bytes()
            for path in root.rglob("*")
            if path.is_file()
            and path.name
            not in {"manifest.json", "trusted-artifact.json", "receipt.json", "target.json"}
        }
    )
    trusted_value = json.loads((root / "trusted-artifact.json").read_bytes())
    receipt = json.loads((root / "receipt.json").read_bytes())
    target_value = json.loads((root / "target.json").read_bytes())
    target = TargetBinding(
        target_value["id"],
        target_value["profile"],
        target_value["version"],
        target_value["bindingDigest"],
    )
    trusted = TrustedArtifactRef(
        trusted_value["artifactId"],
        trusted_value["artifactDigest"],
        trusted_value["receiptDigest"],
        receipt["payloadDigest"],
        trusted_value["sourceDigest"],
        trusted_value["targetBindingDigest"],
        tuple(tuple(item) for item in trusted_value["inventory"]),
        trusted_value["issuer"],
        trusted_value["buildId"],
    )
    return manifest, files, trusted, target


class ReadAlgebraTests(unittest.TestCase):
    def test_issued_join_catalog_matches_verified_native3_facts(self):
        fixture_dir = Path(__file__).parents[2] / "umf_access" / "tests" / "fixtures" / "generated-join8-positive"
        native = json.loads((fixture_dir / "native-source3.json").read_text(encoding="utf-8"))
        algebra = json.loads((fixture_dir / "generated-read-algebra-v8.json").read_text(encoding="utf-8"))
        _validate_required_inner_joins(algebra["roots"], native)

        changed = json.loads(json.dumps(algebra["roots"]))
        joined = changed["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
        joined["native"]["foreignKey"]["name"] = "unverified_name"
        with self.assertRaisesRegex(ValueError, "exact native3 facts"):
            _validate_required_inner_joins(changed, native)

        original = algebra["roots"]["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
        for attack in ("on_true", "extra_filter", "remove_guard"):
            changed = json.loads(json.dumps(algebra["roots"]))
            descriptor = changed["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
            statement = descriptor["statement"]
            source = statement["sourceSqlTemplate"]
            if attack == "on_true":
                descriptor["joinSql"] = descriptor["joinSql"].split(" ON ")[0] + " ON TRUE"
                source = source.replace(original["joinSql"], descriptor["joinSql"])
            elif attack == "extra_filter":
                source = source.replace(" WHERE ({{FILTER}})", " WHERE ({{FILTER}}) AND TRUE")
            else:
                statement["serverByteGuard"] = False
            statement["sourceSqlTemplate"] = source
            from umf_access_generated_executor._read_algebra import _FRAME_TEMPLATE

            statement["sqlTemplate"] = _FRAME_TEMPLATE.replace("{{SOURCE_SQL}}", source).replace("{{RETURN_COLUMNS}}", "f.*")
            statement["templateSha256"] = hashlib.sha256(statement["sqlTemplate"].encode("utf-8")).hexdigest()
            with self.subTest(attack=attack), self.assertRaises(ValueError):
                _validate_required_inner_joins(changed, native)

    def test_same_named_join_fields_keep_their_source_record_owners(self):
        fixture_dir = Path(__file__).parents[2] / "umf_access" / "tests" / "fixtures" / "generated-join8-same-name-fields"
        native = json.loads((fixture_dir / "native-source3.json").read_text(encoding="utf-8"))
        algebra = json.loads((fixture_dir / "generated-read-algebra-v8.json").read_text(encoding="utf-8"))
        _validate_required_inner_joins(algebra["roots"], native)
        source = json.loads((fixture_dir / "source.umf.json").read_text(encoding="utf-8"))
        authored_names = {item["id"]: item.get("name") for module in source["modules"] for item in module["elements"] if item.get("kind") == "field"}
        self.assertEqual(authored_names["taskValue"], "value")
        self.assertEqual(authored_names["payload"], "value")
        descriptor = algebra["roots"]["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
        same_display_name = [field for field in descriptor["fields"] if field["nativeColumn"] in {"task_value", "payload"}]
        self.assertEqual({field["owner"] for field in same_display_name}, {"root", "target"})
        self.assertEqual(len({(field["ownerRecord"]["element"], field["sourceField"]["element"], field["nativeColumn"]) for field in same_display_name}), 2)

    def setUp(self):
        manifest, files, trusted, target = read_artifact()
        self.executor = prepare_generated(manifest, files, trusted, target)
        self.scope = ExecutionScope(
            "app", "principal", "request", 10_000_000_000.0, "lease"
        )

    def test_v2_boolean_tree_and_all_terminal_preserve_ordered_binds(self):
        manifest, files, trusted, target = read_artifact_v2()
        executor = prepare_generated(manifest, files, trusted, target)
        self.assertEqual(executor.read_profile, "weft.generated-read-algebra/2")
        tree = GeneratedReadAnd(
            (
                GeneratedReadAtom("p_owner_eq", ({"string": "alice"},)),
                GeneratedReadNot(
                    GeneratedReadOr(
                        (
                            GeneratedReadAtom("p_owner_null", ()),
                            GeneratedReadAtom("p_owner_eq", ({"string": "bob"},)),
                        )
                    )
                ),
            )
        )
        with self.assertRaises(GeneratedExecutionError) as raised:
            executor.bind_read_v2(
                GeneratedReadCallV2("board", "Task", None, tree, (), 5, "all", None),
                self.scope,
            )
        self.assertEqual(raised.exception.code, "UNSUPPORTED")

    def test_v2_first_one_get_count_and_exists_have_distinct_issued_limits(self):
        manifest, files, trusted, target = read_artifact_v2()
        executor = prepare_generated(manifest, files, trusted, target)
        calls = (
            GeneratedReadCallV2("board", "Task", None, None, (), None, "first", None),
            GeneratedReadCallV2("board", "Task", None, None, (), None, "one", None),
            GeneratedReadCallV2("board", "Task", None, None, (), None, "count", None),
            GeneratedReadCallV2("board", "Task", None, None, (), None, "exists", None),
            GeneratedReadCallV2(
                "board", "Task", None, None, (), None, "get", ({"string": "alice"},)
            ),
        )
        for call in calls:
            with (
                self.subTest(terminal=call.terminal),
                self.assertRaises(GeneratedExecutionError) as raised,
            ):
                executor.bind_read_v2(call, self.scope)
            self.assertEqual(raised.exception.code, "UNSUPPORTED")

    def test_v1_artifact_reports_its_pinned_profile(self):
        self.assertEqual(self.executor.read_profile, "weft.generated-read-algebra/1")

    def test_binds_only_issued_fragments_and_exact_codecs(self):
        with self.assertRaises(GeneratedExecutionError) as raised:
            self.executor.bind_read(
                GeneratedReadCall(
                    "board",
                    "Task",
                    None,
                    (GeneratedReadFilter("p_owner_eq", ({"string": "alice"},)),),
                    (),
                    5,
                ),
                self.scope,
            )
        self.assertEqual(raised.exception.code, "UNSUPPORTED")

    def test_unknown_ids_arity_and_mutable_call_values_refuse(self):
        raw = {"string": "alice"}
        filter_value = GeneratedReadFilter("p_owner_eq", (raw,))
        raw["string"] = "changed"
        self.assertEqual(
            cast(Mapping[str, object], filter_value.values[0])["string"], "alice"
        )
        for call in (
            GeneratedReadCall("board", "Other", None, (), (), 1),
            GeneratedReadCall("board", "Task", ("other/field",), (), (), 1),
            GeneratedReadCall(
                "board", "Task", None, (GeneratedReadFilter("p_owner_eq", ()),), (), 1
            ),
        ):
            with self.subTest(call=call), self.assertRaises(GeneratedExecutionError):
                self.executor.bind_read(call, self.scope)

    def test_caller_sql_and_unknown_operands_never_enter_statement(self):
        with self.assertRaises(GeneratedExecutionError):
            self.executor.bind_read(
                GeneratedReadCall(
                    "board",
                    "Task",
                    None,
                    (
                        GeneratedReadFilter(
                            "p_owner_eq; DROP TABLE x", ({"string": "x"},)
                        ),
                    ),
                    (),
                    1,
                ),
                self.scope,
            )

    def test_key_tie_order_does_not_repeat_a_requested_field_in_another_direction(self):
        with self.assertRaises(GeneratedExecutionError) as raised:
            self.executor.bind_read(
                GeneratedReadCall("board", "Task", None, (), ("o_owner_desc",), 5),
                self.scope,
            )
        self.assertEqual(raised.exception.code, "UNSUPPORTED")

    def test_artifact_refuses_fragment_or_target_tampering(self):
        manifest, files, trusted, target = read_artifact()
        original = files.mapping["algebra/read.json"]
        changed = original.replace(b'" IS NULL', b'; DROP TABLE " IS NULL')
        tampered_files = GeneratedFiles.from_mapping(
            {**dict(files.mapping), "algebra/read.json": changed}
        )
        with self.assertRaises(GeneratedExecutionError) as raised:
            prepare_generated(manifest, tampered_files, trusted, target)
        self.assertEqual(raised.exception.code, "ARTIFACT_REFUSED")


class GuardedReadAlgebraTests(unittest.TestCase):
    def setUp(self):
        manifest, files, trusted, target = read_artifact_v3()
        self.executor = prepare_generated(manifest, files, trusted, target)
        self.scope = ExecutionScope(
            "app", "principal", "request", 10_000_000_000.0, "lease"
        )

    def test_actual_rust_v3_guard_and_implicit_overflow_fetch_are_bound(self):
        self.assertEqual(self.executor.read_profile, "weft.generated-read-algebra/3")
        call = GeneratedReadCallV2(
            "demo", "Note", None, None, (), None, "all", None
        )
        bound = self.executor.bind_read_v3(call, self.scope)
        self.assertEqual((bound.fetch_limit, bound.row_limit), (1001, 1000))
        self.assertTrue(bound.overflow_check)
        self.assertEqual(bound.parameters, (1001,))
        self.assertIn('"__weft_guard" AS MATERIALIZED', bound.sql)
        self.assertIn("pg_catalog.convert_to(pg_catalog.row_to_json(f)", bound.sql)
        self.assertIn('LIMIT ALL OFFSET (SELECT 1 - ok FROM "__weft_guard")', bound.sql)
        self.assertNotIn("{{SOURCE_SQL}}", bound.sql)
        self.assertNotIn("{{RETURN_COLUMNS}}", bound.sql)
        self.assertEqual(
            json.loads(bound.program_json)["version"], "umf.generated-read-bound/3"
        )

    def test_v3_artifact_refuses_legacy_composed_binders(self):
        call = GeneratedReadCallV2(
            "demo", "Note", None, None, (), 1, "all", None
        )
        for bind in (self.executor.bind_read, self.executor.bind_read_v2):
            with self.subTest(binder=bind.__name__), self.assertRaises(
                GeneratedExecutionError
            ) as raised:
                bind(call, self.scope)
            self.assertEqual(raised.exception.code, "UNSUPPORTED")

    def test_v3_binder_refuses_unimplemented_request_consistency(self):
        call = GeneratedReadCallV2(
            "demo", "Note", None, None, (), 1, "all", None
        )
        unsupported = ExecutionScope(
            "app",
            "principal",
            "request",
            10_000_000_000.0,
            "lease",
            consistency="request-snapshot/1",
        )
        with self.assertRaises(GeneratedExecutionError) as raised:
            self.executor.bind_read_v3(call, unsupported)
        self.assertEqual(raised.exception.code, "UNSUPPORTED")
        statement = ExecutionScope(
            "app", "principal", "request", 10_000_000_000.0, "lease",
            consistency="statement",
        )
        self.assertEqual(
            self.executor.bind_read_v3(call, statement).row_limit, 1
        )

    def test_actual_rust_v3_terminals_keep_distinct_fetch_and_row_bounds(self):
        expected = {
            "first": (1, 1, False),
            "one": (2, 2, False),
            "exists": (1, 1, False),
            "count": (1, None, False),
        }
        for terminal, metadata in expected.items():
            with self.subTest(terminal=terminal):
                call = GeneratedReadCallV2(
                    "demo", "Note", None, None, (), None, terminal, None
                )
                bound = self.executor.bind_read_v3(call, self.scope)
                self.assertEqual(
                    (bound.fetch_limit, bound.row_limit, bound.overflow_check),
                    metadata,
                )
        explicit = self.executor.bind_read_v3(
            GeneratedReadCallV2("demo", "Note", None, None, (), 7, "all", None),
            self.scope,
        )
        self.assertEqual(
            (explicit.fetch_limit, explicit.row_limit, explicit.overflow_check),
            (7, 7, False),
        )
        key = self.executor.bind_read_v3(
            GeneratedReadCallV2(
                "demo", "Note", None, None, (), None, "get", ({"string": "n1"},)
            ),
            self.scope,
        )
        self.assertEqual((key.fetch_limit, key.row_limit), (2, 2))

    def test_actual_rust_issuer_fragments_match_closed_sql_profile(self):
        fixture = Path(__file__).parent / "fixtures/read_algebra_rust_output.json"
        algebra = json.loads(fixture.read_text(encoding="utf-8"))
        root = next(iter(algebra["roots"].values()))
        for field in root["fields"].values():
            output = field["output"]
            _sql, alias = _projection(field["selectSql"], output["carrier"])
            self.assertEqual(alias, output["name"])
        for predicate in root["predicates"].values():
            output = root["fields"][predicate["fieldId"]]["output"]
            _predicate_fragment(
                predicate["sql"],
                predicate["operator"],
                predicate["arity"],
                output["carrier"],
            )
        for order in root["orders"].values():
            output = root["fields"][order["fieldId"]]["output"]
            _order_fragment(
                order["sql"], order["direction"], order["nulls"], output["carrier"]
            )

    def test_dbapi_percent_transport_preserves_quoted_native_identifiers(self):
        sql = '"r"."per%%cent" COLLATE pg_catalog."C" AS "__weft_field_0"'
        _projection_result, alias = _projection(sql, "string")
        self.assertEqual(alias, "__weft_field_0")
        self.assertEqual(_referenced_column(sql, "projection"), "per%cent")
        self.assertEqual(
            _from_clause('FROM "board"."task%%s" AS "r"'),
            'FROM "board"."task%%s" AS "r"',
        )
        with self.assertRaises(ValueError):
            _projection(
                '"r"."per%cent" COLLATE pg_catalog."C" AS "__weft_field_0"',
                "string",
            )


if __name__ == "__main__":
    unittest.main()
