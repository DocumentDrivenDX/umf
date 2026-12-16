# SPDX-License-Identifier: MIT OR Apache-2.0
"""Include only the current generated UMF authority in the Python wheel."""

import importlib.util
import os
import platform
import shutil
import subprocess
import sys
import sysconfig
import tempfile
from pathlib import Path

from hatchling.builders.hooks.plugin.interface import BuildHookInterface

_NATIVE_PLATFORM_PATH = Path(__file__).with_name("_native_platform.py")
_NATIVE_PLATFORM_SPEC = importlib.util.spec_from_file_location(
    "umf_hatch_native_platform", _NATIVE_PLATFORM_PATH
)
if _NATIVE_PLATFORM_SPEC is None or _NATIVE_PLATFORM_SPEC.loader is None:
    raise RuntimeError("The native platform inspector cannot be loaded")
_NATIVE_PLATFORM = importlib.util.module_from_spec(_NATIVE_PLATFORM_SPEC)
_NATIVE_PLATFORM_SPEC.loader.exec_module(_NATIVE_PLATFORM)
MACOS_DEPLOYMENT_TARGET = _NATIVE_PLATFORM.MACOS_DEPLOYMENT_TARGET
inspect_macho_file = _NATIVE_PLATFORM.inspect_macho_file
macos_target = _NATIVE_PLATFORM.macos_target

_ACTION_MANIFEST_PATH = Path(__file__).parent / "src/umf/_action_runtime_manifest.py"
_ACTION_MANIFEST_SPEC = importlib.util.spec_from_file_location(
    "umf_action_runtime_manifest", _ACTION_MANIFEST_PATH
)
if _ACTION_MANIFEST_SPEC is None or _ACTION_MANIFEST_SPEC.loader is None:
    raise RuntimeError("The action runtime resource inventory cannot be loaded")
_ACTION_MANIFEST = importlib.util.module_from_spec(_ACTION_MANIFEST_SPEC)
_ACTION_MANIFEST_SPEC.loader.exec_module(_ACTION_MANIFEST)
ACTION_RUNTIME_RESOURCES = (
    ("coreSchema.json", "spec/core/schema.json"),
    ("referenceSchema.json", "spec/core/semantic-type-reference.schema.json"),
    ("packageSchema.json", "spec/core/extension-package.schema.json"),
    ("constraints.json", "spec/metamodel/generated/core-constraints.json"),
    ("domainPolicy.json", "spec/metamodel/generated/domain-policy.json"),
    ("tablesPackage.json", "spec/extensions/tables/package.json"),
    ("actionsPackage.json", "spec/extensions/actions/package.json"),
    ("sagaPackage.json", "spec/extensions/saga/package.json"),
    ("bindingPackage.json", "spec/extensions/binding/package.json"),
    ("stableBindingPackage.json", "spec/extensions/binding-stable/package.json"),
)
if tuple(sorted((filename, source) for _, filename, source in _ACTION_MANIFEST.RESOURCES)) != tuple(sorted(ACTION_RUNTIME_RESOURCES)):
    raise RuntimeError("The fixed action runtime package map differs from its manifest authority")
check_action_runtime_resource_manifest = _ACTION_MANIFEST.check

CORE_RESOURCES = (
    "schema.json",
    "semantic-type-reference.schema.json",
    "extension-package.schema.json",
)

