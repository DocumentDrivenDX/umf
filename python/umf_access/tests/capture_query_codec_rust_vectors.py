# SPDX-License-Identifier: MIT OR Apache-2.0
"""Capture real Rust PreparedQuery exports and bind outcomes for codec parity."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

import weft

from umf_access_generated_executor._canonical import canonical_json, parse_json


ROOT = Path(__file__).resolve().parents[3]


def field(identity: str, scalar: str, *, nullable: bool = False, facets=None, allowed=None):
    result = {
        "id": identity,
        "name": identity,
        "kind": "field",
        "scalarType": scalar,
        "cardinality": "one",
        "nullability": "absent-allowed" if nullable else "required",
        "extensions": {},
    }
    if facets is not None:
        result["facets"] = facets
    if allowed is not None:
        result["allowedValues"] = allowed
    return result


def _input_map():
    return {
        "p_boolean": {"boolean": True},
        "p_string": {"string": "𝄞"},
        "p_integer": {"integerToken": "0"},
        "p_decimal": {"decimalToken": "1.27"},
        "p_float": {"floatToken": "-0.0"},
        "p_nullable_boolean": None,
    }


def _cases():
    cases = []

    def add(name: str, parameter: str | None = None, value=None, *, malformed: str | None = None):
        inputs = _input_map()
        if parameter is not None:
            inputs[parameter] = value
        raw = malformed or canonical_json({"inputs": inputs}).decode("utf-8")
        cases.append((name, raw))

    add("all-defaults")
    add("nullable-null", "p_nullable_boolean", None)
    add("nullable-false", "p_nullable_boolean", {"boolean": False})
    add("boolean-false", "p_boolean", {"boolean": False})
    add("boolean-wrong-wrapper", "p_boolean", {"string": "true"})
    add("string-enum-supplementary", "p_string", {"string": "𝄞"})
    add("string-enum-ascii", "p_string", {"string": "x"})
    add("string-length-refusal", "p_string", {"string": "𝄞xy"})
    add("string-enum-refusal", "p_string", {"string": "y"})
    add(
        "string-lone-surrogate-refusal",
        malformed='{"inputs":{"p_boolean":{"boolean":true},"p_string":{"string":"\\ud800"},"p_integer":{"integerToken":"0"},"p_decimal":{"decimalToken":"1.27"},"p_float":{"floatToken":"-0.0"},"p_nullable_boolean":null}}',
    )
    add("integer-negative-zero", "p_integer", {"integerToken": "-0"})
    add("integer-scientific-integral", "p_integer", {"integerToken": "1.00e3"})
    add("integer-above-js-safe", "p_integer", {"integerToken": "9007199254740993"})
    add("integer-high-width", "p_integer", {"integerToken": "1e1000"})
    add("integer-width-refusal", "p_integer", {"integerToken": "1e2000"})
    add("integer-fraction-refusal", "p_integer", {"integerToken": "1.5"})
    add("integer-leading-zero-refusal", "p_integer", {"integerToken": "01"})
    add("integer-zero-malformed-exponent-refusal", "p_integer", {"integerToken": "0e+"})
    add("integer-trailing-decimal-refusal", "p_integer", {"integerToken": "1."})
    add("decimal-trailing-zero", "p_decimal", {"decimalToken": "1.230"})
    add("decimal-negative-zero", "p_decimal", {"decimalToken": "-0.00"})
    add("decimal-width-boundary", "p_decimal", {"decimalToken": "1.27"})
    add("decimal-range-refusal", "p_decimal", {"decimalToken": "10.01"})
    add("decimal-scale-refusal", "p_decimal", {"decimalToken": "1.231"})
    add("decimal-zero-malformed-exponent-refusal", "p_decimal", {"decimalToken": "0e+"})
    add("float-negative-zero-token", "p_float", {"floatToken": "-0.0"})
    add("float-positive-zero-token", "p_float", {"floatToken": "0"})
    add("float-positive-zero-decimal-token", "p_float", {"floatToken": "0.0"})
    add("float-enum-refusal", "p_float", {"floatToken": "1.5"})
    add("float-overflow-refusal", "p_float", {"floatToken": "1e4000"})
    add("float-nan-refusal", "p_float", {"floatToken": "NaN"})
    add("float-infinity-refusal", "p_float", {"floatToken": "Infinity"})
    add("float-space-refusal", "p_float", {"floatToken": " 1.0"})
    add("float-underscore-refusal", "p_float", {"floatToken": "1_0"})
    return cases


def capture() -> dict[str, object]:
    source = json.loads(
        (ROOT / "tests/binding/fixtures/table-lifecycle-note.json").read_text()
    )
    module = source["modules"][0]
    module["elements"].extend(
        [
            field("p_boolean", "boolean"),
            field(
                "p_string",
                "string",
                facets={"length": {"unit": "unicode-scalar", "min": 1, "max": 2}},
                allowed=[{"string": "𝄞"}, {"string": "x"}],
            ),
            field(
                "p_integer",
                "integer",
                facets={
                    "integerWidth": {"bits": 4097, "signed": True},
                    "range": {
                        "min": {"integerToken": "-5"},
                        "minInclusive": True,
                        "max": {"integerToken": "1e1000"},
                        "maxInclusive": True,
                    },
                },
            ),
            field(
                "p_decimal",
                "decimal",
                facets={
                    "precision": 8,
                    "scale": 2,
                    "range": {
                        "min": {"decimalToken": "0.00"},
                        "minInclusive": True,
                        "max": {"decimalToken": "10.00"},
                        "maxInclusive": True,
                    },
                },
            ),
            field("p_float", "float", allowed=[{"floatToken": "-0.0"}]),
            field("p_nullable_boolean", "boolean", nullable=True),
        ]
    )
    ref = lambda identity: {"module": "demo", "element": identity}
    parameter_ids = [
        "p_boolean",
        "p_string",
        "p_integer",
        "p_decimal",
        "p_float",
        "p_nullable_boolean",
    ]
    query_sql = (
        "SELECT 'fixed' AS id FROM notes WHERE :p_boolean IS NOT NULL "
        "AND :p_string IS NOT NULL AND :p_integer IS NOT NULL "
        "AND :p_decimal IS NOT NULL AND :p_float IS NOT NULL "
        "AND (:p_nullable_boolean IS NULL OR :p_nullable_boolean IS NOT NULL)"
    )
    module["extensions"]["umf.tables"]["commands"].append(
        {
            "version": "umf.table-operation/0.1",
            "id": "codec_vectors",
            "parameters": [
                {"id": identity, "field": ref(identity)}
                for identity in parameter_ids
            ],
            "body": {
                "kind": "query",
                "language": "weft.pg-select/0.1",
                "sql": query_sql,
                "outputs": [{"name": "id", "field": ref("id")}],
                "maxRows": 10,
            },
            "consistency": "statement",
            "replay": "none",
        }
    )
    source_text = json.dumps(source, ensure_ascii=False, separators=(",", ":"))
    configuration = {
        "module": "demo",
        "schema": "codec_vectors_schema",
        "ownerRole": "codec_vectors_owner",
        "personRole": "codec_vectors_person",
        "batchRole": "codec_vectors_batch",
        "groupRoles": {},
    }
    source_digest = hashlib.sha256(source_text.encode("utf-8")).hexdigest()
    configuration_digest = hashlib.sha256(canonical_json(configuration)).hexdigest()
    deployment_digest = hashlib.sha256(
        canonical_json(
            {
                "sourceDigest": source_digest,
                "configurationDigest": configuration_digest,
                "profile": "postgresql18/0.1",
            }
        )
    ).hexdigest()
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
        "modelSha256": source_digest,
        "nativeLifecycle": {
            "version": "umf.table-lifecycle/0.1",
            "module": "demo",
            "configurationDigest": configuration_digest,
            "deploymentDigest": deployment_digest,
        },
    }
    module_request = {
        "version": "weft.table-operation-module/0.1",
        "target": "postgresql18",
        "module": "demo",
        "binding": binding,
    }
    prepared_module = weft.prepare_table_operation_module_json(
        canonical_json(module_request).decode("utf-8")
    )
    prepared_query = prepared_module.prepare_query("codec_vectors")
    exported = prepared_query.export_generated_program_json()
    if type(exported) is not str:
        raise AssertionError("Rust exporter did not return UTF-8 JSON text")
    export_value = parse_json(exported)
    cases = []
    for name, input_json in _cases():
        result = parse_json(prepared_query.bind_json(input_json))
        accepted = result.get("status") != "error" and isinstance(
            result.get("nativeInputs"), list
        )
        native_inputs = result.get("nativeInputs") if accepted else None
        cases.append(
            {
                "case": name,
                "export": exported,
                "inputsJson": input_json,
                "rustNativeInputs": native_inputs,
                "rustAccepted": accepted,
            }
        )
    return {
        "version": "umf.query-codec-rust-vectors/1",
        "sourceDigest": source_digest,
        "programDigest": export_value["programDigest"],
        "cases": cases,
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    options = parser.parse_args()
    output = canonical_json(capture())
    options.output.parent.mkdir(parents=True, exist_ok=True)
    options.output.write_bytes(output + b"\n")
    print(json.dumps({"cases": len(parse_json(output)["cases"]), "sha256": hashlib.sha256(output).hexdigest()}))


if __name__ == "__main__":
    main()
