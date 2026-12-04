import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
import {createWorkflowEngine} from '../index.js';
import * as node from '../index.js';
import {checkVectors} from '../../../../scripts/workflow-vectors.mjs';

const directory = new URL('../../../../crates/umf-core/tests/fixtures/workflow/', import.meta.url);
const vectors = JSON.parse(readFileSync(new URL('decisions.json', directory), 'utf8'));
const source = file => new Uint8Array(readFileSync(new URL(file, directory)));

test('Node workflow decisions match the shared vectors that Rust and Python also run', () => {
  assert.equal(vectors.cases.length > 70, true);
  assert.deepEqual(checkVectors(createWorkflowEngine(), vectors, source), []);
});

test('the top-level exports are the engine functions', () => {
  const engine = createWorkflowEngine();
  for (const name of Object.keys(engine)) assert.equal(node[name], engine[name], name);
});

test('decisions keep the consumer request untouched and hold no state between calls', () => {
  const engine = createWorkflowEngine();
  const wait = vectors.cases.find(row => row.name.startsWith('the earliest event wins'));
  const before = JSON.stringify(wait.request);
  const bytes = source(vectors.sources[wait.source]);
  const first = engine.resolveWorkflowWait(bytes, vectors.profile, wait.request);
  assert.equal(JSON.stringify(wait.request), before);
  assert.deepEqual(engine.resolveWorkflowWait(bytes, vectors.profile, wait.request), first);
});

test('a definition under the other profile is refused before any decision', () => {
  const engine = createWorkflowEngine();
  const result = engine.initialWorkflowRunState(source('reply.json'), 'umf.workflow/1');
  assert.deepEqual(result.findings.map(row => row.code), ['PROFILE']);
});
