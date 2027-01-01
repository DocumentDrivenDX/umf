# SPDX-License-Identifier: MIT OR Apache-2.0
"""The browser package is assembled deterministically from an SDK archive and names the package in the repo."""
import gzip
import io
import json
import runpy
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MODULE = runpy.run_path(str(ROOT / "scripts/registry/package-wasm-package.py"))


def sdk_archive(directory, version, drop=()):
    files = {'package/package.json': json.dumps({'version': version}).encode(), 'package/LICENSE-MIT': b'mit'}
    for name in MODULE['REQUIRED']:
        files[MODULE['RUNTIME'] + name] = name.encode()
    for name in drop:
        del files[MODULE['RUNTIME'] + name]
    path = Path(directory) / 'sdk.tgz'
    with path.open('wb') as raw, gzip.GzipFile(fileobj=raw, mode='wb', mtime=0) as gz, tarfile.open(fileobj=gz, mode='w') as tf:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
    return path


class WasmPackage(unittest.TestCase):
    def test_repo_manifest_is_publishable_under_the_same_name(self):
        manifest = json.loads((ROOT / "bindings/core/wasm/package.json").read_text())
        self.assertEqual(manifest["name"], MODULE['NAME'])
        self.assertNotIn("private", manifest)
        self.assertEqual(manifest["publishConfig"], {"access": "public"})

    def test_assembled_package_is_deterministic_and_complete(self):
        with tempfile.TemporaryDirectory() as tmp:
            sdk = sdk_archive(tmp, '1.2.3')
            first = MODULE['assemble']('1.2.3', sdk, Path(tmp) / 'a')
            second = MODULE['assemble']('1.2.3', sdk, Path(tmp) / 'b')
            self.assertEqual(first.read_bytes(), second.read_bytes())
            members = MODULE['read_archive'](first)
            package = json.loads(members['package/package.json'])
            self.assertEqual((package['name'], package['version']), (MODULE['NAME'], '1.2.3'))
            self.assertNotIn('private', package)
            self.assertEqual(package['exports']['./pkg/*'], './pkg/*')
            self.assertEqual(package['exports']['./package.json'], './package.json')
            self.assertIn('package/pkg/umf_core_wasm_bg.wasm', members)
            self.assertIn('package/LICENSE-MIT', members)

    def test_refuses_a_version_mismatch_and_missing_runtime_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError):
                MODULE['assemble']('1.2.4', sdk_archive(tmp, '1.2.3'), Path(tmp) / 'out')
            with self.assertRaises(ValueError):
                MODULE['assemble']('1.2.3', sdk_archive(tmp, '1.2.3', drop=['src/app.js']), Path(tmp) / 'out')


if __name__ == "__main__":
    unittest.main()
