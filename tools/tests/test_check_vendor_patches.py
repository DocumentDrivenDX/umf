import importlib.util
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "scripts/check-vendor-patches.py"
spec = importlib.util.spec_from_file_location("check_vendor_patches", SCRIPT)
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def test_differences_reports_deleted_changed_retyped_and_added_files(tmp_path):
    expected, actual = tmp_path / "expected", tmp_path / "actual"
    for tree in (expected, actual):
        (tree / "tests").mkdir(parents=True)
        for name in ("Cargo.lock", "README.md", "same.rs", "changed.rs", "tests/basic.rs"):
            (tree / name).write_text("one")
    (actual / "Cargo.lock").unlink()
    (actual / "tests/basic.rs").unlink()
    (actual / "README.md").unlink()
    (actual / "README.md").mkdir()
    (actual / "changed.rs").write_text("two")
    (actual / "tags").write_text("one")

    assert check.differences(expected, actual) == ["Cargo.lock", "README.md", "changed.rs", "tags", "tests/basic.rs"]
