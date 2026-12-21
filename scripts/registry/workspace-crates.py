#!/usr/bin/env python3
"""Package, qualify, and publish UMF's Rust release crates."""
import argparse
from graphlib import TopologicalSorter
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tomllib

from archive_rust_candidates import normalize_manifest as normalize_fork_manifest, write_archive, toml_value
from publish_01011 import (
    REPO, SEMVER, check_archive, crate_metadata, crate_payload, crate_visible, digest, public_request, require,
    upload_crate, wait_visible,
)

CORE = "umf-core"
# umf-core's patched dependency closure. UMF builds these packages from vendored
# or patched source (crates/umf-core/vendor, see VENDOR-NOTES.md) or they depend
# on one that is, so a published umf-core depends on fork crates that carry the
# same source. Each entry maps a package in umf-core's Cargo resolve to its fork
# crate and the fork version that carries its current source. When a fork's
# source or dependencies change, give it the next patch version: prepare refuses
# a published fork version that differs from the source.
FORKS = {
    ("hashbrown", "0.12.3"): ("umf-hashbrown-012", "0.12.3"),
    ("hashbrown", "0.13.2"): ("umf-hashbrown-013", "0.13.2"),
    ("indexmap", "1.9.3"): ("umf-indexmap-1", "1.9.3"),
    ("json-syntax", "0.12.5"): ("umf-json-syntax", "0.12.5"),
    ("saphyr-parser", "0.1.0"): ("umf-saphyr-parser", "0.1.0"),
    ("linked-data", "0.1.2"): ("umf-linked-data", "0.1.3"),
    ("oxttl", "0.2.5"): ("umf-oxttl", "0.2.6"),
    ("json-ld-syntax", "0.21.4"): ("umf-json-ld-syntax", "0.21.5"),
    ("json-ld-core", "0.21.4"): ("umf-json-ld-core", "0.21.6"),
    ("json-ld-context-processing", "0.21.4"): ("umf-json-ld-context-processing", "0.21.7"),
    ("json-ld-expansion", "0.21.4"): ("umf-json-ld-expansion", "0.21.8"),
    ("json-ld-compaction", "0.21.4"): ("umf-json-ld-compaction", "0.21.10"),
    ("json-ld-serialization", "0.21.4"): ("umf-json-ld-serialization", "0.21.6"),
    ("json-ld", "0.21.4"): ("umf-json-ld", "0.21.10"),
}
DESCRIPTIONS = {
    CORE: "Host-independent Unified Metadata Format core library.",
    "umf-cli": "Command-line interface for Unified Metadata Format.",
    "umf-codegen": "Unified Metadata Format code generation library.",
    "umf-core-wire": "Wire bindings for the Unified Metadata Format core.",
    "umf-graphql": "GraphQL adapter for Unified Metadata Format.",
    "umf-metamodel": "Unified Metadata Format metamodel library.",
    "umf-metamodel-cli": "Command-line compiler for the Unified Metadata Format metamodel.",
    "umf-tagged-wire": "Tagged wire representation for Unified Metadata Format.",
}
INCLUDE = re.compile(r'(include(?:_str|_bytes)?!\s*\(\s*")([^"]+)')


def stage_sources(root, destination, name):
    crate = root / "crates" / name
    ignore = shutil.ignore_patterns("vendor") if name == CORE else None
    shutil.copytree(crate, destination, ignore=ignore)
    for license_file in ("LICENSE-APACHE", "LICENSE-MIT"):
        shutil.copyfile(root / license_file, destination / license_file)
    for path in sorted(destination.rglob("*.rs")):
        original = crate / path.relative_to(destination)

        def relocate(match):
            resource = (original.parent / match[2]).resolve()
            if resource.is_relative_to(crate):
                return match[0]
            require(resource.is_relative_to(root), f"Resource outside release source: {original}")
            packaged = destination / "packaged-resources" / resource.relative_to(root)
            packaged.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(resource, packaged)
            return match[1] + Path(os.path.relpath(packaged, path.parent)).as_posix()

        source = path.read_text()
        relocated = INCLUDE.sub(relocate, source)
        if relocated != source:
            path.write_text(relocated)