SDIST_SOURCE_FILES = (
    "spec/extensions/access/package.json",
    'spec/core/cardinality-postgresql-projection.schema.json',
    'spec/core/cardinality-parquet-projection.schema.json',
    'spec/core/facets-parquet-projection.schema.json',
    'spec/core/key-parquet-projection.schema.json',
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    # Keep native include_str!/include_bytes! authority files available for offline builds
    # from an extracted source archive.
    "spec/extensions/arrow/package.json",
    "spec/extensions/arrow/integration-schema.json",
    "spec/extensions/ddd/package.json",
    "spec/extensions/dashboard/package.json",
    "spec/extensions/binding-128/package.json",
    "spec/extensions/avro/package.json",
    "spec/extensions/parquet/package.json",
    "spec/extensions/parquet-nullability/package.json",
    "spec/extensions/parquet-keys/package.json",
    "spec/extensions/parquet-cardinality/package.json",
    "spec/extensions/parquet-facets/package.json",
    "spec/extensions/parquet/idl.json",
    "spec/extensions/dbt-manifest/package.json",
    "spec/extensions/dbt-artifact/package.json",
    "spec/extensions/dbt-semantic/package.json",
    "spec/extensions/dbt-manifest/native-schema.json",
    "spec/extensions/dbt-artifact/run-results-v6-schema.json",
    "spec/extensions/dbt-artifact/catalog-v1-schema.json",
    "spec/extensions/dbt-artifact/sources-v3-schema.json",
    "spec/extensions/dbt-semantic/native-schema.json",
    "spec/extensions/rdf/package.json",
    "spec/extensions/generalized-rdf/package.json",
    "spec/extensions/rdf/schema.json",
    "spec/extensions/generalized-rdf/dataset-schema.json",
    "spec/extensions/openapi/package.json",
    "spec/extensions/openapi/upstream/2.0-schema.json",
    "spec/extensions/openapi/upstream/3.0-schema.json",
    "spec/extensions/openapi/upstream/3.1-schema.json",
    "spec/extensions/openapi/upstream/3.2-schema.json",
    "spec/extensions/openapi/upstream/3.1-meta.json",
    "spec/extensions/openapi/upstream/3.2-meta.json",
    "spec/extensions/openapi/upstream/3.1-dialect.json",
    "spec/extensions/openapi/upstream/3.2-dialect.json",
    "spec/domain-packs/public-company-intelligence/sources/scoped-submissions-0000004962.json",
    "spec/domain-packs/public-company-intelligence/sources/scoped-companyfacts-0000004962.json",
    "spec/loader-companion/1.0.0/loader.schema.json",
    "spec/loader-companion/1.0.0/inventory.schema.json",
    "spec/extensions/json-schema/package.json",
    "spec/extensions/delta/package.json",
    "spec/extensions/delta/datatype-schema.json",
    "spec/extensions/delta-table/package.json",
    "spec/extensions/delta-table/context-schema.json",
    "spec/extensions/delta-definition/package.json",
    "spec/extensions/protobuf/package.json",
    "spec/extensions/arrow-ipc/package.json",
    "spec/core/cardinality-operation-v6.schema.json",
    "spec/core/cardinality-operation-v4.schema.json",
    "spec/core/cardinality-avro-projection.schema.json",
    "spec/core/cardinality-sqlserver-projection.schema.json",
    "spec/core/field-avro-projection.schema.json",
    "spec/core/field-sqlserver-projection.schema.json",
    "spec/core/field-postgresql-projection.schema.json",
    "spec/core/record-avro-projection.schema.json",
    "spec/core/field-parquet-projection.schema.json",
    "spec/core/record-parquet-projection.schema.json",
    "spec/core/field-classification-inspection.schema.json",
    "spec/core/field-projection-inspection.schema.json",
    "spec/core/record-postgresql-projection.schema.json",
    "spec/core/key-postgresql-projection.schema.json",
    "spec/core/facets-postgresql-projection.schema.json",
    "spec/core/record-projection-inspection.schema.json",
    "spec/core/structured-classification-inspection.schema.json",
    "spec/core/record-sqlserver-projection.schema.json",
    "spec/core/kind-operation-v8.schema.json",
    "spec/core/kind-operation-v6.schema.json",
    "spec/core/record-type-operation-v6.schema.json",
    "spec/core/avro-record-type-classification.schema.json",
    "spec/core/avro-cardinality-classification.schema.json",
    "spec/core/key-avro-projection.schema.json",
    "spec/core/key-sqlserver-projection.schema.json",
    "spec/core/avro-key-classification.schema.json",
    "spec/core/parquet-relationship-classification.schema.json",
    "spec/core/parquet-nullability-classification.schema.json",
    "spec/core/parquet-field-classification.schema.json",
    "spec/core/tablespec-field-classification.schema.json",
    "spec/core/tablespec-record-classification.schema.json",
    "spec/core/field-tablespec-projection.schema.json",
    "spec/core/record-tablespec-projection.schema.json",
    "spec/core/cardinality-tablespec-projection.schema.json",
    "spec/core/nullability-tablespec-projection.schema.json",
    "spec/core/tablespec-cardinality-classification.schema.json",
    "spec/core/tablespec-key-classification.schema.json",
    "spec/core/tablespec-facet-classification.schema.json",
    "spec/core/tablespec-nullability-classification.schema.json",
    "spec/core/tablespec-relationship-classification.schema.json",
    "spec/core/sqlserver-field-classification.schema.json",
    "spec/core/sqlserver-record-classification.schema.json",
    "spec/core/sqlserver-cardinality-classification.schema.json",
    "spec/core/sqlserver-relationship-classification.schema.json",
    "spec/extensions/sqlserver-relationships/package.json",
    "spec/extensions/sqlserver-facets/package.json",
    "spec/core/sqlserver-facet-classification.schema.json",
    "spec/core/sqlserver-key-classification.schema.json",
    "spec/core/sqlserver-nullability-classification.schema.json",
    "spec/extensions/sqlserver-keys/package.json",
    "spec/extensions/sqlserver-nullability/native.schema.json",
    "spec/extensions/sqlserver-nullability/package.json",
    "spec/extensions/sqlserver-cardinality/package.json",
    "spec/core/parquet-key-classification.schema.json",
    "spec/core/parquet-cardinality-classification.schema.json",
    "spec/core/parquet-facet-classification.schema.json",
    "spec/core/avro-relationship-classification.schema.json",
    "spec/core/avro-nullability-classification.schema.json",
    "spec/extensions/avro-nullability/package.json",
    "spec/core/avro-facet-classification.schema.json",
    "spec/core/facets-avro-projection.schema.json",
    "spec/core/facets-sqlserver-projection.schema.json",
    "spec/core/nullability-avro-projection.schema.json",
    "spec/core/nullability-sqlserver-projection.schema.json",
    "spec/extensions/security-v0.2/ontology.schema.json",
    "spec/core/native-json.schema.json",
    "spec/extensions/avro-facets/package.json",
    "spec/extensions/avro-cardinality/package.json",
    "spec/core/avro-record-classification.schema.json",
    "spec/core/avro-field-classification.schema.json",
    "spec/core/parquet-record-type-classification.schema.json",
    "spec/core/parquet-record-classification.schema.json",
    "spec/extensions/delta-log/package.json",
    "spec/extensions/delta-log/action-schema.json",
    "spec/extensions/security/schema.json",
    "spec/extensions/security/package.json",
    "spec/extensions/security/ontology.schema.json",
    "spec/extensions/security-v0.2/package.json",
    "spec/extensions/security-protection/package.json",
    "spec/extensions/security-protection/domain-resolution.schema.json",
    "spec/core/nullability-operation-v7.schema.json",
    "spec/core/nullability-operation-v5.schema.json",
    "spec/core/nullability-parquet-projection.schema.json",
    "spec/core/facet-operation-v3.schema.json",
    "spec/core/facet-operation-v5.schema.json",
    "spec/core/key-operation-v2.schema.json",
    "spec/core/key-operation-v4.schema.json",
    "spec/core/key-tuple-operation-v4.schema.json",
    "spec/core/scalar-type-inspection-v0.3.schema.json",
    "spec/core/record-members-inspection-v0.3.schema.json",
    "spec/core/reference-links-inspection-v0.3.schema.json",
    "spec/core/relationship-tablespec-projection.schema.json",
    "spec/core/relationship-sqlserver-projection.schema.json",
    "spec/core/relationship-parquet-projection.schema.json",
    "native/tablespec/sources/src/tablespec/schemas/umf.schema.json",
    "native/tablespec/relationship-runtime/domain-base-types.json",
    "spec/core/relationship-operation.schema.json",
    "spec/core/relationship-extras.schema.json",
    "spec/core/postgresql-relationship-classification.schema.json",
    "spec/extensions/postgresql-relationships/package.json",
    "spec/core/relationship-postgresql-projection.schema.json",
    "spec/projections/postgresql-relationship-layout-result.schema.json",
    "spec/core/relationship-avro-projection.schema.json",
    "spec/core/relationship-operation-v3.schema.json",
    "spec/core/evolution-operation.schema.json",
    "spec/core/dataset-value-operation.schema.json",
    "spec/core/dataset-value-compact-operation.schema.json",
    "spec/core/relationship-metadata-selection-v2.schema.json",
    "spec/extensions/semantic-types/package.json",
    "spec/core/semantic-types-operation.schema.json",
    "spec/metamodel/umf.yaml",
    "spec/extensions/iceberg/package.json",
    "spec/extensions/iceberg/datatype-schema.json",
    "spec/extensions/iceberg-table/package.json",
    "spec/extensions/iceberg-table/datatype-schema.json",
    "spec/extensions/spark/package.json",
    "spec/extensions/spark/datatype-schema.json",
    "spec/extensions/typespec/package.json",
    "spec/extensions/typespec/compiler-report.schema.json",
    "spec/extensions/typespec/semantic-graph.schema.json",
    "spec/extensions/typespec/json-schema-emission.schema.json",
    "spec/extensions/typespec/libraries.json",
    "spec/extensions/actions/plan.schema.json",
    "spec/extensions/actions/plan-model.schema.json",
    "spec/extensions/actions/plan-capabilities.schema.json",
    "spec/extensions/actions/plan-inspection.schema.json",
    "spec/extensions/actions/plan-assessment.schema.json",
    "spec/extensions/actions/executor-profile.schema.json",
    "spec/extensions/actions/manifest.schema.json",
    "spec/extensions/actions/manifest-inspection.schema.json",
    "spec/extensions/actions/tx-results.schema.json",
    "spec/extensions/actions/bulk.schema.json",
    "spec/extensions/actions/manifest.schema.json",
    "spec/extensions/actions/manifest-inspection.schema.json",
    "spec/extensions/actions/tx-results.schema.json",
    "spec/extensions/actions/bulk.schema.json",
    "spec/extensions/smithy/package.json",
    "spec/extensions/smithy/native-assembly.schema.json",
    "spec/extensions/smithy/assembly-result.schema.json",
    "spec/extensions/smithy/native-selection.schema.json",
    "spec/extensions/smithy/selection-result.schema.json",
    "spec/extensions/smithy/native-structure.schema.json",
    "spec/extensions/graphql/package.json",
    "spec/extensions/jsonld/package.json",
    "spec/extensions/shacl/package.json",
    "spec/extensions/owl/package.json",
    "spec/extensions/tablespec/package.json",
    "spec/extensions/saga/package.json",
    "spec/extensions/workflow/workflow-1.schema.json",
    "spec/extensions/workflow/evidence-1.schema.json",
    "spec/extensions/sqlserver/package.json",
    "spec/extensions/sqlserver/capture.schema.json",
    "spec/projections/sqlserver-relationship-layout.schema.json",
    "spec/projections/postgresql-relationship-layout.schema.json",
    "spec/projections/ddd-postgresql-policy.schema.json",
    "spec/projections/ddd-postgresql-projection.schema.json",
    "spec/projections/sqlserver-physical-binding.schema.json",
    "spec/extensions/postgresql-catalog/capture.schema.json",
    "spec/extensions/postgresql-catalog/package.json",
    "spec/extensions/postgresql-cardinality/package.json",
    "spec/core/postgresql-cardinality-classification.schema.json",
    "spec/extensions/postgresql-nullability/package.json",
    "spec/core/postgresql-nullability-classification.schema.json",
    "spec/core/nullability-postgresql-projection.schema.json",
    "spec/core/postgresql-field-classification.schema.json",
    "spec/core/postgresql-composite-classification.schema.json",
    "spec/core/postgresql-ddl-kinds.schema.json",
    "spec/core/postgresql-record-classification.schema.json",
    "spec/extensions/postgresql-catalog/facet-constraints-v1.schema.json",
    "spec/extensions/postgresql-catalog/cardinality-v1.schema.json",
    "spec/extensions/postgresql-catalog/key-observations-v1.schema.json",
    "spec/extensions/postgresql-keys/package.json",
    "spec/core/postgresql-key-classification.schema.json",
    "spec/core/postgresql-key-catalog-correlation.schema.json",
    "spec/extensions/postgresql-facets/package.json",
    "spec/core/postgresql-facet-classification.schema.json",
    "spec/extensions/postgresql/package.json",
    "spec/extensions/postgresql/native-ast.schema.json",
    "fixtures/sqlserver/catalog.json",
    "fixtures/validation/facets-sqlserver-discovery-native.json",
    "spec/extensions/linkml/package.json",
    "spec/extensions/linkml/native-schema.json",
    "spec/extensions/odcs/package.json",
    "spec/extensions/odcs/native-3.0.0.json",
    "spec/extensions/odcs/native-3.0.1.json",
    "spec/extensions/odcs/native-3.0.2.json",
    "spec/extensions/odcs/native-3.1.0.json",
    "spec/extensions/odcs/native-3.2.0.json",
    "spec/core/key-tablespec-projection.schema.json",
    "spec/core/facets-tablespec-projection.schema.json",
)
SDIST_SOURCE_TREES = (
    "crates",
    "bindings/core/python",
    "bindings/core/node",
    "bindings/core/wasm",
    "bindings/core/wasm-abi",
    "bindings/pack-tools/wasm",
)
SDIST_EXCLUDED_DIRS = {
    ".git",
    ".venv",
    "__pycache__",
    "node_modules",
    "pkg",
    "target",
    ".pytest_cache",
}
SDIST_EXCLUDED_SUFFIXES = {
    ".a",
    ".dylib",
    ".dll",
    ".node",
    ".o",
    ".pyc",
    ".pyo",
    ".rmeta",
    ".rlib",
    ".so",
    ".wasm",
}


