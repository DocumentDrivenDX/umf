# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import hashlib
import json
import sys
import types
import unittest
from pathlib import Path
from unittest.mock import patch

from umf_access.build.generated_native import (
    GeneratedArtifactContext,
    GeneratorBuildFacts,
    VerifiedBuildReceipt,
    _check_export,
    _issue_read_algebra,
    _native_source,
    finalize_generated_table_build,
    prepare_generated_table_build,
)
from umf_access_generated_executor import TargetBinding
from umf_access_generated_executor._canonical import canonical_json, parse_json
from umf_access_generated_executor._native import _check_source
from umf_access.build.catalog import _ordinary_page_is_typed


def _bundle(*, include_query: bool = True):
    document = {
        "umf": "0.10.0",
        "id": "demo-document",
        "vocabularies": {"umf.tables": {"version": "0.1.0"}},
        "modules": [
            {
                "id": "demo",
                "namespace": "demo",
                "elements": [
                    {"id": "id", "kind": "field", "scalarType": "string", "cardinality": "one", "nullability": "required", "extensions": {}},
                    {"id": "owner", "kind": "field", "scalarType": "string", "cardinality": "one", "nullability": "required", "extensions": {}},
                    {"id": "Note", "kind": "record", "members": [{"module": "demo", "element": "id"}, {"module": "demo", "element": "owner"}], "keys": [{"id": "primary", "primary": True, "fields": [{"module": "demo", "element": "id"}]}], "extensions": {}},
                ],
                "extensions": {
                    "umf.tables": {
                        "tables": [{
                            "id": "notes", "name": "notes",
                            "record": {"module": "demo", "element": "Note"},
                            "columns": [
                                {"name": "id", "field": {"module": "demo", "element": "id"}, "nativeType": {"kind": "text"}},
                                {"name": "owner", "field": {"module": "demo", "element": "owner"}, "nativeType": {"kind": "text"}},
                            ],
                        }],
                        "commands": (
                            [{"id": "read_many", "body": {"kind": "query"}}]
                            if include_query
                            else []
                        )
                    }
                },
            }
        ],
        "relationships": [],
        "consumerExtension": {"preserve": [1, 2, 3]},
    }
    source_text = json.dumps(document, ensure_ascii=False, separators=(",", ":"))
    source_digest = hashlib.sha256(source_text.encode("utf-8")).hexdigest()
    configuration = {
        "schema": "demo_schema",
        "module": "demo",
        "ownerRole": "demo_owner",
        "personRole": "demo_person",
        "batchRole": "demo_batch",
        "groupRoles": {},
    }
    config_digest = hashlib.sha256(canonical_json(configuration)).hexdigest()
    body = {
        "version": "umf.table-deployment/0.1",
        "canonicalization": "RFC8785",
        "source": {"format": "json", "utf8": source_text},
        "sourceDigest": source_digest,
        "configuration": configuration,
        "configurationDigest": config_digest,
        "module": "demo",
        "profile": "postgresql18/0.1",
        "steps": [],
        "expectedCatalog": {
            "tables": [{"id": "notes", "name": "notes"}],
            "checks": [{"id": "notes.owner"}],
        },
        "seedSets": [],
        "nativeQualified": False,
    }
    bundle_digest = hashlib.sha256(canonical_json(body)).hexdigest()
    return {**body, "bundleDigest": bundle_digest}


def _query_export(model_digest: str):
    program = {
        "status": "compiled",
        "version": "weft.table-operation/0.1",
        "module": "demo",
        "operation": "read_many",
        "binding": {"modelSha256": model_digest},
        "modelSha256": model_digest,
        "transport": {"profile": "dbapi-percent/0.1", "bindEmptyParameterTuple": True},
        "dbapiSql": "SELECT 1",
        "nativeDescriptionSql": "SELECT 1",
        "dbapiParameterOrder": [],
        "parameterSources": [],
        "outputs": [],
        "result": {"kind": "many", "maxRows": 1},
        "obligations": {},
    }
    export = {
        "version": "weft.generated-query-program/1",
        "readiness": "export-only",
        "programDigest": hashlib.sha256(canonical_json(program)).hexdigest(),
        "source": {"modelSha256": model_digest, "module": "demo", "operation": "read_many"},
        "target": {"id": "postgresql18", "modelSha256": model_digest},
        "parameterOrder": [],
        "parameters": [],
        "parameterSources": [],
        "outputs": [],
        "obligations": {},
        "template": {},
        "program": program,
    }
    return canonical_json(export)


class _PreparedQuery:
    def __init__(self, exported: bytes):
        self.exported = exported

    def export_generated_program_json(self):
        return self.exported.decode("utf-8")


