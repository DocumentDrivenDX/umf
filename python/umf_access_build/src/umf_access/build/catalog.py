# SPDX-License-Identifier: MIT OR Apache-2.0
"""Capture explicit trusted Python modules and publish deterministic stage-two files.

Only the build tool imports declarations and Weft. Runtime code contains inert
catalog artifacts and explicit model references; it never imports declarations.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib
import importlib.metadata
import inspect
import json
import keyword
import os
import re
import shutil
import sys
import tempfile
from collections.abc import Mapping
from contextlib import contextmanager
from dataclasses import replace
from pathlib import Path
from threading import Lock
from types import UnionType
from typing import Annotated, Any, Union, cast, get_args, get_origin

from pydantic import create_model

from ..capture import ProjectionRef, capture
from ..codec_support import make_projection_model, make_scalar_projection_model
from ..dsl import (
    FieldRef,
    Node,
    RecordRef,
    nullable_join_owners,
    render_logical,
    render_related_logical,
)
from ..engine_catalog import EngineRead
from ..manifest_commands import manifest_registry
from ..native_program import NativeProgram, program_json
from ..related_keys import key_descriptor, make_related_result_model, validate_decoder
from ..reviewed import (
    CatalogRead,
    ReadBuildError,
    ReadCompiler,
    ReviewedSQL,
    captured_source,
)
from ..types import MISSING, RUNTIME_IDENTITY, ActionRef, StrictModel
from .approximate import require_approximate_profile
from .commands import emit_command
from .privileges import privilege_report
from .search import emit_search

OWNED = (
    "queries.py",
    "generated_models.py",
    "_umf/catalog.json",
    "_umf/catalog-manifest.json",
    "_umf/privileges.json",
)


class CatalogBuildError(ValueError):
    def __init__(self, message: str, *, code: str | None = None, **metadata: object):
        super().__init__(message)
        self.code = code
        self.metadata = metadata


_owned_destinations: set[Path] = set()
_destination_lock = Lock()


@contextmanager
def _own_destination(root: Path, package: object):
    if (
        type(package) is not str
        or not re.fullmatch(r"[a-z][a-z0-9_]*", package)
        or keyword.iskeyword(package)
    ):
        raise CatalogBuildError("explicit generated package required")
    destination = (root / package).resolve()
    with _destination_lock:
        if destination in _owned_destinations:
            raise CatalogBuildError(
                "output already has a cooperating operation", code="OUTPUT_BUSY"
            )
        _owned_destinations.add(destination)
    try:
        yield
    finally:
        with _destination_lock:
            _owned_destinations.remove(destination)


def _json(value: object) -> str:
    return json.dumps(
        value,
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
        allow_nan=False,
    )


def _generated_read_models(
    targets: list[dict[str, Any]],
    records: dict[tuple[str, str], type],
    weft_pin: object,
    read_profile: str = "v4",
) -> tuple[bytes, list[dict[str, Any]]]:
    """Emit typed per-client facades from exact Rust-issued read algebra IDs."""
    from umf_access_generated_executor._canonical import canonical_json, parse_json

    from .generated_native import _issue_read_algebra

    clients: list[dict[str, Any]] = []
    declarations: list[str] = []
    column_types: dict[tuple[str, str], dict[str, str]] = {}
    key_type_names: dict[tuple[str, str], str] = {}
    for target in targets:
        if target.get("kind") not in ("postgresql", "lakebase"):
            continue
        binding = target.get("binding")
        if not isinstance(binding, dict):
            continue
        lifecycle = binding.get("nativeLifecycle")
        if not isinstance(lifecycle, dict):
            # Legacy reviewed-query targets keep their current generated catalog.
            continue
        if set(lifecycle) != {"version", "module", "configurationDigest", "deploymentDigest"}:
            raise CatalogBuildError("generated read requires an exact native lifecycle pin")
        if (
            type(weft_pin) is not dict
            or weft_pin.get("distribution") != "weft-sql"
            or type(weft_pin.get("version")) is not str
        ):
            raise CatalogBuildError("generated read facade requires a pinned Weft build distribution")
        try:
            if importlib.metadata.version("weft-sql") != weft_pin["version"]:
                raise CatalogBuildError("WEFT_BLOCKED: installed Rust Weft differs from the generated model pin")
            import weft
        except ImportError as error:
            raise CatalogBuildError("generated read facade requires build-time Rust Weft") from error
        if getattr(weft, "__version__", None) != weft_pin["version"]:
            raise CatalogBuildError("WEFT_BLOCKED: imported Rust Weft version differs from the generated model pin")
        module_id = lifecycle.get("module")
        profile = "postgresql18" if target["kind"] == "postgresql" else "lakebase18"
        binding_digest = hashlib.sha256(canonical_json(binding)).hexdigest()
        source_digest = binding.get("modelSha256")
        target_id = target.get("id")
        native_source3: Mapping[str, object] | None = None
        if read_profile == "v8":
            bundle = target.get("deploymentBundle")
            if not isinstance(bundle, Mapping):
                raise CatalogBuildError("generated read v8 requires the exact original deployment bundle")
            try:
                import umf_codegen
                from .generated_native import _native_source

                verified_bundle = umf_codegen.verify_table_deployment(dict(bundle))
                if canonical_json(verified_bundle) != canonical_json(bundle):
                    raise ValueError("installed UMF codegen changed the deployment bundle")
                projected, _document_id, _core_version, module_ids, _bundle_input_digest, _operations = _native_source(
                    cast(Mapping[str, object], verified_bundle),
                    parse_json,
                    canonical_json,
                    relationship_binding=cast(Mapping[str, object], binding),
                )
                projected_configuration = projected.get("configuration")
                if (
                    projected.get("sourceDigest") != source_digest
                    or module_id not in module_ids
                    or not isinstance(projected_configuration, Mapping)
                    or projected_configuration.get("module") != module_id
                    or projected_configuration.get("schema") != binding.get("schema")
                    or projected.get("configurationDigest") != lifecycle.get("configurationDigest")
                    or projected.get("bundleDigest") != lifecycle.get("deploymentDigest")
                    or projected.get("version") != "umf.native-table-source/3"
                    or verified_bundle.get("source", {}).get("utf8") != binding.get("modelJson")
                ):
                    raise ValueError("verified native-source3 differs from exact source/lifecycle pins")
                native_source3 = cast(Mapping[str, object], projected)
            except Exception as error:
                raise CatalogBuildError("UMF codegen refused the exact v8 deployment bundle/source") from error
        try:
            algebra_bytes, algebra, algebra_version = _issue_read_algebra(
                weft,
                target_id=profile,
                binding=binding,
                module=module_id,
                source_digest=source_digest,
                binding_digest=binding_digest,
                canonical_json=canonical_json,
                parse_json=parse_json,
                profile=read_profile,
                native_source3=native_source3,
            )
        except Exception as error:
            raise CatalogBuildError("Rust Weft refused generated Record model metadata") from error
        if (
            algebra.get("version") != f"weft.generated-read-algebra/{algebra_version}"
            or algebra.get("readiness") != f"weft.generated-read-executable/{algebra_version}"
            or algebra.get("source") != {"modelSha256": source_digest, "module": module_id}
            or algebra.get("target") != {
                "id": profile,
                "modelSha256": source_digest,
                "bindingDigest": binding_digest,
            }
            or canonical_json(algebra) != algebra_bytes
            or type(target_id) is not str
            or not target_id
            or not isinstance(algebra.get("roots"), dict)
        ):
            raise CatalogBuildError("Rust Weft algebra does not pin the exact generated model binding")
        algebra_digest = hashlib.sha256(algebra_bytes).hexdigest()
        algebra_version = int(algebra["version"].rsplit("/", 1)[-1])
        root_declarations: list[str] = []
        root_metadata: list[dict[str, Any]] = []
        for root_key, root in algebra.get("roots", {}).items():
            raw_module, raw_record = root.get("module"), root.get("record")
            if any(type(value) is not str or not value for value in (raw_module, raw_record)):
                raise CatalogBuildError("Rust generated root identity is malformed")
            escape = lambda part: part.replace("~", "~0").replace("/", "~1")
            if root_key != escape(raw_module) + "/" + escape(raw_record):
                raise CatalogBuildError("Rust generated root key differs from raw Record identity")
            row_type = records.get((raw_module, raw_record))
            if row_type is None:
                raise CatalogBuildError("Rust-admitted Record root is absent from the generated SDK")
            if raw_module != module_id:
                raise CatalogBuildError("Rust root escaped the selected generated module")
            fields = root.get("fields")
            default_selection = root.get("defaultSelection")
            members = getattr(row_type, "UMF_FIELDS", None)
            if (
                not isinstance(fields, dict)
                or type(default_selection) is not list
                or any(type(field_id) is not str for field_id in default_selection)
                or len(set(default_selection)) != len(default_selection)
                or type(members) is not tuple
                or set(default_selection) != set(fields)
            ):
                raise CatalogBuildError("stage-one Record lacks exact field/member metadata")
            max_rows = root.get("maxRows")
            if type(max_rows) is not int or not 1 <= max_rows <= 1000:
                raise CatalogBuildError("Rust read root has an unsupported row bound")
            attributes: dict[tuple[str, str], str] = {}
            member_order: list[tuple[str, str]] = []
            for member in members:
                if type(member) is not tuple or len(member) != 3:
                    raise CatalogBuildError("stage-one UMF_FIELDS entry differs")
                field_module, field_element, attribute = member
                if any(type(value) is not str or not value for value in member):
                    raise CatalogBuildError("stage-one UMF_FIELDS identity differs")
                identity = (field_module, field_element)
                if identity in attributes:
                    raise CatalogBuildError("duplicate qualified Record member identity")
                attributes[identity] = attribute
                member_order.append(identity)

            def qualified(identity: tuple[str, str], _escape=escape) -> str:
                return _escape(identity[0]) + "/" + _escape(identity[1])

            expected_default = [qualified(identity) for identity in member_order]
            if default_selection != expected_default:
                raise CatalogBuildError("Rust default selection differs from complete stage-one Record field order")
            predicate_map: dict[str, dict[str, str]] = {}
            for predicate_id, predicate in root.get("predicates", {}).items():
                field_id, operator = predicate.get("fieldId"), predicate.get("operator")
                if type(field_id) is not str or type(operator) is not str:
                    raise CatalogBuildError("Rust predicate descriptor is malformed")
                if operator in ("eq", "ne", "lt", "le", "gt", "ge", "is-null", "is-not-null"):
                    operations = predicate_map.setdefault(field_id, {})
                    if operator in operations:
                        raise CatalogBuildError("Rust emitted duplicate Field predicate operations")
                    operations[operator] = predicate_id
            order_map: dict[str, dict[str, str]] = {}
            for order_id, order in root.get("orders", {}).items():
                field_id, direction = order.get("fieldId"), order.get("direction")
                if type(field_id) is not str or direction not in ("asc", "desc"):
                    raise CatalogBuildError("Rust order descriptor is malformed")
                directions = order_map.setdefault(field_id, {})
                if direction in directions:
                    raise CatalogBuildError("Rust emitted duplicate Field ordering directions")
                directions[direction] = order_id
            field_lines: list[str] = []
            default_fields: list[str] = []
            for field_id in default_selection:
                descriptor = fields.get(field_id)
                source_field = descriptor.get("sourceField") if isinstance(descriptor, dict) else None
                if not isinstance(source_field, dict):
                    raise CatalogBuildError("Rust Field source reference is malformed")
                identity = (source_field.get("module"), source_field.get("element"))
                attribute = attributes.get(identity)
                if attribute is None or qualified(identity) != field_id:
                    raise CatalogBuildError("Rust Field lacks exact stage-one Row attribute mapping")
                column = getattr(getattr(row_type, "c", None), attribute, None)
                field_ref = getattr(column, "ref", None)
                if (getattr(field_ref, "field_module", None), getattr(field_ref, "field", None)) != identity:
                    raise CatalogBuildError("stage-one Column identity differs from Rust Field")
                model_fields = getattr(row_type, "model_fields", None)
                model_field = model_fields.get(attribute) if isinstance(model_fields, dict) else None
                annotation = getattr(model_field, "annotation", None)
                if annotation is None:
                    raise CatalogBuildError("stage-one Record lacks exact row-field typing metadata")
                carrier = descriptor.get("output", {}).get("carrier")
                if type(carrier) is not str or not carrier:
                    raise CatalogBuildError("Rust Field output carrier absent")
                python_type = _generated_read_type(
                    annotation, carrier, row_type.__module__.rsplit(".", 1)[0]
                )
                column_types.setdefault((raw_module, raw_record), {})[attribute] = python_type
                field_lines.append(
                    "GeneratedFieldBinding("
                    f"field={row_type.__name__}.c.{attribute}.ref, attribute={attribute!r}, carrier={carrier!r}, "
                    f"output={descriptor['output']!r}, predicates={predicate_map.get(field_id, {})!r}, "
                    f"orders={order_map.get(field_id, {})!r})"
                )
                default_fields.append(f"{row_type.__name__}.c.{attribute}.ref")
            key_type_name = "None"
            key_id: str | None = None
            ordinary_page_typed = False
            if algebra_version >= 3:
                record_ref = getattr(getattr(row_type, "objects", None), "ref", None)
                key_id = getattr(record_ref, "key_id", None)
                source = getattr(row_type, "UMF_SOURCE", None)
                if type(key_id) is not str or not key_id or source is None:
                    raise CatalogBuildError("stage-one Record lacks its selected source Key identity")
                key_module = importlib.import_module(
                    row_type.__module__.rsplit(".", 1)[0] + ".keys"
                )
                key_identity = {
                    "documentId": source.document_id,
                    "coreVersion": source.core_version,
                    "module": raw_module,
                    "element": raw_record,
                    "key": key_id,
                }
                key_types = [
                    value
                    for value in vars(key_module).values()
                    if isinstance(value, type)
                    and issubclass(value, StrictModel)
                    and getattr(value, "UMF_KEY", False)
                    and dict(getattr(value, "KEY_IDENTITY", {})) == key_identity
                    and getattr(value, "UMF_SOURCE", None) == source
                ]
                if len(key_types) != 1:
                    raise CatalogBuildError("stage-one selected original Key class is absent or ambiguous")
                key_type = key_types[0]
                key_fields = getattr(key_type, "UMF_FIELDS", None)
                primary_key = root.get("primaryKey")
                if type(key_fields) is not tuple or type(primary_key) is not list:
                    raise CatalogBuildError("Rust v2 algebra or stage-one Key field order is absent")
                issued_key_fields = []
                for component in primary_key:
                    if not isinstance(component, dict) or type(component.get("fieldId")) is not str:
                        raise CatalogBuildError("Rust v2 primary Key component is malformed")
                    issued_field = fields.get(component["fieldId"])
                    source_field = issued_field.get("sourceField") if isinstance(issued_field, dict) else None
                    if not isinstance(source_field, dict):
                        raise CatalogBuildError("Rust v2 primary Key component lacks source Field metadata")
                    issued_key_fields.append((source_field.get("module"), source_field.get("element")))
                source_key_fields = []
                for member in key_fields:
                    if type(member) is not tuple or len(member) != 3:
                        raise CatalogBuildError("stage-one selected Key field metadata differs")
                    source_key_fields.append((member[0], member[1]))
                if issued_key_fields != source_key_fields:
                    raise CatalogBuildError("Rust primary Key order differs from the original stage-one Key")
                if algebra_version in {6, 7, 8}:
                    page_support = root.get("ordinaryPage")
                    if not isinstance(page_support, dict):
                        raise CatalogBuildError("Rust ordinary Page inventory is missing or malformed")
                    if isinstance(page_support, dict) and page_support.get("status") == "eligible":
                        if len(source_key_fields) != 1:
                            raise CatalogBuildError("eligible Rust ordinary Page requires exactly one source Key Field")
                        page_key = page_support.get("key", {})
                        page_key_field = page_key.get("fieldId") if isinstance(page_key, dict) else None
                        page_field = fields.get(page_key_field) if type(page_key_field) is str else None
                        page_source_field = page_field.get("sourceField") if isinstance(page_field, dict) else None
                        if (
                            not isinstance(page_source_field, dict)
                            or (page_source_field.get("module"), page_source_field.get("element")) != source_key_fields[0]
                        ):
                            raise CatalogBuildError("Rust ordinary Page key differs from the original selected source Key")
                        ordinary_page_typed = _ordinary_page_is_typed(
                            root, binding=binding, module=raw_module, record=raw_record,
                            source_digest=source_digest, target_id=profile,
                            binding_digest=binding_digest,
                            allow_field_name_binding=algebra_version == 8,
                        )
                    else:
                        # Validate a closed unsupported disposition while
                        # keeping ordinary Record reads available.
                        ordinary_page_typed = _ordinary_page_is_typed(
                            root, binding=binding, module=raw_module, record=raw_record,
                            source_digest=source_digest, target_id=profile,
                            binding_digest=binding_digest,
                            allow_field_name_binding=False,
                        )
                key_type_name = key_type.__name__
                key_type_names[(raw_module, raw_record)] = key_type_name
            local_name = f"_facade_{len(clients)}_{len(root_declarations)}"
            field_tuple = "(" + ", ".join(field_lines) + ("," if field_lines else "") + ")"
            default_tuple = "(" + ", ".join(default_fields) + ("," if default_fields else "") + ")"
            root_declarations.append(
                f"{local_name} = client.model(module={raw_module!r}, record={raw_record!r}, "
                f"row_type={row_type.__name__}, fields={field_tuple}, default_selection={default_tuple}, "
                f"max_rows={max_rows!r}, source_digest={source_digest!r}, "
                f"target_binding_digest={binding_digest!r}, algebra_digest={algebra_digest!r}, "
                f"key_type={key_type_name}, key_id={key_id!r})"
            )
            root_entry = {"module": raw_module, "record": raw_record, "variable": local_name}
            if algebra_version in {6, 7, 8}:
                root_entry["ordinaryPage"] = ordinary_page_typed
            if algebra_version == 8:
                root_entry["requiredJoins"] = _required_join_protocol_metadata(
                    row_type, root, raw_module, raw_record, records
                )
            root_metadata.append(root_entry)
        clients.append({
            "targetId": target_id,
            "targetProfile": profile,
            "algebraVersion": algebra_version,
            "sourceDigest": source_digest,
            "bindingDigest": binding_digest,
            "algebraDigest": algebra_digest,
            "roots": root_metadata,
        })
        if not root_metadata:
            raise CatalogBuildError("Rust-issued algebra has no Record roots in the generated SDK")
        declarations.extend(root_declarations)

    target_pins = [(client["targetProfile"], client["bindingDigest"]) for client in clients]
    if len(set(target_pins)) != len(target_pins):
        raise CatalogBuildError("duplicate generated client target binding")
    if clients:
        root_sets = [
            {(root["module"], root["record"]) for root in client["roots"]}
            for client in clients
        ]
        if any(root_set != root_sets[0] for root_set in root_sets[1:]):
            raise CatalogBuildError("generated client targets have different Record inventories")
        page_sets = [
            {(root["module"], root["record"]): root.get("ordinaryPage", False) for root in client["roots"]}
            for client in clients
        ]
        if any(page_set != page_sets[0] for page_set in page_sets[1:]):
            raise CatalogBuildError("generated client targets have different ordinary Page eligibility")
    lines = [
        "# Generated stage-two typed Record facades. Regenerate; do not edit.",
        "from __future__ import annotations",
        "from collections.abc import Awaitable, Callable, Mapping",
        "from datetime import date, datetime",
        "from decimal import Decimal",
        "from typing import Protocol, TypeVar, cast",
        "from types import SimpleNamespace",
        "from uuid import UUID",
        "from umf_access.dsl import Terminal",
        "from umf_access.unified.generated_client import GeneratedClient, GeneratedFieldBinding, GeneratedReadColumn, GeneratedReadQuery",
        "from .models import *",
        "from .keys import *",
        "from . import fields as _fields",
    ]
    if any(client["algebraVersion"] == 8 for client in clients):
        lines.append("from umf_access.dsl import RequiredJoin")
        lines.append("from typing import Literal")
        lines.append("from umf_access.unified.generated_join_query import GeneratedJoinedReadQuery")
    facade_records = {
        (meta["module"], meta["record"])
        for client in clients
        for meta in client["roots"]
    }
    # Algebra v3 is an additive successor to v2 and retains its typed terminal
    # surface (including the source Key identity used by get()).
    g3_profiles = bool(clients) and all(client["algebraVersion"] >= 2 for client in clients)
    if g3_profiles:
        lines.extend([
            "from .keys import *",
            "from typing import Any, NoReturn, overload",
            "from umf_access.dsl import Ordering, Predicate",
            "_GeneratedReadResultT = TypeVar('_GeneratedReadResultT')",
            *(
                f"_GeneratedReadT{index} = TypeVar('_GeneratedReadT{index}')"
                for index in range(1, 9)
            ),
            "",
        ])
        if any(root.get("ordinaryPage") for client in clients for root in client["roots"]):
            lines.append("from umf_access.dsl import Page, Continuation")
    for record_identity in sorted(facade_records):
        row_type = records[record_identity]
        columns_protocol = row_type.__name__ + "GeneratedColumns"
        lines.extend([
            f"class {columns_protocol}(Protocol):",
            *(
                f"    {attribute}: GeneratedReadColumn[{row_type.__name__}, {annotation}]"
                for attribute, annotation in column_types[record_identity].items()
            ),
            *(
                f"    {join['attribute']}: RequiredJoin[{row_type.__name__}, {join['targetRow']}, Any]"
                for client in clients if client["algebraVersion"] == 8
                for root in client["roots"]
                if (root["module"], root["record"]) == record_identity
                for join in root.get("requiredJoins", ())
            ),
            "",
        ])
        query_protocol = row_type.__name__ + "GeneratedQuery"
        if g3_profiles:
            key_type = key_type_names.get(record_identity)
            if key_type is None:
                raise CatalogBuildError("Rust v2 Record has no exact generated Key type")
            lines.extend([
                f"class {query_protocol}(Protocol[_GeneratedReadResultT]):",
                "    def __bool__(self) -> NoReturn: ...",
                f"    def filter(self, *predicates: Predicate[{row_type.__name__}]) -> {query_protocol}[_GeneratedReadResultT]: ...",
                f"    def where(self, *predicates: Predicate[{row_type.__name__}]) -> {query_protocol}[_GeneratedReadResultT]: ...",
            ])
            for count in range(1, 9):
                args = ", ".join(
                    f"c{index}: GeneratedReadColumn[{row_type.__name__}, _GeneratedReadT{index}]"
                    for index in range(1, count + 1)
                )
                result = "tuple[" + ", ".join(
                    f"_GeneratedReadT{index}" for index in range(1, count + 1)
                ) + "]"
                lines.extend([
                    "    @overload",
                    f"    def select(self, {args}, /) -> {query_protocol}[{result}]: ...",
                ])
            joined_target_rows = sorted({
                join["targetRow"]
                for client in clients if client["algebraVersion"] == 8
                for root in client["roots"]
                if (root["module"], root["record"]) == record_identity
                for join in root.get("requiredJoins", ()) if join["eligible"]
            })
            if len(joined_target_rows) > 1:
                join_protocol_lines = [
                    line
                    for target_row in joined_target_rows
                    for line in (
                        "    @overload",
                        f"    def join(self, relationship: RequiredJoin[{row_type.__name__}, {target_row}, Any], *, how: Literal['inner'] | None = None) -> GeneratedJoinedReadQuery[{row_type.__name__}, {target_row}, _GeneratedReadResultT]: ...",
                    )
                ]
            elif len(joined_target_rows) == 1:
                target_row = joined_target_rows[0]
                join_protocol_lines = [
                    f"    def join(self, relationship: RequiredJoin[{row_type.__name__}, {target_row}, Any], *, how: Literal['inner'] | None = None) -> GeneratedJoinedReadQuery[{row_type.__name__}, {target_row}, _GeneratedReadResultT]: ..."
                ]
            else:
                join_protocol_lines = [
                    "    def join(self, *_args: object, **_kwargs: object) -> NoReturn: ..."
                ]
            lines.extend([
                f"    def select(self, *columns: Any) -> {query_protocol}[Any]: ...",
                f"    def order_by(self, *items: Ordering[{row_type.__name__}]) -> {query_protocol}[_GeneratedReadResultT]: ...",
                f"    def limit(self, rows: int) -> {query_protocol}[_GeneratedReadResultT]: ...",
                "    def all(self) -> Terminal[list[_GeneratedReadResultT]]: ...",
                "    def first(self) -> Terminal[_GeneratedReadResultT | None]: ...",
                "    def one(self) -> Terminal[_GeneratedReadResultT]: ...",
                "    def count(self) -> Terminal[int]: ...",
                "    def exists(self) -> Terminal[bool]: ...",
                f"    def get(self, key: {key_type}) -> Terminal[{row_type.__name__}]: ...",
                (
                    f"    def page(self, *, size: int, after: Continuation[{key_type}] | None = None, snapshot: bool = False) -> Terminal[Page[_GeneratedReadResultT, {key_type}]]: ..."
                    if any(
                        root["module"] == record_identity[0]
                        and root["record"] == record_identity[1]
                        and root.get("ordinaryPage", False)
                        for client in clients for root in client["roots"]
                    )
                    else "    def page(self, *_args: object, **_kwargs: object) -> NoReturn: ..."
                ),
                *join_protocol_lines,
                "    def group_by(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "    def having(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "    def related(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "    def include_keys(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "    def search(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "    def into(self, *_args: object, **_kwargs: object) -> NoReturn: ...",
                "",
            ])
        else:
            query_protocol = "GeneratedReadQuery"
        lines.extend([
            f"class {row_type.__name__}ClientFacade(Protocol):",
            f"    c: {columns_protocol}",
            (
                f"    objects: {query_protocol}[{row_type.__name__}]"
                if g3_profiles
                else f"    objects: {query_protocol}[{row_type.__name__}, {row_type.__name__}]"
            ),
            "",
        ])
    lines.extend(["class GeneratedModels(Protocol):"])
    facade_names = sorted(
        {records[identity] for identity in facade_records},
        key=lambda cls: (cls.__module__, cls.__name__),
    )
    if facade_names:
        lines.extend(f"    {row_type.__name__}: {row_type.__name__}ClientFacade" for row_type in facade_names)
    else:
        lines.append("    pass")
    lines.extend([
        "",
        "_GeneratedResultT = TypeVar('_GeneratedResultT')",
        "",
        "class GeneratedClientFacade(Protocol):",
        "    models: GeneratedModels",
        "    async def run(self, terminal: Terminal[_GeneratedResultT]) -> _GeneratedResultT: ...",
        "",
        "def models_for(client: GeneratedClient) -> GeneratedModels:",
    ])
    if clients:
        lines.append("    target_id = client.target.id")
        for client_index, target in enumerate(clients):
            condition = (
                f"target_id == {target['targetId']!r} and "
                f"client.target_binding_digest == {target['bindingDigest']!r}"
            )
            lines.append(f"    {'if' if client_index == 0 else 'elif'} {condition}:")
            local_to_expr: list[str] = []
            for root in target["roots"]:
                declarations_line = next(line for line in declarations if line.startswith(root["variable"] + " = "))
                lines.append("        " + declarations_line)
                row_type = records[(root["module"], root["record"])]
                local_to_expr.append(f"{row_type.__name__}=cast({row_type.__name__}ClientFacade, {root['variable']})")
            lines.append("        return cast(GeneratedModels, SimpleNamespace(" + ", ".join(local_to_expr) + "))")
        lines.append('    raise ValueError("generated Record facade is not compiled for this target")')
    else:
        lines.append('    raise ValueError("no Rust-issued generated Record facades are available")')
    if clients:
        lines.extend([
            "",
            "def make_generated_client(native_binding: object, invoke: Callable[[object], Awaitable[Mapping[str, object]]]) -> GeneratedClientFacade:",
            "    return cast(GeneratedClientFacade, GeneratedClient.from_host(native_binding, invoke, model_factory=models_for))",
        ])
    return ("\n".join(lines) + "\n").encode("utf-8"), clients


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _read(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 33_554_432:
        raise CatalogBuildError("ordinary bounded source file required")
    return path.read_bytes()


def _type(annotation: object, package: str) -> str:
    from decimal import Decimal

    from ..types import Vector

    if annotation == Vector:
        return "Vector"
    from datetime import date, datetime

    if annotation in (str, int, bool, bytes, float):
        return annotation.__name__
    if annotation is type(None):
        return "None"
    if annotation is MISSING:
        return "MISSING"
    if annotation is Decimal:
        return "Decimal"
    if annotation in (date, datetime):
        raise CatalogBuildError("temporal catalog qualification held")
    origin = get_origin(annotation)
    if origin is Annotated:
        return _type(get_args(annotation)[0], package)
    if origin is list and len(get_args(annotation)) == 1:
        return "list[" + _type(get_args(annotation)[0], package) + "]"
    if origin in (UnionType, Union):
        return " | ".join(_type(a, package) for a in get_args(annotation))
    if (
        isinstance(annotation, type)
        and issubclass(annotation, StrictModel)
        and annotation.__module__ in (package + ".keys", package + ".models")
    ):
        return annotation.__name__
    raise CatalogBuildError("unsupported catalog signature carrier")


def _generated_read_type(annotation: object, carrier: str, package: str) -> str:
    """Use exact Rust-admitted `/2` output carriers for generated row typing only."""
    from datetime import date, datetime
    from uuid import UUID

    if carrier == "date" and annotation is date:
        return "date"
    if carrier == "timestamp" and annotation is datetime:
        return "datetime"
    if carrier == "uuid" and annotation in (UUID, object):
        return "UUID"
    return _type(annotation, package)


def _ordinary_page_is_typed(root: Mapping[str, Any], *, binding: Mapping[str, Any], module: str, record: str,
                            source_digest: str, target_id: str,
                            binding_digest: str, allow_field_name_binding: bool = False) -> bool:
    """Validate the issuer's closed ordinary-Page joins before advertising DSL typing."""
    page = root.get("ordinaryPage")
    if not isinstance(page, dict) or page.get("profile") != "weft.generated-ordinary-page/1":
        raise CatalogBuildError("Rust v6 root lacks its ordinary Page descriptor")
    status = page.get("status")
    if status == "unsupported":
        if type(page.get("reason")) is not str or not page["reason"]:
            raise CatalogBuildError("Rust v6 unsupported Page root lacks a refusal reason")
        return False
    if status != "eligible":
        raise CatalogBuildError("Rust v6 ordinary Page status is not closed")
    key = page.get("key")
    primary = root.get("primaryKey")
    key_output = key.get("output") if isinstance(key, dict) else None
    if (
        not isinstance(key, dict) or type(primary) is not list or len(primary) != 1
        or type(root.get("primaryKeyId")) is not str
        or key.get("id") != root["primaryKeyId"]
        or key.get("fieldId") != primary[0].get("fieldId")
        or key.get("direction") != "asc"
        or key.get("nulls") != "last"
        or key.get("collation") != 'pg_catalog."C"'
        or not isinstance(key_output, dict)
        or key_output.get("carrier") != "string"
        or key_output.get("nullable") is not False
        or not isinstance(key_output.get("nativeType"), dict)
        or key_output["nativeType"].get("kind") not in ("text", "varchar")
        or key_output.get("oid") not in (25, 1043)
    ):
        raise CatalogBuildError("Rust v6 Page key does not join the exact single string source Key")
    fields = root.get("fields")
    page_sql = page.get("page")
    field_outputs = page_sql.get("fieldOutputs") if isinstance(page_sql, dict) else None
    if (
        not isinstance(fields, dict) or type(field_outputs) is not list
        or page.get("snapshot") != {"supported": False, "trueOutcome": "UNSUPPORTED"}
        or page.get("size") != {"slot": "size", "carrier": "int64", "minimum": 1, "maximum": 1000, "identity": True}
        or page_sql.get("serverByteGuard") is not True
        or page_sql.get("lookaheadRows") != 1
    ):
        raise CatalogBuildError("Rust v6 Page selectable field inventory is absent")
    try:
        source_json = binding["modelJson"]
        if type(source_json) is not str or hashlib.sha256(source_json.encode("utf-8", errors="strict")).hexdigest() != source_digest or binding.get("modelSha256") != source_digest:
            raise ValueError("source digest differs")
        source_model = json.loads(source_json)
    except (KeyError, TypeError, ValueError, UnicodeEncodeError, json.JSONDecodeError) as error:
        raise CatalogBuildError("Rust v6 Page binding lacks its exact original source model") from error
    modules = source_model.get("modules") if isinstance(source_model, dict) else None
    source_modules = [item for item in modules if isinstance(item, dict) and item.get("id") == module] if isinstance(modules, list) else []
    if len(source_modules) != 1:
        raise CatalogBuildError("Rust v6 Page original source module is absent or ambiguous")
    source_element_names: dict[tuple[str, str], str] = {}
    if allow_field_name_binding:
        elements = source_modules[0].get("elements")
        records = [item for item in elements if isinstance(item, dict) and item.get("kind") == "record" and item.get("id") == record] if isinstance(elements, list) else []
        if len(records) != 1 or not isinstance(records[0].get("members"), list):
            raise CatalogBuildError("Rust v8 Page source Record Field inventory is absent or ambiguous")
        member_refs = records[0]["members"]
        member_identities = []
        for member in member_refs:
            if not isinstance(member, dict) or set(member) != {"module", "element"} or member.get("module") != module or type(member.get("element")) is not str:
                raise CatalogBuildError("Rust v8 Page source Record member Field ref is malformed")
            member_identities.append((member["module"], member["element"]))
        if len(member_identities) != len(set(member_identities)):
            raise CatalogBuildError("Rust v8 Page source Record repeats an original Field ref")
        for element in elements:
            if not isinstance(element, dict) or element.get("kind") != "field" or element.get("module", module) != module:
                continue
            identity = (module, element.get("id"))
            if identity not in member_identities:
                continue
            field_id = identity[1]
            if type(field_id) is not str or not field_id:
                raise CatalogBuildError("Rust v8 Page source Field identity is malformed")
            query_name = element.get("name", field_id)
            if type(query_name) is not str or not query_name:
                raise CatalogBuildError("Rust v8 Page source Field query name is malformed")
            source_element_names[identity] = query_name
        if set(source_element_names) != set(member_identities):
            raise CatalogBuildError("Rust v8 Page source Record member does not resolve to an exact Field")
        if len(set(source_element_names.values())) != len(source_element_names):
            raise CatalogBuildError("Rust v8 Page source Record Field query names are ambiguous")
    extensions = source_modules[0].get("extensions")
    tables_decl = extensions.get("umf.tables", {}).get("tables") if isinstance(extensions, dict) and isinstance(extensions.get("umf.tables"), dict) else None
    source_tables = [
        item for item in tables_decl if isinstance(item, dict)
        and item.get("record") == {"module": module, "element": record}
    ] if isinstance(tables_decl, list) else []
    table_bindings = binding.get("tables")
    bound_tables = [
        item for item in table_bindings if isinstance(item, dict)
        and item.get("logical") == [module, record]
    ] if isinstance(table_bindings, list) else []
    if len(source_tables) != 1 or len(bound_tables) != 1:
        raise CatalogBuildError("Rust v6 Page source/native table join is absent or ambiguous")
    source_columns = source_tables[0].get("columns")
    bound_columns = bound_tables[0].get("columns")
    if not isinstance(source_columns, list) or not isinstance(bound_columns, list):
        raise CatalogBuildError("Rust v6 Page native column inventory is malformed")
    source_by_field: dict[tuple[str, str], dict[str, Any]] = {}
    for column in source_columns:
        if not isinstance(column, dict) or not isinstance(column.get("field"), dict):
            raise CatalogBuildError("Rust v6 Page source column Field is malformed")
        ref = column["field"]
        identity = (ref.get("module"), ref.get("element"))
        if any(type(part) is not str or not part for part in identity) or identity in source_by_field:
            raise CatalogBuildError("Rust v6 Page source column Fields are duplicated or malformed")
        source_by_field[identity] = column
    bound_by_field: dict[str, dict[str, Any]] = {}
    for column in bound_columns:
        if not isinstance(column, dict) or type(column.get("logical")) is not str:
            raise CatalogBuildError("Rust v6 Page bound column identity is malformed")
        logical = column["logical"]
        if logical in bound_by_field:
            raise CatalogBuildError("Rust v6 Page bound column Fields are duplicated")
        bound_by_field[logical] = column
    oid_by_native_type = {
        "boolean": 16, "int2": 21, "int4": 23, "int8": 20,
        "float4": 700, "float8": 701, "numeric": 1700,
        "text": 25, "varchar": 1043, "char": 1042,
        "uuid": 2950, "date": 1082, "timestamp": 1114,
        "timestamptz": 1184, "bytea": 17,
    }
    by_id: dict[str, dict[str, Any]] = {}
    for item in field_outputs:
        if not isinstance(item, dict) or type(item.get("fieldId")) is not str:
            raise CatalogBuildError("Rust v6 Page field output is malformed")
        field_id = item["fieldId"]
        if field_id in by_id:
            raise CatalogBuildError("Rust v6 Page field output is duplicated")
        descriptor = fields.get(field_id)
        output = item.get("output")
        ordinary = descriptor.get("output") if isinstance(descriptor, dict) else None
        source_ref = item.get("sourceField")
        identity = (source_ref.get("module"), source_ref.get("element")) if isinstance(source_ref, dict) else (None, None)
        source_column = source_by_field.get(identity)
        bound_name = source_element_names.get(identity) if allow_field_name_binding else identity[1]
        bound_column = bound_by_field.get(bound_name) if identity[0] == module else None
        native_type = source_column.get("nativeType") if source_column else None
        native_type_kind = native_type.get("kind") if isinstance(native_type, dict) else None
        if (
            not isinstance(descriptor, dict) or not isinstance(output, dict)
            or item.get("sourceField") != descriptor.get("sourceField")
            or source_column is None or bound_column is None
            or item.get("nativeColumn") != source_column.get("name")
            or bound_column.get("native") != source_column.get("name")
            or bound_column.get("carrier") != output.get("carrier")
            or bound_column.get("nullable") is not output.get("nullable")
            or output.get("nativeType") != native_type
            or output.get("oid") != oid_by_native_type.get(native_type_kind)
            or not isinstance(ordinary, dict)
            or any(output.get(name) != ordinary.get(name) for name in ("carrier", "name", "nullable"))
            or type(output.get("nativeType")) is not dict
            or type(output.get("oid")) is not int
        ):
            raise CatalogBuildError("Rust v6 Page field output differs from its exact Record Field")
        by_id[field_id] = item
    if set(by_id) != set(fields):
        raise CatalogBuildError("Rust v6 Page selectable fields differ from the exact Record inventory")
    key_field_id = key["fieldId"]
    key_field = fields.get(key_field_id)
    key_source_ref = key_field.get("sourceField") if isinstance(key_field, dict) else None
    key_identity = (key_source_ref.get("module"), key_source_ref.get("element")) if isinstance(key_source_ref, dict) else (None, None)
    key_bound_name = source_element_names.get(key_identity) if allow_field_name_binding else key_identity[1]
    key_bound_column = bound_by_field.get(key_bound_name) if key_identity[0] == module else None
    key_output_field = by_id.get(key_field_id, {}).get("output")
    if (
        not isinstance(key_field, dict) or key_identity not in source_by_field
        or key_bound_column is None
        or bound_tables[0].get("key") != [key_bound_column.get("logical")]
        or not isinstance(key_output_field, dict)
        or any(key_output.get(name) != key_output_field.get(name) for name in ("carrier", "nullable", "nativeType", "oid"))
    ):
        raise CatalogBuildError("Rust v6 Page key does not join the original native/source Key column")
    continuation = page.get("continuation")
    fixed = continuation.get("fixed") if isinstance(continuation, dict) else None
    precondition = page.get("nativeCollationPrecondition")
    if (
        not isinstance(fixed, dict)
        or fixed.get("module") != module or fixed.get("record") != record
        or fixed.get("sourceModelSha256") != source_digest
        or fixed.get("targetModelSha256") != source_digest
        or fixed.get("targetId") != target_id or fixed.get("bindingDigest") != binding_digest
        or fixed.get("keyId") != root["primaryKeyId"] or fixed.get("keyFieldId") != key_field_id
        or fixed.get("issuedPageTemplateSha256") != page_sql.get("templateSha256")
        or type(fixed.get("issuedProgramDigest")) is not str
        or not re.fullmatch(r"[0-9a-f]{64}", fixed["issuedProgramDigest"])
        or not isinstance(continuation, dict)
        or continuation.get("profile") != "weft.generated-ordinary-page-continuation-identity/1"
        or continuation.get("ownerCursor") is not None
        or continuation.get("exactFullPageYieldsContinuation") is not True
        or not isinstance(precondition, dict)
        or precondition.get("profile") != "weft.generated-table-collation-c/1"
        or precondition.get("required") is not True
        or precondition.get("expected") != {"schema": "pg_catalog", "name": "C", "deterministic": True}
    ):
        raise CatalogBuildError("Rust v6 Page identity or physical C-collation precondition differs")
    return True


