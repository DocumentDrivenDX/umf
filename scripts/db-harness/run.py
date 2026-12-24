#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Run every database case under a corpus directory against one PostgreSQL connection.

Test-only. Each case opens its own connections and rolls them back. The harness
observes the last statement and asks the core `fixtures/compare` for the verdict.

    python scripts/db-harness/run.py --dsn "host=... dbname=..." --corpus fixtures/<dir> [--log run.json]
"""
from __future__ import annotations

import argparse
import importlib
import importlib.util
import json
import sys
from functools import partial
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import psycopg
from psycopg import sql
from psycopg.rows import dict_row

sys.path.insert(0, str(Path(__file__).parent))
from umf_fixture_loop import compare, corpora, load_cases, plan  # noqa: E402 - the sibling module is not on the package path


def load_provider(reference: str):
    if reference.endswith(".py"):
        spec = importlib.util.spec_from_file_location(Path(reference).stem, reference)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module
    return importlib.import_module(reference)


def failure(error: psycopg.Error) -> dict:
    return {"failure": {
        "sqlstate": error.sqlstate,
        "constraint": error.diag.constraint_name,
        "message": error.diag.message_primary,
    }}


def open_savepoint(connection: psycopg.Connection) -> bool:
    return connection.info.transaction_status != psycopg.pq.TransactionStatus.IDLE


def execute(providers: dict, session: tuple[psycopg.Connection, set], statement: dict) -> dict:
    connection, applied = session
    try:
        connection.execute("SAVEPOINT umf_statement")
        try:
            outcome = run_statement(providers, connection, applied, statement)
            if open_savepoint(connection):
                connection.execute("RELEASE SAVEPOINT umf_statement")
        except psycopg.Error:
            if open_savepoint(connection):
                connection.execute("ROLLBACK TO SAVEPOINT umf_statement")
                connection.execute("RELEASE SAVEPOINT umf_statement")
            raise
        if statement.get("commit"):
            connection.commit()
        return outcome
    except psycopg.Error as error:
        return failure(error)


def run_statement(providers: dict, connection: psycopg.Connection, applied: set, statement: dict) -> dict:
    connection.execute("RESET ROLE")
    for name in applied:
        connection.execute("SELECT set_config(%s, NULL, true)", (name,))
    applied.clear()
    if statement.get("role"):
        connection.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(statement["role"])))
    for name, value in statement.get("settings", {}).items():
        connection.execute("SELECT set_config(%s, %s, true)", (name, value))
        applied.add(name)
    if "action" in statement:
        return providers["actions"].run(statement["action"], connection) or {"rows": []}
    with connection.cursor(row_factory=dict_row) as cursor:
        cursor.execute(statement["sql"], statement.get("params"))
        rows = cursor.fetchall() if cursor.description else []
    return {"rows": json.loads(json.dumps(rows, default=str))}


def install(dsn: str, document: dict) -> None:
    with psycopg.connect(dsn, autocommit=True) as admin:
        for statement in document.get("model", []):
            admin.execute(statement)
        for table, rows in document.get("rows", {}).items():
            target = sql.SQL(".").join(sql.Identifier(part) for part in table.split("."))
            for row in rows:
                columns = sql.SQL(", ").join(sql.Identifier(column) for column in row)
                marks = sql.SQL(", ").join(sql.Placeholder() for _ in row)
                values = [json.dumps(v) if isinstance(v, (dict, list)) else v for v in row.values()]
                admin.execute(sql.SQL("INSERT INTO {} ({}) VALUES ({})").format(target, columns, marks), values)


def run_statements(dsn: str, statements: list[str]) -> list[str]:
    errors = []
    try:
        with psycopg.connect(dsn, autocommit=True) as admin:
            for statement in statements:
                try:
                    admin.execute(statement)
                except psycopg.Error as error:
                    errors.append(f"{statement}: {error}")
    except psycopg.Error as error:
        errors.append(f"connect: {error}")
    return errors


def observe(dsn: str, case: dict, providers: dict) -> dict:
    sessions: dict[str, tuple[psycopg.Connection, set]] = {}

    def session(statement: dict) -> tuple[psycopg.Connection, set]:
        name = statement.get("session", "main")
        if name not in sessions:
            connection = psycopg.connect(dsn, autocommit=False)
            sessions[name] = (connection, set())
            connection.execute("SET statement_timeout = '20s'")
        return sessions[name]

    resolved = []
    for item in case["statements"]:
        group = [
            {**{key: value for key, value in member.items() if key != "lowered"}, **providers["lowerer"].lower(member["lowered"])}
            if "lowered" in member else member
            for member in item.get("concurrent", [item])
        ]
        resolved.append(("concurrent" in item, group))
    last = resolved[-1][1][-1]
    observed: dict = {}
    named: dict = {}
    log: list[str] = []
    try:
        errors = run_statements(dsn, case.get("setup", []))
        if errors:
            raise RuntimeError("setup failed: " + "; ".join(errors))
        for concurrent, group in resolved:
            if concurrent:
                names = [member.get("session", "main") for member in group]
                if len(set(names)) != len(names):
                    raise RuntimeError("concurrent steps need distinct sessions")
            connections = [session(member) for member in group]
            log.extend(member["sql"] for member in group if member.get("logged") and "sql" in member)
            with ThreadPoolExecutor(max_workers=len(group)) as pool:
                outcomes = list(pool.map(partial(execute, providers), connections, group))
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
        for connection, _ in sessions.values():
            for close in (connection.rollback, connection.close):
                try:
                    close()
                except psycopg.Error:
                    pass


def run_case(dsn: str, name: str, case: dict, providers: dict) -> dict:
    try:
        report = compare(case, observe(dsn, case, providers))
    except Exception as error:
        report = {"pass": False, "differences": [], "error": str(error)}
    errors = run_statements(dsn, case.get("teardown", []))
    if errors:
        message = "teardown failed: " + "; ".join(errors)
        report = {**report, "pass": False, "error": "; ".join(filter(None, [report.get("error"), message]))}
    return {"case": name, **report}


def server_version(dsn: str) -> str:
    with psycopg.connect(dsn) as connection:
        return connection.execute("SHOW server_version").fetchone()[0]


def run(dsn: str, corpus: Path, target: str, providers: dict) -> list[dict]:
    selected, results = plan(load_cases(corpus, "database"), target, frozenset(providers))
    files: dict[str, list[tuple[str, dict]]] = {}
    for name, case in selected:
        files.setdefault(name.split("#")[0], []).append((name, case))
    for file, cases in files.items():
        document = cases[0][1].get("install", {})
        try:
            try:
                install(dsn, document)
                failed = None
            except Exception as error:
                failed = f"install failed: {error}"
            for name, case in cases:
                if failed:
                    results.append({"case": name, "pass": False, "differences": [], "error": failed})
                else:
                    results.append(run_case(dsn, name, case, providers))
        finally:
            errors = run_statements(dsn, document.get("teardown", []))
            if errors:
                results.append({"case": f"{file}#teardown", "pass": False, "differences": [], "error": "; ".join(errors)})
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dsn", required=True)
    parser.add_argument("--target", default="postgresql", help="run cases whose targets list names this target")
    parser.add_argument("--lowerer", help="module or .py file with lower(lowered) -> {sql, params}; runs `lowered` statements")
    parser.add_argument("--actions", help="module or .py file with run(action, connection) -> outcome or None; runs `action` steps")
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--log", type=Path, help="write the full results as JSON")
    args = parser.parse_args(argv)
    providers = {name: load_provider(reference) for name, reference in (("lowerer", args.lowerer), ("actions", args.actions)) if reference}
    results = run(args.dsn, args.corpus, args.target, providers)
    for result in results:
        if "skipped" in result:
            print(f"SKIP {result['case']}: {result['skipped']}")
            continue
        print(("PASS " if result["pass"] else "FAIL ") + result["case"])
        if not result["pass"]:
            print("     " + json.dumps(result.get("error") or result["differences"]))
    if args.log:
        document = {"corpora": corpora(args.corpus), "target": args.target, "server_version": server_version(args.dsn), "results": results}
        args.log.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    skipped = sum("skipped" in result for result in results)
    ran = len(results) - skipped
    failed = sum(not result["pass"] for result in results if "skipped" not in result)
    print(f"{ran - failed} passed, {failed} failed, {skipped} skipped on target {args.target}")
    return 1 if failed or not ran else 0


if __name__ == "__main__":
    raise SystemExit(main())
