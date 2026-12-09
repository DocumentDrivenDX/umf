from typing import assert_type
from umf_access.dsl import Terminal
from umf_access.unified.generated_join_query import GeneratedJoinedReadQuery
from .generated_sdk import GeneratedClientFacade
from .models import Note, Task


def typed_calls(client: GeneratedClientFacade) -> None:
    root = client.models.Task
    target = client.models.Note
    joined = root.objects.join(root.c.task_note)
    assert_type(joined, GeneratedJoinedReadQuery[Task, Note, Task])
    mixed = joined.where((root.c.task_owner == "alice") & (target.c.payload == "ready"))
    selected = mixed.order_by(root.c.task_value.asc(), target.c.payload.desc()).limit(8).select(
        root.c.task_value, target.c.payload
    )
    assert_type(selected.all(), Terminal[list[tuple[str, str]]])
    assert_type(joined.select().all(), Terminal[list[tuple[()]]])
    preselected = root.objects.select(root.c.task_id).join(root.c.task_note)
    assert_type(preselected, GeneratedJoinedReadQuery[Task, Note, tuple[str]])