def _required_join_protocol_metadata(
    row_type: type[Any],
    root: Mapping[str, Any],
    module: str,
    record: str,
    records: Mapping[tuple[str, str], type[Any]],
) -> list[dict[str, Any]]:
    """Link issued join cuts to original generated RequiredJoin attributes."""
    from umf_access.dsl import RequiredJoin

    catalog = root.get("requiredInnerJoins")
    relationships = catalog.get("relationships") if isinstance(catalog, dict) else None
    if not isinstance(relationships, dict):
        raise CatalogBuildError("Rust v8 required Relationship catalog is malformed")

    def escape(value: str) -> str:
        return value.replace("~", "~0").replace("/", "~1")

    authored: dict[str, tuple[str, RequiredJoin[Any, Any, Any]]] = {}
    columns = getattr(row_type, "c", None)
    if columns is None:
        raise CatalogBuildError("stage-one Record has no generated Column namespace")
    for attribute in dir(columns):
        if attribute.startswith("_"):
            continue
        value = getattr(columns, attribute)
        if not isinstance(value, RequiredJoin):
            continue
        ref = value.ref
        identity = escape(cast(str, ref.field_module)) + "/" + escape(ref.field)
        if identity in authored:
            raise CatalogBuildError("stage-one RequiredJoin identity is ambiguous")
        authored[identity] = (attribute, value)

    result: list[dict[str, Any]] = []
    for identity, (attribute, original) in authored.items():
        disposition = relationships.get(identity)
        if not isinstance(disposition, dict):
            raise CatalogBuildError("stage-one RequiredJoin is missing from Rust v8 inventory")
        admitted = disposition.get("status") != "unsupported"
        if admitted:
            logical = disposition.get("relationship")
            target_ref = logical.get("target") if isinstance(logical, dict) else None
            if not isinstance(target_ref, dict):
                raise CatalogBuildError("Rust v8 admitted Relationship target is malformed")
            target_identity = (target_ref.get("module"), target_ref.get("element"))
            if (original.target.module, original.target.element, original.target.key_id) != (
                target_ref.get("module"), target_ref.get("element"), target_ref.get("key")
            ):
                raise CatalogBuildError("Rust v8 Relationship target differs from stage-one RequiredJoin")
        else:
            target_identity = (original.target.module, original.target.element)
        target_row = records.get(cast(tuple[str, str], target_identity))
        if target_row is None:
            if admitted:
                raise CatalogBuildError("Rust v8 join target has no generated Record facade")
            continue
        result.append({
            "attribute": attribute,
            "identity": identity,
            "targetRow": target_row.__name__,
            "eligible": admitted,
        })
    return result


