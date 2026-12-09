"""Genuine Weft66 combined Page/forward admission fixture checks."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import unittest

from umf_access_generated_executor import (
    GeneratedFiles,
    GeneratedForwardConnectionCall,
    GeneratedManifest,
    GeneratedOrdinaryPageCall,
    TargetBinding,
    TrustedArtifactRef,
    canonical_json,
    prepare_generated,
)
from umf_access.unified.generated_page import valid_ordinary_page_result


FIXTURE = Path(__file__).parent / "fixtures/generated-page7-combined"


class OrdinaryPageV7CombinedTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = json.loads((FIXTURE / "build-report.json").read_bytes())
        cls.manifest = GeneratedManifest.from_json(canonical_json(
            json.loads((FIXTURE / "artifact/manifest.json").read_bytes())
        ))
        cls.files = GeneratedFiles.from_mapping({
            "algebra/read.json": (FIXTURE / "artifact/algebra/read.json").read_bytes(),
            "native/native-table-source.json": (FIXTURE / "artifact/native/native-table-source.json").read_bytes(),
        })
        trusted_value = json.loads((FIXTURE / "trusted-artifact.json").read_bytes())
        cls.trusted = TrustedArtifactRef(
            artifact_id=trusted_value["artifactId"],
            artifact_digest=trusted_value["artifactDigest"],
            receipt_digest=trusted_value["receiptDigest"],
            payload_digest=trusted_value["payloadDigest"],
            source_digest=trusted_value["sourceDigest"],
            target_binding_digest=trusted_value["targetBindingDigest"],
            inventory=tuple((name, digest) for name, digest in trusted_value["inventory"]),
            issuer=trusted_value["issuer"],
            build_id=trusted_value["buildId"],
        )
        target_value = json.loads((FIXTURE / "target.json").read_bytes())
        cls.target = TargetBinding(
            target_value["id"], target_value["profile"], target_value["version"],
            target_value["bindingDigest"],
        )
        cls.executor = prepare_generated(cls.manifest, cls.files, cls.trusted, cls.target)

    def test_actual_weft66_issued_root_admits_both_binders(self):
        report = self.report
        self.assertEqual(report["weftVersion"], "0.4.66.dev1")
        self.assertEqual(report["algebraRootIds"], ["demo/Note"])
        self.assertEqual(report["rootCapabilities"]["demo/Note"], {
            "page": "eligible", "forward": "eligible",
        })
        root = self.executor.ordinary_page_roots[0]
        self.assertEqual((root.root_id, root.module, root.record), ("demo/Note", "demo", "Note"))
        page = self.executor.prepare_ordinary_page(
            GeneratedOrdinaryPageCall("demo/Note", (), None, 2)
        )
        self.assertEqual(page.output_descriptors, ())
        forward = self.executor.bind_forward_connection(
            GeneratedForwardConnectionCall("demo", "Note", None, None, 2, None)
        )
        self.assertEqual(forward.first, 2)

    def test_result_validator_accepts_native_tuple_fields_and_checks_order(self):
        call = GeneratedOrdinaryPageCall("demo/Note", ("demo/id", "demo/owner"), None, 1)
        prepared = self.executor.prepare_ordinary_page(call)
        algebra_raw = self.files.mapping["algebra/read.json"]
        algebra = json.loads(algebra_raw)
        root = algebra["roots"]["demo/Note"]
        support = root["ordinaryPage"]
        page = support["page"]
        fixed = support["continuation"]["fixed"]
        output_by_id = {item["fieldId"]: item for item in page["fieldOutputs"]}
        fields = tuple({
            "field": output_by_id[field_id]["sourceField"],
            "output": output_by_id[field_id]["output"],
        } for field_id in call.selected_field_ids)
        table = {
            "version": "umf.generated-ordinary-page-result/1",
            "sourceDigest": self.trusted.source_digest,
            "targetBindingDigest": self.target.binding_digest,
            "artifactDigest": self.trusted.artifact_digest,
            "receiptDigest": self.trusted.receipt_digest,
            "algebraInventoryDigest": hashlib.sha256(algebra_raw).hexdigest(),
            "issuedProgramDigest": fixed["issuedProgramDigest"],
            "pageTemplateSha256": page["templateSha256"],
            "rootId": call.root_id,
            "size": call.size,
            "selectedFieldIds": list(call.selected_field_ids),
            "module": "demo",
            "record": "Note",
            "identityDigest": prepared.identity_digest.hex(),
            "fields": fields,
            "rows": ({
                "ordinal": 1,
                "key": {"string": "n1"},
                "values": ({"string": "n1"}, {"string": "alice"}),
            },),
        }
        result = {"schema": self.trusted.source_digest, "table": table}
        self.assertTrue(valid_ordinary_page_result(result, call, self.executor))
        table["fields"] = tuple(reversed(fields))
        self.assertFalse(valid_ordinary_page_result(result, call, self.executor))


if __name__ == "__main__":
    unittest.main()