class Resolve:
    """umf-core's Cargo resolve and the packages in it that need fork crates."""

    def __init__(self, source):
        metadata = json.loads(subprocess.run(
            ["cargo", "metadata", "--format-version=1", "--locked"],
            cwd=source, check=True, stdout=subprocess.PIPE, text=True).stdout)
        self.packages = {package["id"]: package for package in metadata["packages"]}
        self.nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
        self.lock = {(package["name"], package["version"]): package.get("checksum")
                     for package in tomllib.loads((source / "Cargo.lock").read_text())["package"]}
        self.core = next(package["id"] for package in metadata["packages"] if package["name"] == CORE)
        closure, pending = set(), [self.core]
        while pending:
            package = pending.pop()
            if package not in closure:
                closure.add(package)
                pending.extend(self.runtime_dependencies(package))
        closure.discard(self.core)
        # A package needs a fork when UMF builds it from local source, or when
        # one of its dependencies has a fork.
        self.forked = {package for package in closure if self.packages[package]["source"] is None}
        while True:
            dependents = {package for package in closure - self.forked
                          if self.forked.intersection(self.runtime_dependencies(package))}
            if not dependents:
                break
            self.forked |= dependents
        found = {self.key(package) for package in self.forked}
        require(found == FORKS.keys(),
                "FORKS must list exactly umf-core's patched closure: "
                f"missing {sorted(found - FORKS.keys())}, unused {sorted(FORKS.keys() - found)}")

    def key(self, package):
        return self.packages[package]["name"], self.packages[package]["version"]

    def runtime_dependencies(self, package):
        return [dependency["pkg"] for dependency in self.nodes[package]["deps"]
                if any(kind["kind"] in (None, "build") for kind in dependency["dep_kinds"])]

    def redirect(self, manifest, package):
        """Point a manifest's runtime dependencies on forked packages at their fork crates."""
        for section in [manifest, *manifest.get("target", {}).values()]:
            for kind in ("dependencies", "build-dependencies"):
                for alias, entry in section.get(kind, {}).items():
                    name = entry.get("package", alias) if isinstance(entry, dict) else alias
                    targets = [dependency["pkg"] for dependency in self.nodes[package]["deps"]
                               if self.packages[dependency["pkg"]]["name"] == name]
                    forked = [target for target in targets if target in self.forked]
                    if not forked:
                        continue
                    require(len(forked) == 1, f"Ambiguous dependency {alias} of {self.key(package)}")
                    fork, fork_version = FORKS[self.key(forked[0])]
                    entry = section[kind][alias] = {} if not isinstance(entry, dict) else entry
                    entry.pop("path", None)
                    entry.update(package=fork, version=f"={fork_version}")

    def stage_fork(self, package, destination, version):
        """Copy a forked package's source and write its fork manifest."""
        meta = self.packages[package]
        upstream, upstream_version = self.key(package)
        fork, fork_version = FORKS[(upstream, upstream_version)]
        if meta["source"] is None:
            origin = Path(meta["manifest_path"]).parent
            shutil.copytree(origin, destination, ignore=shutil.ignore_patterns(
                "target", ".git", "tests", "examples", "benches", "testdata"))
            provenance = f"the UMF source tree at {origin.name}; see umf-core's vendor/VENDOR-NOTES.md"
        else:
            checksum = self.lock[(upstream, upstream_version)]
            require(checksum, f"Cargo.lock has no checksum for {upstream} {upstream_version}")
            cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
            archives = [archive for archive in (cargo_home / "registry/cache").glob(
                f"*/{upstream}-{upstream_version}.crate") if digest(archive) == checksum]
            require(archives, f"No cached crates.io archive of {upstream} {upstream_version} matches Cargo.lock")
            with tarfile.open(archives[0]) as bundle:
                bundle.extractall(destination.parent / "upstream", filter="data")
            shutil.move(destination.parent / "upstream" / f"{upstream}-{upstream_version}", destination)
            provenance = f"the crates.io archive with SHA-256 {checksum}"
        for generated in ("Cargo.toml.orig", "Cargo.lock", ".cargo_vcs_info.json"):
            (destination / generated).unlink(missing_ok=True)
        (destination / "UMF-SOURCE-PROVENANCE.txt").write_text(
            f"{fork} {fork_version} carries {upstream} {upstream_version} as UMF {version} builds it,\n"
            f"from {provenance}.\n")
        manifest = tomllib.loads((destination / "Cargo.toml").read_text())
        manifest["package"].update(name=fork, version=fork_version)
        self.redirect(manifest, package)
        normalize_fork_manifest(manifest, {})
        return manifest


