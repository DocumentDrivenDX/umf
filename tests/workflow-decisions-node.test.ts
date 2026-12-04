// SPDX-License-Identifier: MIT OR Apache-2.0
// Node addon conformance of the workflow decision functions. Rust, Python and Chromium run the
// same crates/umf-core/tests/fixtures/workflow/decisions.json; every host must agree.
import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';
import * as node from '../bindings/core/node/index.js';
// @ts-expect-error plain JavaScript shared with the browser check
import {checkVectors} from '../scripts/workflow-vectors.mjs';

const directory = new URL('../crates/umf-core/tests/fixtures/workflow/', import.meta.url);
const vectors = JSON.parse(readFileSync(new URL('decisions.json', directory), 'utf8'));
const source = (file: string) => new Uint8Array(readFileSync(new URL(file, directory)));
const engine: any = node.createWorkflowEngine();
const correlated = 'umf.workflow.correlated/1';
const reply = source('reply.json');

test('the Node addon matches the shared decision vectors', () => {
  const decisions = vectors.cases.filter((row: {function: string}) => row.function !== 'compileWorkflow');
  expect(decisions.length).toBeGreaterThan(150);
  expect(checkVectors(engine, vectors, source)).toEqual([]);
});

test('the top-level exports are the engine functions', () => {
  for (const name of Object.keys(engine)) expect((node as any)[name]).toBe(engine[name]);
  expect(Object.keys(engine)).toHaveLength(16);
});

test('decisions are deterministic and a resolved wait refuses a replayed extra call', () => {
  const row = vectors.cases.find((entry: {name: string}) => entry.name.startsWith('the earliest event wins'));
  const first = engine.resolveWorkflowWait(reply, correlated, row.request);
  expect(engine.resolveWorkflowWait(reply, correlated, row.request)).toEqual(first);
  const twice = {...row.request, calls: [...row.request.calls, ...row.request.calls]};
  expect(engine.resolveWorkflowWait(reply, correlated, twice).findings.map((f: {code: string}) => f.code)).toEqual(['WAIT_RESOLVED']);
});

test('a request that cannot be encoded as JSON is a finding, not a throw', () => {
  const result = engine.admitWorkflow(reply, correlated, {candidates: [], history: [], now: 10n} as any);
  expect(result.ok).toBe(false);
  expect(result.findings[0]).toMatchObject({code: 'REQUEST', path: ''});
});

test('a definition under the other profile is refused before any decision', () => {
  const result = engine.initialWorkflowRunState(reply, 'umf.workflow/1');
  expect(result.findings.map((f: {code: string}) => f.code)).toEqual(['PROFILE']);
});
