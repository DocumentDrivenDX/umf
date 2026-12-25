#!/usr/bin/env python3
"""Check that each vendored crate equals its pinned crates.io release, less its omitted paths, plus its patch file."""
import io
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VENDOR = ROOT / "crates/umf-core/vendor"
PATCHES = ROOT / "patches/rust"
HASHBROWN_OMITTED = (".cargo_vcs_info.json", ".gitignore", "benches", "clippy.toml", "tests")
LOCK_OMITTED = (".cargo_vcs_info.json", "Cargo.lock")
CRATES = {
    "hashbrown-0.12.3": ("hashbrown-0.12.3", HASHBROWN_OMITTED),
    "hashbrown-0.13.2": ("hashbrown-0.13.2", HASHBROWN_OMITTED),
    "json-ld-compaction-0.21.4": ("json-ld-compaction-0.21.4", LOCK_OMITTED),
    "json-ld-context-processing-0.21.4": ("json-ld-context-processing-0.21.4", LOCK_OMITTED),
    "json-ld-expansion-0.21.4": ("json-ld-expansion-0.21.4", LOCK_OMITTED),
    "oxttl-0.2.5": ("oxttl", LOCK_OMITTED),
    "saphyr-parser-0.1.0": ("saphyr-parser", ()),
}


def files(tree):
    return {path.relative_to(tree).as_posix(): path.read_bytes() for path in tree.rglob("*") if path.is_file()}


def differences(expected, actual):
    left, right = files(expected), files(actual)
    return sorted(path for path in left.keys() | right.keys() if left.get(path) != right.get(path))


def main():
    failed = False
    for release, (directory, omitted) in CRATES.items():
        name = release.rpartition("-")[0]
        url = f"https://static.crates.io/crates/{name}/{release}.crate"
        with urllib.request.urlopen(url) as response, tempfile.TemporaryDirectory() as scratch:
            tarfile.open(fileobj=io.BytesIO(response.read())).extractall(scratch, filter="data")
            tree = Path(scratch) / release
            for path in omitted:
                target = tree / path
                shutil.rmtree(target) if target.is_dir() else target.unlink()
            subprocess.run(["patch", "-s", "-p1", "-i", str(PATCHES / f"{release}.patch")], cwd=tree, check=True)
            found = differences(tree, VENDOR / directory)
        print(f"{release}: {'ok' if not found else 'differs: ' + ', '.join(found)}")
        failed |= bool(found)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
