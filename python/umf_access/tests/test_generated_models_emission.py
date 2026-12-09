# SPDX-License-Identifier: MIT OR Apache-2.0
"""Stage-two facades link typed Row members to Rust-issued algebra IDs."""

from __future__ import annotations

import hashlib
import json
import sys
import tempfile
import types
import unittest
from collections.abc import Mapping
from datetime import date, datetime
from pathlib import Path
from typing import ClassVar
from unittest.mock import patch
from uuid import UUID

from umf_access.build.catalog import (
    CatalogBuildError,
    _ordinary_page_is_typed,
    _generated_read_models,
    _generated_read_type,
    _type,
    compile_catalog,
)
from umf_access.dsl import FieldRef, GeneratedSource
from umf_access.types import RUNTIME_IDENTITY, StrictModel
from umf_access_generated_executor._canonical import canonical_json


class Thing:
    UMF_FIELDS = (("demo", "second", "name"), ("demo", "first", "id"))
    model_fields: ClassVar[dict[str, object]] = {
        "name": types.SimpleNamespace(annotation=str),
        "id": types.SimpleNamespace(annotation=str),
    }


Thing.c = types.SimpleNamespace(
    name=types.SimpleNamespace(
        ref=FieldRef("demo", "Thing", "second", field_module="demo")
    ),
    id=types.SimpleNamespace(
        ref=FieldRef("demo", "Thing", "first", field_module="demo")
    ),
)
Thing.UMF_SOURCE = GeneratedSource(
    "demo-document", "0.10.0", "a" * 64, "b" * 64, "umf-access-runtime/0.1"
)
Thing.objects = types.SimpleNamespace(ref=types.SimpleNamespace(key_id="primary"))


class ThingKey(StrictModel):
    UMF_KEY: ClassVar[bool] = True
    KEY_IDENTITY: ClassVar[Mapping[str, str]] = {
        "documentId": "demo-document",
        "coreVersion": "0.10.0",
        "module": "demo",
        "element": "Thing",
        "key": "primary",
    }
    UMF_SOURCE: ClassVar[GeneratedSource] = Thing.UMF_SOURCE
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "first", "id"),)
    id: str


