# SPDX-License-Identifier: MIT OR Apache-2.0
# Generated from pinned UMF inputs. Regenerate; do not edit.
from __future__ import annotations
from datetime import date, datetime
from decimal import Decimal
from typing import Annotated, ClassVar, TYPE_CHECKING, TypeVar, final
from pydantic import BeforeValidator, TypeAdapter
from umf_access.dsl import FieldRef, GeneratedSource
from umf_access.types import MISSING, StrictModel, Vector
from umf_access.values import validate_integer, validate_decimal, validate_string, validate_date, validate_instant, validate_local, validate_boolean, validate_binary, validate_length, validate_range, validate_allowed, validate_vector, validate_float32, FieldValidator
_AliasTag = TypeVar("_AliasTag")
UMF_GENERATED_SOURCE = GeneratedSource(document_id="synthetic-table-lifecycle", core_version="0.10.0", document_sha256="a0489fea5ce87b3ca294007a9987d681ebefa07d52ed26beb83f4f76b55dcb5d", input_digest="fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604", runtime_abi="umf-access-runtime/0.1")
if TYPE_CHECKING:
    from .fields import NoteColumns, NoteQuery, NoteAlias
    from .fields import TaskColumns, TaskQuery, TaskAlias

validate_field__modules_0_extensions_umf_access_views_0_fields_0 = FieldValidator(kind="string")

validate_field__modules_0_extensions_umf_access_views_0_fields_1 = FieldValidator(kind="string")

validate_field__modules_0_extensions_umf_access_views_0_fields_2 = FieldValidator(kind="boolean")

validate_field__modules_0_extensions_umf_access_views_0_fields_3 = FieldValidator(kind="decimal", precision=8, scale=2)

validate_field__modules_0_extensions_umf_access_views_0_fields_4 = FieldValidator(kind="string")

validate_field__modules_0_extensions_umf_access_views_1_fields_0 = FieldValidator(kind="string")

validate_field__modules_0_extensions_umf_access_views_1_fields_1 = FieldValidator(kind="string")

validate_field__modules_0_extensions_umf_access_views_1_fields_2 = FieldValidator(kind="string")

@final
class Note(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    c: ClassVar[NoteColumns]
    objects: ClassVar[NoteQuery]
    @classmethod
    def alias(cls, tag: type[_AliasTag]) -> NoteAlias[_AliasTag]:
        from .fields import NoteAlias
        return NoteAlias(tag)
    id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_0)]
    owner: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_1)]
    enabled: Annotated[bool, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_2)]
    amount: Annotated[Decimal, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_3)]
    payload: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_4)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"), ("demo", "owner", "owner"), ("demo", "enabled", "enabled"), ("demo", "amount", "amount"), ("demo", "payload", "payload"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class NoteCreate(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_0)]
    owner: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_1)]
    enabled: Annotated[bool, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_2)]
    amount: Annotated[Decimal, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_3)]
    payload: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_4)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"), ("demo", "owner", "owner"), ("demo", "enabled", "enabled"), ("demo", "amount", "amount"), ("demo", "payload", "payload"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class NotePatch(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = ()
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class Task(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    c: ClassVar[TaskColumns]
    objects: ClassVar[TaskQuery]
    @classmethod
    def alias(cls, tag: type[_AliasTag]) -> TaskAlias[_AliasTag]:
        from .fields import TaskAlias
        return TaskAlias(tag)
    task_id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_0)]
    task_owner: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_1)]
    task_value: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_2)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "taskId", "task_id"), ("demo", "taskOwner", "task_owner"), ("demo", "taskValue", "task_value"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class TaskCreate(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    task_id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_0)]
    task_owner: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_1)]
    task_value: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_2)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "taskId", "task_id"), ("demo", "taskOwner", "task_owner"), ("demo", "taskValue", "task_value"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class TaskPatch(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = ()
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

__all__ = ["Note", "NoteCreate", "NotePatch", "Task", "TaskCreate", "TaskPatch"]