class _RustWeftModule:
    __version__ = "0.4.63.dev1"

    def __init__(self, bundle, exported, *, version="0.4.63.dev1"):
        self.__version__ = version
        self.bundle = bundle
        self.exported = exported
        self.request = None
        self.v8_force_refuse = False
        self.prepare_generated_read_algebra_v4_json = self._prepare_v4_algebra
        self.prepare_generated_read_algebra_v5_json = self._prepare_v5_algebra
        self.prepare_generated_read_algebra_v6_json = self._prepare_v6_algebra
        self.prepare_generated_read_algebra_v7_json = self._prepare_v7_algebra
        self.prepare_generated_read_algebra_v8_json = self._prepare_v8_algebra

    def prepare_table_operation_module_json(self, request_json):
        self.request = parse_json(request_json)
        return self

    def prepare_query(self, operation_id):
        if operation_id != "read_many":
            raise ValueError("unknown operation")
        return _PreparedQuery(self.exported)

    def prepare_generated_read_algebra_json(self, request_json):
        self.algebra_request = parse_json(request_json)
        digest = self.algebra_request["binding"]["modelSha256"]
        return canonical_json({
            "version": "weft.generated-read-algebra/1",
            "readiness": "weft.generated-read-executable/1",
            "source": {"modelSha256": digest, "module": self.algebra_request["module"]},
            "target": {
                "id": self.algebra_request["target"],
                "modelSha256": digest,
                "bindingDigest": hashlib.sha256(canonical_json(self.algebra_request["binding"])).hexdigest(),
            },
            "roots": {"demo/record": {}},
        }).decode("utf-8")

    def _prepare_v4_algebra(self, request_json):
        return self._prepare_algebra(request_json, 4)

    def _prepare_v5_algebra(self, request_json):
        return self._prepare_algebra(request_json, 5)

    def _prepare_v6_algebra(self, request_json):
        return self._prepare_algebra(request_json, 6)

    def _prepare_v7_algebra(self, request_json):
        return self._prepare_algebra(request_json, 7)

    def _prepare_v8_algebra(self, request_json):
        return self._prepare_algebra(request_json, 8)

    def _prepare_algebra(self, request_json, version):
        self.algebra_request = parse_json(request_json)
        digest = self.algebra_request["binding"]["modelSha256"]
        result = {
            "version": f"weft.generated-read-algebra/{version}",
            "readiness": f"weft.generated-read-executable/{version}",
            "source": {"modelSha256": digest, "module": self.algebra_request["module"]},
            "target": {
                "id": self.algebra_request["target"],
                "modelSha256": digest,
                "bindingDigest": hashlib.sha256(canonical_json(self.algebra_request["binding"])).hexdigest(),
            },
            "roots": {"demo/record": {}},
        }
        if version >= 5:
            result["executorAbi"] = {"major": 1, "minor": version}
        if version == 8:
            native = self.algebra_request["nativeSource3"]
            rows = native.get("relationships", [])
            first_source = None
            for row in rows:
                logical = row.get("logical", {})
                source = logical.get("source") if isinstance(logical, dict) else None
                if isinstance(source, dict):
                    first_source = source
                    break
            module = first_source.get("module", self.algebra_request["module"]) if first_source else self.algebra_request["module"]
            record = first_source.get("element", "record") if first_source else "record"
            relations = {}
            for row in rows:
                identity = row["logicalIdentity"]
                key = identity["module"].replace("~", "~0").replace("/", "~1") + "/" + identity["id"].replace("~", "~0").replace("/", "~1")
                logical = row.get("logical", {})
                if not self.v8_force_refuse and row.get("status") == "admitted" and isinstance(logical.get("source"), dict) and (logical["source"].get("module"), logical["source"].get("element")) == (module, record):
                    relations[key] = {"profile": "weft.generated-required-inner-join/1", "relationship": logical, "binding": row["binding"], "native": row["native"]}
                else:
                    relations[key] = {"status": "unsupported", "reason": "ROOT_OUTSIDE_PROFILE"}
            result["roots"] = {
                module.replace("~", "~0").replace("/", "~1") + "/" + record.replace("~", "~0").replace("/", "~1"): {
                    "module": module,
                    "record": record,
                    "requiredInnerJoins": {
                        "profile": "weft.generated-required-inner-join-catalog/1",
                        "relationships": relations,
                    },
                }
            }
        return canonical_json(result).decode("utf-8")