def _without_missing(annotation: object) -> object:
    args = get_args(annotation)
    if not args or MISSING not in args:
        return annotation
    parts = [a for a in args if a is not MISSING]
    result = parts[0]
    for part in parts[1:]:
        result = result | part
    return result


def _engine_selected_key(ref: RecordRef) -> dict[str, str]:
    if type(ref.key_id) is not str or not ref.key_id:
        raise CatalogBuildError("WEFT_BLOCKED: original selected Record Key required")
    return {"module": ref.module, "record": ref.element, "key": ref.key_id}


def _native_binding_source(columns: Any) -> dict[str, str]:
    binding = columns.get("binding") if type(columns) is dict else None
    if (
        type(binding) is not dict
        or set(binding) != {"sourceId", "documentJson", "documentSha256"}
        or any(type(binding[k]) is not str or not binding[k] for k in binding)
    ):
        raise CatalogBuildError("native columns require an original binding source")
    try:
        digest = _sha(binding["documentJson"].encode("utf-8"))
    except UnicodeEncodeError as error:
        raise CatalogBuildError("native binding source must be UTF-8") from error
    if digest != binding["documentSha256"]:
        raise CatalogBuildError("native binding source digest differs")
    return binding


def _native_column_bindings(target: dict[str, Any]) -> tuple[dict[str, str], ...]:
    """Collect original byte references only; native owners admit their meaning."""
    if target.get("version") == "weft.related-read/0.1":
        source, destination = target.get("source"), target.get("target")
        if (
            type(source) is not dict or type(destination) is not dict
            or source.get("version") == "weft.related-read/0.1"
            or destination.get("version") == "weft.related-read/0.1"
            or type(source.get("binding")) is not dict
            or source["binding"] != destination.get("binding")
        ):
            raise CatalogBuildError("related reads require one identical original native binding")
        return _native_column_bindings(source) + _native_column_bindings(destination)
    bindings = []
    unity = target.get("unitySearch")
    if type(unity) is dict and "nativeColumns" in unity:
        bindings.append(_native_binding_source(unity["nativeColumns"]))
    logical = target.get("binding")
    if type(logical) is dict and "nativeColumns" in logical:
        columns = logical["nativeColumns"]
        sets = columns.get("sets") if type(columns) is dict else None
        if type(sets) is not list or not 1 <= len(sets) <= 64:
            raise CatalogBuildError(
                "bounded original native ColumnSet sources required"
            )
        bindings.extend(_native_binding_source(item) for item in sets)
    return tuple(bindings)