def add_sdist_source_closure(repository: Path, build_data: dict) -> None:
    """Force-include required Rust source files, never generated build output."""
    for name in SDIST_SOURCE_FILES:
        source = repository / name
        if not source.is_file():
            raise FileNotFoundError(f"Rust sdist source file is missing: {name}")
        build_data["force_include"][str(source)] = name

    for name in SDIST_SOURCE_TREES:
        root = repository / name
        if not root.is_dir():
            raise FileNotFoundError(f"Rust sdist source tree is missing: {name}")
        for directory, directories, files in os.walk(root):
            current = Path(directory)
            directories[:] = sorted(
                entry for entry in directories if entry not in SDIST_EXCLUDED_DIRS
            )
            for filename in sorted(files):
                source = current / filename
                if (
                    source.is_symlink()
                    or source.suffix.lower() in SDIST_EXCLUDED_SUFFIXES
                ):
                    continue
                if filename == ".DS_Store":
                    continue
                target = source.relative_to(repository).as_posix()
                build_data["force_include"][str(source)] = target


def add_action_runtime_resources(
    repository: Path, package_root: Path, build_data: dict, *, wheel: bool
) -> None:
    """Carry the fixed resources into a wheel or rebuildable source archive."""
    manifest = package_root / "src/umf/action_runtime_resource_manifest.json"
    if not manifest.is_file() or manifest.is_symlink():
        raise FileNotFoundError(
            "The pinned action runtime resource inventory is missing"
        )
    manifest_target = (
        "umf/action_runtime_resource_manifest.json"
        if wheel
        else "src/umf/action_runtime_resource_manifest.json"
    )
    build_data["force_include"][str(manifest)] = manifest_target
    helper = package_root / "src/umf/_action_runtime_manifest.py"
    if not helper.is_file() or helper.is_symlink():
        raise FileNotFoundError("The action runtime manifest helper is missing")
    helper_target = "umf/_action_runtime_manifest.py" if wheel else "src/umf/_action_runtime_manifest.py"
    build_data["force_include"][str(helper)] = helper_target
    if wheel:
        return
    for filename, source_name in ACTION_RUNTIME_RESOURCES:
        source = repository / source_name
        if not source.is_file() or source.is_symlink():
            raise FileNotFoundError(
                f"The official action runtime resource is missing: {source_name}"
            )
        build_data["force_include"][str(source)] = source_name


