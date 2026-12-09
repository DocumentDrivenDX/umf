# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build a stage-one/stage-two SDK from the exact source used by native PG E2E.

This helper is build/test-only. It invokes the installed candidate UMF compiler
and Rust Weft issuer, verifies the source deployment, and writes the emitted SDK
to a caller-selected directory. It does not start PostgreSQL or create trust.
"""

from __future__ import annotations

import hashlib
import importlib.metadata
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any

CODEGEN_VERSION = "0.1.0a8"
COHORTS = {
    "v6": {"runtime": "0.1.0.dev16", "executor": "0.1.0a8", "build": "0.1.0.dev26", "weft": "0.4.65.dev1"},
    "v7": {"runtime": "0.1.0.dev17", "executor": "0.1.0a9", "build": "0.1.0.dev27", "weft": "0.4.66.dev1"},
    "v8": {"runtime": "0.1.0.dev21", "executor": "0.1.0a11", "build": "0.1.0.dev31", "weft": "0.4.67.dev1"},
}
WEFT_VERSIONS = {profile: cohort["weft"] for profile, cohort in COHORTS.items()}


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def emit_sdk(
    *,
    source_text: str,
    configuration: dict[str, Any],
    binding: dict[str, Any],
    target_id: str,
    output: Path,
    package: str = "generated_fixture",
    read_profile: str = "v6",
) -> dict[str, object]:
    """Compile exact original source and emit stage-one plus typed read facade."""
    if type(source_text) is not str or not source_text:
        raise ValueError("exact original UMF source text is required")
    if type(package) is not str or not re.fullmatch(r"[a-z][a-z0-9_]*", package):
        raise ValueError("explicit generated package name required")
    if type(target_id) is not str or not target_id:
        raise ValueError("exact artifact target ID is required")
    output = output.resolve()
    if output.exists() or output.is_symlink():
        raise ValueError("SDK output directory already exists")
    output.mkdir(parents=True)

    if importlib.metadata.version("umf-codegen") != CODEGEN_VERSION:
        raise RuntimeError("the UMF codegen 0.1.0a8 candidate must be selected")
    if read_profile not in COHORTS:
        raise ValueError("explicit generated read profile v6, v7, or v8 is required")
    cohort = COHORTS[read_profile]
    if read_profile == "v8" and importlib.metadata.version("umf-access-build") == "0.1.0.dev30":
        cohort = {"runtime": "0.1.0.dev20", "executor": "0.1.0a11", "build": "0.1.0.dev30", "weft": "0.4.67.dev1"}
    for distribution, expected in (
        ("umf-access", cohort["runtime"]),
        ("umf-access-generated-executor", cohort["executor"]),
        ("umf-access-build", cohort["build"]),
    ):
        if importlib.metadata.version(distribution) != expected:
            raise RuntimeError(f"the {read_profile} SDK cohort requires {distribution}=={expected}")
    weft_version = cohort["weft"]
    if importlib.metadata.version("weft-sql") != weft_version:
        raise RuntimeError(f"the Weft {weft_version} candidate must be selected")
    import umf_codegen
    import weft

    if getattr(weft, "__version__", None) != weft_version:
        raise RuntimeError("imported Weft source version differs from wheel metadata")
    source_bytes = source_text.encode("utf-8", errors="strict")
    source_digest = _sha(source_bytes)
    if (
        binding.get("modelJson") != source_text
        or binding.get("modelSha256") != source_digest
    ):
        raise ValueError("native binding does not pin the exact supplied UMF source")

    compiled = umf_codegen.compile_table_deployment(
        source_text, configuration=configuration, format="json"
    )
    if compiled.get("status") != "compiled" or type(compiled.get("bundle")) is not dict:
        raise ValueError("candidate UMF compiler refused the exact table source")
    bundle = compiled["bundle"]
    verified = umf_codegen.verify_table_deployment(bundle)
    if verified != bundle:
        raise ValueError("candidate UMF verifier changed the compiled deployment")
    if (
        bundle.get("sourceDigest") != source_digest
        or bundle.get("source", {}).get("utf8") != source_text
        or binding.get("schema") != configuration.get("schema")
        or binding.get("nativeLifecycle")
        != {
            "version": "umf.table-lifecycle/0.1",
            "module": configuration.get("module"),
            "configurationDigest": bundle.get("configurationDigest"),
            "deploymentDigest": bundle.get("bundleDigest"),
        }
    ):
        raise ValueError("verified UMF deployment and Weft binding provenance differ")

    document = json.loads(source_text)
    module_id = configuration.get("module")
    selected_module = next(
        (item for item in document["modules"] if item.get("id") == module_id), None
    )
    table_declaration = (
        selected_module.get("extensions", {}).get("umf.tables")
        if isinstance(selected_module, dict)
        else None
    )
    records = (
        [
            dict(table["record"])
            for table in table_declaration.get("tables", [])
            if isinstance(table, dict)
            and isinstance(table.get("record"), dict)
            and table["record"].get("module") == module_id
        ]
        if isinstance(table_declaration, dict)
        else []
    )
    if not records:
        raise ValueError("no selected Record roots are available for the SDK")

    repo_root = Path(__file__).resolve().parents[3]
    with tempfile.TemporaryDirectory(prefix="umf-emitted-stage-one-") as temporary:
        source_path = Path(temporary) / "source.json"
        stage_one_root = Path(temporary) / "stage-one"
        source_path.write_text(source_text, encoding="utf-8")
        generated = subprocess.run(
            [
                "bun",
                "scripts/emit-generated-sdk-stage-one.ts",
                str(source_path),
                str(stage_one_root),
                package,
                str(module_id),
                cohort["runtime"],
            ],
            cwd=repo_root,
            check=True,
            capture_output=True,
            text=True,
        )
        stage_one_metadata = json.loads(generated.stdout)
        for item in stage_one_metadata["files"]:
            relative = Path(item["path"])
            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("UMF source compiler emitted an unsafe stage-one path")
            origin = stage_one_root / relative
            if _sha(origin.read_bytes()) != item["sha256"]:
                raise ValueError("UMF source compiler stage-one file digest differs")
            destination = output / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(origin.read_bytes())

    from umf_access.build.catalog import compile_catalog

    target = {
        "id": target_id,
        "kind": "postgresql",
        "backendId": "weft-postgresql",
        "backendVersion": weft_version,
        "targetProfile": "postgresql18",
        "binding": binding,
        "platform": [{"name": "postgresql", "versions": ["18"]}],
        "nativeActions": [],
    }
    if read_profile == "v8":
        # This build-only input is reverified by UMF-codegen inside Build before
        # it is projected into native-source3. It is never accepted from a
        # runtime binding or emitted as caller-supplied deployment authority.
        target["deploymentBundle"] = bundle
    build_configuration = {
        "package": package,
        "modules": [],
        "targets": [target],
        "weft": {"distribution": "weft-sql", "version": weft_version},
        "umf": {
            "documents": [{"path": "original-model.json", "sha256": source_digest}]
        },
    }
    (output / "original-model.json").write_bytes(source_bytes)
    generated = compile_catalog(build_configuration, output, object(), read_profile=read_profile)
    for name, data in generated.items():
        relative = Path(name)
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError("catalog compiler emitted an unsafe path")
        path = output / package / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        if path.exists() or path.is_symlink():
            raise ValueError("catalog output collides with stage-one SDK file")
        path.write_bytes(data)

    facade = output / package / "generated_models.py"
    facade_bytes = facade.read_bytes()
    compile(facade_bytes, str(facade), "exec")
    catalog = json.loads((output / package / "_umf/catalog.json").read_bytes())
    if read_profile == "v8":
        for section in (catalog.get("configuration"), catalog.get("buildProvenance", {}).get("configuration")):
            targets = section.get("targets") if isinstance(section, dict) else None
            if not isinstance(targets, list) or any(
                isinstance(target, dict) and "deploymentBundle" in target for target in targets
            ):
                raise ValueError("verified deployment bundle leaked into the emitted runtime catalog")
    clients = catalog.get("generatedReadClients")
    if type(clients) is not list or len(clients) != 1:
        raise ValueError("generated SDK did not publish one exact native client")
    client = clients[0]
    if client.get("targetId") != target_id or client.get("algebraVersion") != int(read_profile[1:]):
        raise ValueError("generated SDK target or Rust read algebra profile differs")
    if client.get("sourceDigest") != source_digest:
        raise ValueError("generated SDK and native source digests differ")
    for cache in output.rglob("__pycache__"):
        if cache.is_dir() and not cache.is_symlink():
            shutil.rmtree(cache)
    return {
        "status": "pass",
        "compiler": str(Path(umf_codegen.__file__).resolve()),
        "codegenVersion": CODEGEN_VERSION,
        "runtimeVersion": cohort["runtime"],
        "executorVersion": cohort["executor"],
        "buildVersion": cohort["build"],
        "weftVersion": weft_version,
        "sourceDigest": source_digest,
        "bundleDigest": bundle["bundleDigest"],
        "targetId": target_id,
        "targetBindingDigest": client["bindingDigest"],
        "algebraDigest": client["algebraDigest"],
        "sdkPath": str((output / package).resolve()),
        "facadePath": str(facade.resolve()),
        "generatedModelsSha256": _sha(facade_bytes),
        "files": sorted(
            str(path.relative_to(output / package))
            for path in (output / package).rglob("*")
            if path.is_file()
        ),
    }


__all__ = ["CODEGEN_VERSION", "COHORTS", "WEFT_VERSIONS", "emit_sdk"]
