// SPDX-License-Identifier: MIT OR Apache-2.0
/** Test/build bridge from the authoritative source generator to an SDK directory. */
import {createHash} from 'node:crypto';
import {mkdir, readFile, readdir, writeFile} from 'node:fs/promises';
import {dirname, join, resolve} from 'node:path';
import {generateAccessPackage} from '../src/compilation/index';
import type {AccessProfile} from '../src/compilation/ir/index';
import {profile, request} from '../tests/compilation/access-fixtures';

const [sourcePath, outputPath, packageName, moduleId, runtimeVersionOverride] = process.argv.slice(2);
if (!sourcePath || !outputPath || !packageName || !moduleId) {
  throw new Error('Expected source path, output directory, package name and module ID');
}
const sourceText = await readFile(sourcePath, 'utf8');
const document = JSON.parse(sourceText) as {
  modules: {id: string; elements: {id: string; kind: string}[]; extensions?: Record<string, unknown>}[];
};
const module = document.modules.find((item) => item.id === moduleId);
if (!module) throw new Error('Selected module is absent from exact source');
const tableExtension = module.extensions?.['umf.tables'];
if (!tableExtension || typeof tableExtension !== 'object' || Array.isArray(tableExtension)) {
  throw new Error('Selected module has no admitted umf.tables declaration');
}
const req = request();
req.sources = [{id: 'logical', format: 'json', text: sourceText}];
req.logical = 'logical';
req.package = packageName;
req.records = module.elements
  .filter((element) => element.kind === 'record')
  .map((element) => ({module: moduleId, element: element.id}));
if (!req.records.length) throw new Error('Selected module has no Record models');

const runtime = JSON.parse(await readFile('python/umf_access/compatibility-profile.json', 'utf8')) as {
  python: string;
  runtimeAbi: {version: string};
  runtimeDependencies: {pydantic: string};
};
const generatedProfile = JSON.parse(await readFile('python/umf_access/compatibility-profile.generated.json', 'utf8')) as {
  candidateRuntimeSourceVersion: string;
};
const runtimeVersion = runtimeVersionOverride ?? generatedProfile.candidateRuntimeSourceVersion;
if (!new Set(['0.1.0.dev16', '0.1.0.dev17', '0.1.0.dev18', '0.1.0.dev19', '0.1.0.dev20', '0.1.0.dev21']).has(runtimeVersion)) {
  throw new Error('Expected an explicitly supported generated SDK runtime contract version');
}
const pinned: AccessProfile = profile();
pinned.python.version = runtime.python;
pinned.dependencies = [
  {distribution: 'umf_access', version: runtimeVersion},
  {distribution: 'pydantic', version: runtime.runtimeDependencies.pydantic},
];
pinned.vocabularies.push({id: 'umf.tables', version: '0.1.0'});
pinned.importedNames = ['datetime', 'decimal', 'typing', 'types', 'pydantic', 'umf_access'];
pinned.codeSha256 = createHash('sha256').update(await readFile(import.meta.filename)).digest('hex');
const compilerFiles = (await readdir('src/compilation', {recursive: true}))
  .map(String).filter((path) => path.endsWith('.ts')).sort();
const compilerSources = Object.fromEntries(await Promise.all(compilerFiles.map(async (path) => [
  path,
  createHash('sha256').update(await readFile(join('src/compilation', path))).digest('hex'),
] as const)));
pinned.compilerVersion = 'experimental-access-generator-' + createHash('sha256').update(JSON.stringify(compilerSources)).digest('hex');
pinned.subset = 'Exact source compiler test bridge for emitted SDK/native E2E';
const result = generateAccessPackage(req, pinned);
if (result.outcome !== 'candidate') throw new Error(JSON.stringify(result.diagnostics));
const root = resolve(outputPath);
for (const file of result.files) {
  const destination = join(root, file.path);
  await mkdir(dirname(destination), {recursive: true});
  await writeFile(destination, file.text, {flag: 'wx'});
}
console.log(JSON.stringify({
  inputDigest: result.inputDigest,
  sourceDigest: createHash('sha256').update(sourceText).digest('hex'),
  files: result.files.map(({path, sha256}) => ({path, sha256})),
}));