def add_sdist_action_runtime_package_copies(
    repository: Path, build_data: dict, staging_root: Path
) -> None:
    """Keep installed resource copies in the sdist alongside canonical inputs."""
    staging_root.mkdir(parents=True, exist_ok=True)
    for filename, source_name in ACTION_RUNTIME_RESOURCES:
        source = repository / source_name
        if not source.is_file() or source.is_symlink():
            raise FileNotFoundError(
                f"The official action runtime resource is missing: {source_name}"
            )
        staged = staging_root / filename
        shutil.copyfile(source, staged)
        build_data["force_include"][str(staged)] = (
            f"src/umf/action_runtime_resources/{filename}"
        )


def add_wheel_action_runtime_package_copies(
    repository: Path, build_data: dict, staging_root: Path
) -> None:
    """Stage fixed resource copies so later directory includes cannot replace them."""
    staging_root.mkdir(parents=True, exist_ok=True)
    for filename, source_name in ACTION_RUNTIME_RESOURCES:
        source = repository / source_name
        if not source.is_file() or source.is_symlink():
            raise FileNotFoundError(
                f"The official action runtime resource is missing: {source_name}"
            )
        staged = staging_root / filename
        shutil.copyfile(source, staged)
        build_data["force_include"][str(staged)] = (
            f"umf/action_runtime_resources/{filename}"
        )


