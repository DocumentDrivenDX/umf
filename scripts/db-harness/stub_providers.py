# SPDX-License-Identifier: MIT OR Apache-2.0
"""Stub providers for the self-test corpus: a lowerer and an action runner."""


def lower(lowered: dict) -> dict:
    return {"sql": "SELECT %s::integer AS n", "params": [lowered["inputs"]["n"]]}


def run(action: dict, connection) -> dict | None:
    if action["name"] == "commit":
        connection.commit()
    if action["name"] == "fail":
        connection.execute("SELECT 1 / 0")
    return None