def _check_native_column_sources(
    targets: list[dict[str, Any]], manifest: dict[str, Any], root: Path, package: str
) -> None:
    bindings = [
        binding for target in targets for binding in _native_column_bindings(target)
    ]
    if not bindings:
        return
    path = f"{package}/_umf/sources.json"
    entries = [item for item in manifest["inventory"] if item["path"] == path]
    if len(entries) != 1:
        raise CatalogBuildError("native binding requires inventoried stage-one sources")
    data = _read(root / path)
    if _sha(data) != entries[0]["sha256"]:
        raise CatalogBuildError("stage-one source drift")
    sources = json.loads(data)
    if type(sources) is not list:
        raise CatalogBuildError("invalid stage-one source inventory")
    for binding in bindings:
        matches = [
            s for s in sources if type(s) is dict and s.get("id") == binding["sourceId"]
        ]
        if len(matches) != 1 or matches[0].get("text") != binding["documentJson"]:
            raise CatalogBuildError(
                "native binding differs from retained stage-one source"
            )


def _resolve_schema_binding(target: dict[str, Any]) -> None:
    if "schemaBinding" not in target:
        return
    mode, binding = target["schemaBinding"], target.get("binding")
    if (
        target.get("kind") not in ("postgresql", "lakebase")
        or mode not in ("qualified", "search-path")
        or type(binding) is not dict
        or "schemaBinding" in binding
        and binding["schemaBinding"] != mode
        or mode == "qualified"
        and (type(binding.get("schema")) is not str or not binding["schema"])
        or mode == "search-path"
        and binding.get("schema") is not None
    ):
        raise CatalogBuildError(
            "schemaBinding differs from the explicit native binding"
        )
    binding["schemaBinding"] = mode