class CustomBuildHook(BuildHookInterface):
    def initialize(self, version, build_data):
        package_root = Path(self.root)
        repository = (
            package_root
            if (package_root / "spec/core").is_dir()
            else package_root.parent
        )
        check_action_runtime_resource_manifest(repository, package_root)
        if self.target_name == "sdist":
            # Carry the pinned native source closure so an sdist can produce
            # this abi3 wheel without JavaScript runtimes or downloads.
            add_sdist_source_closure(repository, build_data)
            add_action_runtime_resources(
                repository, package_root, build_data, wheel=False
            )
            self._action_runtime_staging = tempfile.TemporaryDirectory(
                prefix="umf-sdist-action-resources-"
            )
            add_sdist_action_runtime_package_copies(
                repository,
                build_data,
                Path(self._action_runtime_staging.name),
            )
            return
        if self.target_name != "wheel":
            return
        add_action_runtime_resources(repository, package_root, build_data, wheel=True)
        self._action_runtime_staging = tempfile.TemporaryDirectory(
            prefix="umf-wheel-action-resources-"
        )
        add_wheel_action_runtime_package_copies(
            repository,
            build_data,
            Path(self._action_runtime_staging.name),
        )
        core = repository / "spec/core"
        for name in CORE_RESOURCES:
            source = core / name
            if not source.is_file():
                raise FileNotFoundError(
                    f"Current generated UMF schema is missing: {name}"
                )
            build_data["force_include"][str(source)] = f"umf/spec/core/{name}"

        generated = repository / "spec/metamodel/generated"
        required = (
            "core-constraints.json",
            "domain-policy.json",
            "python-shapes.json",
            "manifest.json",
        )
        for name in required:
            if not (generated / name).is_file():
                raise FileNotFoundError(f"Generated UMF resource is missing: {name}")
        build_data["force_include"][str(generated)] = "umf/spec/metamodel/generated"

        for path, name in (
            (repository / "spec/extensions/domain-pack/schema.json", "domain-pack"),
            (
                repository / "spec/extensions/dataset-source/schema.json",
                "dataset-source",
            ),
        ):
            if not path.is_file():
                raise FileNotFoundError(f"Canonical {name} schema is missing")
            build_data["force_include"][str(path)] = (
                f"umf/spec/extensions/{name}/schema.json"
            )

        # CI's python-native job runs this cargo command once and both python jobs
        # point UMF_NATIVE_PREBUILT_DIR at its output (the extension is abi3, so one
        # build serves every Python version); they then need no cargo. Release
        # builds never set it.
        prebuilt = os.environ.get("UMF_NATIVE_PREBUILT_DIR")
        cargo = os.environ.get("CARGO") or shutil.which("cargo")
        if not cargo and not prebuilt:
            raise RuntimeError(
                "Building umf-core from source requires the pinned Rust 1.90 cargo toolchain"
            )
        build_env = os.environ.copy()
        cargo_command = [
            cargo or "cargo",
            "build",
            "--locked",
            "--release",
            "--manifest-path",
            str(repository / "Cargo.toml"),
            "-p",
            "umf-core-python",
            "-p",
            "umf-cli",
            "--features",
            "umf-core-python/native-postgresql,umf-cli/native-postgresql",
        ]
        native_target = None
        platform_tag = sysconfig.get_platform().replace("-", "_").replace(".", "_")
        expected_machine = None
        if sys.platform == "darwin":
            native_target, platform_tag, expected_machine = macos_target(
                sys.platform, platform.machine().lower()
            )
            build_env.pop("CARGO_BUILD_TARGET", None)
            build_env["MACOSX_DEPLOYMENT_TARGET"] = MACOS_DEPLOYMENT_TARGET
            cargo_command.extend(["--target", native_target])
            # Apple ld 27 can emit a dyld-invalid LINKEDIT string-pool offset
            # when release symbols are stripped. Keep the actual extension
            # unstripped on macOS; the installed-artifact smoke test imports it.
            build_env["CARGO_PROFILE_RELEASE_STRIP"] = "none"
            flags = build_env.get("RUSTFLAGS", "")
            for flag in ("-C debuginfo=2", "-C strip=none"):
                if flag not in flags:
                    flags = f"{flags} {flag}".strip()
            build_env["RUSTFLAGS"] = flags
        if prebuilt:
            target = Path(prebuilt)
        else:
            subprocess.run(
                cargo_command,
                cwd=repository,
                env=build_env,
                check=True,
            )
            target = Path(os.environ.get("CARGO_TARGET_DIR", repository / "target"))
            if native_target is not None:
                target = target / native_target
            target = target / "release"
        candidates = (
            target / "lib_rust_core.dylib",
            target / "lib_rust_core.so",
            target / "_rust_core.dll",
        )
        extension = next((path for path in candidates if path.is_file()), None)
        if extension is None:
            raise FileNotFoundError(
                f"Compiled Python Rust extension is missing under {target}"
            )
        build_data["force_include"][str(extension)] = "umf/_rust_core.abi3.so"
        if expected_machine is not None:
            inspect_macho_file(extension, expected_machine)
        cli = target / ("umf.exe" if os.name == "nt" else "umf")
        if not cli.is_file():
            raise FileNotFoundError(f"Compiled Rust CLI is missing under {target}")
        if expected_machine is not None:
            inspect_macho_file(cli, expected_machine)
        build_data["force_include"][str(cli)] = f"umf/_bin/{cli.name}"
        # The explicit platform tag is based on a verified thin Mach-O slice,
        # never on a universal2 Python interpreter's sysconfig platform.
        build_data["pure_python"] = False
        build_data["infer_tag"] = False
        build_data["tag"] = f"cp311-abi3-{platform_tag}"

    def finalize(self, version, build_data, artifact_path):
        staging = getattr(self, "_action_runtime_staging", None)
        if staging is not None:
            staging.cleanup()
