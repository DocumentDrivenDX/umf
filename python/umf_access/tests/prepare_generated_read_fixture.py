# SPDX-License-Identifier: MIT OR Apache-2.0
"""Provision one disposable PostgreSQL fixture and emit a local generated-read artifact.

This is test support only. The receipt issuer below is deliberately local and
must not be treated as deployment provenance.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import json
import re
import shutil
import sys
import subprocess
import tomllib
import uuid
import zipfile
from pathlib import Path

import psycopg
from psycopg import sql


def _json_bytes(value: object) -> bytes:
    from umf_access_generated_executor._canonical import canonical_json

    return canonical_json(value)


def _write_source_sidecar(output: Path, source_text: str, source_digest: str) -> None:
    """Preserve fixture input bytes and prove they match the issued source pin."""
    source_bytes = source_text.encode("utf-8")
    if hashlib.sha256(source_bytes).hexdigest() != source_digest:
        raise ValueError("fixture source sidecar differs from the issued source digest")
    (output / "source.umf.json").write_bytes(source_bytes)


def _inventory(
    root: Path, files: list[Path], *, version: str
) -> tuple[dict[str, object], str]:
    """Hash a closed set of regular files using root-relative POSIX paths."""
    if root.is_symlink():
        raise ValueError(f"{version} root refuses symlinks: {root}")
    root = root.resolve(strict=True)
    entries: list[dict[str, str]] = []
    seen: set[str] = set()
    for candidate in files:
        if candidate.is_symlink():
            raise ValueError(f"{version} refuses symlinks: {candidate}")
        resolved = candidate.resolve(strict=True)
        if root not in resolved.parents or not resolved.is_file():
            raise ValueError(f"{version} path escapes or is not a file: {candidate}")
        relative = resolved.relative_to(root).as_posix()
        if relative in seen:
            raise ValueError(f"{version} contains duplicate path: {relative}")
        seen.add(relative)
        entries.append({"path": relative, "sha256": hashlib.sha256(resolved.read_bytes()).hexdigest()})
    entries.sort(key=lambda entry: entry["path"])
    if not entries:
        raise ValueError(f"{version} is empty")
    preimage = {"version": version, "files": entries}
    from umf_access_generated_executor._canonical import canonical_json

    return preimage, hashlib.sha256(canonical_json(preimage)).hexdigest()


def _tree_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for path in root.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"source inventory refuses symlinks: {path}")
        if path.is_file():
            files.append(path)
    return files


def _weft_inventory(root: Path) -> tuple[dict[str, object], str, dict[str, object]]:
    """Inventory all first-party build inputs and the local Cargo patch source."""
    if root.is_symlink():
        raise ValueError(f"Weft source root refuses symlinks: {root}")
    root = root.resolve(strict=True)
    files: list[Path] = []
    root_files = (
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml",
        "LICENSE.md", "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-LICENSES.txt",
    )
    for relative in root_files:
        candidate = root / relative
        if candidate.exists():
            files.append(candidate)
    crate_names = ("weft-core", "weft-postgresql", "weft-runtime", "weft-python", "weft-databricks")
    for name in crate_names:
        crate = root / "crates" / name
        for relative in ("Cargo.toml", "build.rs", "pyproject.toml", "README.md"):
            candidate = crate / relative
            if candidate.exists():
                files.append(candidate)
        source = crate / "src"
        if source.exists():
            files.extend(_tree_files(source))
    vendor = root / "vendor" / "ahash"
    for relative in ("Cargo.toml", "build.rs"):
        candidate = vendor / relative
        if candidate.exists():
            files.append(candidate)
    if (vendor / "src").exists():
        files.extend(_tree_files(vendor / "src"))
    preimage, digest = _inventory(
        root, files, version="weft.build-source-inventory/1"
    )
    pyproject = tomllib.loads((root / "crates/weft-python/pyproject.toml").read_text())
    build_context = {
        "sourceHead": _git_head(root),
        "sourceWorkingTreeDirty": _git_dirty(root),
        "maturinFeatures": pyproject.get("tool", {}).get("maturin", {}).get("features"),
        "buildProfile": "release",
        "rustToolchainFile": (root / "rust-toolchain.toml").read_text().strip(),
        "cargoVersion": _tool_version("cargo", "--version"),
        "rustcVersion": _tool_version("rustc", "--version"),
        "maturinVersion": _tool_version("maturin", "--version"),
    }
    return preimage, digest, build_context


def _git_head(root: Path) -> str | None:
    git = shutil.which("git")
    if git is None:
        return None
    result = subprocess.run(
        [git, "-C", str(root), "rev-parse", "HEAD"],
        check=False, capture_output=True, text=True,
    )
    return result.stdout.strip() if result.returncode == 0 else None


def _git_dirty(root: Path) -> bool | None:
    git = shutil.which("git")
    if git is None:
        return None
    result = subprocess.run(
        [git, "-C", str(root), "status", "--porcelain", "--untracked-files=all"],
        check=False, capture_output=True, text=True,
    )
    return bool(result.stdout) if result.returncode == 0 else None


def _tool_version(executable: str, option: str) -> str | None:
    path = shutil.which(executable)
    if path is None:
        return None
    result = subprocess.run([path, option], check=False, capture_output=True, text=True)
    return result.stdout.strip() if result.returncode == 0 else None


def _package_inventory(module: object) -> tuple[dict[str, object], str]:
    module_file = getattr(module, "__file__", None)
    if type(module_file) is not str:
        raise ValueError("UMF codegen source package path is unavailable")
    if Path(module_file).is_symlink():
        raise ValueError("UMF codegen package refuses symlinked module source")
    package_root = Path(module_file).resolve(strict=True).parent
    if package_root.is_symlink():
        raise ValueError("UMF codegen package refuses a symlinked source directory")
    files = [
        path for path in _tree_files(package_root)
        if "__pycache__" not in path.parts
    ]
    return _inventory(
        package_root, files, version="umf.codegen-package-inventory/1"
    )


def _codegen_version(module: object) -> str:
    module_file = getattr(module, "__file__", None)
    if type(module_file) is not str:
        raise ValueError("UMF codegen source package path is unavailable")
    package_project = Path(module_file).resolve().parents[2]
    pyproject = package_project / "pyproject.toml"
    if pyproject.is_file():
        project = tomllib.loads(pyproject.read_text()).get("project", {})
        if project.get("name") != "umf-codegen" or type(project.get("version")) is not str:
            raise ValueError("UMF codegen source project identity is malformed")
        version = project["version"]
        installed = importlib.metadata.version("umf-codegen")
        if installed != version:
            raise ValueError("UMF codegen installed metadata differs from imported source project")
        return version
    return importlib.metadata.version("umf-codegen")


def _verify_generator_source_pins(
    manifest: dict[str, object], *, umf_digest: str, weft_digest: str
) -> None:
    generator = manifest.get("generator")
    if not isinstance(generator, dict):
        raise ValueError("generated manifest lacks pinned generator facts")
    expected = {"umfSourceDigest": umf_digest, "weftSourceDigest": weft_digest}
    if any(generator.get(key) != value for key, value in expected.items()):
        raise ValueError("generated manifest generator digest differs from source inventory")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dsn")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--weft-wheel", required=True, type=Path)
    parser.add_argument("--weft-source", required=True, type=Path)
    parser.add_argument("--profile", choices=("v1", "v2", "v3", "v4", "v5"), default="v1")
    parser.add_argument(
        "--two-roots",
        action="store_true",
        help="v5 fixture only: add a distinct Task Record/table route",
    )
    parser.add_argument(
        "--weft-version",
        choices=("0.4.63.dev1", "0.4.64.dev1"),
        help="select an exact Weft build; v4 accepts the frozen 0.4.63 or candidate 0.4.64 issuer",
    )
    parser.add_argument(
        "--emit-sdk",
        action="store_true",
        help="emit a typed stage-two SDK from the exact source, binding and target",
    )
    parser.add_argument(
        "--artifact-only",
        action="store_true",
        help="emit a test artifact without connecting to PostgreSQL or claiming an installation reference",
    )
    args = parser.parse_args()

    if args.two_roots and args.profile != "v5":
        parser.error("--two-roots is supported only with --profile v5")

    if not args.artifact_only and not args.dsn:
        raise SystemExit("--dsn is required unless --artifact-only is selected")

    if not args.weft_wheel.is_file():
        raise SystemExit("the pinned Weft wheel does not exist")
    wheel_root = args.output.parent / (args.output.name + "-weft")
    wheel_root.mkdir(parents=True, exist_ok=False)
    with zipfile.ZipFile(args.weft_wheel) as archive:
        archive.extractall(wheel_root)
    sys.path.insert(0, str(wheel_root))

    import umf_codegen
    import weft
    from umf_access.build.generated_native import (
        GeneratedArtifactContext,
        GeneratorBuildFacts,
        VerifiedBuildReceipt,
        finalize_generated_table_build,
        prepare_generated_table_build,
    )
    from umf_access.lifecycle import apply_table_migration
    from umf_access_generated_executor import TargetBinding
    from umf_access_generated_executor._canonical import canonical_json

    expected_weft, expected_api = {
        "v1": ("0.4.58.dev1", "prepare_generated_read_algebra_json"),
        "v2": ("0.4.59.dev1", "prepare_generated_read_algebra_v2_json"),
        "v3": ("0.4.60.dev1", "prepare_generated_read_algebra_v3_json"),
        "v4": ("0.4.63.dev1", "prepare_generated_read_algebra_v4_json"),
        "v5": ("0.4.64.dev1", "prepare_generated_read_algebra_v5_json"),
    }[args.profile]
    if args.weft_version is not None:
        allowed_versions = {expected_weft}
        if args.profile == "v4":
            allowed_versions.add("0.4.64.dev1")
        if args.weft_version not in allowed_versions:
            raise SystemExit("the selected Weft version is not supported by this exact fixture profile")
        expected_weft = args.weft_version
    if weft.__version__ != expected_weft or not hasattr(weft, expected_api):
        raise SystemExit(
            f"the pinned {expected_weft} Rust read-algebra issuer is required"
        )
    weft_source_inventory, weft_source_digest, weft_build_context = _weft_inventory(
        args.weft_source
    )
    umf_source_inventory, umf_source_digest = _package_inventory(umf_codegen)
    umf_codegen_version = _codegen_version(umf_codegen)
    native_weft_module = getattr(weft, "weft", None)
    native_weft_path = getattr(native_weft_module, "__file__", None)
    if type(native_weft_path) is not str or not Path(native_weft_path).is_file():
        raise SystemExit("the imported Weft PyO3 extension path is unavailable")
    weft_binary_digest = hashlib.sha256(Path(native_weft_path).read_bytes()).hexdigest()
    weft_wheel_digest = hashlib.sha256(args.weft_wheel.read_bytes()).hexdigest()
    if args.output.exists():
        raise SystemExit("output directory already exists")

    suffix = uuid.uuid4().hex[:8]
    schema = "generated_fixture_" + suffix
    owner_role = "generated_owner_" + suffix
    person_role = "generated_person_" + suffix
    batch_role = "generated_batch_" + suffix
    actor_role = "generated_actor_" + suffix
    module_id = "demo"
    configuration = {
        "module": module_id,
        "schema": schema,
        "ownerRole": owner_role,
        "personRole": person_role,
        "batchRole": batch_role,
        "groupRoles": {},
    }
    repository = Path(__file__).resolve().parents[3]
    source = json.loads(
        (repository / "tests/binding/fixtures/table-lifecycle-note.json").read_text()
    )
    if args.profile in {"v2", "v3", "v4", "v5"}:
        module = source["modules"][0]
        table = module["extensions"]["umf.tables"]["tables"][0]
        record = next(item for item in module["elements"] if item["id"] == "Note")
        additional_fields = (
            ("enabled", "boolean", None, {"kind": "boolean"}),
            ("attempts", "integer", None, {"kind": "int8"}),
            (
                "amount",
                "decimal",
                {"precision": 8, "scale": 2},
                {"kind": "numeric", "precision": 8, "scale": 2},
            ),
            ("day", "date", None, {"kind": "date"}),
            ("observed", "timestamp", None, {"kind": "timestamptz"}),
            ("guid", "uuid", None, {"kind": "uuid"}),
        )
        if args.profile in {"v3", "v4", "v5"}:
            additional_fields += (("payload", "string", None, {"kind": "text"}),)
        for identity, scalar, facets, native_type in additional_fields:
            field: dict[str, object] = {
                "id": identity,
                "kind": "field",
                "scalarType": scalar,
                "cardinality": "one",
                "nullability": "required",
                "extensions": {},
            }
            if facets is not None:
                field["facets"] = facets
            module["elements"].append(field)
            reference = {"module": "demo", "element": identity}
            record["members"].append(reference)
            table["columns"].append(
                {"field": reference, "name": identity, "nativeType": native_type}
            )
    module = source["modules"][0]
    record = next(item for item in module["elements"] if item["id"] == "Note")
    task = None
    if args.two_roots:
        task_fields = (
            ("task_id", "string"),
            ("task_owner", "string"),
            ("task_value", "string"),
        )
        task_refs = []
        for identity, scalar in task_fields:
            module["elements"].append({
                "id": identity,
                "kind": "field",
                "scalarType": scalar,
                "cardinality": "one",
                "nullability": "required",
                "extensions": {},
            })
            task_refs.append({"module": module_id, "element": identity})
        task = {
            "id": "Task",
            "kind": "record",
            "members": task_refs,
            "keys": [{
                "id": "primary",
                "name": "primary",
                "primary": True,
                "fields": [task_refs[0]],
            }],
            "extensions": {},
        }
        module["elements"].append(task)
        task_table = {
            "id": "tasks",
            "record": {"module": module_id, "element": "Task"},
            "name": "tasks",
            "columns": [
                {"field": task_refs[0], "name": "task_id", "nativeType": {"kind": "text"}},
                {"field": task_refs[1], "name": "task_owner", "nativeType": {"kind": "text"}},
                {"field": task_refs[2], "name": "task_value", "nativeType": {"kind": "text"}},
            ],
            "indexes": [],
            "checks": [],
            "foreignKeys": [],
            "policy": {
                "mode": "native-rls",
                "person": {
                    "select": {"kind": "owner", "field": task_refs[1]},
                    "insert": {"kind": "owner", "field": task_refs[1]},
                    "update": {"kind": "owner", "field": task_refs[1]},
                    "delete": {"kind": "owner", "field": task_refs[1]},
                },
                "batch": {
                    "select": {"kind": "allow"},
                    "insert": {"kind": "deny"},
                    "update": {"kind": "deny"},
                    "delete": {"kind": "deny"},
                },
            },
        }
        module["extensions"]["umf.tables"]["tables"].append(task_table)
    source_fields = {
        item["id"]: item
        for item in module["elements"]
        if item.get("kind") == "field"
    }
    source["vocabularies"]["umf.access"] = {"version": "0.1.0"}
    module["extensions"]["umf.access"] = {
        "views": [
            {
                "record": {"module": module["id"], "element": record["id"]},
                "selectedKey": {
                    "module": module["id"],
                    "element": record["id"],
                    "key": "primary",
                },
                "fields": [
                    {
                        "field": reference,
                        "row": {"missing": False, "null": False},
                        "create": {"missing": False, "null": False},
                        **(
                            {"temporal": "instant"}
                            if source_fields[reference["element"]]["scalarType"]
                            == "timestamp"
                            else {}
                        ),
                        "mutable": False,
                        "generated": False,
                    }
                    for reference in record["members"]
                ],
            }
        ] + ([
            {
                "record": {"module": module_id, "element": "Task"},
                "selectedKey": {"module": module_id, "element": "Task", "key": "primary"},
                "fields": [
                    {
                        "field": {"module": module_id, "element": field_id},
                        "row": {"missing": False, "null": False},
                        "create": {"missing": False, "null": False},
                        "mutable": False,
                        "generated": False,
                    }
                    for field_id in ("task_id", "task_owner", "task_value")
                ],
            }
        ] if args.two_roots else []),
        "columns": [],
        "search": [],
        "searchBindings": [],
    }
    source_text = json.dumps(source, ensure_ascii=False, separators=(",", ":"))
    deployment = umf_codegen.compile_table_deployment(
        source_text, configuration=configuration
    )
    if deployment.get("status") != "compiled":
        raise RuntimeError(
            "UMF table deployment compilation refused: "
            + json.dumps(
                deployment.get("diagnostics", deployment.get("issues")),
                sort_keys=True,
            )
        )
    bundle = deployment["bundle"]
    migration = umf_codegen.compile_table_migration(
        migration_id="generated-fixture-" + suffix,
        predecessor=None,
        previous_bundle=None,
        next_bundle=bundle,
    )
    if migration.get("status") != "compiled":
        raise RuntimeError("UMF table migration compilation refused")
    plan = migration["plan"]
    binding_columns = [
        {"logical": "id", "native": "id", "carrier": "string", "nullable": False},
        {"logical": "owner", "native": "owner", "carrier": "string", "nullable": False},
    ]
    if args.profile in {"v2", "v3", "v4", "v5"}:
        binding_columns.extend(
            [
                {
                    "logical": "enabled",
                    "native": "enabled",
                    "carrier": "boolean",
                    "nullable": False,
                },
                {
                    "logical": "attempts",
                    "native": "attempts",
                    "carrier": "integer",
                    "nullable": False,
                },
                {
                    "logical": "amount",
                    "native": "amount",
                    "carrier": "decimal",
                    "nullable": False,
                },
                {
                    "logical": "day",
                    "native": "day",
                    "carrier": "date",
                    "nullable": False,
                },
                {
                    "logical": "observed",
                    "native": "observed",
                    "carrier": "timestamp",
                    "nullable": False,
                },
                {
                    "logical": "guid",
                    "native": "guid",
                    "carrier": "uuid",
                    "nullable": False,
                },
                *(
                    [
                        {
                            "logical": "payload",
                            "native": "payload",
                            "carrier": "string",
                            "nullable": False,
                        }
                    ]
                    if args.profile in {"v3", "v4", "v5"}
                    else []
                ),
            ]
        )
    binding = {
        "version": "umf.raw-read-binding/0.1",
        "schema": schema,
        "tables": [
            {
                "logical": ["demo", "Note"],
                "native": "notes",
                "columns": binding_columns,
                "key": ["id"],
            }
        ] + ([
            {
                "logical": ["demo", "Task"],
                "native": "tasks",
                "columns": [
                    {"logical": "task_id", "native": "task_id", "carrier": "string", "nullable": False},
                    {"logical": "task_owner", "native": "task_owner", "carrier": "string", "nullable": False},
                    {"logical": "task_value", "native": "task_value", "carrier": "string", "nullable": False},
                ],
                "key": ["task_id"],
            }
        ] if args.two_roots else []),
        "relationships": [],
        "modelJson": source_text,
        "modelSha256": bundle["sourceDigest"],
        "nativeLifecycle": {
            "version": "umf.table-lifecycle/0.1",
            "module": module_id,
            "configurationDigest": bundle["configurationDigest"],
            "deploymentDigest": bundle["bundleDigest"],
        },
    }
    target = TargetBinding(
        "postgresql18",
        "pg18/1",
        "18",
        hashlib.sha256(canonical_json(binding)).hexdigest(),
    )

    installed = None
    if not args.artifact_only:
        with psycopg.connect(args.dsn, autocommit=True) as admin:
            if admin.info.server_version // 10000 != 18:
                raise RuntimeError("fixture DSN must point to PostgreSQL 18")
            if not re.fullmatch(r"[a-z][a-z0-9_]{0,62}", schema):
                raise RuntimeError("generated schema identifier is invalid")
            for role in (owner_role, person_role, batch_role, actor_role):
                admin.execute(
                    sql.SQL(
                        "CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS "
                        "NOCREATEDB NOCREATEROLE NOREPLICATION"
                    ).format(sql.Identifier(role))
                )
            admin.execute(
                sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
                    sql.Identifier(person_role), sql.Identifier(actor_role)
                )
            )
            admin.execute(
                sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
                    sql.Identifier(schema), sql.Identifier(owner_role)
                )
            )
            with admin.transaction():
                admin.execute(
                    sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(owner_role))
                )
                admin.execute("SET LOCAL search_path=pg_catalog")
                installed = apply_table_migration(
                    admin,
                    plan,
                    approved_digest=plan["digest"],
                    expected_head=None,
                    person_roles=(actor_role,),
                )
            insert = (
                "INSERT INTO {}.notes "
                "(id, owner, enabled, attempts, amount, day, observed, guid, payload) "
                "VALUES (%s, %s, TRUE, 7, 12.50, DATE '2026-11-04', "
                "TIMESTAMPTZ '2026-11-04 12:34:56+00', "
                "'00000000-0000-0000-0000-000000000001'::uuid, 'fabricated')"
                if args.profile in {"v3", "v4", "v5"}
                else "INSERT INTO {}.notes (id, owner) VALUES (%s, %s)"
            )
            admin.execute(
                sql.SQL(insert).format(sql.Identifier(schema)),
                ("a", actor_role),
            )
            if args.two_roots:
                admin.execute(
                    sql.SQL(
                        "INSERT INTO {}.tasks (task_id, task_owner, task_value) VALUES (%s, %s, %s)"
                    ).format(sql.Identifier(schema)),
                    ("a", actor_role, "task-route-value"),
                )

    generated_context = GeneratedArtifactContext(
        "generated-read-fixture-" + suffix,
        GeneratorBuildFacts(
            "umf-codegen",
            umf_codegen_version,
            umf_source_digest,
            "weft-sql",
            weft.__version__,
            weft_source_digest,
        ),
        target,
    )
    unsigned = prepare_generated_table_build(
        bundle, binding, generated_context,
        profile="v5" if args.profile == "v5" else "v4",
    )
    algebra = json.loads(dict(unsigned.files)["algebra/read.json"])
    expected_readiness = f"weft.generated-read-executable/{args.profile[-1]}"
    if algebra.get("readiness") != expected_readiness:
        raise RuntimeError("Rust Weft did not issue executable read algebra")
    receipt = VerifiedBuildReceipt(
        "b" * 64,
        "isolated-local-fixture",
        "pg18-generated-read-" + suffix,
        unsigned.payload_digest,
        unsigned.inventory,
    )
    final = finalize_generated_table_build(unsigned, receipt)
    manifest = json.loads(final.manifest_json)
    _verify_generator_source_pins(
        manifest, umf_digest=umf_source_digest, weft_digest=weft_source_digest
    )
    args.output.mkdir(parents=True)
    _write_source_sidecar(args.output, source_text, manifest["source"]["sha256"])
    (args.output / "artifact").mkdir()
    package = args.output / "artifact"
    (package / "manifest.json").write_bytes(final.manifest_json)
    for path, content in final.files:
        destination = package / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(content)
    trusted = {
        "artifactId": manifest["artifactId"],
        "artifactDigest": manifest["artifactDigest"],
        "receiptDigest": receipt.receipt_digest,
        "sourceDigest": manifest["source"]["sha256"],
        "targetBindingDigest": target.binding_digest,
        "inventory": [list(entry) for entry in unsigned.inventory],
        "issuer": receipt.issuer,
        "buildId": receipt.build_id,
    }
    trusted_bytes = _json_bytes(trusted)
    (args.output / "trusted-artifact.json").write_bytes(trusted_bytes)
    source_provenance = {
        "version": "umf.generated-build-source-provenance/1",
        "generatorSourceDigests": {
            "umf-codegen": umf_source_digest,
            "weft-sql": weft_source_digest,
        },
        "sourceDigestDefinitions": {
            "umf-codegen": "SHA-256 of canonical umf.codegen-package-inventory/1 over all regular files under the imported umf_codegen package tree, including embedded generated assets; this identifies package payload, not the full UMF TypeScript source repository.",
            "weft-sql": "SHA-256 of canonical weft.build-source-inventory/1 over the inventoried first-party Rust/Python build inputs and local vendored ahash source.",
        },
        "weftBuildSourceInventory": weft_source_inventory,
        "umfCodegenPackageInventory": umf_source_inventory,
        "weftArtifacts": {
            "wheelPath": str(args.weft_wheel.resolve()),
            "wheelSha256": weft_wheel_digest,
            "pyo3BinaryPath": str(Path(native_weft_path).resolve()),
            "pyo3BinarySha256": weft_binary_digest,
        },
        "umfCodegenDistribution": {
            "name": "umf-codegen",
            "version": umf_codegen_version,
            "inventoryScope": "imported package payload including embedded generated assets; not the complete UMF TypeScript repository",
        },
        "buildContext": {
            "weft": weft_build_context,
            "weftWheelFilename": args.weft_wheel.name,
            "maturinFeaturesFromPackagingConfig": weft_build_context["maturinFeatures"],
            "profile": args.profile,
            "receiptIssuer": receipt.issuer,
            "scope": "local fixture build; no deployment authority",
            "attestation": "source snapshot and exact wheel/binary identities are paired in this fixture record; this is not a reproducible-build attestation",
        },
    }
    (args.output / "generator-source-provenance.json").write_bytes(
        _json_bytes(source_provenance)
    )
    (package / "trusted-artifact.json").write_bytes(trusted_bytes)
    (package / "receipt.json").write_bytes(
        _json_bytes({"payloadDigest": unsigned.payload_digest})
    )
    if installed is not None:
        (args.output / "installation-reference.json").write_bytes(
            _json_bytes(installed["installationReference"])
        )
    (args.output / "target.json").write_bytes(
        _json_bytes(
            {
                "id": target.id,
                "profile": target.profile,
                "version": target.version,
                "bindingDigest": target.binding_digest,
            }
        )
    )
    sdk_result = None
    if args.emit_sdk:
        if args.profile != "v4":
            raise ValueError("typed SDK emission requires the generated-read v4 profile")
        from emitted_sdk_helper import emit_sdk

        sdk_result = emit_sdk(
            source_text=source_text,
            configuration=configuration,
            binding=binding,
            target_id=target.id,
            output=args.output / "generated-sdk",
        )
    report = {
        "status": "pass",
        "receiptIssuer": receipt.issuer,
        "schema": schema,
        "actorRole": actor_role,
        "artifact": str(package),
        "trustedArtifact": str(args.output / "trusted-artifact.json"),
        "target": str(args.output / "target.json"),
        "sourceDigest": manifest["source"]["sha256"],
        "targetBindingDigest": target.binding_digest,
        "artifactDigest": manifest["artifactDigest"],
        "installationReferenceCreated": installed is not None,
    }
    if sdk_result is not None:
        report["generatedSdk"] = sdk_result
    if installed is not None:
        report["installationReference"] = str(
            args.output / "installation-reference.json"
        )
        if args.two_roots:
            report["fixtureRowIds"] = {"Note": "a", "Task": "a"}
            report["fixtureProjectedDistinguishers"] = {"Task.task_value": "task-route-value"}
        else:
            report["fixtureRowId"] = "fixture-note-" + suffix
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
