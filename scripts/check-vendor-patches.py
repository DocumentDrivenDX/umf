#!/usr/bin/env python3
"""Check that each vendored crate equals its pinned crates.io release plus its patch file."""
import filecmp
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
CRATES = {
    "hashbrown-0.12.3": "hashbrown-0.12.3",
    "hashbrown-0.13.2": "hashbrown-0.13.2",
    "oxttl-0.2.5": "oxttl",
    "saphyr-parser-0.1.0": "saphyr-parser",
}
OMITTED = (".cargo_vcs_info.json", ".gitignore", "benches", "clippy.toml", "tests", "Cargo.lock")


def differences(left, right, prefix=""):
    comparison = filecmp.dircmp(left, right)
    found = [prefix + name for name in comparison.left_only + comparison.right_only + comparison.diff_files]
    for name in comparison.common_dirs:
        found += differences(left / name, right / name, f"{prefix}{name}/")
    return found


def main():
    failed = False
    for release, directory in CRATES.items():
        name, _, version = release.rpartition("-")
        url = f"https://static.crates.io/crates/{name}/{release}.crate"
        with urllib.request.urlopen(url) as response, tempfile.TemporaryDirectory() as scratch:
            tarfile.open(fileobj=io.BytesIO(response.read())).extractall(scratch, filter="data")
            tree = Path(scratch) / release
            for omitted in OMITTED:
                if not (VENDOR / directory / omitted).exists():
                    target = tree / omitted
                    shutil.rmtree(target) if target.is_dir() else target.unlink(missing_ok=True)
            subprocess.run(["patch", "-s", "-p1", "-i", str(PATCHES / f"{release}.patch")], cwd=tree, check=True)
            found = differences(tree, VENDOR / directory)
        print(f"{release}: {'ok' if not found else 'differs: ' + ', '.join(found)}")
        failed |= bool(found)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
