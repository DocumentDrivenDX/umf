// SPDX-License-Identifier: MIT OR Apache-2.0
// Load every export of an unpacked SDK tarball the way Node resolves it, so a module the
// tarball does not ship fails the release. Usage: node check-sdk-exports.mjs PACKAGE_DIR
import {readFileSync} from 'node:fs';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const root = path.resolve(process.argv[2]);
const metadata = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
const failures = [];
for (const [subpath, conditions] of Object.entries(metadata.exports)) {
  const target = typeof conditions === 'string' ? conditions : conditions.node ?? conditions.import ?? conditions.default;
  try {
    await import(pathToFileURL(path.join(root, target)).href);
    console.log(`loaded ${subpath} from ${target}`);
  } catch (error) {
    failures.push(`${subpath} (${target}): ${error.code ?? error.name}: ${error.message}`);
  }
}
for (const failure of failures) console.error(failure);
process.exit(failures.length ? 1 : 0);
