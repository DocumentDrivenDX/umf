"""Page/6 trusted-executor preparation against the retained build artifact."""
import json
import hashlib
import unittest
from decimal import Decimal
from decimal import localcontext
from pathlib import Path

from umf_access_generated_executor import (
    GeneratedExecutionError,
    GeneratedManifest,
    GeneratedFiles,
    GeneratedOrdinaryPageCall,
    GeneratedOrdinaryPagePosition,
    GeneratedReadAnd,
    GeneratedReadAtom,
    TargetBinding,
    TrustedArtifactRef,
    canonical_json,
    prepare_generated,
)
from umf_access_generated_executor._ordinary_page import _normalize_where, _preflight_json_budget
from umf_access.unified.generated_page import valid_ordinary_page_result
from umf_access.unified.generated_page import _fits_native_type
from umf_access_generated_executor._ordinary_page import _bounded_canonical_json_size


EVIDENCE = Path(__file__).parents[3] / "docs/helix/04-build/evidence/generated-ordinary-page-v6-build-20261105"


class OrdinaryPageV6Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        manifest_value = json.loads((EVIDENCE / "manifest.json").read_bytes())
        cls.manifest = GeneratedManifest.from_json(canonical_json(manifest_value))
        cls.files = GeneratedFiles.from_mapping({
            "algebra/read.json": (EVIDENCE / "algebra/read.json").read_bytes(),
            "native/native-table-source.json": (EVIDENCE / "native/native-table-source.json").read_bytes(),
        })
        receipt = json.loads((EVIDENCE / "receipt-ref.json").read_bytes())
        manifest = cls.manifest.value
        source = manifest["source"]
        target_value = manifest["target"]
        inventory = tuple(sorted(manifest["inventory"].items()))
        trusted = TrustedArtifactRef(
            artifact_id=manifest["artifactId"],
            artifact_digest=manifest["artifactDigest"],
            receipt_digest=receipt["receiptDigest"],
            payload_digest=receipt["payloadDigest"],
            source_digest=source["sha256"],
            target_binding_digest=target_value["bindingDigest"],
            inventory=inventory,
            issuer=receipt["issuer"],
            build_id=receipt["buildId"],
        )
        target = TargetBinding(
            target_value["id"], target_value["profile"], target_value["version"], target_value["bindingDigest"]
        )
        cls.trusted = trusted
        cls.target = target
        cls.executor = prepare_generated(cls.manifest, cls.files, trusted, target)
        cls.root_id = "demo/Note"
        cls.root = cls.executor.read_algebra_json
        cls.algebra = json.loads(cls.root)
        cls.descriptor = cls.algebra["roots"][cls.root_id]["ordinaryPage"]

    def call(self, **changes):
        values = dict(root_id=self.root_id, selected_field_ids=(), where=None, size=20)
        values.update(changes)
        return GeneratedOrdinaryPageCall(**values)

    def _executor_with_algebra(self, algebra, *, profile):
        manifest = json.loads(canonical_json(self.manifest.value))
        algebra_bytes = canonical_json(algebra)
        files = GeneratedFiles.from_mapping({
            "algebra/read.json": algebra_bytes,
            "native/native-table-source.json": self.files.mapping["native/native-table-source.json"],
        })
        manifest["algebra"] = {"profile": f"weft.generated-read-algebra/{profile}", "algebraPath": "algebra/read.json"}
        manifest["executor"]["minMinor"] = profile
        manifest["executor"]["maxMinor"] = profile
        manifest["inventory"]["algebra/read.json"] = hashlib.sha256(algebra_bytes).hexdigest()
        manifest["provenance"]["receiptDigest"] = "3" * 64
        manifest.pop("artifactDigest")
        payload = dict(manifest)
        del payload["provenance"]
        payload_digest = hashlib.sha256(canonical_json(payload)).hexdigest()
        artifact_digest = hashlib.sha256(canonical_json(manifest)).hexdigest()
        manifest["artifactDigest"] = artifact_digest
        parsed_manifest = GeneratedManifest.from_json(canonical_json(manifest))
        trusted = TrustedArtifactRef(
            artifact_id=manifest["artifactId"], artifact_digest=artifact_digest,
            receipt_digest=manifest["provenance"]["receiptDigest"], payload_digest=payload_digest,
            source_digest=manifest["source"]["sha256"],
            target_binding_digest=manifest["target"]["bindingDigest"],
            inventory=tuple(sorted(manifest["inventory"].items())),
            issuer=manifest["provenance"]["issuer"], build_id=manifest["provenance"]["buildId"],
        )
        return prepare_generated(parsed_manifest, files, trusted, self.target)

    def predicate(self):
        root = self.algebra["roots"][self.root_id]
        identity = next(
            key for key, value in root["predicates"].items()
            if value["fieldId"] == "demo/owner" and value["operator"] == "eq" and value["arity"] == 1
        )
        return identity

    def test_prepare_is_owned_by_verified_executor_and_projection_slots_render_exactly(self):
        prepared = self.executor.prepare_ordinary_page(self.call())
        self.assertEqual(prepared.output_descriptors, ())
        self.assertEqual(len(prepared.page_parameters), 3)
        page = self.descriptor["page"]
        expected = page["sqlTemplate"].replace("{{PUBLIC_PROJECTION}}", "").replace("{{FILTER}}", "TRUE")
        self.assertEqual(prepared.page_sql, expected)
        call = self.call(selected_field_ids=("demo/id", "demo/owner"))
        two = self.executor.prepare_ordinary_page(call)
        root = self.algebra["roots"][self.root_id]
        projection = page["projectionSlot"]["nonemptyPrefix"] + page["projectionSlot"]["nonemptyPrefix"].join(root["fields"][field]["selectSql"] for field in call.selected_field_ids)
        expected = page["sqlTemplate"].replace("{{PUBLIC_PROJECTION}}", projection).replace("{{FILTER}}", "TRUE")
        self.assertEqual(two.page_sql, expected)
        self.assertIn('AS "__weft_page_key", "r".', two.page_sql)
        self.assertEqual(len(two.output_descriptors), 2)

    def test_executor_exposes_only_immutable_eligible_page_root_projection(self):
        roots = self.executor.ordinary_page_roots
        self.assertEqual([(item.root_id, item.module, item.record) for item in roots], [(self.root_id, "demo", "Note")])
        with self.assertRaises((AttributeError, TypeError)):
            roots[0].module = "elsewhere"

    def test_profile7_admits_combined_root_and_refuses_page_source_join_drift(self):
        algebra = json.loads(self.root)
        algebra["version"] = "weft.generated-read-algebra/7"
        algebra["readiness"] = "weft.generated-read-executable/7"
        algebra["executorAbi"] = {"major": 1, "minor": 7}
        algebra["roots"][self.root_id]["forwardConnectionSupport"] = {
            "profile": "weft.generated-forward-connection/1",
            "status": "unsupported", "reason": "ROOT_OUTSIDE_PROFILE",
        }
        fixed = algebra["roots"][self.root_id]["ordinaryPage"]["continuation"]["fixed"]
        issued_root = json.loads(canonical_json(algebra["roots"][self.root_id]))
        issued_fixed = issued_root["ordinaryPage"]["continuation"]["fixed"]
        del issued_fixed["issuedProgramDigest"]
        fixed["issuedProgramDigest"] = hashlib.sha256(canonical_json(issued_root)).hexdigest()
        executor = self._executor_with_algebra(algebra, profile=7)
        self.assertEqual(executor.read_profile, "weft.generated-read-algebra/7")
        self.assertEqual(len(executor.prepare_ordinary_page(self.call()).identity_digest), 32)
        self.assertEqual([(root.root_id, root.module, root.record) for root in executor.ordinary_page_roots], [(self.root_id, "demo", "Note")])

        altered = json.loads(canonical_json(algebra))
        altered["roots"][self.root_id]["ordinaryPage"]["page"]["fieldOutputs"][0]["nativeColumn"] = "forged"
        with self.assertRaises(GeneratedExecutionError) as refused:
            self._executor_with_algebra(altered, profile=7)
        self.assertEqual(refused.exception.code, "ARTIFACT_REFUSED")

    def test_public_result_predicate_freshly_prepares_and_checks_lookahead(self):
        call = self.call(size=1)
        prepared = self.executor.prepare_ordinary_page(call)
        page = self.descriptor["page"]
        fixed = self.descriptor["continuation"]["fixed"]

        def frame(rows):
            return {"schema": self.manifest.value["source"]["sha256"], "table": {
                "version": "umf.generated-ordinary-page-result/1",
                "sourceDigest": self.manifest.value["source"]["sha256"],
                "targetBindingDigest": self.target.binding_digest,
                "artifactDigest": self.trusted.artifact_digest,
                "receiptDigest": self.trusted.receipt_digest,
                "algebraInventoryDigest": hashlib.sha256(self.root).hexdigest(),
                "issuedProgramDigest": fixed["issuedProgramDigest"],
                "pageTemplateSha256": page["templateSha256"],
                "rootId": self.root_id, "size": 1, "selectedFieldIds": [],
                "module": "demo", "record": "Note",
                "identityDigest": prepared.identity_digest.hex(),
                "fields": [], "rows": rows,
            }}

        valid = frame([{"ordinal": 1, "key": {"string": "n1"}, "values": []}])
        self.assertTrue(valid_ordinary_page_result(valid, call, self.executor))
        bad_lookahead = frame([
            {"ordinal": 1, "key": {"string": "n1"}, "values": []},
            {"ordinal": 2, "key": {"string": 2}, "values": []},
        ])
        self.assertFalse(valid_ordinary_page_result(bad_lookahead, call, self.executor))
        bad_pin = frame([])
        bad_pin["table"]["identityDigest"] = "0" * 64
        self.assertFalse(valid_ordinary_page_result(bad_pin, call, self.executor))

    def test_page_result_reuses_decoder_domains_and_physical_bounds(self):
        self.assertFalse(_fits_native_type(2**63, {"kind": "int8"}))
        self.assertTrue(_fits_native_type(2**63 - 1, {"kind": "int8"}))
        self.assertFalse(_fits_native_type(
            Decimal("1.24"), {"kind": "numeric", "precision": 3, "scale": 1}
        ))
        self.assertTrue(_fits_native_type(
            Decimal("12.3"), {"kind": "numeric", "precision": 3, "scale": 1}
        ))

    def test_numeric_38_12_bounds_ignore_decimal_context_precision(self):
        maximum = Decimal("9" * 26 + "." + "9" * 12)
        negative_maximum = Decimal("-" + "9" * 26 + "." + "9" * 12)
        beyond = Decimal("1" + "0" * 26 + "." + "0" * 12)
        negative_beyond = Decimal("-1" + "0" * 26 + "." + "0" * 12)
        native = {"kind": "numeric", "precision": 38, "scale": 12}
        for precision in (2, 28):
            with localcontext() as context:
                context.prec = precision
                self.assertTrue(_fits_native_type(maximum, native))
                self.assertTrue(_fits_native_type(negative_maximum, native))
                self.assertFalse(_fits_native_type(beyond, native))
                self.assertFalse(_fits_native_type(negative_beyond, native))

    def test_page_result_size_accounting_is_exact_and_not_node_limited(self):
        maximum = 8 * 1024 * 1024
        wide_tree = ["x" for _ in range(150_001)]
        self.assertGreater(len(wide_tree) * 2, 250_000)
        self.assertLessEqual(_bounded_canonical_json_size(wide_tree, maximum), maximum)
        self.assertEqual(_bounded_canonical_json_size({"value": "é\\\"\n"}, 64), 20)
        self.assertEqual(_bounded_canonical_json_size("x" * (maximum - 2), maximum), maximum)
        with self.assertRaises(GeneratedExecutionError):
            _bounded_canonical_json_size("x" * (maximum - 1), maximum)

    def test_nested_filter_binding_order_and_continuation_identity_excludes_after(self):
        predicate_id = self.predicate()
        atom = lambda value: GeneratedReadAtom(predicate_id, ({"string": value},))
        term = GeneratedReadAnd((atom("alice"), atom("bob")))
        first_call = self.call(selected_field_ids=("demo/id",), where=term)
        first = self.executor.prepare_ordinary_page(first_call)
        after = GeneratedOrdinaryPagePosition(first.identity_digest, {"string": "m"}, {"string": "m"})
        resumed = self.executor.prepare_ordinary_page(self.call(selected_field_ids=("demo/id",), where=term, after=after))
        self.assertEqual(first.identity_digest, resumed.identity_digest)
        self.assertEqual(resumed.page_parameters, ("alice", "bob", "m", "m", 20))

    def test_context_drift_refuses_original_position_before_binding(self):
        predicate_id = self.predicate()
        term = GeneratedReadAtom(predicate_id, ({"string": "alice"},))
        original = self.call(selected_field_ids=("demo/id",), where=term)
        prepared = self.executor.prepare_ordinary_page(original)
        position = GeneratedOrdinaryPagePosition(prepared.identity_digest, {"string": "m"}, {"string": "m"})
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(selected_field_ids=("demo/id",), where=term, size=21, after=position))
        changed_value = GeneratedReadAtom(predicate_id, ({"string": "bob"},))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(selected_field_ids=("demo/id",), where=changed_value, after=position))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(selected_field_ids=("demo/id", "demo/owner"), where=term, after=position))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(selected_field_ids=("demo/id",), where=None, after=position))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(root_id="other/Root", after=position))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(snapshot=True))
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(size=1001))

    def test_continuation_key_and_sort_value_must_match(self):
        first = self.executor.prepare_ordinary_page(self.call())
        position = GeneratedOrdinaryPagePosition(first.identity_digest, {"string": "m"}, {"string": "n"})
        with self.assertRaises(GeneratedExecutionError):
            self.executor.prepare_ordinary_page(self.call(after=position))

    def test_call_and_position_preflight_budgets(self):
        # Call accounting includes every repeated occurrence before codec and
        # identity expansion, even when the same scalar is reused.
        predicate_id = self.predicate()
        repeated = "x" * 80_000
        term = GeneratedReadAnd(tuple(
            GeneratedReadAtom(predicate_id, ({"string": repeated},))
            for _ in range(3)
        ))
        with self.assertRaises(GeneratedExecutionError) as error:
            self.call(where=term)
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")

        # JSON escape expansion is budgeted conservatively without materializing
        # a serialized copy.
        GeneratedOrdinaryPageCall("demo/Note", (), None, 20)
        escaped = "\x01" * 180_000
        with self.assertRaises(GeneratedExecutionError) as error:
            self.call(where=GeneratedReadAtom(predicate_id, ({"string": escaped},)))
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")
        utf8_expansion = "é" * 90_000
        with self.assertRaises(GeneratedExecutionError) as error:
            self.call(where=GeneratedReadAtom(predicate_id, ({"string": utf8_expansion},)))
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")

        digest = b"d" * 32
        valid_position = GeneratedOrdinaryPagePosition(digest, {"string": "x" * 21_700}, {"string": "ok"})
        self.assertIsInstance(valid_position.key, object)
        with self.assertRaises(GeneratedExecutionError) as error:
            GeneratedOrdinaryPagePosition(digest, {"string": "x" * 22_000}, {"string": "ok"})
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")

    def test_preflight_rejects_fanout_before_iteration_and_invalid_scalars_cleanly(self):
        class NoIterTuple(tuple):
            def __iter__(self):
                raise AssertionError("oversized tuple was iterated")

        oversized_tuple = NoIterTuple(("demo/id",) * 200_000)
        with self.assertRaises(GeneratedExecutionError) as error:
            GeneratedOrdinaryPageCall("demo/Note", oversized_tuple, None, 20)
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")

        class NoItems(dict):
            def items(self):
                raise AssertionError("oversized mapping was expanded")

        oversized_mapping = NoItems({str(index): None for index in range(5_000)})
        with self.assertRaises(GeneratedExecutionError) as error:
            _preflight_json_budget(oversized_mapping, 1024 * 1024)
        self.assertEqual(error.exception.code, "LIMIT_EXCEEDED")

        with self.assertRaises(GeneratedExecutionError) as error:
            GeneratedOrdinaryPageCall("demo/Note", ("\ud800",), None, 20)
        self.assertEqual(error.exception.code, "INVALID")
        with self.assertRaises(GeneratedExecutionError) as error:
            GeneratedOrdinaryPageCall("demo/Note", (), None, 10**5000)
        self.assertEqual(error.exception.code, "INVALID")
        self.assertEqual(GeneratedOrdinaryPageCall("demo/Note", (), None, 1).size, 1)
        self.assertEqual(GeneratedOrdinaryPageCall("demo/Note", (), None, 1000).size, 1000)

    def test_closed_wire_roundtrip_keeps_more_than_eight_fields_and_near_budget_call(self):
        # Page selection follows the issued inventory and logical call budget;
        # the v2 terminal's eight-field cap does not apply here.
        selected = tuple(f"demo/f{index}-" + ("x" * 4_000) for index in range(20))
        call = self.call(selected_field_ids=selected)
        self.assertEqual(GeneratedOrdinaryPageCall.from_mapping(call.to_mapping()), call)
        self.assertGreater(len(selected), 8)

        large = self.call(where=GeneratedReadAtom(self.predicate(), ({"string": "y" * 145_000},)))
        self.assertEqual(GeneratedOrdinaryPageCall.from_mapping(large.to_mapping()), large)

    def test_closed_wire_roundtrip_position_and_refuses_malformed_bounds(self):
        term = GeneratedReadAtom(self.predicate(), ({"string": "a"},))
        initial = self.call(selected_field_ids=("demo/id",), where=term)
        identity = self.executor.prepare_ordinary_page(initial).identity_digest
        position = GeneratedOrdinaryPagePosition(identity, {"string": "z" * 10_000}, {"string": "z" * 10_000})
        resumed = self.call(selected_field_ids=initial.selected_field_ids, where=term, after=position)
        self.assertEqual(GeneratedOrdinaryPageCall.from_mapping(resumed.to_mapping()), resumed)
        malformed = resumed.to_mapping()
        malformed["unexpected"] = True
        with self.assertRaises(GeneratedExecutionError):
            GeneratedOrdinaryPageCall.from_mapping(malformed)
        malformed = resumed.to_mapping()
        malformed["after"]["identityDigest"] = "A" * 64
        with self.assertRaises(GeneratedExecutionError):
            GeneratedOrdinaryPageCall.from_mapping(malformed)

    def test_issued_template_and_target_drift_fail_artifact_admission(self):
        altered = self.files.mapping["algebra/read.json"].replace(b"LIMIT (%s", b"LIMIT  (%s", 1)
        files = GeneratedFiles.from_mapping({
            **dict(self.files.mapping),
            "algebra/read.json": altered,
        })
        with self.assertRaises(GeneratedExecutionError):
            prepare_generated(self.manifest, files, self.trusted, self.target)
        changed_target = TargetBinding(
            self.target.id, self.target.profile, self.target.version, "0" * 64
        )
        with self.assertRaises(GeneratedExecutionError):
            prepare_generated(self.manifest, self.files, self.trusted, changed_target)

    def test_continuation_filter_identity_uses_codec_normalized_values(self):
        codec = {
            "profile": "weft.query-codec-instructions/1",
            "steps": [
                {"op": "require-exact-wrapper", "wrapper": "decimalToken", "nullable": False},
                {"op": "parse-carrier", "carrier": "decimal", "profile": "weft.exact-coefficient/1", "scale": 2, "precision": 8, "maxTokenBytes": 4000000},
                {"op": "check-refinements", "carrier": "decimal", "length": None, "integerWidth": None, "range": None, "allowedIdentities": None},
                {"op": "normalize-native-query-value", "carrier": "decimal", "mode": "canonical-scaled-decimal"},
            ],
        }
        root = {
            "fields": {"demo/amount": {"output": {"carrier": "decimal", "nullable": False}}},
            "predicates": {"p_amount": {"fieldId": "demo/amount", "arity": 1, "codec": codec}},
        }
        first_tree, first_values = _normalize_where(GeneratedReadAtom("p_amount", ({"decimalToken": "1000.00"},)), root)
        second_tree, second_values = _normalize_where(GeneratedReadAtom("p_amount", ({"decimalToken": "1000"},)), root)
        self.assertEqual(first_tree, second_tree)
        self.assertEqual(first_values, second_values)


if __name__ == "__main__":
    unittest.main()