def _algebra(request):
    binding = request["binding"]
    binding_digest = hashlib.sha256(canonical_json(binding)).hexdigest()
    source_digest = binding["modelSha256"]
    return {
        "version": "weft.generated-read-algebra/4",
        "readiness": "weft.generated-read-executable/4",
        "source": {"modelSha256": source_digest, "module": "demo"},
        "target": {
            "id": "postgresql18",
            "modelSha256": source_digest,
            "bindingDigest": binding_digest,
        },
        "roots": {
            "demo/Thing": {
                "module": "demo",
                "record": "Thing",
                "fromSql": 'FROM "demo"."things" AS "r"',
                "defaultSelection": ["demo/second", "demo/first"],
                "fields": {
                    "demo/first": {
                        "sourceField": {"module": "demo", "element": "first"},
                        "selectSql": '"r"."id" AS "__weft_field_1"',
                        "output": {"carrier": "string", "name": "id", "nullable": False},
                        "frameSelectSql": 'f."__weft_field_1"',
                    },
                    "demo/second": {
                        "sourceField": {"module": "demo", "element": "second"},
                        "selectSql": '"r"."name" AS "__weft_field_0"',
                        "output": {"carrier": "string", "name": "name", "nullable": False},
                        "frameSelectSql": 'f."__weft_field_0"',
                    },
                },
                "predicates": {
                    "p_eq_first": {
                        "fieldId": "demo/first",
                        "operator": "eq",
                        "sql": '"r"."id" = %s',
                        "arity": 1,
                        "codec": {"profile": "weft.query-codec-instructions/1", "steps": []},
                    },
                    "p_eq_second": {
                        "fieldId": "demo/second",
                        "operator": "eq",
                        "sql": '"r"."name" = %s',
                        "arity": 1,
                        "codec": {"profile": "weft.query-codec-instructions/1", "steps": []},
                    },
                    "p_null_second": {
                        "fieldId": "demo/second",
                        "operator": "is-null",
                        "sql": '"r"."name" IS NULL',
                        "arity": 0,
                    },
                },
                "orders": {
                    "o_asc_second": {
                        "fieldId": "demo/second",
                        "direction": "asc",
                        "nulls": "last",
                        "sql": '"r"."name" ASC NULLS LAST',
                    },
                    "o_desc_first": {
                        "fieldId": "demo/first",
                        "direction": "desc",
                        "nulls": "last",
                        "sql": '"r"."id" DESC NULLS LAST',
                    },
                    "o_asc_first": {
                        "fieldId": "demo/first",
                        "direction": "asc",
                        "nulls": "last",
                        "sql": '"r"."id" ASC NULLS LAST',
                    },
                },
                "keyTieOrder": ["o_asc_first"],
                "maxRows": 1000,
                "obligations": {},
                "nativeReadGuard": {
                    "profile": "pg18-composed-native-frame/1",
                    "byteMetric": "pg18-row-json-utf8/1",
                    "maxNativeBytes": 8388608,
                    "sqlstate": "22012",
                    "partialFrames": False,
                    "template": {
                        "version": "weft.pg18-composed-frame-template/1",
                        "sql": "WITH \"__weft_source\" AS MATERIALIZED ({{SOURCE_SQL}}), \"__weft_guard\" AS MATERIALIZED (SELECT CASE WHEN COALESCE(pg_catalog.sum(pg_catalog.octet_length(pg_catalog.convert_to(pg_catalog.row_to_json(f)::pg_catalog.text, 'UTF8'))),0) <= 8388608 THEN 1::pg_catalog.int8 ELSE 1::pg_catalog.int8 / (pg_catalog.count(*) - pg_catalog.count(*)) END AS ok FROM \"__weft_source\" AS f) SELECT {{RETURN_COLUMNS}} FROM \"__weft_source\" AS f ORDER BY f.\"__weft_ordinal\" LIMIT ALL OFFSET (SELECT 1 - ok FROM \"__weft_guard\")",
                        "sha256": "0" * 64,
                    },
                },
                "frameOrdinalSql": 'ROW_NUMBER() OVER (ORDER BY {{ORDER_SQL}}) AS "__weft_ordinal"',
                "frameScalarOrdinalSql": '1::pg_catalog.int8 AS "__weft_ordinal"',
                "primaryKey": [{"fieldId": "demo/first", "predicateId": "p_eq_first"}],
                "primaryKeyId": "primary",
                "terminals": {
                    "first": {"limit": 1, "cardinality": "zero-or-one"},
                    "one": {"limit": 2, "cardinality": "exactly-one"},
                    "count": {
                        "selectSql": 'pg_catalog.count(*) AS "__weft_count"',
                        "output": {"name": "__weft_count", "carrier": "integer", "nullable": False, "nativeType": {"kind": "int8"}, "oid": 20},
                        "cardinality": "one-integer",
                        "frameSelectSql": 'f."__weft_count"',
                    },
                    "exists": {
                        "selectSql": 'true AS "__weft_exists"',
                        "output": {"name": "__weft_exists", "carrier": "boolean", "nullable": False, "nativeType": {"kind": "boolean"}, "oid": 16},
                        "limit": 1,
                        "cardinality": "row-presence",
                        "frameSelectSql": 'f."__weft_exists"',
                    },
                    "get": {"limit": 2, "cardinality": "exactly-one"},
                },
            }
        },
    }


def _page_binding(fields):
    columns = [
        {"field": {"module": "demo", "element": element}, "name": native, "nativeType": {"kind": "text"}}
        for element, native in fields
    ]
    model = {
        "modules": [{"id": "demo", "extensions": {
            "umf.tables": {"tables": [{
                "record": {"module": "demo", "element": "Thing"},
                "columns": columns,
            }]},
        }}],
    }
    model_json = json.dumps(model, separators=(",", ":"))
    return {
        "version": "umf.raw-read-binding/0.1", "schema": "demo",
        "tables": [{
            "logical": ["demo", "Thing"], "native": "things",
            "columns": [
                {"logical": element, "native": native, "carrier": "string", "nullable": False}
                for element, native in fields
            ],
            "key": [fields[0][0]],
        }],
        "relationships": [], "modelJson": model_json,
        "modelSha256": hashlib.sha256(model_json.encode()).hexdigest(),
    }


