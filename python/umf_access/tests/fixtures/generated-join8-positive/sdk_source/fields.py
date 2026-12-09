# SPDX-License-Identifier: MIT OR Apache-2.0
# Generated from pinned UMF inputs. Regenerate; do not edit.
from __future__ import annotations
from datetime import date, datetime
from decimal import Decimal
from typing import TypedDict, overload, ClassVar, Mapping, Generic, TypeVar, cast, Never
from pydantic import BaseModel
from umf_access.types import MISSING
from types import MappingProxyType
from umf_access.dsl import Join, RequiredJoin, OptionalJoin, RequiredNavigation, OptionalNavigation, ManyNavigation, JoinProjection, Column, FieldRef, RecordRef, Query, Terminal, Related, Param, Selection, AliasOwner, RecordAlias, alias_column, alias_record, alias_relationship
from .models import *
from .models import UMF_GENERATED_SOURCE
from .keys import *
from umf_access.dsl.search import KeywordIndex, VectorIndex, RankedQuery, SearchLeg, RANKED_MODEL_PROFILE, require_ranked_model_profile
from umf_access.types import Vector
require_ranked_model_profile(RANKED_MODEL_PROFILE, "umf.ranked-generated-model/0.1")
_AliasTag = TypeVar("_AliasTag")
_RankedRow = TypeVar("_RankedRow")
_ProjectionT = TypeVar("_ProjectionT", bound=BaseModel)
_RankedT1 = TypeVar("_RankedT1")
_RankedT2 = TypeVar("_RankedT2")
_RankedT3 = TypeVar("_RankedT3")
_RankedT4 = TypeVar("_RankedT4")
_RankedT5 = TypeVar("_RankedT5")
_RankedT6 = TypeVar("_RankedT6")
_RankedT7 = TypeVar("_RankedT7")
_RankedT8 = TypeVar("_RankedT8")

class NoteColumns:
    id: Column[Note, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="id", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/0"
    owner: Column[Note, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="owner", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/1"
    enabled: Column[Note, bool] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="enabled", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/3"
    amount: Column[Note, Decimal] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="amount", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/4"
    payload: Column[Note, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="payload", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/5"

class NoteUpdate(TypedDict, total=False):
    pass

class NoteQuery(Query[Note, Note, NoteKey]):
    UMF_UPDATE_FIELDS: ClassVar[Mapping[str, FieldRef]] = MappingProxyType({})
    def update(self) -> Terminal[object]:
        return self._update_present({})

Note.c = NoteColumns()
Note.objects = NoteQuery(RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Note", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="id", field_module="demo", logical_name=None),)))

class NoteAliasColumns(Generic[_AliasTag]):
    def __init__(self, tag: type[_AliasTag]) -> None:
        self.id: Column[AliasOwner[Note, _AliasTag], str] = alias_column(Note.c.id, tag)
        self.owner: Column[AliasOwner[Note, _AliasTag], str] = alias_column(Note.c.owner, tag)
        self.enabled: Column[AliasOwner[Note, _AliasTag], bool] = alias_column(Note.c.enabled, tag)
        self.amount: Column[AliasOwner[Note, _AliasTag], Decimal] = alias_column(Note.c.amount, tag)
        self.payload: Column[AliasOwner[Note, _AliasTag], str] = alias_column(Note.c.payload, tag)

class NoteAlias(RecordAlias[Note, _AliasTag]):
    def __init__(self, tag: type[_AliasTag]) -> None:
        super().__init__(alias_record(Note.objects.ref, tag), tag)
    @property
    def c(self) -> NoteAliasColumns[_AliasTag]:
        return NoteAliasColumns(self.tag)
    @property
    def objects(self) -> Query[AliasOwner[Note, _AliasTag], Note, NoteKey]:
        return Query(self.ref)

class TaskColumns:
    task_id: Column[Task, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskId", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/6"
    task_owner: Column[Task, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskOwner", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/7"
    task_value: Column[Task, str] = Column(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskValue", field_module="demo", temporal=None, logical_name=None))
    "UMF source logical#/modules/0/elements/8"
    task_note: RequiredNavigation[Task, Note, TaskKey, NoteKey, NoteKey, TaskKey] = RequiredNavigation(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="TaskNote", field_module="demo", logical_name="TaskNote"), RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Note", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="id", field_module="demo", logical_name=None),)), optional=False, source_query=RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Task", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskId", field_module="demo", logical_name=None),)), target_query=RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Note", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Note", field="id", field_module="demo", logical_name=None),)), inverse_key_target=RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Task", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskId", field_module="demo", logical_name=None),)))
    "UMF source logical#/modules/0/relationships/0"

class TaskUpdate(TypedDict, total=False):
    pass

class TaskQuery(Query[Task, Task, TaskKey]):
    UMF_UPDATE_FIELDS: ClassVar[Mapping[str, FieldRef]] = MappingProxyType({})
    def update(self) -> Terminal[object]:
        return self._update_present({})

Task.c = TaskColumns()
Task.objects = TaskQuery(RecordRef(source=UMF_GENERATED_SOURCE, key_id="primary", module="demo", element="Task", logical_namespace="demo", logical_name=None, key=(FieldRef(source=UMF_GENERATED_SOURCE, module="demo", element="Task", field="taskId", field_module="demo", logical_name=None),)))

class TaskAliasColumns(Generic[_AliasTag]):
    def __init__(self, tag: type[_AliasTag]) -> None:
        self.task_id: Column[AliasOwner[Task, _AliasTag], str] = alias_column(Task.c.task_id, tag)
        self.task_owner: Column[AliasOwner[Task, _AliasTag], str] = alias_column(Task.c.task_owner, tag)
        self.task_value: Column[AliasOwner[Task, _AliasTag], str] = alias_column(Task.c.task_value, tag)
        self.task_note: RequiredJoin[AliasOwner[Task, _AliasTag], Note, NoteKey] = alias_relationship(Task.c.task_note, tag)

class TaskAlias(RecordAlias[Task, _AliasTag]):
    def __init__(self, tag: type[_AliasTag]) -> None:
        super().__init__(alias_record(Task.objects.ref, tag), tag)
    @property
    def c(self) -> TaskAliasColumns[_AliasTag]:
        return TaskAliasColumns(self.tag)
    @property
    def objects(self) -> Query[AliasOwner[Task, _AliasTag], Task, TaskKey]:
        return Query(self.ref)
