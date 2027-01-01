#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Assemble the @umf/core-rust-wasm browser package from a verified SDK archive."""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import tarfile

NAME = '@umf/core-rust-wasm'
REPOSITORY = 'https://github.com/DocumentDrivenDX/umf'
RUNTIME = 'package/dist/runtime/wasm/'
LICENSES = ('LICENSE.md', 'LICENSE-MIT', 'LICENSE-APACHE')
REQUIRED = ('index.js', 'index-node.js', 'loader.js', 'index.d.ts',
            'pkg/umf_core_wasm.js', 'pkg/umf_core_wasm.d.ts', 'pkg/umf_core_wasm_bg.wasm',
            'src/wire.js', 'src/app.js')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_archive(path):
    result = {}
    with tarfile.open(path, 'r:gz') as tf:
        for member in tf.getmembers():
            name = PurePosixPath(member.name)
            if not member.isfile() or name.is_absolute() or '..' in name.parts or member.name in result:
                raise ValueError(f'unsafe or duplicate archive member: {member.name}')
            result[member.name] = tf.extractfile(member).read()
    return result


def assemble(version, sdk_archive, output):
    sdk = read_archive(sdk_archive)
    if json.loads(sdk['package/package.json'])['version'] != version:
        raise ValueError('SDK package version mismatch')
    members = {name[len(RUNTIME):]: data for name, data in sdk.items() if name.startswith(RUNTIME)}
    missing = [name for name in REQUIRED if name not in members]
    if missing:
        raise ValueError(f'SDK archive lacks WASM runtime files: {", ".join(missing)}')
    for name in LICENSES:
        if f'package/{name}' in sdk:
            members[name] = sdk[f'package/{name}']
    members['package.json'] = (json.dumps({
        'name': NAME,
        'version': version,
        'description': 'UMF core compiled to WebAssembly, for browsers and Node',
        'license': 'MIT OR Apache-2.0',
        'repository': {'type': 'git', 'url': REPOSITORY},
        'type': 'module',
        'main': 'index.js',
        'types': 'index.d.ts',
        'exports': {
            '.': {'types': './index.d.ts', 'node': './index-node.js', 'import': './index.js'},
            './pkg/*': './pkg/*',
            './package.json': './package.json',
        },
        'files': ['index.js', 'index-node.js', 'loader.js', 'index.d.ts', 'src/', 'pkg/', *LICENSES],
        'publishConfig': {'access': 'public'},
    }, indent=2) + '\n').encode()
    output.mkdir(parents=True, exist_ok=True)
    out = output / f'umf-core-rust-wasm-{version}.tgz'
    with out.open('wb') as raw, gzip.GzipFile(filename='', fileobj=raw, mode='wb', mtime=0) as gz, \
            tarfile.open(fileobj=gz, mode='w') as tf:
        for name, data in sorted(members.items()):
            info = tarfile.TarInfo(f'package/{name}')
            info.mode, info.mtime, info.uid, info.gid, info.size = 0o644, 0, 0, 0, len(data)
            tf.addfile(info, io.BytesIO(data))
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sdk_archive', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    version = json.loads(read_archive(args.sdk_archive)['package/package.json'])['version']
    out = assemble(version, args.sdk_archive, args.output)
    print(f'{out}\n{sha(out.read_bytes())}  {out.name}')


if __name__ == '__main__':
    main()