def rust_sources(files):
    """The files that decide what a crate compiles: src/**/*.rs and build.rs."""
    return {path: content for path, content in files.items()
            if path == "build.rs" or (path.startswith("src/") and path.endswith(".rs"))}


def archive_files(data):
    with tarfile.open(fileobj=io.BytesIO(data)) as bundle:
        return {member.name.split("/", 1)[1]: bundle.extractfile(member).read()
                for member in bundle.getmembers() if member.isfile()}


def runtime_dependencies(dependencies):
    # crates.io stores a bare requirement such as "1.0" as "^1.0".
    def requirement(text):
        return ", ".join(part if part[:1] in "^=~<>*" else f"^{part}" for part in map(str.strip, text.split(",")))
    return sorted(
        (entry.get("explicit_name_in_toml", entry["name"]), entry["name"], requirement(entry["version_req"]),
         entry["kind"],
         entry["target"], entry["optional"], entry["default_features"], tuple(sorted(entry["features"])))
        for entry in dependencies if entry["kind"] != "dev")


def published_fork(record, archive):
    """Whether this fork version is on crates.io; refuse one that differs from the staged fork."""
    name = record["name"]
    response = public_request(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}", missing_ok=True)
    if response is None:
        return False
    with response:
        entries = [json.loads(line) for line in response if line.strip()]
    entry = next((entry for entry in entries if entry["vers"] == record["version"]), None)
    if entry is None:
        return False
    with public_request(f'https://static.crates.io/crates/{name}/{record["file"]}') as download:
        published = archive_files(download.read())
    index_dependencies = [
        dict(name=dep.get("package", dep["name"]), explicit_name_in_toml=dep["name"], version_req=dep["req"],
             kind=dep["kind"], target=dep["target"], optional=dep["optional"],
             default_features=dep["default_features"], features=dep["features"])
        for dep in entry["deps"]]
    differences = []
    if rust_sources(published) != rust_sources(archive_files(archive.read_bytes())):
        differences.append("Rust source")
    if runtime_dependencies(index_dependencies) != runtime_dependencies(crate_metadata(archive, record)["deps"]):
        differences.append("dependencies")
    require(not differences, f'{name} {record["version"]} on crates.io has different '
            f'{" and ".join(differences)}; give it the next version in FORKS')
    return True


def package_forks(source, directory, version):
    """Stage every fork crate and return the records of fork versions not yet on crates.io."""
    resolve = Resolve(source)
    staged = directory / "forks"
    manifests = {}
    for package in sorted(resolve.forked, key=resolve.key):
        fork, _ = FORKS[resolve.key(package)]
        manifests[fork] = resolve.stage_fork(package, staged / fork, version)
    graph = {fork: {dep.get("package") for section in [manifest, *manifest.get("target", {}).values()]
                    for kind in ("dependencies", "build-dependencies")
                    for dep in section.get(kind, {}).values()
                    if isinstance(dep, dict) and dep.get("package") in manifests}
             for fork, manifest in manifests.items()}
    records = []
    for fork in TopologicalSorter(graph).static_order():
        manifest = manifests[fork]
        record = dict(name=fork, version=manifest["package"]["version"])
        record["file"] = f'{fork}-{record["version"]}.crate'
        archive = directory / record["file"]
        write_archive(staged / fork, archive, manifest)
        record.update(bytes=archive.stat().st_size, sha256=digest(archive))
        if published_fork(record, archive):
            print(f'{fork} {record["version"]} is on crates.io with this source', flush=True)
            archive.unlink()
            continue
        records.append(record)
        print(f"{record['sha256']}  {record['file']}", flush=True)
    return resolve, records


