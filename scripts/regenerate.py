#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Regenerate every generated file, or with --check report every one that is stale."""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PY = sys.executable

# Order matters: the saga package feeds the codegen resources, the action runtime custody and plan identity.
# The metamodel outputs embed a digest of the sources, the codegen literals embed the outputs, and the manifest
# records the literals file (which is excluded from the compiler digest). The rest is the set-version.py order.
STEPS = [
    ("saga package", [PY, "scripts/build-saga-package.py"], [PY, "scripts/build-saga-package.py", "--check"]),
    ("metamodel", ["bun", "scripts/metamodel/build.ts"], ["bun", "scripts/metamodel/build.ts", "--check"]),
    ("codegen literals", [PY, "tools/generate_codegen_resource_literals.py"], [PY, "tools/generate_codegen_resource_literals.py", "--check"]),
    ("metamodel manifest", ["bun", "scripts/metamodel/build.ts"], None),
    ("action runtime resources", [PY, "scripts/action-runtime-resources.py"], [PY, "scripts/action-runtime-resources.py", "--check"]),
    ("codegen resources", [PY, "scripts/sync-codegen-resources.py", "--write"], [PY, "scripts/sync-python-resources.py", "--check"]),
    ("action plan identity", ["bun", "scripts/actions-plan-identity.ts"], ["bun", "scripts/actions-plan-identity.ts", "--check"]),
]


def run(command):
    print("+", " ".join(command), flush=True)
    return subprocess.run(command, cwd=ROOT).returncode


def main(argv):
    if argv not in ([], ["--check"]):
        sys.exit("usage: python3 scripts/regenerate.py [--check]")
    if argv:
        stale = [name for name, _, check in STEPS if check and run(check) != 0]
        if stale:
            print(f"::error::Stale generated files: {', '.join(stale)}. Run: python3 scripts/regenerate.py", file=sys.stderr)
            sys.exit(1)
        return
    for name, write, _ in STEPS:
        if run(write) != 0:
            sys.exit(f"regenerate: step '{name}' failed")


if __name__ == "__main__":
    main(sys.argv[1:])
