#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Run every database case under a corpus directory against one PostgreSQL connection.

Test-only. Each case opens its own connections and rolls them back. The harness
observes the last statement and asks the core `fixtures/compare` for the verdict.

    python scripts/db-harness/run.py --dsn "host=... dbname=..." --corpus fixtures/<dir> [--log run.json]
"""
from __future__ import annotations

import argparse
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import psycopg
from psycopg import sql
from psycopg.rows import dict_row

sys.path.insert(0, str(Path(__file__).parent))
from umf_fixture_loop import compare, load_cases, plan  # noqa: E402 - the sibling module is not on the package path


def execute(connection: psycopg.Connection, statement: dict) -> dict:
    with connection.cursor(row_factory=dict_row) as cursor:
        cursor.execute("RESET ROLE")
        if statement.get("role"):
            cursor.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(statement["role"])))
        for name, value in statement.get("settings", {}).items():
            cursor.execute("SELECT set_config(%s, %s, true)", (name, value))
        try:
            cursor.execute(statement["sql"], statement.get("params"))
        except psycopg.Error as error:
            return {"failure": {
                "sqlstate": error.sqlstate,
                "constraint": error.diag.constraint_name,
                "message": error.diag.message_primary,
            }}
        rows = cursor.fetchall() if cursor.description else []
        return {"rows": json.loads(json.dumps(rows, default=str))}


def observe(dsn: str, case: dict) -> dict:
    sessions: dict[str, psycopg.Connection] = {}

    def session(statement: dict) -> psycopg.Connection:
        name = statement.get("session", "main")
        if name not in sessions:
            sessions[name] = psycopg.connect(dsn, autocommit=False)
            sessions[name].execute("SET statement_timeout = '20s'")
        return sessions[name]

    items = case["statements"]
    flat = [member for item in items for member in item.get("concurrent", [item])]
    last = flat[-1]
    observed: dict = {}
    named: dict = {}
    log: list[str] = []
    try:
        with psycopg.connect(dsn, autocommit=True) as admin:
            for statement in case.get("setup", []):
                admin.execute(statement)
        for item in items:
            group = item.get("concurrent", [item])
            if "concurrent" in item:
                names = [member.get("session", "main") for member in group]
                if len(set(names)) != len(names):
                    raise RuntimeError("concurrent steps need distinct sessions")
            connections = [session(member) for member in group]
            log.extend(member["sql"] for member in group if member.get("logged"))
            with ThreadPoolExecutor(max_workers=len(group)) as pool:
                outcomes = list(pool.map(execute, connections, group))
            for member, outcome in zip(group, outcomes):
                if member.get("observe"):
                    named[member["observe"]] = outcome
                if member is last:
                    observed.update(outcome)
                elif "failure" in outcome and not member.get("observe"):
                    raise RuntimeError(f"statement failed: {outcome['failure']['message']}")
        if named:
            observed["steps"] = named
        if log:
            observed["log"] = log
        return observed
    finally:
        for connection in sessions.values():
            connection.rollback()
            connection.close()
        with psycopg.connect(dsn, autocommit=True) as admin:
            for statement in case.get("teardown", []):
                admin.execute(statement)


def run(dsn: str, corpus: Path, target: str) -> list[dict]:
    selected, results = plan(load_cases(corpus, "database"), target)
    for name, case in selected:
        try:
            report = compare(case, observe(dsn, case))
        except Exception as error:
            report = {"pass": False, "differences": [], "error": str(error)}
        results.append({"case": name, **report})
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dsn", required=True)
    parser.add_argument("--target", default="postgresql", help="run cases whose targets list names this target")
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--log", type=Path, help="write the full results as JSON")
    args = parser.parse_args()
    results = run(args.dsn, args.corpus, args.target)
    for result in results:
        if "skipped" in result:
            print(f"SKIP {result['case']}: {result['skipped']}")
            continue
        print(("PASS " if result["pass"] else "FAIL ") + result["case"])
        if not result["pass"]:
            print("     " + json.dumps(result.get("error") or result["differences"]))
    if args.log:
        args.log.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    skipped = sum("skipped" in result for result in results)
    ran = len(results) - skipped
    failed = sum(not result["pass"] for result in results if "skipped" not in result)
    print(f"{ran - failed} passed, {failed} failed, {skipped} skipped on target {args.target}")
    return 1 if failed or not ran else 0


if __name__ == "__main__":
    raise SystemExit(main())
