// SPDX-License-Identifier: MIT OR Apache-2.0
// Run in a directory where @umf/core-rust-wasm is installed: build the app engine from the public surface only.
import {readFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import assert from 'node:assert/strict';

const {createAppEngine} = await import('@umf/core-rust-wasm');
const module = await import('@umf/core-rust-wasm/pkg/umf_core_wasm.js');
const wasm = createRequire(import.meta.url).resolve('@umf/core-rust-wasm/pkg/umf_core_wasm_bg.wasm');
await module.default({module_or_path: await readFile(wasm)});
const engine = createAppEngine(module);
const result = engine.evaluate({rule: {language: 'umf.app.expr', version: '2', expression: '{"+":[1,2]}'}});
assert.equal(result.value, 3);
assert.equal('diagnostics' in result, false);
console.log('createAppEngine evaluated 1+2 =', result.value);
