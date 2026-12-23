#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Run every database case under a corpus directory against one PostgreSQL connection.

Test-only. Each case runs in its own transaction, which is rolled back. The harness
observes the last statement and asks the core `fixtures/compare` for the verdict.

    python scripts/db-harness/run.py --dsn "host=... dbname=..." --corpus fixtures/<dir> [--log run.json]
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import psycopg
from psycopg import sql
from psycopg.rows import dict_row

sys.path.insert(0, str(Path(__file__).parent))
from umf_fixture_loop import compare, load_cases  # noqa: E402 - the sibling module is not on the package path


def observe(connection: psycopg.Connection, case: dict) -> dict:
    statements = case["statements"]
    with connection.cursor(row_factory=dict_row) as cursor:
        for index, statement in enumerate(statements):
            last = index == len(statements) - 1
            cursor.execute("RESET ROLE")
            if statement.get("role"):
                cursor.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(statement["role"])))
            for name, value in statement.get("settings", {}).items():
                cursor.execute("SELECT set_config(%s, %s, true)", (name, value))
            try:
                cursor.execute(statement["sql"], statement.get("params"))
            except psycopg.Error as error:
                if not last:
                    raise RuntimeError(f"setup statement {index} failed: {error}") from error
                return {"failure": {
                    "sqlstate": error.sqlstate,
                    "constraint": error.diag.constraint_name,
                    "message": error.diag.message_primary,
                }}
            if last:
                rows = cursor.fetchall() if cursor.description else []
                return {"rows": json.loads(json.dumps(rows, default=str))}
    raise RuntimeError("a database case needs at least one statement")


def run(dsn: str, corpus: Path) -> list[dict]:
    results = []
    with psycopg.connect(dsn, autocommit=False) as connection:
        for name, case in load_cases(corpus, "database"):
            try:
                report = compare(case, observe(connection, case))
            except Exception as error:
                report = {"pass": False, "differences": [], "error": str(error)}
            finally:
                connection.rollback()
            results.append({"case": name, **report})
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dsn", required=True)
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--log", type=Path, help="write the full results as JSON")
    args = parser.parse_args()
    results = run(args.dsn, args.corpus)
    for result in results:
        print(("PASS " if result["pass"] else "FAIL ") + result["case"])
        if not result["pass"]:
            print("     " + json.dumps(result.get("error") or result["differences"]))
    if args.log:
        args.log.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    failed = sum(not result["pass"] for result in results)
    print(f"{len(results) - failed} passed, {failed} failed, {len(results)} database cases")
    return 1 if failed or not results else 0


if __name__ == "__main__":
    raise SystemExit(main())
