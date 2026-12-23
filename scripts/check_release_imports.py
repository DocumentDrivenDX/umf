#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Refuse a release asset that imports a module it does not ship or declare.

Wheels: every import in every module, at any depth (inside functions too), that names the
wheel's own packages must resolve to a module in the wheel, or to a name its package
`__init__` binds; an import of another UMF package must name a distribution the wheel
requires. Other assets are reported as not applicable here: `check-sdk-exports.mjs` loads
the SDK tarball's exports, and the release smoke runs the CLI tarball and builds the sdist.
"""
from __future__ import annotations

import ast
import re
import sys
import zipfile
from email.parser import Parser
from pathlib import PurePosixPath

FIRST_PARTY = {"umf": "umf-core", "umf_access": "umf-access", "umf_codegen": "umf-codegen",
               "umf_access_generated_executor": "umf-access-generated-executor",
               "umf_migration_runtime": "umf-migration-runtime", "weft": "weft", "umf_weft": "umf-weft"}
# Authoring-only paths that import the compiler or Weft on purpose. The prepared migration path
# refuses seeds and backfills and passes its own installation and plan hooks, so it reaches
# neither; `prepared-runtime-native.py` applies a prepared install with the runtime wheel alone
# to hold that.
OPTIONAL = {(dist, top) for dist in ("umf-access", "umf-migration-runtime") for top in ("umf_codegen", "weft")}


def _module(path: str) -> str | None:
    parts = PurePosixPath(path).parts
    if not parts or ".dist-info" in parts[0] or ".data" in parts[0]:
        return None
    name = parts[-1]
    if name == "__init__.py":
        return ".".join(parts[:-1])
    if name.endswith(".py"):
        return ".".join((*parts[:-1], name[:-3]))
    if name.endswith((".so", ".pyd")):
        return ".".join((*parts[:-1], name.split(".")[0]))
    return None


def _bound(tree: ast.Module) -> set[str]:
    names: set[str] = set()
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            names.add(node.name)
        elif isinstance(node, (ast.Import, ast.ImportFrom)):
            names.update((alias.asname or alias.name).split(".")[0] for alias in node.names)
        elif isinstance(node, (ast.Assign, ast.AnnAssign)):
            for target in node.targets if isinstance(node, ast.Assign) else [node.target]:
                names.update(n.id for n in ast.walk(target) if isinstance(n, ast.Name))
    return names


def _guarded(tree: ast.Module) -> set[int]:
    """Line numbers of imports inside a `try` that handles ImportError."""
    lines: set[int] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Try) and any(
            any(isinstance(n, ast.Name) and n.id in {"ImportError", "ModuleNotFoundError"} for n in ast.walk(h.type))
            for h in node.handlers if h.type is not None
        ):
            lines.update(n.lineno for stmt in node.body for n in ast.walk(stmt) if isinstance(n, (ast.Import, ast.ImportFrom)))
    return lines


def check_wheel(path: str) -> list[str]:
    with zipfile.ZipFile(path) as wheel:
        files = wheel.namelist()
        sources = {m: wheel.read(f).decode() for f in files if f.endswith(".py") and (m := _module(f))}
        packages = {_module(f) for f in files if f.endswith("/__init__.py")}
        metadata = next(f for f in files if f.endswith(".dist-info/METADATA"))
        info = Parser().parsestr(wheel.read(metadata).decode())
        requires = info.get_all("Requires-Dist") or []
        dist = info["Name"].lower().replace("_", "-")
    modules = {m for f in files if (m := _module(f))}
    tops = {m.split(".")[0] for m in modules}
    declared = {re.split(r"[\s;<>=!~\[(]", r, maxsplit=1)[0].lower().replace("_", "-") for r in requires}
    trees = {m: ast.parse(s, m) for m, s in sources.items()}
    problems = []
    for module, tree in trees.items():
        base = module.split(".") if module in packages else module.split(".")[:-1]
        guarded = _guarded(tree)
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                targets = [(alias.name, None) for alias in node.names]
            elif isinstance(node, ast.ImportFrom):
                if node.level:
                    if node.level - 1 > len(base) - 1:
                        problems.append(f"{path}: {module}:{node.lineno} imports beyond its top-level package")
                        continue
                    anchor = base[: len(base) - (node.level - 1)]
                    target = ".".join([*anchor, *([node.module] if node.module else [])])
                else:
                    target = node.module or ""
                targets = [(target, [alias.name for alias in node.names])]
            else:
                continue
            for target, names in targets:
                top = target.split(".")[0]
                where = f"{path}: {module}:{node.lineno}"
                if top in tops:
                    if target not in modules:
                        problems.append(f"{where} imports {target}, which the wheel does not contain")
                    elif names and target in packages:
                        bound = _bound(trees[target]) if target in trees else set()
                        for name in names:
                            if name != "*" and f"{target}.{name}" not in modules and name not in bound:
                                problems.append(f"{where} imports {target}.{name}, which the wheel does not contain")
                elif (top in FIRST_PARTY and FIRST_PARTY[top] not in declared and node.lineno not in guarded
                      and (dist, top) not in OPTIONAL):
                    problems.append(f"{where} imports {top}, a distribution the wheel does not require")
    return problems


def main(paths: list[str]) -> int:
    problems: list[str] = []
    for path in paths:
        if path.endswith(".whl"):
            found = check_wheel(path)
        else:
            print(f"not applicable: {path}")
            continue
        print(f"{'refused' if found else 'checked'}: {path}")
        problems += found
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
