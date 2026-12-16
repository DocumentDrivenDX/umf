// SPDX-License-Identifier: MIT OR Apache-2.0
// Serve Wrangler's local D1 over JSON lines: one request line is one primary batch.
// Usage: node d1_local.mjs <directory containing node_modules/wrangler> <empty scratch directory>
import { writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

const [root, scratch] = process.argv.slice(2);
const require = createRequire(join(resolve(root), 'package.json'));
const { getPlatformProxy } = await import(pathToFileURL(require.resolve('wrangler')).href);
const configPath = join(scratch, 'wrangler.json');
writeFileSync(configPath, JSON.stringify({
  name: 'd1-local',
  compatibility_date: '2026-11-01',
  d1_databases: [{ binding: 'DB', database_name: 'local', database_id: '00000000-0000-0000-0000-000000000001' }],
}));
const platform = await getPlatformProxy({ configPath, persist: false });
const reply = value => process.stdout.write(`D1 ${JSON.stringify(value)}\n`);
reply({ ready: true });
for await (const line of createInterface({ input: process.stdin })) {
  try {
    const session = platform.env.DB.withSession('first-primary');
    const batch = JSON.parse(line).map(([sql, values]) => {
      const statement = session.prepare(sql);
      return values.length ? statement.bind(...values) : statement;
    });
    reply({ rows: (await session.batch(batch)).map(result => result.results) });
  } catch (error) {
    reply({ error: String(error) });
  }
}
await platform.dispose();