def resolve_configuration(
    configuration: dict[str, Any], root: Path
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Resolve only explicitly named local files, before importing declarations.

    Compact inline configurations retain their experimental profile. The full
    profile additionally pins the installed compiler and original UMF sources.
    """
    root = root.resolve()
    compact = {"package", "modules", "targets"}
    if set(configuration) not in (compact, compact | {"weft", "umf"}):
        raise CatalogBuildError("unknown or missing catalog configuration member")
    resolved = json.loads(_json(configuration))
    provenance: dict[str, Any] = {"configuration": configuration, "sources": []}
    if "weft" not in configuration:
        provenance["profile"] = "experimental-inline/0.1"
        for target in resolved.get("targets", []):
            _resolve_schema_binding(target)
        return resolved, provenance
    pin = configuration["weft"]
    if (
        type(pin) is not dict
        or set(pin) != {"distribution", "version"}
        or pin["distribution"] != "weft-sql"
        or type(pin["version"]) is not str
    ):
        raise CatalogBuildError("explicit Weft distribution/version required")
    if importlib.metadata.version(pin["distribution"]) != pin["version"]:
        raise CatalogBuildError(
            "WEFT_BLOCKED: installed compiler version differs from configuration"
        )
    provenance.update(profile="source-pinned/0.1", weft=pin)

    def source(descriptor: Any) -> bytes:
        if (
            type(descriptor) is not dict
            or set(descriptor) != {"path", "sha256"}
            or type(descriptor["path"]) is not str
        ):
            raise CatalogBuildError("explicit local path and SHA-256 source required")
        relative = Path(descriptor["path"])
        if relative.is_absolute() or ".." in relative.parts:
            raise CatalogBuildError("source must be inside the explicit build root")
        path = root / relative
        if any(
            p.is_symlink() for p in (path, *path.parents)
        ) or not path.resolve().is_relative_to(root.resolve()):
            raise CatalogBuildError("source symlinks or root escape refused")
        data = _read(path)
        if _sha(data) != descriptor["sha256"]:
            raise CatalogBuildError("pinned source bytes differ")
        provenance["sources"].append(descriptor)
        return data

    umf = configuration["umf"]
    if (
        type(umf) is not dict
        or set(umf) != {"documents"}
        or type(umf["documents"]) is not list
        or not 1 <= len(umf["documents"]) <= 64
    ):
        raise CatalogBuildError("explicit bounded UMF document inventory required")
    originals = [source(d).decode("utf-8") for d in umf["documents"]]
    if len(set(originals)) != len(originals):
        raise CatalogBuildError("duplicate original document source")
    for target in resolved["targets"]:
        if "bindingSource" in target:
            if "binding" in target:
                raise CatalogBuildError("duplicate binding source")
            target["binding"] = program_json(
                source(target.pop("bindingSource")).decode("utf-8")
            )
        _resolve_schema_binding(target)
        if target.get("kind") in ("truss", "ashlar"):
            requests = target.get("engineRequests")
            manifests = target.get("manifestCommands")
            if manifests is not None:
                if target["kind"] != "truss" or type(manifests) is not dict or not manifests:
                    raise CatalogBuildError("MANIFEST_ORIGINAL_CONFIGURATION_REQUIRED")
                for entry in manifests.values():
                    if (type(entry) is not dict or set(entry) != {"configuration", "request"}
                            or type(entry["configuration"]) is not str or type(entry["request"]) is not dict):
                        raise CatalogBuildError("MANIFEST_ORIGINAL_CONFIGURATION_REQUIRED")
                    registry = manifest_registry(entry["configuration"])
                    model = entry["request"].get("model")
                    if (type(registry) is not dict or type(registry.get("actions")) is not list
                            or type(model) is not dict or model.get("utf8") not in originals
                            or any(type(action) is not dict or type(action.get("snapshot")) is not dict
                                   or action["snapshot"].get("utf8") not in originals
                                   for action in registry["actions"])):
                        raise CatalogBuildError("manifest models must equal complete original pinned documents")
            if requests is None and manifests is not None:
                pass  # Command-only target; read declarations still require their own owner request.
            elif (
                type(requests) is not dict
                or not requests
                or any(
                    type(r) is not dict
                    or not r.get("modules")
                    or any(m.get("documentJson") not in originals for m in r["modules"])
                    for r in requests.values()
                )
            ):
                raise CatalogBuildError(
                    "complete original pinned engine request source inventory required"
                )
        if target.get("binding", {}).get("modelJson") not in originals:
            raise CatalogBuildError(
                "binding model must equal one complete original pinned document"
            )
        if any(
            binding["documentJson"] not in originals
            for binding in _native_column_bindings(target)
        ):
            raise CatalogBuildError(
                "native binding must equal one complete original pinned document"
            )
    return resolved, provenance


def compile_catalog(
    configuration: dict[str, Any], root: Path, compiler: ReadCompiler, *, read_profile: str = "v4"
) -> dict[str, bytes]:
    with _own_destination(root, configuration.get("package")):
        return _compile_catalog_owned(configuration, root, compiler, read_profile=read_profile)


def _compile_catalog_owned(
    configuration: dict[str, Any], root: Path, compiler: ReadCompiler, *, read_profile: str = "v4"
) -> dict[str, bytes]:
    if read_profile not in ("v4", "v5", "v6", "v7", "v8"):
        raise CatalogBuildError("generated read profile must be explicitly selected from v4 through v8")
    configuration, configuration_provenance = resolve_configuration(configuration, root)
    package = configuration.get("package")
    if (
        type(package) is not str
        or not re.fullmatch(r"[a-z][a-z0-9_]*", package)
        or keyword.iskeyword(package)
    ):
        raise CatalogBuildError("explicit generated package required")
    package_root = root / package
    manifest = json.loads(_read(package_root / "_umf/manifest.json"))
    if manifest["runtimeAbi"] != {
        "distribution": RUNTIME_IDENTITY[0],
        "version": RUNTIME_IDENTITY[1],
        "abi": RUNTIME_IDENTITY[2],
    }:
        raise CatalogBuildError("CATALOG_STALE: stage-one runtime ABI differs")
    for item in manifest["inventory"]:
        relative = Path(item["path"])
        if (
            relative.is_absolute()
            or ".." in relative.parts
            or relative.parts[0] != package
        ):
            raise CatalogBuildError("unsafe stage-one inventory")
        if _sha(_read(root / relative)) != item["sha256"]:
            raise CatalogBuildError("stage-one source drift")
    modules = configuration.get("modules")
    targets = configuration.get("targets")
    has_native_lifecycle_target = isinstance(targets, list) and any(
        isinstance(target, dict)
        and target.get("kind") in ("postgresql", "lakebase")
        and isinstance(target.get("binding"), dict)
        and isinstance(target["binding"].get("nativeLifecycle"), dict)
        for target in targets
    )
    if (
        not isinstance(modules, list)
        or (not modules and not has_native_lifecycle_target)
        or len(set(modules)) != len(modules)
        or not isinstance(targets, list)
        or not targets
    ):
        raise CatalogBuildError(
            "explicit ordered declaration modules and targets required"
        )
    if (
        len(modules) > 64
        or len(targets) > 32
        or len({t["id"] for t in targets}) != len(targets)
    ):
        raise CatalogBuildError("catalog bound or duplicate target")
    _check_native_column_sources(targets, manifest, root, package)
    sys.path.insert(0, str(root))
    generated = importlib.import_module(package)
    imported_digest = getattr(
        importlib.import_module(package + ".keys"), "BUNDLE_INPUT_DIGEST", None
    )
    if imported_digest != manifest["inputDigest"]:
        raise CatalogBuildError("CATALOG_STALE: mixed loaded generation")
    models: dict[str, Any] = {
        v.__name__: v
        for v in vars(generated).values()
        if isinstance(v, type) and issubclass(v, StrictModel)
    }
    records = {
        (m.objects.ref.module, m.objects.ref.element): m
        for m in models.values()
        if hasattr(m, "objects")
    }
    generated_models, generated_read_clients = _generated_read_models(
        targets, records, configuration.get("weft"), read_profile=read_profile
    )
    provenance = []
    declarations = []
    names = set()
    for name in modules:
        if type(name) is not str or not all(
            re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", part) and not keyword.iskeyword(part)
            for part in name.split(".")
        ):
            raise CatalogBuildError("explicit absolute Python module names required")
        module = importlib.import_module(name)
        source_path = Path(inspect.getfile(module)).resolve()
        provenance.append(
            {"module": name, "path": str(source_path), "sha256": _sha(_read(source_path))}
        )
        for symbol, function in vars(module).items():
            if (
                callable(function)
                and getattr(function, "__module__", None) == name
                and getattr(function, "__umf_kind__", None) in ("query", "command")
            ):
                if symbol in names:
                    raise CatalogBuildError("duplicate public catalog name")
                names.add(symbol)
                declarations.append((symbol, capture(function)))
    # Validate original capture before resolving aliases or manufacturing result
    # classes: count/tuple projections otherwise erase their source provenance.
    for _, declaration in declarations:
        for variant in declaration.variants:
            for target in targets:
                source = captured_source(variant, binding=target["binding"])
                root_ref = cast(RecordRef, variant.node.args[0])
                record = records.get((root_ref.module, root_ref.element))
                original_root = replace(
                    root_ref,
                    alias=None,
                    key=tuple(replace(field, alias=None) for field in root_ref.key),
                )
                if (
                    source.input_digest != manifest["inputDigest"]
                    or record is None
                    or getattr(record, "UMF_SOURCE", None) != source
                    or record.objects.ref != original_root
                ):
                    raise ReadBuildError(
                        "CATALOG_STALE: captured root differs from selected stage-one generation"
                    )
    if (
        not declarations
        and not any(t.get("nativeActions") for t in targets)
        and not generated_read_clients
    ) or len(declarations) > 1000:
        raise CatalogBuildError("bounded declarations required")
    lines = [
        "# Generated stage-two catalog. Regenerate; do not edit.",
        "from __future__ import annotations",
        "from datetime import timedelta",
        "from decimal import Decimal",
        "from typing import ClassVar, cast, overload, TypeVar",
        "from collections.abc import Awaitable, Generator, AsyncGenerator",
        "from umf_access.types import MISSING",
        "from umf_access.types import StrictModel",
        "from umf_access.reviewed import CatalogRead",
        "from umf_access.engine_catalog import EngineRead",
        "from umf_access.pages import ReadPage, ReadContinuation",
        "from umf_access.dsl import Page, Continuation, WithKeys",
        "from umf_access.related_keys import make_related_result_model",
        "from umf_access.protocols import ReadTarget, AsyncReadTarget",
        "from umf_access.catalog import Argument, ReadPlan, ReadVariant, TargetPin, run_query, run_stream",
        "from umf_access.codec_support import make_projection_model, make_scalar_projection_model",
        "from .models import *",
        "from .keys import *",
        "",
    ]
    lines.extend(
        [
            "from umf_access.commands import BulkTarget, AsyncBulkTarget, CommandVariant, CommandPlan",
            "from umf_access.native_program import NativeProgram",
            "_PlanT = TypeVar('_PlanT')",
            "",
        ]
    )
    lines.extend(
        [
            "from umf_access.search_catalog import SearchPlan, SearchVariant, SearchEntry, SearchTarget, AsyncSearchTarget",
            "from umf_access.dsl import SearchResult, Fusion",
            "from umf_access.types import Vector",
            "",
        ]
    )
    entries = []
    native_programs = []
    action_module = (
        importlib.import_module(package + ".actions")
        if any(s["role"] == "action-ref" for s in manifest["symbols"])
        else None
    )
    action_refs = (
        [a for a in vars(action_module).values() if isinstance(a, ActionRef)]
        if action_module
        else []
    )
    action_requests = {}
    for target in targets:
        if set(target) - {
            "id",
            "kind",
            "backendId",
            "backendVersion",
            "targetProfile",
            "schemaBinding",
            "binding",
            "platform",
            "nativeActions",
            "manifestCommands",
            "security",
            "roleMappings",
            "sessionPrincipal",
            "maxItems",
            "vectorBindings",
            "unitySearch",
            "snapshots",
            "engineRequests",
            "engineCompiler",
            "deploymentBundle",
        }:
            raise CatalogBuildError("unknown target configuration member")
        if "deploymentBundle" in target and read_profile != "v8":
            raise CatalogBuildError("deploymentBundle is an explicit v8 build input only")
        if target.get("manifestCommands") is not None and target["kind"] != "truss":
            raise CatalogBuildError("MANIFEST_TARGET_UNSUPPORTED")
        if target["kind"] in ("truss", "ashlar"):
            # CONTRACT-071: engine action dispatch stays in the engine SDK;
            # shared generated packages may still retain selected ActionRefs.
            if target.get("nativeActions"):
                raise CatalogBuildError("engine targets have no native action catalog entries")
            continue
        requests = target.get("nativeActions")
        if requests is None:
            requests = []
            for reference in action_refs:
                if not all(
                    key in target
                    for key in ("security", "roleMappings", "sessionPrincipal")
                ):
                    raise CatalogBuildError(
                        "WEFT_BLOCKED: selected actions require original target security, role mappings and principal profile"
                    )
                action_source = reference.source
                if action_source is None:
                    raise CatalogBuildError("original selected action source required")
                requests.append(
                    {
                        "version": "weft.native-action/0.1",
                        "target": {
                            "postgresql": "postgresql18",
                            "lakebase": "lakebase18",
                            "spark-delta": "spark-delta4",
                        }.get(target["kind"]),
                        "binding": target["binding"],
                        "source": {
                            "documentId": action_source.document_id,
                            "coreVersion": action_source.core_version,
                            "module": action_source.module,
                            "action": action_source.action,
                            "documentSha256": action_source.document_sha256,
                            "actionPointer": action_source.action_pointer,
                            "invocation": {
                                "id": action_source.invocation_id,
                                "version": action_source.invocation_version,
                            },
                        },
                        "security": target["security"],
                        "roleMappings": target["roleMappings"],
                        "sessionPrincipal": target["sessionPrincipal"],
                    }
                )
        if {(r["source"]["module"], r["source"]["action"]) for r in requests} != {
            (a.module, a.action) for a in action_refs
        } or len(requests) != len(action_refs):
            raise CatalogBuildError(
                "every selected action must compile once for each raw target"
            )
        for action_request in requests:
            if action_request["binding"] != target["binding"] or action_request[
                "target"
            ] != {
                "postgresql": "postgresql18",
                "lakebase": "lakebase18",
                "spark-delta": "spark-delta4",
            }.get(target["kind"]):
                raise CatalogBuildError("native action target/binding differs")
            original = action_request["source"]
            action_module = importlib.import_module(package + ".actions")
            selected_actions = [
                a
                for a in vars(action_module).values()
                if getattr(a, "source", None) is not None
                and a.source.document_sha256 == original["documentSha256"]
                and a.module == original["module"]
                and a.action == original["action"]
            ]
            if len(selected_actions) != 1:
                raise CatalogBuildError(
                    "native action is outside selected stage-one generation"
                )
            program = NativeProgram.build(
                compiler, action_request, bundle_input_digest=manifest["inputDigest"]
            )
            native_programs.append((target["id"], program))
            action_requests[(target["id"], original["module"], original["action"])] = (
                action_request
            )
            entries.append(
                {
                    "name": original["action"],
                    "kind": "native-action",
                    "targetId": target["id"],
                    "artifact": json.loads(program.original_json),
                    "bundleInputDigest": manifest["inputDigest"],
                }
            )
    if native_programs:
        lines.append("from umf_access.native_program import NativeProgram")
        lines.append("from .actions import *")
        lines.append(
            "NATIVE_ACTION_PROGRAMS = ("
            + ", ".join(
                "("
                + repr(target_id)
                + ", NativeProgram("
                + repr(program.original_json)
                + ", "
                + repr(program.statements_json)
                + ", "
                + repr(program.bundle_input_digest)
                + "))"
                for target_id, program in native_programs
            )
            + ",)"
        )
    for number, (name, declaration) in enumerate(declarations):
        if declaration.kind == "command":
            if any(target["kind"] == "ashlar" for target in targets):
                raise CatalogBuildError("ASHLAR_COMMAND_UNSUPPORTED: Ashlar has no SDK BulkTarget")
            command_ref = cast(RecordRef, declaration.variants[0].node.args[0])
            command_record = records[(command_ref.module, command_ref.element)]
            command_lines, command_entries = emit_command(
                compiler,
                declaration,
                command_record,
                targets,
                action_requests,
                action_refs,
                manifest,
                number,
                name,
                package,
                _type,
            )
            lines.extend(command_lines)
            entries.extend(command_entries)
            continue
        first = declaration.variants[0]
        node = first.node
        terminal = node.op
        steps = cast(tuple[Node, ...], node.args[1])
        snapshot = any(step.op == "snapshot" for step in steps)
        record_ref = cast(RecordRef, node.args[0])
        record = records[(record_ref.module, record_ref.element)]
        projection = next(
            (cast(ProjectionRef, s.args[0]) for s in steps if s.op == "into"), None
        )
        selected = cast(
            tuple[FieldRef | Node, ...] | None,
            next((s.args for s in steps if s.op == "select"), None),
        )
        cursor_name = (
            str(cast(Node, node.args[3]).args[0]) if terminal == "page" else None
        )
        cursor_key = None
        if cursor_name:
            cursor_parameter = next(
                p for p in declaration.parameters if p.name == cursor_name
            )
            cursor_key = next(
                a
                for a in get_args(cursor_parameter.carrier)
                if isinstance(a, type) and issubclass(a, StrictModel)
            )
        cursor_key_name = cursor_key.__name__ if cursor_key is not None else "object"
        key_components: tuple[tuple[str, int], ...] = ()
        tuple_names: tuple[str, ...] = ()
        nullable_fields: tuple[str, ...] = ()
        nullable_owners = nullable_join_owners(steps)
        if terminal == "group_count":
            grouped_fields = cast(
                tuple[FieldRef | Node, ...],
                next((s.args for s in steps if s.op == "group"), ()),
            )
            selected = (*grouped_fields, Node("aggregate", ("count", None, None)))
        scalar_result = selected is not None and any(
            isinstance(value, Node) for value in selected
        )
        if scalar_result and projection is None:
            assert selected is not None
            specs = []
            expressions = []
            for ordinal, value in enumerate(selected):
                alias = f"col_{ordinal}"
                field_ref: object
                operation: str
                argument: object
                if isinstance(value, FieldRef):
                    field_ref, operation, argument = value, "field", None
                elif value.op == "aggregate":
                    raw_operation, field_ref, argument = value.args
                    operation = cast(str, raw_operation)
                elif value.op == "bucket_width":
                    field_ref, argument = value.args
                    operation = "bucket_width"
                else:
                    raise CatalogBuildError(
                        "WEFT_BLOCKED: unsupported selected scalar expression"
                    )
                if field_ref is None and operation == "count":
                    owner, field_name, nullable = record, "", False
                elif isinstance(field_ref, FieldRef):
                    owner = records[(field_ref.module, field_ref.element)]
                    matches = [
                        n
                        for n in owner.model_fields
                        if getattr(owner.c, n).ref == replace(field_ref, alias=None)
                    ]
                    if len(matches) != 1:
                        raise CatalogBuildError(
                            "CATALOG_STALE: scalar field differs from original generated source"
                        )
                    field_name = matches[0]
                    nullable = (
                        field_ref.module,
                        field_ref.element,
                        field_ref.alias,
                    ) in nullable_owners
                else:
                    raise CatalogBuildError(
                        "WEFT_BLOCKED: scalar source metadata is absent"
                    )
                if operation in ("sum", "min", "max", "avg"):
                    nullable = True
                if operation in ("count", "count_distinct", "approx_count_distinct"):
                    nullable = False
                specs.append((alias, owner, field_name, operation, argument, nullable))
                expressions.append(
                    f"({alias!r}, {owner.__name__}, {field_name!r}, {operation!r}, {argument!r}, {nullable!r})"
                )
            result_expr = f"_Q{number}Result"
            result = make_scalar_projection_model(result_expr, tuple(specs))
            lines.append(
                f"{result_expr} = make_scalar_projection_model({result_expr!r}, ({', '.join(expressions)},))"
            )
            projection_fields = tuple(selected)
            projection_names = tuple(spec[0] for spec in specs)
            tuple_names = projection_names
            return_type = (
                "tuple["
                + ", ".join(
                    _type(result.model_fields[n].annotation, package)
                    for n in tuple_names
                )
                + "]"
            )
        elif projection is not None:
            result = models[projection.name]
            result_expr = result.__name__
            return_type = result.__name__
            projection_fields = projection.fields
            projection_names = projection.names
        elif terminal == "count":
            result = create_model("_Count", __base__=StrictModel, count=(int, ...))
            result_expr = f"_Q{number}Result"
            return_type = "int"
            projection_fields = ()
            projection_names = ()
            lines.extend([f"class {result_expr}(StrictModel):", "    count: int", ""])
        else:
            refs = (
                selected
                if selected is not None
                else tuple(
                    replace(getattr(record.c, n).ref, alias=record_ref.alias)
                    for n in record.model_fields
                )
            )
            if terminal == "exists":
                refs = record_ref.key
            owner_fields = []
            for ordinal, ref in enumerate(refs):
                if not isinstance(ref, FieldRef):
                    raise CatalogBuildError(
                        "WEFT_BLOCKED: non-field projection metadata requires scalar result"
                    )
                owner = records[(ref.module, ref.element)]
                field = next(
                    n
                    for n in owner.model_fields
                    if getattr(owner.c, n).ref == replace(ref, alias=None)
                )
                alias = (
                    f"_col_{ordinal}"
                    if selected is not None or terminal == "exists"
                    else field
                )
                owner_fields.append((alias, owner, field))
            if selected is None and terminal != "exists":
                result = record
                result_expr = record.__name__
                return_type = record.__name__
            else:
                # Field names must be public Pydantic identifiers; preserve tuple order independently.
                owner_fields = [(a.removeprefix("_"), o, f) for a, o, f in owner_fields]
                nullable_fields = tuple(
                    a
                    for index, (a, _owner, _field) in enumerate(owner_fields)
                    if (cast(FieldRef, refs[index]).module, cast(FieldRef, refs[index]).element, cast(FieldRef, refs[index]).alias)
                    in nullable_owners
                )
                result = make_projection_model(
                    f"_Q{number}Result",
                    tuple(owner_fields),
                    nullable_fields=nullable_fields,
                )
                result_expr = f"_Q{number}Result"
                args = ", ".join(
                    f"({a!r}, {o.__name__}, {f!r})" for a, o, f in owner_fields
                )
                lines.append(
                    f"{result_expr} = make_projection_model({result_expr!r}, ({args},), nullable_fields={nullable_fields!r})"
                )
                tuple_names = (
                    tuple(a for a, _, _ in owner_fields) if terminal != "exists" else ()
                )
                return_type = (
                    "tuple["
                    + ", ".join(
                        (
                            _type(o.model_fields[f].annotation, package)
                            + (" | None" if a in nullable_fields else "")
                        )
                        for a, o, f in owner_fields
                    )
                    + "]"
                    if terminal != "exists"
                    else "bool"
                )
            projection_fields = tuple(refs)
            projection_names = tuple(a for a, _, _ in owner_fields)
        related_field = None
        related_row_expr = None
        related_base_result = None
        includes = tuple(step for step in steps if step.op == "include_keys")
        if includes:
            if len(includes) != 1 or terminal not in ("all", "first", "one", "get", "page") or any(step.op in ("group", "having") for step in steps):
                raise CatalogBuildError("WEFT_BLOCKED: WR-A6 bounded relationship Keys require an entity-row terminal")
            include = includes[0]
            if len(include.args) not in (3, 4) or not isinstance(include.args[0], FieldRef) or not isinstance(include.args[2], RecordRef):
                raise CatalogBuildError("CATALOG_STALE: regenerate original relationship Key metadata")
            relation_ref = cast(FieldRef, include.args[0])
            bound = include.args[1]
            key_target = cast(RecordRef, include.args[2])
            if type(bound) is not int or not 1 <= bound <= 1000:
                raise CatalogBuildError("WEFT_BLOCKED: WR-A6 bounded relationship Key limit required")
            if key_target.source is None or key_target.key_id is None:
                raise CatalogBuildError("CATALOG_STALE: original relationship Key source missing")
            identity = {"documentId": key_target.source.document_id, "coreVersion": key_target.source.core_version, "module": key_target.module, "element": key_target.element, "key": key_target.key_id}
            key_module = importlib.import_module(package + ".keys")
            keys = [value for value in vars(key_module).values() if isinstance(value, type) and issubclass(value, StrictModel) and getattr(value, "UMF_KEY", False) and dict(getattr(value, "KEY_IDENTITY", {})) == identity and getattr(value, "UMF_SOURCE", None) == key_target.source]
            if len(keys) != 1:
                raise CatalogBuildError("CATALOG_STALE: exact original relationship Key class required")
            related_key_model = keys[0]
            related_field = relation_ref.field + "_keys"
            decoder = {"profile": "pg-related-keys-json/0.1", "bound": bound, "relationship": {"module": relation_ref.field_module, "id": relation_ref.field, "direction": include.args[3] if len(include.args) == 4 else "forward"}, "key": key_descriptor(related_key_model)}
            related_row_expr = result_expr
            related_base_result = result
            if any(target["kind"] in ("postgresql", "lakebase") for target in targets):
                related_expr = f"_Q{number}Related"
                result = make_related_result_model(related_expr, result, related_key_model, related_field, decoder, record)
                lines.append(f"{related_expr} = make_related_result_model({related_expr!r}, {related_row_expr}, {related_key_model.__name__}, {related_field!r}, {decoder!r}, {record.__name__})")
                result_expr = related_expr
            return_type = "WithKeys[" + return_type + ", " + related_key_model.__name__ + "]"
        item_return_type = return_type
        if terminal in ("all", "group_count"):
            return_type = "list[" + return_type + "]"
        elif terminal == "first":
            return_type += " | None"
        elif terminal == "page":
            return_type = "Page[" + return_type + ", " + cursor_key_name + "]"
        elif terminal == "search_top":
            return_type = "SearchResult[" + return_type + "]"
        argument_code = []
        signature = []
        argument_names = []
        for parameter in declaration.parameters:
            annotation = (
                "Continuation[" + cursor_key_name + "] | None"
                if parameter.name == cursor_name
                else _type(parameter.carrier, package)
            )
            signature.append(
                f"{parameter.name}: {annotation}"
                + (" = MISSING" if parameter.optional else "")
            )
            argument_names.append(parameter.name)
            key = next(
                (
                    a
                    for a in (get_args(parameter.carrier) or (parameter.carrier,))
                    if isinstance(a, type) and issubclass(a, StrictModel)
                ),
                None,
            )
            argument_code.append(
                f"Argument({parameter.name!r}, {annotation}, {parameter.optional!r}, {key.__name__ if key else 'None'})"
            )
        if terminal == "search_top":
            key_module = importlib.import_module(package + ".keys")
            key_models = {
                n: v
                for n, v in vars(key_module).items()
                if isinstance(v, type)
                and issubclass(v, StrictModel)
                and hasattr(v, "KEY_IDENTITY")
            }
            search_lines, search_entries = emit_search(
                compiler,
                declaration,
                record,
                targets,
                manifest,
                number,
                name,
                result_expr,
                cast(tuple[FieldRef, ...], projection_fields),
                projection_names,
                tuple_names,
                signature,
                argument_code,
                argument_names,
                return_type,
                key_models,
            )
            lines.extend(search_lines)
            entries.extend(search_entries)
            continue
        variants = []
        for vi, variant in enumerate(declaration.variants):
            parameters: dict[str, Any] = {}
            paths: list[tuple[str, str, str | None]] = []
            parameter_lines: list[str] = []
            for parameter in declaration.parameters:
                if (
                    parameter.name == cursor_name
                    or parameter.optional
                    and parameter.name not in variant.presence
                ):
                    continue
                carrier = _without_missing(parameter.carrier)
                if parameter.key_components:
                    key = next(
                        a
                        for a in (get_args(carrier) or (carrier,))
                        if isinstance(a, type) and issubclass(a, StrictModel)
                    )
                    for component in parameter.key_components:
                        flat = parameter.name + "__" + component
                        parameters[flat] = (key.model_fields[component].annotation, ...)
                        paths.append((flat, parameter.name, component))
                        parameter_lines.append(
                            f"    {flat}: {_type(key.model_fields[component].annotation, package)}"
                        )
                else:
                    parameters[parameter.name] = (carrier, ...)
                    paths.append((parameter.name, parameter.name, None))
                    parameter_lines.append(
                        f"    {parameter.name}: {_type(carrier, package)}"
                    )
            params_name = f"_Q{number}P{vi}"
            params = create_model(params_name, __base__=StrictModel, **parameters)
            type.__setattr__(params, "UMF_BUNDLE_INPUT_DIGEST", manifest["inputDigest"])
            type.__setattr__(params, "UMF_RUNTIME_ABI", RUNTIME_IDENTITY)
            type.__setattr__(params, "UMF_SOURCE", record.UMF_SOURCE)
            lines.extend(
                [
                    f"class {params_name}(StrictModel):",
                    *(parameter_lines or ["    pass"]),
                    f"    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = {manifest['inputDigest']!r}",
                    f"    UMF_RUNTIME_ABI: ClassVar[tuple[str,str,str]] = {RUNTIME_IDENTITY!r}",
                    f"    UMF_SOURCE: ClassVar[object] = {record.__name__}.UMF_SOURCE",
                    "",
                ]
            )
            # Every variant carries identical projections; only explicit presence changes predicates.
            current = variant
            if projection is None and terminal != "count":
                current = replace(
                    variant,
                    node=Node(
                        node.op,
                        (
                            variant.node.args[0],
                            tuple(
                                s
                                for s in cast(tuple[Node, ...], variant.node.args[1])
                                if s.op != "select"
                            )
                            + (
                                Node(
                                    "into",
                                    (
                                        ProjectionRef(
                                            package + ".models",
                                            result.__name__,
                                            projection_fields,
                                            projection_names,
                                        ),
                                    ),
                                ),
                            ),
                            *variant.node.args[2:],
                        ),
                    ),
                )
            for target_index, target in enumerate(targets):
                kind = target["kind"]
                entry_result = result
                entry_result_expr = result_expr
                if related_field is not None and kind not in ("postgresql", "lakebase", "truss", "ashlar"):
                    raise CatalogBuildError("WEFT_BLOCKED: WR-A6 target-specific bounded relationship-Key output profile required")
                if snapshot and kind not in ("spark-delta", "unity-catalog", "ashlar"):
                    raise CatalogBuildError(
                        "SNAPSHOT_UNSUPPORTED: selected target has no admitted snapshot pages"
                    )
                profile = {
                    "postgresql": "postgresql18",
                    "lakebase": "lakebase18",
                    "spark-delta": "spark-delta4",
                }.get(kind)
                engine = kind in ("truss", "ashlar")
                if profile is None and not engine:
                    raise CatalogBuildError(
                        "WEFT_BLOCKED: target has no admitted read compiler"
                    )
                binding = target["binding"]
                engine_page = replace(current, node=Node("all", current.node.args[:2])) if engine and terminal == "page" else None
                related = render_related_logical(engine_page or current, binding=binding, owner_bound=engine_page is not None)
                logical = related.target_sql if related is not None else render_logical(current, binding=binding)
                if terminal == "count":
                    logical = logical.replace(
                        "SELECT COUNT(*) FROM", 'SELECT COUNT(*) AS "count" FROM', 1
                    )
                entry_class = "CatalogRead"
                if engine:
                    if terminal == "page" and related is None:
                        logical = render_logical(
                            replace(current, node=Node("all", current.node.args[:2])),
                            binding=binding,
                            owner_bound=True,
                        )
                    method = target.get("engineCompiler")
                    if method not in (
                        {"truss-runtime", "truss-runtime-binary"}
                        if kind == "truss"
                        else {
                            "registered",
                            "ashlar-spark4",
                            "ashlar-spark4-fields",
                            "ashlar-spark4-sdk",
                            "ashlar-spark4-sdk-pages",
                            "ashlar-dbsql-20261016",
                            "ashlar-spark4-pages",
                            "ashlar-dbsql-20261016-pages",
                        }
                    ):
                        raise CatalogBuildError(
                            "explicit engine compiler selection required"
                        )
                    if (
                        terminal == "page"
                        and kind == "ashlar"
                        and method
                        not in ("ashlar-spark4-pages", "ashlar-dbsql-20261016-pages", "ashlar-spark4-sdk-pages")
                    ):
                        raise CatalogBuildError(
                            "WEFT_BLOCKED: separately registered original Ashlar page compiler required"
                        )
                    original = target.get("engineRequests", {}).get(
                        name + ":" + str(vi)
                    )
                    if type(original) is not dict or original.get("sql") != logical:
                        raise CatalogBuildError(
                            "original admitted engine SQL must equal the captured declaration"
                        )
                    native = original.get("target", {})
                    if any(
                        native.get(k) != target[k]
                        for k in ("backendId", "backendVersion", "targetProfile")
                    ):
                        raise CatalogBuildError("original engine target differs")
                    if not original.get("modules") or any(
                        m.get("documentJson") != binding["modelJson"]
                        for m in original["modules"]
                    ):
                        raise CatalogBuildError(
                            "original engine model differs from selected logical binding"
                        )
                    navigation: dict[str, Any] = {
                        "related_source": {**original, "sql": related.source_sql},
                        "relationship": related.relationship,
                    } if related is not None else {}
                    if method == "truss-runtime-binary" and related is not None:
                        raise CatalogBuildError("WEFT_BLOCKED: explicit Truss binary profile does not admit navigation")
                    successor_engine = method in ("ashlar-spark4-sdk", "ashlar-spark4-sdk-pages", "truss-runtime-binary")
                    if successor_engine:
                        if terminal == "page":
                            navigation["selected_key"] = _engine_selected_key(record_ref)
                        if method != "truss-runtime-binary" and terminal != "page" and any(step.op == "order" for step in current.node.args[1]):
                            navigation["order_key"] = _engine_selected_key(record_ref)
                        if related is not None:
                            source_step = next(step for step in current.node.args[1] if step.op == "related")
                            source_ref = source_step.args[0]
                            navigation["source_selected_key"] = _engine_selected_key(cast(RecordRef, source_ref))
                    if related_field is not None:
                        original_program = EngineRead.compile_original(
                            compiler, original, method=method,
                            page_size=cast(int, node.args[2]) if terminal == "page" else None,
                            **navigation,
                        )
                        original_outputs = program_json(original_program).get("outputs")
                        candidates = [output for output in original_outputs if type(output) is dict and output.get("name") == related_field] if type(original_outputs) is list else []
                        if len(candidates) != 1 or candidates[0].get("carrier") != "related-keys" or candidates[0].get("nullable") is not False:
                            raise CatalogBuildError("WEFT_BLOCKED: WR-A6 original engine related-Key output descriptor required")
                        engine_decoder = validate_decoder(candidates[0].get("decoder"), related_key_model)
                        if any(engine_decoder[key] != decoder[key] for key in ("bound", "relationship", "key")) or related_base_result is None:
                            raise CatalogBuildError("CATALOG_STALE: original engine relationship or Key differs from captured declaration")
                        entry_result_expr = f"_Q{number}RelatedE{vi}_{target_index}"
                        entry_result = make_related_result_model(entry_result_expr, related_base_result, related_key_model, related_field, engine_decoder, record)
                        lines.append(f"{entry_result_expr} = make_related_result_model({entry_result_expr!r}, {related_row_expr}, {related_key_model.__name__}, {related_field!r}, {engine_decoder!r}, {record.__name__})")
                        compiled: CatalogRead[Any, Any] = EngineRead.from_original(original_program, parameters=params, result=entry_result)
                    else:
                        compiled = EngineRead.build(
                            compiler,
                            original,
                            parameters=params,
                            result=result,
                            method=method,
                            page_size=cast(int, node.args[2])
                            if terminal == "page"
                            else None,
                            **navigation,
                        )
                    entry_class = "EngineRead"
                else:
                    try:
                        compiled = ReviewedSQL(
                            logical, params, result, 1000, keyset=terminal == "page"
                        ).build(
                            compiler,
                            target=cast(str, profile),
                            binding=binding,
                            snapshots=target.get("snapshots"),
                            snapshot=snapshot,
                            stream_page_size=terminal == "page",
                            related_source=related.source_sql if related is not None else None,
                            related_relationship=related.relationship if related is not None else None,
                        )
                    except ReadBuildError as error:
                        if _requests_approximate_distinct(node):
                            raise CatalogBuildError(
                                "WEFT_BLOCKED: WR-A10 approximate distinct; "
                                + str(error)
                            ) from error
                        raise
                if _requests_approximate_distinct(node):
                    require_approximate_profile(compiled.artifact(), profile)
                context = _json(
                    {
                        "inputDigest": manifest["inputDigest"],
                        "entryName": name,
                        "presence": variant.presence,
                        "targetId": target["id"],
                        "configurationSha256": _sha(_json(configuration).encode()),
                        **({"selectedKey": navigation["selected_key"]} if engine and successor_engine and terminal == "page" else {}),
                        **({"sourceSelectedKey": navigation["source_selected_key"]} if engine and successor_engine and related is not None else {}),
                        **({"orderKey": navigation["order_key"]} if engine and successor_engine and "order_key" in navigation else {}),
                    }
                )
                compiled = replace(compiled, context_json=context)
                if cursor_key is not None:
                    ordering = json.loads(compiled.artifact_json).get("cursorOrdering")
                    if engine:
                        engine_program = cast(EngineRead[Any, Any], compiled).artifact()
                        ordered_page = engine_program.get("page") if engine_program["version"] == "weft.engine-page/0.2" and engine_program["compiler"] == "ashlar-spark4-sdk-pages" else None
                        native_key = ordered_page["key"] if ordered_page is not None else engine_program["artifact"]["logicalPlan"]["pageKey"]
                        key_identity = dict(cursor_parameter.key_identity)
                        fields = getattr(cursor_key, "UMF_FIELDS", ())
                        if (
                            native_key["id"] != key_identity["key"]
                            or key_identity["module"] != record_ref.module
                            or key_identity["element"] != record_ref.element
                            or [
                                (f["documentId"], f["module"], f["element"])
                                for f in native_key["fields"]
                            ]
                            != [
                                (key_identity["documentId"], m, e) for m, e, _ in fields
                            ]
                        ):
                            raise CatalogBuildError(
                                "WEFT_BLOCKED: native authored page Key differs from declared Key"
                            )
                        ordering = [
                            {
                                "table": [
                                    record_ref.logical_namespace,
                                    record_ref.logical_name,
                                ],
                                "field": getattr(
                                    record.c, python_name
                                ).ref.logical_name,
                            }
                            for _, _, python_name in fields
                        ]
                    if not isinstance(ordering, list):
                        raise CatalogBuildError(
                            "WEFT_BLOCKED: complete ordering provenance required"
                        )
                    components = []
                    for key_ordinal, key_field in enumerate(cursor_key.model_fields):
                        if engine and ordered_page is not None:
                            components.append((key_field, ordered_page["keySlots"][key_ordinal]))
                            continue
                        logical = getattr(record.c, key_field).ref.logical_name
                        matches = [
                            i
                            for i, item in enumerate(ordering)
                            if item["table"]
                            == [
                                record.objects.ref.logical_namespace,
                                record.objects.ref.logical_name,
                            ]
                            and item["field"] == logical
                        ]
                        if len(matches) != 1:
                            raise CatalogBuildError(
                                "WEFT_BLOCKED: exact selected Key absent from ordering"
                            )
                        components.append((key_field, matches[0]))
                    key_components = tuple(components)
                digest = (
                    original["target"]["bindingSha256"]
                    if engine
                    else _sha(_json(binding).encode())
                )
                platform = tuple(
                    (p["name"], tuple(str(v) for v in p["versions"]))
                    for p in target["platform"]
                )
                pin = (
                    kind,
                    target["backendId"],
                    target["backendVersion"],
                    target["targetProfile"],
                    digest,
                    platform,
                )
                variants.append(
                    f"ReadVariant({variant.presence!r}, TargetPin{pin!r}, {entry_class}({compiled.artifact_json!r}, {params_name}, {entry_result_expr}, context_json={context!r}), {tuple(paths)!r})"
                )
                entries.append(
                    {
                        "name": name,
                        "kind": "query",
                        "targetId": target["id"],
                        "presence": variant.presence,
                        "artifact": json.loads(compiled.artifact_json),
                        "pin": pin,
                        "parameters": paths,
                    }
                )
        plan = f"_Q{number}"
        argument_tuple = (
            "(" + ", ".join(argument_code) + ("," if argument_code else "") + ")"
        )
        lines.extend(
            [
                f"{plan} = ReadPlan({name!r}, {terminal!r}, {argument_tuple}, ({', '.join(variants)},), {tuple_names!r}, {cursor_name!r}, {cursor_key.__name__ if cursor_key else 'None'}, {key_components!r}" + (f", related_field={related_field!r}, related_row_model={related_row_expr}" if related_field is not None else "") + ")",
                "",
            ]
        )
        arguments = "{" + ", ".join(repr(n) + ": " + n for n in argument_names) + "}"
        # Required parameters precede optional parameters without changing declaration binding.
        ordered = [s for s in signature if " = MISSING" not in s] + [
            s for s in signature if " = MISSING" in s
        ]
        tail = ", *, " + ", ".join(ordered + ["timeout: timedelta | None = None"])
        for target_type, returned in [
            ("ReadTarget", return_type),
            ("AsyncReadTarget", "Awaitable[" + return_type + "]"),
        ]:
            lines.extend(
                [
                    "@overload",
                    f"def {name}(target: {target_type}{tail}) -> {returned}: ...",
                ]
            )
        combined = f"{return_type} | Awaitable[{return_type}]"
        lines.extend(
            [
                f"def {name}(target: ReadTarget | AsyncReadTarget{tail}) -> {combined}:",
                f"    return cast({combined}, run_query({plan}, target, {arguments}, timeout=timeout))",
                "",
            ]
        )
        if terminal == "page":
            item_type = item_return_type
            stream_tail = ", *, " + ", ".join(
                ordered
                + [
                    "max_rows: int",
                    "page_size: int | None = None",
                    "timeout: timedelta | None = None",
                ]
            )
            for target_type, returned in [
                ("ReadTarget", f"Generator[{item_type},None,None]"),
                ("AsyncReadTarget", f"AsyncGenerator[{item_type},None]"),
            ]:
                lines.extend(
                    [
                        "@overload",
                        f"def {name}_stream(target: {target_type}{stream_tail}) -> {returned}: ...",
                    ]
                )
            lines.extend(
                [
                    f"def {name}_stream(target: ReadTarget | AsyncReadTarget{stream_tail}) -> Generator[{item_type},None,None] | AsyncGenerator[{item_type},None]:",
                    f"    return cast(Generator[{item_type},None,None] | AsyncGenerator[{item_type},None], run_stream({plan},target,{arguments},max_rows=max_rows,page_size=page_size,timeout=timeout))",
                    "",
                ]
            )
    catalog_configuration = configuration
    catalog_configuration_provenance = configuration_provenance
    if read_profile == "v8":
        catalog_configuration = json.loads(_json(configuration))
        for target in catalog_configuration.get("targets", []):
            if isinstance(target, dict):
                target.pop("deploymentBundle", None)
        catalog_configuration_provenance = dict(configuration_provenance)
        catalog_configuration_provenance["configuration"] = catalog_configuration
    catalog = {
        "contract": "umf-access-catalog/0.1",
        "inputDigest": manifest["inputDigest"],
        "runtimeAbi": manifest["runtimeAbi"],
        "modules": provenance,
        "configuration": catalog_configuration,
        "buildProvenance": catalog_configuration_provenance,
        "entries": entries,
        "generatedReadClients": generated_read_clients,
    }
    outputs = {
        "queries.py": ("\n".join(lines) + "\n").encode(),
        "generated_models.py": generated_models,
        "_umf/catalog.json": (_json(catalog) + "\n").encode(),
        "_umf/privileges.json": (
            _json(privilege_report(targets, entries)) + "\n"
        ).encode(),
    }
    stage = {
        "contract": "umf-access-catalog/0.1",
        "inputDigest": manifest["inputDigest"],
        "runtimeAbi": manifest["runtimeAbi"],
        "inventory": [
            {"path": name, "sha256": _sha(data)}
            for name, data in sorted(outputs.items())
        ],
    }
    outputs["_umf/catalog-manifest.json"] = (_json(stage) + "\n").encode()
    return outputs


def publish_catalog(
    root: Path, package: str, outputs: dict[str, bytes], *, check: bool = False
) -> None:
    with _own_destination(root, package):
        _publish_catalog_owned(root, package, outputs, check=check)


def _requests_approximate_distinct(value: object) -> bool:
    if isinstance(value, Node):
        return (
            value.op == "aggregate"
            and len(value.args) == 3
            and value.args[0] == "approx_count_distinct"
        ) or any(_requests_approximate_distinct(child) for child in value.args)
    if isinstance(value, tuple):
        return any(_requests_approximate_distinct(child) for child in value)
    return False


def _check_publication_generation(
    root: Path, package: str, outputs: dict[str, bytes]
) -> None:
    if set(outputs) != set(OWNED):
        raise CatalogBuildError("exact owned stage-two paths required")
    manifest = json.loads(_read(root / package / "_umf/manifest.json"))
    identity = {key: manifest.get(key) for key in ("inputDigest", "runtimeAbi")}
    if (
        identity["runtimeAbi"]
        != dict(zip(("distribution", "version", "abi"), RUNTIME_IDENTITY, strict=True))
        or type(identity["inputDigest"]) is not str
    ):
        raise CatalogBuildError(
            "CATALOG_STALE: stage-one identity differs", code="CATALOG_STALE"
        )
    for name in ("_umf/catalog.json", "_umf/catalog-manifest.json"):
        candidate = json.loads(outputs[name])
        if any(candidate.get(key) != value for key, value in identity.items()):
            raise CatalogBuildError(
                "CATALOG_STALE: candidate belongs to another stage-one generation",
                code="CATALOG_STALE",
            )
    inventory = manifest.get("inventory")
    if type(inventory) is not list:
        raise CatalogBuildError(
            "CATALOG_STALE: stage-one inventory required", code="CATALOG_STALE"
        )
    seen: set[str] = set()
    for item in inventory:
        if (
            type(item) is not dict
            or set(item) != {"path", "sha256"}
            or type(item["path"]) is not str
        ):
            raise CatalogBuildError(
                "CATALOG_STALE: invalid stage-one inventory", code="CATALOG_STALE"
            )
        relative = Path(item["path"])
        if (
            relative.is_absolute()
            or ".." in relative.parts
            or not relative.parts
            or str(relative) != item["path"]
            or "\\" in item["path"]
            or relative.parts[0] != package
            or str(relative.relative_to(package)) in OWNED
            or item["path"] in seen
        ):
            raise CatalogBuildError(
                "CATALOG_STALE: unsafe stage-one inventory", code="CATALOG_STALE"
            )
        seen.add(item["path"])
        path = root / relative
        if (
            any(parent.is_symlink() for parent in (path, *path.parents))
            or _sha(_read(path)) != item["sha256"]
        ):
            raise CatalogBuildError(
                "CATALOG_STALE: stage-one source drift", code="CATALOG_STALE"
            )


def _publication_tree(destination: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for path in sorted(destination.rglob("*")):
        if path.is_symlink():
            raise CatalogBuildError("package symlinks refuse publication")
        if path.is_file():
            files[str(path.relative_to(destination))] = _read(path)
    return files


def _publish_catalog_owned(
    root: Path, package: str, outputs: dict[str, bytes], *, check: bool = False
) -> None:
    destination = root / package
    if any(path.is_symlink() for path in (destination, *destination.parents)):
        raise CatalogBuildError("package symlinks refuse publication")
    _check_publication_generation(root, package, outputs)
    previous = destination / "_umf/catalog-manifest.json"
    if previous.exists():
        inventory = json.loads(_read(previous))["inventory"]
        expected = set(OWNED) - {"_umf/catalog-manifest.json"}
        if (
            type(inventory) is not list
            or len(inventory) != len(expected)
            or any(
                type(item) is not dict
                or set(item) != {"path", "sha256"}
                or type(item["path"]) is not str
                for item in inventory
            )
            or {item["path"] for item in inventory} != expected
            or any(
                _sha(_read(destination / item["path"])) != item["sha256"]
                for item in inventory
            )
        ):
            raise CatalogBuildError("catalog hand edit or unsafe inventory")
    elif any((destination / path).exists() for path in OWNED):
        raise CatalogBuildError("unowned existing catalog output")
    if check:
        if any(
            not (destination / name).is_file() or _read(destination / name) != data
            for name, data in outputs.items()
        ):
            raise CatalogBuildError("CATALOG_STALE: regenerated bytes differ")
        return
    if set(outputs) != set(OWNED) or destination.is_symlink():
        raise CatalogBuildError("exact owned stage-two paths required")
    before = _publication_tree(destination)
    stage = Path(tempfile.mkdtemp(prefix=".umf-catalog-", dir=root))
    candidate = stage / package
    backup = stage / "original"
    moved = False
    installed = False
    try:
        shutil.copytree(destination, candidate)
        for name, data in outputs.items():
            path = candidate / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        if _publication_tree(destination) != before:
            raise CatalogBuildError(
                "output changed while staging", code="OUTPUT_CHANGED"
            )
        os.replace(destination, backup)
        moved = True
        try:
            os.replace(candidate, destination)
            installed = True
        except BaseException:
            try:
                os.replace(backup, destination)
                moved = False
            except BaseException as restore_error:
                raise CatalogBuildError(
                    "replacement and restoration failed; original package retained",
                    code="WRITE_UNRESOLVED",
                    destination=str(destination.resolve()),
                    backup=str(backup.resolve()),
                    staging=str(stage.resolve()),
                    unresolved=True,
                ) from restore_error
            raise
    finally:
        if not moved or installed:
            shutil.rmtree(stage)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["catalog"])
    parser.add_argument("--config", type=Path, required=True)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--read-profile", choices=("v4", "v5", "v6", "v7", "v8"), default="v4")
    args = parser.parse_args()
    try:
        weft = cast(ReadCompiler, importlib.import_module("weft"))
        root = args.root.resolve()
        config = program_json(_read(args.config).decode("utf-8"))
        with _own_destination(root, config.get("package")):
            outputs = _compile_catalog_owned(config, root, weft, read_profile=args.read_profile)
            _publish_catalog_owned(root, config["package"], outputs, check=args.check)
        print(_json({"status": "pass", "files": list(OWNED)}))
        return 0
    except (ValueError, KeyError, TypeError) as error:
        details: dict[str, Any] = {"status": "refused", "reason": str(error)}
        if isinstance(error, CatalogBuildError) and error.code is not None:
            details.update(code=error.code, **error.metadata)
        print(_json(details), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