class GeneratedNativeBuildTests(unittest.TestCase):
    def setUp(self):
        self.bundle = _bundle()
        self.target = TargetBinding("postgresql18", "pg18/1", "18", "b" * 64)
        self.context = GeneratedArtifactContext(
            "demo-build-1",
            GeneratorBuildFacts(
                "umf-codegen", "0.1.0a8", "c" * 64,
                "weft-sql", "0.4.63.dev1", "d" * 64,
            ),
            self.target,
        )

    def _prepare(self, bundle=None, *, profile="v4", weft_version=None):
        bundle = self.bundle if bundle is None else bundle
        verifier = types.SimpleNamespace(verify_table_deployment=lambda value: value)
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": "demo_schema",
            "tables": [{
                "logical": ["demo", "Note"], "native": "notes",
                "columns": [
                    {"logical": "id", "native": "id", "carrier": "string", "nullable": False},
                    {"logical": "owner", "native": "owner", "carrier": "string", "nullable": False},
                ],
                "key": ["id"],
            }],
            "relationships": [],
            "modelJson": bundle["source"]["utf8"],
            "modelSha256": bundle["sourceDigest"],
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": bundle["configurationDigest"],
                "deploymentDigest": bundle["bundleDigest"],
            },
        }
        version = weft_version or ("0.4.64.dev1" if profile == "v5" else "0.4.66.dev1" if profile == "v7" else "0.4.63.dev1")
        weft = _RustWeftModule(
            bundle, _query_export(bundle["sourceDigest"]), version=version
        )
        generator = GeneratorBuildFacts(
            self.context.generator.umf_distribution,
            self.context.generator.umf_version,
            self.context.generator.umf_source_digest,
            self.context.generator.weft_distribution,
            version,
            self.context.generator.weft_source_digest,
        )
        context = GeneratedArtifactContext(
            self.context.artifact_id,
            generator,
            TargetBinding(
                self.target.id,
                self.target.profile,
                self.target.version,
                hashlib.sha256(canonical_json(binding)).hexdigest(),
            ),
        )
        with patch.dict(sys.modules, {"umf_codegen": verifier, "weft": weft}):
            unsigned = prepare_generated_table_build(bundle, binding, context, profile=profile)
        if bundle is self.bundle:
            self.assertEqual(weft.request["target"], self.target.id)
            self.assertEqual(weft.request["binding"], binding)
        self.assertEqual(weft.algebra_request["binding"], binding)
        return unsigned

    def test_v4_rust_issuer_selects_exact_executor_abi_minor_four(self):
        unsigned = self._prepare()
        payload = parse_json(unsigned.payload_json)
        algebra = parse_json(dict(unsigned.files)["algebra/read.json"])
        self.assertEqual(payload["executor"], {
            "abiMajor": 1,
            "minMinor": 4,
            "maxMinor": 4,
            "packageId": "umf-access-generated-executor",
        })
        self.assertEqual(payload["algebra"], {
            "profile": "weft.generated-read-algebra/4",
            "algebraPath": "algebra/read.json",
        })
        self.assertEqual(algebra["version"], "weft.generated-read-algebra/4")
        self.assertEqual(algebra["readiness"], "weft.generated-read-executable/4")

    def test_candidate_weft_64_default_still_emits_admitted_v4(self):
        unsigned = self._prepare(profile="v4", weft_version="0.4.64.dev1")
        payload = parse_json(unsigned.payload_json)
        algebra = parse_json(dict(unsigned.files)["algebra/read.json"])
        self.assertEqual(payload["generator"]["weftVersion"], "0.4.64.dev1")
        self.assertEqual(payload["executor"]["minMinor"], 4)
        self.assertEqual(payload["executor"]["maxMinor"], 4)
        self.assertEqual(algebra["version"], "weft.generated-read-algebra/4")

    def test_v5_is_explicit_and_selects_exact_executor_abi_minor_five(self):
        unsigned = self._prepare(profile="v5")
        payload = parse_json(unsigned.payload_json)
        algebra = parse_json(dict(unsigned.files)["algebra/read.json"])
        self.assertEqual(payload["executor"], {
            "abiMajor": 1,
            "minMinor": 5,
            "maxMinor": 5,
            "packageId": "umf-access-generated-executor",
        })
        self.assertEqual(payload["algebra"], {
            "profile": "weft.generated-read-algebra/5",
            "algebraPath": "algebra/read.json",
        })
        self.assertEqual(algebra["readiness"], "weft.generated-read-executable/5")

    def test_v6_is_explicit_and_inventories_exact_issuer_bytes_for_executor_minor_six(self):
        unsigned = self._prepare(profile="v6", weft_version="0.4.65.dev1")
        payload = parse_json(unsigned.payload_json)
        algebra_bytes = dict(unsigned.files)["algebra/read.json"]
        self.assertEqual(payload["executor"], {
            "abiMajor": 1,
            "minMinor": 6,
            "maxMinor": 6,
            "packageId": "umf-access-generated-executor",
        })
        self.assertEqual(payload["algebra"], {
            "profile": "weft.generated-read-algebra/6",
            "algebraPath": "algebra/read.json",
        })
        self.assertEqual(algebra_bytes, canonical_json(parse_json(algebra_bytes)))
        self.assertEqual(
            dict(unsigned.inventory)["algebra/read.json"],
            hashlib.sha256(algebra_bytes).hexdigest(),
        )
        self.assertEqual(payload["generator"]["weftVersion"], "0.4.65.dev1")

    def test_v7_is_explicit_and_selects_exact_combined_executor_abi_minor_seven(self):
        unsigned = self._prepare(profile="v7")
        payload = parse_json(unsigned.payload_json)
        algebra = parse_json(dict(unsigned.files)["algebra/read.json"])
        self.assertEqual(payload["executor"], {
            "abiMajor": 1, "minMinor": 7, "maxMinor": 7,
            "packageId": "umf-access-generated-executor",
        })
        self.assertEqual(algebra["executorAbi"], {"major": 1, "minor": 7})
        self.assertEqual(payload["generator"]["weftVersion"], "0.4.66.dev1")

    def test_join8_native_source_projects_verified_relationship_and_exact_native_facts(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-positive"
        source_bytes = (fixture_root / "source.umf.json").read_bytes()
        bundle = parse_json((fixture_root / "deployment-bundle.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        self.assertEqual(bundle["source"]["utf8"].encode("utf-8"), source_bytes)
        self.assertEqual(binding["modelJson"].encode("utf-8"), source_bytes)
        self.assertEqual(binding["modelSha256"], bundle["sourceDigest"])

        native, *_ = _native_source(
            bundle, parse_json, canonical_json, relationship_binding=binding
        )
        self.assertEqual(native["version"], "umf.native-table-source/3")
        self.assertEqual(
            set(native["expectedCatalog"]),
            {"tables", "checks", "keys", "foreignKeys"},
        )
        relation = native["relationships"][0]
        original = parse_json(source_bytes)["modules"][0]["relationships"][0]
        self.assertEqual(relation["declaration"], original)
        self.assertEqual(relation["logical"]["targetMultiplicity"], {"min": 1, "max": 1})
        self.assertEqual(relation["binding"]["sourceRecord"], ["demo", "Task"])
        self.assertEqual(relation["binding"]["targetRecord"], ["demo", "Note"])
        self.assertEqual(
            relation["binding"]["pairs"][0]["sourceColumn"],
            {
                "tableId": "tasks",
                "tableName": "tasks",
                "columnName": "task_id",
                "field": {"module": "demo", "element": "taskId"},
            },
        )
        self.assertEqual(
            relation["native"]["foreignKey"],
            next(
                row
                for row in parse_json((fixture_root / "deployment-bundle.json").read_bytes())["expectedCatalog"]["foreignKeys"]
                if row["id"] == "taskNoteFk"
            ),
        )
        self.assertEqual(
            relation["native"]["targetKey"],
            next(
                row
                for row in parse_json((fixture_root / "deployment-bundle.json").read_bytes())["expectedCatalog"]["keys"]
                if row["table"] == "notes" and row["id"] == "primary"
            ),
        )
        checked = _check_source(
            parse_json(canonical_json(native)),
            native["sourceDigest"],
            expected_version="umf.native-table-source/3",
        )
        self.assertEqual(checked["relationships"][0]["status"], "admitted")

    def test_join8_native_pairs_preserve_owner_when_authored_field_names_collide(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-same-name-fields"
        bundle = parse_json((fixture_root / "deployment-bundle.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        native, *_ = _native_source(bundle, parse_json, canonical_json, relationship_binding=binding)
        pair = native["relationships"][0]["binding"]["pairs"][0]
        self.assertEqual(pair["sourceField"], {"module": "demo", "element": "taskId"})
        self.assertEqual(pair["targetField"], {"module": "demo", "element": "id"})
        self.assertEqual(pair["sourceColumn"]["field"], pair["sourceField"])
        self.assertEqual(pair["targetColumn"]["field"], pair["targetField"])

    def test_v8_page_alias_mapping_uses_exact_owner_field_refs_and_rejects_wrong_owner(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-same-name-fields"
        algebra = parse_json((fixture_root / "generated-read-algebra-v8.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        for record in ("Note", "Task"):
            self.assertTrue(_ordinary_page_is_typed(
                algebra["roots"][f"demo/{record}"], binding=binding,
                module="demo", record=record,
                source_digest=algebra["source"]["modelSha256"],
                target_id=algebra["target"]["id"],
                binding_digest=algebra["target"]["bindingDigest"],
                allow_field_name_binding=True,
            ))

        # A wrong-owner source Field cannot be recovered by matching its text name.
        from copy import deepcopy
        from umf_access_generated_executor import canonical_json
        bad_root = deepcopy(algebra["roots"]["demo/Task"])
        bad_binding = deepcopy(binding)
        source_model = json.loads(bad_binding["modelJson"])
        module = source_model["modules"][0]
        task = next(item for item in module["elements"] if item.get("id") == "Task")
        task["members"] = [member for member in task["members"] if member["element"] != "taskValue"]
        bad_source = canonical_json(source_model).decode("utf-8")
        bad_digest = hashlib.sha256(bad_source.encode("utf-8")).hexdigest()
        bad_binding["modelJson"] = bad_source
        bad_binding["modelSha256"] = bad_digest
        fixed = bad_root["ordinaryPage"]["continuation"]["fixed"]
        fixed["sourceModelSha256"] = bad_digest
        fixed["targetModelSha256"] = bad_digest
        bad_binding_digest = hashlib.sha256(canonical_json(bad_binding)).hexdigest()
        fixed["bindingDigest"] = bad_binding_digest
        with self.assertRaisesRegex(Exception, "Page field output differs"):
            _ordinary_page_is_typed(
                bad_root, binding=bad_binding, module="demo", record="Task",
                source_digest=bad_digest, target_id=algebra["target"]["id"],
                binding_digest=bad_binding_digest, allow_field_name_binding=True,
            )

    def test_join8_unrelated_optional_relationship_is_preserved_as_refused(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-positive"
        bundle = parse_json((fixture_root / "deployment-bundle.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        source_document = parse_json(bundle["source"]["utf8"])
        optional = {
            **source_document["modules"][0]["relationships"][0],
            "id": "OptionalTaskNote",
            "name": "OptionalTaskNote",
            "targetMultiplicity": {"min": 0, "max": 1},
        }
        source_document["modules"][0]["relationships"].append(optional)
        source_text = canonical_json(source_document).decode("utf-8")
        source_digest = hashlib.sha256(source_text.encode("utf-8")).hexdigest()
        bundle["source"] = {"format": "json", "utf8": source_text}
        bundle["sourceDigest"] = source_digest
        binding["modelJson"] = source_text
        binding["modelSha256"] = source_digest
        binding["relationships"].append(
            {
                "id": "OptionalTaskNote",
                "module": "demo",
                "source": ["demo", "Task"],
                "target": ["demo", "Note"],
                "pairs": [["taskId", "id"]],
                "toOne": True,
            }
        )
        native, *_ = _native_source(
            bundle, parse_json, canonical_json, relationship_binding=binding
        )
        self.assertEqual([item["status"] for item in native["relationships"]], ["admitted", "refused"])
        refused = native["relationships"][1]
        self.assertEqual(refused["declaration"], optional)
        self.assertEqual(refused["logicalIdentity"], {"module": "demo", "id": "OptionalTaskNote"})
        self.assertIn("target-not-required-to-one", refused["reasons"])
        self.assertNotIn("binding", refused)
        self.assertNotIn("native", refused)

    def test_join8_request_includes_exact_native_source3_without_changing_legacy_requests(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-positive"
        bundle = parse_json((fixture_root / "deployment-bundle.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        native, *_ = _native_source(bundle, parse_json, canonical_json, relationship_binding=binding)
        weft = _RustWeftModule(bundle, _query_export(bundle["sourceDigest"]))
        _issue_read_algebra(
            weft,
            target_id="postgresql18",
            binding=binding,
            module="demo",
            source_digest=bundle["sourceDigest"],
            binding_digest=hashlib.sha256(canonical_json(binding)).hexdigest(),
            canonical_json=canonical_json,
            parse_json=parse_json,
            profile="v8",
            native_source3=native,
        )
        self.assertEqual(
            weft.algebra_request,
            {
                "version": "weft.generated-read-algebra-request/8",
                "target": "postgresql18",
                "binding": binding,
                "module": "demo",
                "nativeSource3": native,
            },
        )

    def test_join8_build_preserves_issuer_refusal_of_admitted_native_relationship(self):
        fixture_root = Path(__file__).parent / "fixtures" / "generated-join8-positive"
        bundle = parse_json((fixture_root / "deployment-bundle.json").read_bytes())
        binding = parse_json((fixture_root / "binding.json").read_bytes())
        native, *_ = _native_source(bundle, parse_json, canonical_json, relationship_binding=binding)
        weft = _RustWeftModule(bundle, _query_export(bundle["sourceDigest"]))
        weft.v8_force_refuse = True
        raw, algebra, version = _issue_read_algebra(
            weft,
            target_id="postgresql18",
            binding=binding,
            module="demo",
            source_digest=bundle["sourceDigest"],
            binding_digest=hashlib.sha256(canonical_json(binding)).hexdigest(),
            canonical_json=canonical_json,
            parse_json=parse_json,
            profile="v8",
            native_source3=native,
        )
        self.assertEqual(version, 8)
        self.assertTrue(raw)
        root = next(iter(algebra["roots"].values()))
        self.assertEqual(next(iter(root["requiredInnerJoins"]["relationships"].values())), {"status": "unsupported", "reason": "ROOT_OUTSIDE_PROFILE"})

    def test_unknown_or_missing_read_profile_refuses(self):
        unsigned = self._prepare()
        self.assertEqual(parse_json(unsigned.payload_json)["executor"]["minMinor"], 4)
        with self.assertRaisesRegex(ValueError, "selected from v4, v5, v6, v7, or v8"):
            from umf_access.build.generated_native import _issue_read_algebra
            _issue_read_algebra(
                _RustWeftModule(self.bundle, _query_export(self.bundle["sourceDigest"])),
                target_id="postgresql18", binding={}, module="demo",
                source_digest="a" * 64, binding_digest="b" * 64,
                canonical_json=canonical_json, parse_json=parse_json, profile="v9",
            )

    def test_build_writer_preserves_verified_deployment_and_rust_export_as_unsigned_package(self):
        unsigned = self._prepare()
        payload = parse_json(unsigned.payload_json)
        self.assertEqual(payload["version"], "weft.generated-execution/1")
        self.assertEqual(payload["executor"], {
            "abiMajor": 1,
            "minMinor": 4,
            "maxMinor": 4,
            "packageId": "umf-access-generated-executor",
        })
        self.assertEqual(payload["source"]["sha256"], self.bundle["sourceDigest"])
        self.assertEqual(
            payload["source"]["bundleInputDigest"],
            hashlib.sha256(canonical_json(self.bundle)).hexdigest(),
        )
        self.assertEqual(
            payload["programs"],
            {
                "read_many": {
                    "kind": "query",
                    "programPath": "programs/" + hashlib.sha256(b"read_many").hexdigest() + ".json",
                }
            },
        )
        self.assertEqual(
            payload["algebra"],
            {"profile": "weft.generated-read-algebra/4", "algebraPath": "algebra/read.json"},
        )
        self.assertEqual(
            parse_json(dict(unsigned.files)["algebra/read.json"])["readiness"],
            "weft.generated-read-executable/4",
        )
        self.assertIn("native/native-table-source.json", dict(unsigned.files))
        native = parse_json(dict(unsigned.files)["native/native-table-source.json"])
        self.assertEqual(native["version"], "umf.native-table-source/2")
        self.assertEqual(native["operations"], [{"id": "read_many", "kind": "query"}])
        self.assertEqual(
            native["expectedCatalog"]["tables"][0]["record"],
            {"module": "demo", "element": "Note"},
        )
        self.assertEqual(
            native["expectedCatalog"]["tables"][0]["columns"][0]["field"],
            {"module": "demo", "element": "id"},
        )
        self.assertEqual(native["expectedCatalog"]["checks"], [{"id": "notes.owner"}])
        self.assertEqual(dict(unsigned.inventory), payload["inventory"])

    def test_build_writer_emits_ordinary_read_algebra_without_fixed_query_commands(self):
        weft_bundle = _bundle(include_query=False)
        unsigned = self._prepare(weft_bundle)
        payload = parse_json(unsigned.payload_json)
        self.assertEqual(payload["programs"], {})
        self.assertEqual(
            payload["algebra"],
            {"profile": "weft.generated-read-algebra/4", "algebraPath": "algebra/read.json"},
        )
        files = dict(unsigned.files)
        self.assertIn("algebra/read.json", files)
        self.assertIn("native/native-table-source.json", files)

    def test_fixed_query_export_refuses_result_frame_element_collisions(self):
        exported = parse_json(_query_export("a" * 64))
        exported["outputs"] = [
            {"field": {"module": "demo", "element": "shared"}},
            {"field": {"module": "other", "element": "shared"}},
        ]
        with self.assertRaisesRegex(ValueError, "duplicate Field element IDs"):
            _check_export(
                canonical_json(exported), "read_many", "demo", "a" * 64,
                "postgresql18", parse_json, canonical_json,
            )

    def test_finalization_requires_matching_external_receipt(self):
        unsigned = self._prepare()
        receipt = VerifiedBuildReceipt(
            "e" * 64, "trusted-build", "run-19", unsigned.payload_digest, unsigned.inventory
        )
        final = finalize_generated_table_build(unsigned, receipt)
        manifest = parse_json(final.manifest_json)
        self.assertEqual(manifest["provenance"]["receiptDigest"], "e" * 64)
        preimage = dict(manifest)
        del preimage["artifactDigest"]
        self.assertEqual(hashlib.sha256(canonical_json(preimage)).hexdigest(), final.artifact_digest)

        wrong = VerifiedBuildReceipt(
            "f" * 64, "trusted-build", "run-20", "0" * 64, unsigned.inventory
        )
        with self.assertRaisesRegex(ValueError, "receipt does not pin"):
            finalize_generated_table_build(unsigned, wrong)

    def test_writer_rejects_a_forged_rust_export_pin(self):
        verifier = types.SimpleNamespace(verify_table_deployment=lambda value: value)
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": "demo_schema",
            "tables": [],
            "relationships": [],
            "modelJson": self.bundle["source"]["utf8"],
            "modelSha256": self.bundle["sourceDigest"],
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": self.bundle["configurationDigest"],
                "deploymentDigest": self.bundle["bundleDigest"],
            },
        }
        bad = parse_json(_query_export(self.bundle["sourceDigest"]))
        bad["source"]["operation"] = "other"
        weft = _RustWeftModule(self.bundle, canonical_json(bad))
        context = GeneratedArtifactContext(
            self.context.artifact_id,
            self.context.generator,
            TargetBinding(
                self.target.id,
                self.target.profile,
                self.target.version,
                hashlib.sha256(canonical_json(binding)).hexdigest(),
            ),
        )
        with (
            patch.dict(sys.modules, {"umf_codegen": verifier, "weft": weft}),
            self.assertRaisesRegex(ValueError, "pins differ"),
        ):
            prepare_generated_table_build(self.bundle, binding, context)

    def test_real_original_deployment_and_weft_export_build_fixture(self):
        try:
            import umf_codegen
            import weft
        except ImportError as error:
            self.skipTest("requires the installed original UMF and Weft build toolchains: " + str(error))
        self.assertIn(
            getattr(weft, "__version__", None),
            {"0.4.63.dev1", "0.4.64.dev1", "0.4.65.dev1", "0.4.66.dev1", "0.4.67.dev1"},
            "select an exact frozen .63/.64/.65, accepted .66, or fresh candidate .67 Weft build",
        )
        expected_algebra_profiles = {
            "0.4.63.dev1": (4,),
            "0.4.64.dev1": (4, 5),
            "0.4.65.dev1": (4, 5, 6),
            "0.4.66.dev1": (4, 5, 6, 7),
            "0.4.67.dev1": (4, 5, 6, 7, 8),
        }[weft.__version__]
        actual_algebra_profiles = tuple(
            minor
            for minor in range(4, 9)
            if callable(getattr(weft, f"prepare_generated_read_algebra_v{minor}_json", None))
        )
        self.assertEqual(actual_algebra_profiles, expected_algebra_profiles)
        if not hasattr(weft, "prepare_table_operation_module_json"):
            self.fail("Weft table operation module API is unavailable")
        if not callable(getattr(weft, "prepare_generated_read_algebra_v4_json", None)):
            self.fail("Weft G4 v4 generated-read algebra issuer is unavailable")

        root = Path(__file__).resolve().parents[3]
        source = json.loads(
            (root / "tests/binding/fixtures/table-lifecycle-note.json").read_text()
        )
        ref = lambda element: {"module": "demo", "element": element}
        source["modules"][0]["elements"].extend(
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
        source["modules"][0]["extensions"]["umf.tables"]["commands"].append(
            {
                "version": "umf.table-operation/0.1",
                "id": "analytics",
                "parameters": [{"id": "filter", "field": ref("query_filter")}],
                "body": {
                    "kind": "query",
                    "language": "weft.pg-select/0.1",
                    "sql": "SELECT AVG(LENGTH(owner))::float8 AS average FROM notes WHERE :filter IS NULL OR owner = :filter",
                    "outputs": [
                        {"name": "average", "field": ref("computed_average")}
                    ],
                    "maxRows": 1,
                },
                "consistency": "statement",
                "replay": "none",
            }
        )
        source["vocabularies"]["umf.access"] = {"version": "0.1.0"}
        source["modules"][0]["extensions"]["umf.access"] = {
            "views": [
                {
                    "record": ref("Note"),
                    "selectedKey": {**ref("Note"), "key": "primary"},
                    "fields": [
                        {
                            "field": ref(field_id),
                            "row": {"missing": False, "null": False},
                            "create": {"missing": False, "null": False},
                            "mutable": False,
                            "generated": False,
                        }
                        for field_id in ("id", "owner")
                    ],
                }
            ],
            "columns": [],
            "search": [],
            "searchBindings": [],
        }
        source_text = json.dumps(source, ensure_ascii=False, separators=(",", ":"))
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
        self.assertEqual(deployment["status"], "compiled")
        bundle = deployment["bundle"]
        binding = {
            "version": "umf.raw-read-binding/0.1",
            "schema": configuration["schema"],
            "tables": [
                {
                    "logical": ["demo", "Note"],
                    "native": "notes",
                    "columns": [
                        {"logical": "id", "native": "id", "carrier": "string", "nullable": False},
                        {"logical": "owner", "native": "owner", "carrier": "string", "nullable": False},
                    ],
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
        query_request = {
            "version": "weft.table-operation-module/0.1",
            "target": "postgresql18",
            "module": "demo",
            "binding": binding,
        }
        prepared_query = weft.prepare_table_operation_module_json(
            canonical_json(query_request).decode("utf-8")
        ).prepare_query("analytics")
        if not callable(
            getattr(prepared_query, "export_generated_program_json", None)
        ):
            self.fail("selected Weft must expose the generated query exporter")
        context = GeneratedArtifactContext(
            "generated-fixture-1",
            GeneratorBuildFacts(
                "umf-codegen", "0.1.0a8", "c" * 64,
                "weft-sql", weft.__version__, "d" * 64,
            ),
            TargetBinding(
                "postgresql18",
                "pg18/1",
                "18",
                hashlib.sha256(canonical_json(binding)).hexdigest(),
            ),
        )
        unsigned = prepare_generated_table_build(bundle, binding, context)
        payload = parse_json(unsigned.payload_json)
        self.assertEqual(payload["executor"]["minMinor"], 4)
        self.assertEqual(payload["algebra"]["profile"], "weft.generated-read-algebra/4")
        self.assertEqual(set(payload["programs"]), {"analytics"})
        self.assertEqual(payload["source"]["sha256"], bundle["sourceDigest"])
        self.assertEqual(
            payload["source"]["bundleInputDigest"],
            hashlib.sha256(canonical_json(umf_codegen.verify_table_deployment(bundle))).hexdigest(),
        )
        descriptor = payload["programs"]["analytics"]
        exported = parse_json(dict(unsigned.files)[descriptor["programPath"]])
        self.assertEqual(exported["version"], "weft.generated-query-program/1")
        self.assertEqual(exported["readiness"], "weft.fixed-query-executable/1")
        self.assertEqual(exported["source"]["operation"], "analytics")

        ordinary_source = json.loads(json.dumps(source))
        ordinary_source["modules"][0]["extensions"]["umf.tables"]["commands"] = []
        ordinary_text = json.dumps(ordinary_source, ensure_ascii=False, separators=(",", ":"))
        ordinary_deployment = umf_codegen.compile_table_deployment(
            ordinary_text, configuration=configuration
        )
        self.assertEqual(ordinary_deployment["status"], "compiled", ordinary_deployment)
        ordinary_bundle = ordinary_deployment["bundle"]
        ordinary_binding = {
            **binding,
            "modelJson": ordinary_text,
            "modelSha256": ordinary_bundle["sourceDigest"],
            "nativeLifecycle": {
                "version": "umf.table-lifecycle/0.1",
                "module": "demo",
                "configurationDigest": ordinary_bundle["configurationDigest"],
                "deploymentDigest": ordinary_bundle["bundleDigest"],
            },
        }
        ordinary_context = GeneratedArtifactContext(
            "generated-ordinary-fixture-1",
            context.generator,
            TargetBinding(
                "postgresql18",
                "pg18/1",
                "18",
                hashlib.sha256(canonical_json(ordinary_binding)).hexdigest(),
            ),
        )
        ordinary_unsigned = prepare_generated_table_build(
            ordinary_bundle, ordinary_binding, ordinary_context
        )
        ordinary_payload = parse_json(ordinary_unsigned.payload_json)
        self.assertEqual(ordinary_payload["programs"], {})
        self.assertEqual(
            parse_json(dict(ordinary_unsigned.files)["algebra/read.json"])["readiness"],
            "weft.generated-read-executable/4",
        )


if __name__ == "__main__":
    unittest.main()