class GeneratedModelEmissionTests(unittest.TestCase):
    def test_v8_catalog_emits_join_protocol_from_the_original_required_join(self):
        fixture = Path(__file__).parent / "fixtures" / "generated-join8-positive"
        sys.path.insert(0, str(fixture))
        try:
            from sdk_source import models as stage_one
            algebra = json.loads((fixture / "generated-read-algebra-v8.json").read_text())
            binding = json.loads((fixture / "binding.json").read_text())
            deployment_bundle = json.loads((fixture / "deployment-bundle.json").read_text())
            raw = canonical_json(algebra)
            fake_weft = types.SimpleNamespace(__version__="0.4.67.dev1")
            with (
                patch(
                    "umf_access.build.generated_native._issue_read_algebra",
                    return_value=(raw, algebra, 8),
                ),
                patch("umf_codegen.verify_table_deployment", side_effect=lambda value: value),
                patch("importlib.metadata.version", return_value="0.4.67.dev1"),
                patch.dict(sys.modules, {"weft": fake_weft}),
            ):
                sdk, clients = _generated_read_models(
                    [{"kind": "postgresql", "id": "batten8_demo", "binding": binding,
                      "deploymentBundle": deployment_bundle}],
                    {("demo", "Task"): stage_one.Task, ("demo", "Note"): stage_one.Note},
                    {"distribution": "weft-sql", "version": "0.4.67.dev1"},
                    read_profile="v8",
                )
            source = sdk.decode("utf-8")
            self.assertEqual(clients[0]["algebraVersion"], 8)
            self.assertIn("from umf_access.dsl import RequiredJoin", source)
            self.assertIn("GeneratedJoinedReadQuery[Task, Note, _GeneratedReadResultT]", source)
            self.assertIn("task_note: RequiredJoin[Task, Note, Any]", source)
            self.assertIn("def page(self, *, size: int", source)
            self.assertTrue(clients[0]["roots"][0]["ordinaryPage"])
            compile(sdk, "generated_sdk_v8.py", "exec")

            missing_bundle = {"kind": "postgresql", "id": "batten8_demo", "binding": binding}
            with (
                patch("umf_access.build.generated_native._issue_read_algebra", return_value=(raw, algebra, 8)),
                patch("umf_codegen.verify_table_deployment", side_effect=lambda value: value),
                patch("importlib.metadata.version", return_value="0.4.67.dev1"),
                patch.dict(sys.modules, {"weft": fake_weft}),
            ):
                with self.assertRaisesRegex(CatalogBuildError, "exact original deployment bundle"):
                    _generated_read_models(
                        [missing_bundle],
                        {("demo", "Task"): stage_one.Task, ("demo", "Note"): stage_one.Note},
                        {"distribution": "weft-sql", "version": "0.4.67.dev1"},
                        read_profile="v8",
                    )

            def assert_verified_bundle_refused(candidate_bundle, candidate_binding=binding):
                with (
                    patch("umf_access.build.generated_native._issue_read_algebra", return_value=(raw, algebra, 8)),
                    patch("umf_codegen.verify_table_deployment", side_effect=lambda value: value),
                    patch("importlib.metadata.version", return_value="0.4.67.dev1"),
                    patch.dict(sys.modules, {"weft": fake_weft}),
                ):
                    with self.assertRaisesRegex(CatalogBuildError, "exact v8 deployment bundle/source") as refused:
                        _generated_read_models(
                            [{"kind": "postgresql", "id": "batten8_demo", "binding": candidate_binding,
                              "deploymentBundle": candidate_bundle}],
                            {("demo", "Task"): stage_one.Task, ("demo", "Note"): stage_one.Note},
                            {"distribution": "weft-sql", "version": "0.4.67.dev1"},
                            read_profile="v8",
                        )
                self.assertEqual(
                    str(refused.exception.__cause__),
                    "verified native-source3 differs from exact source/lifecycle pins",
                )

            # These are distinct compiler8-verified bundles: one changes only
            # original source identity, the other changes configuration while
            # retaining the exact source bytes. Neither may be accepted for the
            # positive binding merely because verify_table_deployment succeeds.
            assert_verified_bundle_refused(json.loads((fixture / "source-variant-bundle.json").read_text()))
            assert_verified_bundle_refused(json.loads((fixture / "configuration-variant-bundle.json").read_text()))

            wrong_lifecycle_binding = dict(binding)
            wrong_lifecycle_binding["nativeLifecycle"] = dict(binding["nativeLifecycle"])
            wrong_lifecycle_binding["nativeLifecycle"]["deploymentDigest"] = "f" * 64
            assert_verified_bundle_refused(deployment_bundle, wrong_lifecycle_binding)

            wrong_bundle = dict(deployment_bundle)
            wrong_bundle["bundleDigest"] = "0" * 64
            with (
                patch("umf_access.build.generated_native._issue_read_algebra", return_value=(raw, algebra, 8)),
                patch("umf_codegen.verify_table_deployment", side_effect=lambda value: value),
                patch("importlib.metadata.version", return_value="0.4.67.dev1"),
                patch.dict(sys.modules, {"weft": fake_weft}),
            ):
                with self.assertRaisesRegex(CatalogBuildError, "exact v8 deployment bundle/source"):
                    _generated_read_models(
                        [{"kind": "postgresql", "id": "batten8_demo", "binding": binding,
                          "deploymentBundle": wrong_bundle}],
                        {("demo", "Task"): stage_one.Task, ("demo", "Note"): stage_one.Note},
                        {"distribution": "weft-sql", "version": "0.4.67.dev1"},
                        read_profile="v8",
                    )
        finally:
            sys.path.remove(str(fixture))

    def test_v6_page_type_requires_exact_key_field_output_and_target_identity_joins(self):
        binding = _page_binding([("first", "id")])
        source_digest = binding["modelSha256"]
        field = {
            "sourceField": {"module": "demo", "element": "first"},
            "output": {"carrier": "string", "name": "id", "nullable": False},
        }
        root = {
            "primaryKeyId": "primary",
            "primaryKey": [{"fieldId": "demo/first", "predicateId": "p_eq_first"}],
            "fields": {"demo/first": field},
            "ordinaryPage": {
                "profile": "weft.generated-ordinary-page/1",
                "status": "eligible",
                "key": {
                    "id": "primary", "fieldId": "demo/first", "direction": "asc",
                    "nulls": "last", "collation": 'pg_catalog."C"',
                    "output": {
                        "carrier": "string", "nullable": False,
                        "nativeType": {"kind": "text"}, "oid": 25,
                    },
                },
                "size": {"slot": "size", "carrier": "int64", "minimum": 1, "maximum": 1000, "identity": True},
                "snapshot": {"supported": False, "trueOutcome": "UNSUPPORTED"},
                "page": {
                    "templateSha256": "d" * 64, "serverByteGuard": True, "lookaheadRows": 1,
                    "fieldOutputs": [{
                    "fieldId": "demo/first",
                    "nativeColumn": "id",
                    "sourceField": field["sourceField"],
                    "output": {
                        "carrier": "string", "name": "id", "nullable": False,
                        "nativeType": {"kind": "text"}, "oid": 25,
                    },
                }]},
                "continuation": {
                    "profile": "weft.generated-ordinary-page-continuation-identity/1",
                    "ownerCursor": None, "exactFullPageYieldsContinuation": True,
                    "fixed": {
                    "module": "demo", "record": "Thing", "sourceModelSha256": source_digest,
                    "targetModelSha256": source_digest, "targetId": "postgresql18",
                    "bindingDigest": "b" * 64, "keyId": "primary",
                    "keyFieldId": "demo/first", "issuedPageTemplateSha256": "d" * 64,
                    "issuedProgramDigest": "c" * 64,
                }},
                "nativeCollationPrecondition": {
                    "profile": "weft.generated-table-collation-c/1", "required": True,
                    "expected": {"schema": "pg_catalog", "name": "C", "deterministic": True},
                },
            },
        }
        self.assertTrue(_ordinary_page_is_typed(
            root, binding=binding, module="demo", record="Thing", source_digest=source_digest,
            target_id="postgresql18", binding_digest="b" * 64,
        ))
        root["ordinaryPage"]["page"]["fieldOutputs"][0]["sourceField"] = {
            "module": "other", "element": "field",
        }
        with self.assertRaisesRegex(CatalogBuildError, "exact Record Field"):
            _ordinary_page_is_typed(
                root, binding=binding, module="demo", record="Thing", source_digest=source_digest,
                target_id="postgresql18", binding_digest="b" * 64,
            )

    def test_v6_unsupported_page_is_closed_and_not_advertised(self):
        root = {"ordinaryPage": {
            "profile": "weft.generated-ordinary-page/1",
            "status": "unsupported",
            "reason": "required-string-primary-key-required",
        }}
        self.assertFalse(_ordinary_page_is_typed(
            root, binding={}, module="demo", record="Thing", source_digest="a" * 64,
            target_id="postgresql18", binding_digest="b" * 64,
        ))
        root["ordinaryPage"].pop("reason")
        with self.assertRaisesRegex(CatalogBuildError, "refusal reason"):
            _ordinary_page_is_typed(
                root, binding={}, module="demo", record="Thing", source_digest="a" * 64,
                target_id="postgresql18", binding_digest="b" * 64,
            )

    def test_v6_eligible_facade_emits_typed_page_protocol_for_selected_result(self):
        binding = {
            **_page_binding([("first", "id"), ("second", "name")]),
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1", "module": "demo",
                "configurationDigest": "b" * 64, "deploymentDigest": "c" * 64,
            },
        }
        source_digest = binding["modelSha256"]

        def export(request_json):
            import json

            request = json.loads(request_json)
            algebra = _algebra(request)
            algebra["version"] = "weft.generated-read-algebra/6"
            algebra["readiness"] = "weft.generated-read-executable/6"
            algebra["executorAbi"] = {"major": 1, "minor": 6}
            root = algebra["roots"]["demo/Thing"]
            page_fields = []
            for field_id, descriptor in root["fields"].items():
                page_fields.append({
                    "fieldId": field_id,
                    "nativeColumn": "id" if field_id == "demo/first" else "name",
                    "sourceField": descriptor["sourceField"],
                    "output": {
                        **descriptor["output"], "nativeType": {"kind": "text"}, "oid": 25,
                    },
                })
            root["ordinaryPage"] = {
                "profile": "weft.generated-ordinary-page/1", "status": "eligible",
                "key": {
                    "id": "primary", "fieldId": "demo/first", "direction": "asc",
                    "nulls": "last", "collation": 'pg_catalog."C"',
                    "output": {
                        "carrier": "string", "nullable": False,
                        "nativeType": {"kind": "text"}, "oid": 25,
                    },
                },
                "size": {"slot": "size", "carrier": "int64", "minimum": 1, "maximum": 1000, "identity": True},
                "snapshot": {"supported": False, "trueOutcome": "UNSUPPORTED"},
                "page": {
                    "templateSha256": "d" * 64, "serverByteGuard": True,
                    "lookaheadRows": 1, "fieldOutputs": page_fields,
                },
                "continuation": {
                    "profile": "weft.generated-ordinary-page-continuation-identity/1",
                    "ownerCursor": None, "exactFullPageYieldsContinuation": True,
                    "fixed": {
                        "module": "demo", "record": "Thing", "sourceModelSha256": source_digest,
                        "targetModelSha256": source_digest, "targetId": "postgresql18",
                        "bindingDigest": hashlib.sha256(canonical_json(binding)).hexdigest(),
                        "keyId": "primary", "keyFieldId": "demo/first",
                        "issuedPageTemplateSha256": "d" * 64, "issuedProgramDigest": "e" * 64,
                    },
                },
                "nativeCollationPrecondition": {
                    "profile": "weft.generated-table-collation-c/1", "required": True,
                    "expected": {"schema": "pg_catalog", "name": "C", "deterministic": True},
                },
            }
            return canonical_json(algebra).decode("utf-8")

        weft = types.SimpleNamespace(
            __version__="0.4.65.dev1",
            prepare_generated_read_algebra_v6_json=export,
        )
        target = {"id": "local", "kind": "postgresql", "binding": binding}
        with (
            patch.dict(sys.modules, {"weft": weft}),
            patch("importlib.metadata.version", return_value="0.4.65.dev1"),
            patch("importlib.import_module", return_value=types.SimpleNamespace(ThingKey=ThingKey)),
        ):
            source, clients = _generated_read_models(
                [target], {("demo", "Thing"): Thing},
                {"distribution": "weft-sql", "version": "0.4.65.dev1"},
                read_profile="v6",
            )
        emitted = source.decode("utf-8")
        compile(emitted, "generated_models.py", "exec")
        self.assertEqual(clients[0]["algebraVersion"], 6)
        self.assertTrue(clients[0]["roots"][0]["ordinaryPage"])
        self.assertIn(
            "def page(self, *, size: int, after: Continuation[ThingKey] | None = None, snapshot: bool = False) -> Terminal[Page[_GeneratedReadResultT, ThingKey]]: ...",
            emitted,
        )

    def test_temporal_and_uuid_types_are_enabled_only_by_issued_read_carriers(self):
        self.assertEqual(_generated_read_type(date, "date", "shop"), "date")
        self.assertEqual(_generated_read_type(datetime, "timestamp", "shop"), "datetime")
        self.assertEqual(_generated_read_type(UUID, "uuid", "shop"), "UUID")
        self.assertEqual(_generated_read_type(object, "uuid", "shop"), "UUID")
        for annotation in (date, datetime, UUID, object):
            with self.assertRaises(ValueError):
                _type(annotation, "shop")
        with self.assertRaises(ValueError):
            _generated_read_type(date, "timestamp", "shop")

    def test_uses_exact_record_member_order_and_only_issued_opaque_ids(self):
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": "demo",
            "tables": [{}],
            "relationships": [],
            "modelJson": "{}",
            "modelSha256": "a" * 64,
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": "b" * 64,
                "deploymentDigest": "c" * 64,
            },
        }
        request_seen = []

        def export(request_json):
            import json

            request = json.loads(request_json)
            request_seen.append(request)
            return canonical_json(_algebra(request)).decode("utf-8")

        weft = types.SimpleNamespace(
            __version__="0.4.63.dev1",
            prepare_generated_read_algebra_v4_json=export,
        )
        target = {"id": "local", "kind": "postgresql", "binding": binding}
        with (
            patch.dict(sys.modules, {"weft": weft}),
            patch("importlib.metadata.version", return_value="0.4.63.dev1"),
            patch("importlib.import_module", return_value=types.SimpleNamespace(ThingKey=ThingKey)),
        ):
            source, clients = _generated_read_models(
                [target], {("demo", "Thing"): Thing},
                {"distribution": "weft-sql", "version": "0.4.63.dev1"},
            )

        text = source.decode("utf-8")
        compile(text, "generated_models.py", "exec")
        self.assertEqual(request_seen[0]["module"], "demo")
        self.assertEqual(clients[0]["roots"][0]["record"], "Thing")
        self.assertLess(text.index("Thing.c.name.ref"), text.index("Thing.c.id.ref"))
        self.assertIn("'eq': 'p_eq_second'", text)
        self.assertIn("'is-null': 'p_null_second'", text)
        self.assertIn("'asc': 'o_asc_second'", text)
        self.assertIn("'desc': 'o_desc_first'", text)
        self.assertIn("field=Thing.c.name.ref", text)
        self.assertIn("name: GeneratedReadColumn[Thing, str]", text)
        self.assertIn("class ThingGeneratedQuery(Protocol[_GeneratedReadResultT])", text)
        self.assertIn("objects: ThingGeneratedQuery[Thing]", text)
        self.assertIn("def get(self, key: ThingKey) -> Terminal[Thing]: ...", text)
        self.assertNotIn("def get(self, key: object)", text)
        self.assertIn("models: GeneratedModels", text)
        self.assertIn("def make_generated_client(native_binding: object, invoke: Callable[[object], Awaitable[Mapping[str, object]]]) -> GeneratedClientFacade", text)
        self.assertIn("model_factory=models_for", text)
        self.assertNotIn("render_logical", text)
        package = types.ModuleType("generated_fixture")
        package.__path__ = []
        models_module = types.ModuleType("generated_fixture.models")
        models_module.Thing = Thing
        keys_module = types.ModuleType("generated_fixture.keys")
        keys_module.ThingKey = ThingKey
        fields_module = types.ModuleType("generated_fixture.fields")
        module = types.ModuleType("generated_fixture.generated_models")
        module.__package__ = "generated_fixture"
        with patch.dict(
            sys.modules,
            {
                "generated_fixture": package,
                "generated_fixture.models": models_module,
                "generated_fixture.keys": keys_module,
                "generated_fixture.fields": fields_module,
            },
        ):
            exec(compile(text, "generated_models.py", "exec"), module.__dict__)  # noqa: S102

        class Client:
            target = types.SimpleNamespace(id="local")
            target_binding_digest = clients[0]["bindingDigest"]

            def model(self, **kwargs):
                self.model_args = kwargs
                return types.SimpleNamespace(c=Thing.c, objects=object())

        client = Client()
        facade_models = module.models_for(client)
        self.assertIs(facade_models.Thing.c, Thing.c)
        self.assertEqual(
            [field.attribute for field in client.model_args["fields"]],
            ["name", "id"],
        )

    def test_v4_facade_emits_typed_terminals_and_exact_original_key_model(self):
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": "demo",
            "tables": [{}],
            "relationships": [],
            "modelJson": "{}",
            "modelSha256": "a" * 64,
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": "b" * 64,
                "deploymentDigest": "c" * 64,
            },
        }
        requests = []

        def export(request_json):
            request = json.loads(request_json)
            requests.append(request)
            algebra = _algebra(request)
            algebra["version"] = "weft.generated-read-algebra/4"
            algebra["readiness"] = "weft.generated-read-executable/4"
            root = algebra["roots"]["demo/Thing"]
            root["predicates"]["p_eq_first"] = {
                "fieldId": "demo/first",
                "operator": "eq",
                "sql": '"r"."id" = %s',
                "arity": 1,
                "codec": {
                    "profile": "weft.query-codec-instructions/1",
                    "steps": [{"op": "require-exact-wrapper", "nullable": False}],
                },
            }
            root["primaryKey"] = [{"fieldId": "demo/first", "predicateId": "p_eq_first"}]
            root["terminals"] = {
                "first": {"limit": 1, "cardinality": "zero-or-one"},
                "one": {"limit": 2, "cardinality": "exactly-one"},
                "count": {
                    "selectSql": 'pg_catalog.count(*) AS "__weft_count"',
                    "output": {"name": "__weft_count", "carrier": "integer", "nullable": False, "nativeType": {"kind": "int8"}, "oid": 20},
                    "cardinality": "one-integer",
                    "frameSelectSql": 'f."__weft_count"',
                },
                "exists": {
                    "selectSql": 'true AS "__weft_exists"',
                    "output": {"name": "__weft_exists", "carrier": "boolean", "nullable": False, "nativeType": {"kind": "boolean"}, "oid": 16},
                    "limit": 1,
                    "cardinality": "row-presence",
                    "frameSelectSql": 'f."__weft_exists"',
                },
                "get": {"limit": 2, "cardinality": "exactly-one"},
            }
            return canonical_json(algebra).decode("utf-8")

        weft = types.SimpleNamespace(
            __version__="0.4.63.dev1",
            prepare_generated_read_algebra_v4_json=export,
        )
        target = {"id": "local", "kind": "postgresql", "binding": binding}
        package = types.ModuleType("generated_v3_fixture")
        package.__path__ = []
        models_module = types.ModuleType("generated_v3_fixture.models")
        models_module.Thing = Thing
        keys_module = types.ModuleType("generated_v3_fixture.keys")
        keys_module.ThingKey = ThingKey
        fields_module = types.ModuleType("generated_v3_fixture.fields")
        original_module = Thing.__module__
        Thing.__module__ = "generated_v3_fixture.models"
        with (
            patch.dict(sys.modules, {"weft": weft}),
            patch.dict(
                sys.modules,
                {
                    "generated_v3_fixture": package,
                    "generated_v3_fixture.models": models_module,
                    "generated_v3_fixture.keys": keys_module,
                    "generated_v3_fixture.fields": fields_module,
                },
            ),
            patch("importlib.metadata.version", return_value="0.4.63.dev1"),
        ):
            source, clients = _generated_read_models(
                [target], {("demo", "Thing"): Thing},
                {"distribution": "weft-sql", "version": "0.4.63.dev1"},
            )
        Thing.__module__ = original_module
        text = source.decode("utf-8")
        compile(text, "generated_models.py", "exec")
        self.assertEqual(requests[0]["version"], "weft.generated-read-algebra-request/4")
        self.assertIn("class ThingGeneratedColumns(Protocol)", text)
        self.assertIn("from decimal import Decimal", text)
        self.assertIn("class ThingGeneratedQuery(Protocol[_GeneratedReadResultT])", text)
        self.assertIn("objects: ThingGeneratedQuery[Thing]", text)
        self.assertIn("def get(self, key: ThingKey) -> Terminal[Thing]: ...", text)
        self.assertNotIn("def get(self, key: object)", text)
        self.assertIn("key_type=ThingKey, key_id='primary'", text)
        module = types.ModuleType("generated_v3_fixture.generated_models")
        module.__package__ = "generated_v3_fixture"
        with patch.dict(
            sys.modules,
            {
                "generated_v3_fixture": package,
                "generated_v3_fixture.models": models_module,
                "generated_v3_fixture.keys": keys_module,
                "generated_v3_fixture.fields": fields_module,
            },
        ):
            exec(compile(text, "generated_models.py", "exec"), module.__dict__)  # noqa: S102

        class Client:
            target = types.SimpleNamespace(id="local")
            target_binding_digest = clients[0]["bindingDigest"]

            def model(self, **kwargs):
                self.model_args = kwargs
                return types.SimpleNamespace(c=Thing.c, objects=object())

        client = Client()
        module.models_for(client)
        self.assertIs(client.model_args["key_type"], ThingKey)
        self.assertEqual(client.model_args["key_id"], "primary")

    def test_stage_two_refuses_read_root_without_source_key_identity(self):
        document = {"umf": "0.10.0", "id": "demo", "modules": []}
        model_json = json.dumps(document, separators=(",", ":"))
        source_digest = hashlib.sha256(model_json.encode()).hexdigest()
        input_digest = "e" * 64
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": "demo",
            "tables": [],
            "relationships": [],
            "modelJson": model_json,
            "modelSha256": source_digest,
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": "b" * 64,
                "deploymentDigest": "c" * 64,
            },
        }

        def export(request_json):
            import json

            request = json.loads(request_json)
            return canonical_json(_algebra(request)).decode("utf-8")

        weft = types.SimpleNamespace(
            __version__="0.4.63.dev1",
            prepare_generated_read_algebra_v4_json=export,
        )
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            package = root / "shop"
            metadata = package / "_umf"
            metadata.mkdir(parents=True)
            (package / "__init__.py").write_text(
                "from .models import *\nfrom . import fields as _fields\n"
            )
            (package / "models.py").write_text(
                "from typing import ClassVar\n"
                "from umf_access.types import StrictModel, RUNTIME_IDENTITY\n"
                "class Thing(StrictModel):\n    id: str\n    name: str\n"
                f"Thing.UMF_FIELDS = {Thing.UMF_FIELDS!r}\n"
                f"Thing.UMF_SOURCE = None\nThing.UMF_BUNDLE_INPUT_DIGEST = {input_digest!r}\n"
                "Thing.UMF_RUNTIME_ABI = RUNTIME_IDENTITY\n"
            )
            (package / "fields.py").write_text(
                "from types import SimpleNamespace\n"
                "from .models import Thing\n"
                "from umf_access.dsl import Column, FieldRef\n"
                "Thing.c = SimpleNamespace(\n"
                " name=Column(FieldRef('demo','Thing','second',field_module='demo')),\n"
                " id=Column(FieldRef('demo','Thing','first',field_module='demo')))\n"
                "Thing.objects = SimpleNamespace(ref=SimpleNamespace(module='demo',element='Thing'))\n"
            )
            (package / "keys.py").write_text(f"BUNDLE_INPUT_DIGEST = {input_digest!r}\n")
            inventory = []
            for name in ("__init__.py", "models.py", "fields.py", "keys.py"):
                path = package / name
                inventory.append(
                    {"path": f"shop/{name}", "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                )
            (metadata / "manifest.json").write_text(
                json.dumps(
                    {
                        "inputDigest": input_digest,
                        "runtimeAbi": dict(zip(("distribution", "version", "abi"), RUNTIME_IDENTITY, strict=True)),
                        "inventory": inventory,
                        "symbols": [],
                    }
                )
            )
            doc_path = root / "model.json"
            doc_path.write_text(model_json)
            target = {
                "id": "postgresql18",
                "kind": "postgresql",
                "backendId": "weft-postgresql",
                "backendVersion": "0.58.1",
                "targetProfile": "pg18/1",
                "binding": binding,
                "platform": [{"name": "postgresql", "versions": ["18"]}],
            }
            config = {
                "package": "shop",
                "modules": [],
                "targets": [target],
                "weft": {"distribution": "weft-sql", "version": "0.4.63.dev1"},
                "umf": {
                    "documents": [
                        {"path": "model.json", "sha256": hashlib.sha256(model_json.encode()).hexdigest()}
                    ]
                },
            }
            with (
                patch.dict(sys.modules, {"weft": weft}),
                patch("importlib.metadata.version", return_value="0.4.63.dev1"),
                self.assertRaisesRegex(CatalogBuildError, "selected source Key identity"),
            ):
                compile_catalog(config, root, object())


if __name__ == "__main__":
    unittest.main()