def normalize_manifest(path, name, version, source, selected, resolve=None):
    manifest = tomllib.loads(path.read_text())
    package = manifest["package"]
    require((package["name"], package["version"]) == (name, version),
            f"{path} must declare {name} {version}")
    package.pop("publish", None)
    package["description"] = DESCRIPTIONS[name]
    package["repository"] = f"https://github.com/{REPO}"
    if name == CORE:
        resolve.redirect(manifest, resolve.core)
        package["readme"] = "README.md"
        (path.parent / "README.md").write_text(
            f"# UMF Core\n\nThe host-independent Rust library from UMF {version}.\n\n"
            f"https://github.com/{REPO}/releases/tag/umf-v{version}\n")
    dependencies = set()
    for section in [manifest, *manifest.get("target", {}).values()]:
        for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
            for alias, entry in section.get(kind, {}).items():
                if not isinstance(entry, dict) or "path" not in entry:
                    continue
                dependency = entry.get("package", alias)
                require(dependency in DESCRIPTIONS,
                        f"Unexpected local dependency {dependency} in {name}")
                expected = path.parent.parent / dependency
                require((path.parent / entry["path"]).resolve() == expected.resolve(),
                        f"Unexpected source path for {dependency} in {name}")
                del entry["path"]
                entry["version"] = f"={version}"
                if dependency in selected and kind != "dev-dependencies":
                    dependencies.add(dependency)
    return manifest, sorted(dependencies)


def package_crates(source, directory, version, include_core, resolve):
    selected = [name for name in DESCRIPTIONS if include_core or name != CORE]
    packages = {}
    graph = {}
    for name in selected:
        crate = directory / "sources" / name
        stage_sources(source, crate, name)
        packages[name], graph[name] = normalize_manifest(crate / "Cargo.toml", name, version, source, selected,
                                                         resolve)

    records = []
    for name in TopologicalSorter(graph).static_order():
        archive = directory / f"{name}-{version}.crate"
        write_archive(directory / "sources" / name, archive, packages[name])
        record = dict(name=name, version=version, file=archive.name,
                      bytes=archive.stat().st_size, sha256=digest(archive))
        records.append(record)
        print(f"{record['sha256']}  {record['file']}", flush=True)
    return records


def qualify(directory, records):
    # Patch the staged crates into Cargo resolution and fetch other dependencies from crates.io.
    workspace = directory / "qualification"
    workspace.mkdir()
    members = []
    patches = []
    for record in records:
        archive = directory / record["file"]
        with tarfile.open(archive) as bundle:
            bundle.extractall(workspace, filter="data")
        members.append(archive.stem)
        patches.append(f'{record["name"]} = {{ path = "{archive.stem}" }}')
    (workspace / "Cargo.toml").write_text(
        '[workspace]\nresolver = "2"\nmembers = ' + toml_value(members) +
        "\n\n[patch.crates-io]\n" + "\n".join(patches) + "\n"
    )
    for record in records:
        subprocess.run(["cargo", "check", "-p", record["name"]], cwd=workspace, check=True)


