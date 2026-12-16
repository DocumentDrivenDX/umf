# SPDX-License-Identifier: MIT OR Apache-2.0
"""The two databases the D1 tests run on: SQLite, and Wrangler's local D1."""

import json
import sqlite3
import subprocess
from pathlib import Path

INTERNAL_TABLES = (
    "CREATE TABLE _cf_KV (key TEXT PRIMARY KEY, value BLOB) WITHOUT ROWID",
    "CREATE TABLE _cf_METADATA (key INTEGER PRIMARY KEY, value BLOB)",
)


class BatchError(Exception):
    """The database refused a batch, so none of its statements may persist."""


class SqliteDatabase:
    """SQLite with D1's foreign-key and rename settings and its internal tables."""

    local_d1 = False

    def __init__(self):
        self._connection = sqlite3.connect(":memory:", isolation_level=None)
        self._connection.row_factory = sqlite3.Row
        self._connection.execute("PRAGMA foreign_keys = ON")
        self._connection.execute("PRAGMA legacy_alter_table = OFF")
        for statement in INTERNAL_TABLES:
            self._connection.execute(statement)

    def run(self, *statements):
        """Run ``sql`` or ``(sql, values)`` items as one atomic batch."""
        self._connection.execute("BEGIN IMMEDIATE")
        try:
            rows = [
                [dict(row) for row in self._connection.execute(sql, values)]
                for sql, values in map(_bound, statements)
            ]
        except sqlite3.Error as error:
            self._connection.execute("ROLLBACK")
            raise BatchError(str(error)) from error
        self._connection.execute("COMMIT")
        return rows

    async def batch(self, statements):
        return self.run(*statements)

    def close(self):
        self._connection.close()


class LocalD1Database(SqliteDatabase):
    """A fresh local D1 served by ``d1_local.mjs``."""

    local_d1 = True

    def __init__(self, wrangler, scratch):
        self._process = subprocess.Popen(
            [
                "node",
                str(Path(__file__).with_name("d1_local.mjs")),
                str(wrangler),
                str(scratch),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            cwd=scratch,  # Wrangler writes a .wrangler directory here
            encoding="utf-8",
        )
        assert self._reply() == {"ready": True}

    def _reply(self):
        for line in self._process.stdout:
            if line.startswith("D1 "):
                return json.loads(line[3:])
        raise RuntimeError(f"local D1 exited with status {self._process.wait()}")

    def run(self, *statements):
        self._process.stdin.write(json.dumps(list(map(_bound, statements))) + "\n")
        self._process.stdin.flush()
        reply = self._reply()
        if "error" in reply:
            raise BatchError(reply["error"])
        return reply["rows"]

    def close(self):
        self._process.stdin.close()
        self._process.stdout.close()
        self._process.wait(timeout=30)


def _bound(statement):
    return (statement, ()) if isinstance(statement, str) else statement
