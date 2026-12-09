# SPDX-License-Identifier: MIT OR Apache-2.0
# Generated from pinned UMF inputs. Regenerate; do not edit.
from __future__ import annotations
from .models import *
from .keys import *
from umf_access.codec_support import CodecField, encode_model, decode_model

_codec_NoteCreate: tuple[CodecField, ...] = ({"python": "id", "field": "id", "kind": "identity", "item": None}, {"python": "owner", "field": "owner", "kind": "identity", "item": None}, {"python": "enabled", "field": "enabled", "kind": "identity", "item": None}, {"python": "amount", "field": "amount", "kind": "identity", "item": None}, {"python": "payload", "field": "payload", "kind": "identity", "item": None},)
def encode_Note_create(value: NoteCreate) -> dict[str, object]:
    return encode_model(NoteCreate, value, _codec_NoteCreate)

_codec_NotePatch: tuple[CodecField, ...] = ()
def encode_Note_patch(value: NotePatch) -> dict[str, object]:
    return encode_model(NotePatch, value, _codec_NotePatch)

_codec_Note: tuple[CodecField, ...] = ({"python": "id", "field": "id", "kind": "identity", "item": None}, {"python": "owner", "field": "owner", "kind": "identity", "item": None}, {"python": "enabled", "field": "enabled", "kind": "identity", "item": None}, {"python": "amount", "field": "amount", "kind": "identity", "item": None}, {"python": "payload", "field": "payload", "kind": "identity", "item": None},)
def decode_Note(columns: list[str], row: list[object]) -> Note:
    return decode_model(Note, columns, row, _codec_Note)

_codec_TaskCreate: tuple[CodecField, ...] = ({"python": "task_id", "field": "taskId", "kind": "identity", "item": None}, {"python": "task_owner", "field": "taskOwner", "kind": "identity", "item": None}, {"python": "task_value", "field": "taskValue", "kind": "identity", "item": None},)
def encode_Task_create(value: TaskCreate) -> dict[str, object]:
    return encode_model(TaskCreate, value, _codec_TaskCreate)

_codec_TaskPatch: tuple[CodecField, ...] = ()
def encode_Task_patch(value: TaskPatch) -> dict[str, object]:
    return encode_model(TaskPatch, value, _codec_TaskPatch)

_codec_Task: tuple[CodecField, ...] = ({"python": "task_id", "field": "taskId", "kind": "identity", "item": None}, {"python": "task_owner", "field": "taskOwner", "kind": "identity", "item": None}, {"python": "task_value", "field": "taskValue", "kind": "identity", "item": None},)
def decode_Task(columns: list[str], row: list[object]) -> Task:
    return decode_model(Task, columns, row, _codec_Task)