def prepare(source, directory, version, include_core):
    require(SEMVER.fullmatch(version), "Invalid UMF version")
    if not include_core:
        with public_request("https://index.crates.io/um/f-/umf-core") as response:
            require(any(entry["vers"] == version and not entry["yanked"]
                        for entry in map(json.loads, response) if entry),
                    f"Publish umf-core {version} before releasing its workspace dependents")
    directory.mkdir()
    # Fork crates matter only with umf-core; its dependents use the published core.
    resolve, forks = package_forks(source, directory, version) if include_core else (None, [])
    records = package_crates(source, directory, version, include_core, resolve)
    qualify(directory, forks + records)
    (directory / "manifest.json").write_text(json.dumps(dict(forks=forks, crates=records), indent=2) + "\n")


def check_forks(directory, forks):
    """Check fork archives and return their payloads in publishing order."""
    # prepare found every fork outside this plan on crates.io with the same source.
    expected = {fork: version for fork, version in FORKS.values()}
    planned = {record["name"] for record in forks}
    payloads = []
    seen = set()
    for record in forks:
        require(expected.get(record["name"]) == record["version"] and
                record["file"] == f'{record["name"]}-{record["version"]}.crate', "Unexpected fork archive")
        archive = directory / record["file"]
        check_archive(archive, record)
        for dependency in crate_metadata(archive, record)["deps"]:
            name = dependency["name"]
            if name in expected and dependency["kind"] != "dev":
                require(dependency["version_req"] == f"={expected[name]}" and (name in seen or name not in planned),
                        f'{record["name"]} must follow {name} {expected[name]}')
        payloads.append(crate_payload(archive, record))
        seen.add(record["name"])
    return payloads


def execute(directory, dry_run, include_core):
    plan = json.loads((directory / "manifest.json").read_text())
    forks, records = plan["forks"], plan["crates"]
    require(include_core or not forks, "Fork crates are published only with umf-core")
    fork_payloads = check_forks(directory, forks)
    selected = set(DESCRIPTIONS)
    if not include_core:
        selected.remove(CORE)
    require(len(records) == len(selected) and {record["name"] for record in records} == selected,
            "Incomplete workspace crate archive set")
    if include_core:
        require(records[0]["name"] == CORE, "umf-core must be the first archive")
    versions = {record["version"] for record in records}
    require(len(versions) == 1, "Workspace archives must share one release version")
    payloads = []
    seen = set()
    for record in records:
        require(SEMVER.fullmatch(record["version"]) and
                record["file"] == f'{record["name"]}-{record["version"]}.crate',
                "Unexpected archive filename")
        archive = directory / record["file"]
        check_archive(archive, record)
        for dependency in crate_metadata(archive, record)["deps"]:
            name = dependency["name"]
            if name in selected and dependency["kind"] != "dev":
                require(name in seen and dependency["version_req"] == f'={record["version"]}',
                        f'{record["name"]} must follow {name} at the same version')
        payloads.append(crate_payload(archive, record))
        seen.add(record["name"])
    records, payloads = forks + records, fork_payloads + payloads
    if dry_run:
        for record in records:
            print(f"Would publish {record['file']}")
        return

    # Reject conflicts for the whole release before the first upload.
    pending = [not crate_visible(record) for record in records]
    for record, payload, needs_upload in zip(records, payloads, pending, strict=True):
        if needs_upload:
            upload_crate(payload, record)
        require(wait_visible(crate_visible, record, 90),
                f"{record['file']} is awaiting registry visibility")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare_args = commands.add_parser("prepare")
    prepare_args.add_argument("--source", type=Path, required=True)
    prepare_args.add_argument("--directory", type=Path, required=True)
    prepare_args.add_argument("--version", required=True)
    prepare_args.add_argument("--include-core", action="store_true")
    for command in ("dry-run", "publish"):
        subcommand = commands.add_parser(command)
        subcommand.add_argument("--directory", type=Path, required=True)
        subcommand.add_argument("--include-core", action="store_true")
    args = parser.parse_args()
    try:
        if args.command == "prepare":
            prepare(args.source.resolve(), args.directory.resolve(), args.version, args.include_core)
        else:
            execute(args.directory, args.command == "dry-run", args.include_core)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main()
