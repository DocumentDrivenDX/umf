# SPDX-License-Identifier: MIT OR Apache-2.0
# Generated from pinned UMF inputs. Regenerate; do not edit.
from __future__ import annotations
from umf_access.dsl import GeneratedSource
from typing import Annotated, ClassVar, Mapping, TypeVar, final
from datetime import date, datetime
from decimal import Decimal
from types import MappingProxyType
from pydantic import BeforeValidator
from .models import *
from .models import UMF_GENERATED_SOURCE
from .models import validate_field__modules_0_extensions_umf_access_views_0_fields_0
from .models import validate_field__modules_0_extensions_umf_access_views_0_fields_1
from .models import validate_field__modules_0_extensions_umf_access_views_0_fields_2
from .models import validate_field__modules_0_extensions_umf_access_views_0_fields_3
from .models import validate_field__modules_0_extensions_umf_access_views_0_fields_4
from .models import validate_field__modules_0_extensions_umf_access_views_1_fields_0
from .models import validate_field__modules_0_extensions_umf_access_views_1_fields_1
from .models import validate_field__modules_0_extensions_umf_access_views_1_fields_2
from umf_access.types import MISSING, StrictModel, Vector
BUNDLE_INPUT_DIGEST = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"

@final
class NoteKey(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    UMF_KEY: ClassVar[bool] = True
    KEY_IDENTITY: ClassVar[Mapping[str, str]] = MappingProxyType({"documentId": "synthetic-table-lifecycle", "coreVersion": "0.10.0", "module": "demo", "element": "Note", "key": "primary"})
    id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_0_fields_0)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

@final
class TaskKey(StrictModel):
    UMF_SOURCE: ClassVar[GeneratedSource] = UMF_GENERATED_SOURCE
    UMF_KEY: ClassVar[bool] = True
    KEY_IDENTITY: ClassVar[Mapping[str, str]] = MappingProxyType({"documentId": "synthetic-table-lifecycle", "coreVersion": "0.10.0", "module": "demo", "element": "Task", "key": "primary"})
    task_id: Annotated[str, BeforeValidator(validate_field__modules_0_extensions_umf_access_views_1_fields_0)]
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "taskId", "task_id"),)
    UMF_BUNDLE_INPUT_DIGEST: ClassVar[str] = "fad875751e92cb81a7c54886c91f143dcd9a0d0a1d4ab4944e1366539f982604"
    UMF_RUNTIME_ABI: ClassVar[tuple[str, str, str]] = ("umf_access", "0.1.0.dev17", "umf-access-runtime/0.1")
    UMF_FINAL: ClassVar[bool] = True

__all__ = ["NoteKey", "TaskKey", "BUNDLE_INPUT_DIGEST"]
