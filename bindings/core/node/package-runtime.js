// SPDX-License-Identifier: MIT OR Apache-2.0
// Chooses the engine behind the installed package's Node and Bun entry (ADR-006, amendment of 2026-12-12).
import {readFile} from 'node:fs/promises';
import {refuseIntelMac} from '../wasm/intel-mac.js';

export function selectRuntime(platform = process.platform, arch = process.arch, env = process.env) {
  refuseIntelMac(platform, arch);
  return platform === 'win32' || env.UMF_INTERNAL_FORCE_WASM === '1' ? 'wasm' : 'native';
}

export function loadLoaderContractValidator() {
  return selectRuntime() === 'native' ? import('./loader-contract-validator.node.js') : import('./loader-contract-validator.js');
}

export const NATIVE_ONLY_OPERATIONS = Object.freeze(['createPostgresqlSqlEngine']);

export function refuseNativeOnly(UmfError, operation) {
  return {[operation]() {
    throw new UmfError('WASM_CAPABILITY_UNAVAILABLE', `${operation} is not available in UMF's WASM build, which is what UMF uses on Windows; run it on Linux or an Apple silicon Mac.`);
  }}[operation];
}

const BYTE_OPERATIONS = ['exportProtobufDescriptorSet', 'writeDescriptorSet'];
function returnBuffer(operation) {
  return {[operation.name](input) {
    const bytes = operation(input);
    return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }}[operation.name];
}

export async function loadPublicApi() {
  if (selectRuntime() === 'native') return import('./umf-node-native.js');
  const glue = await import('./umf_core_wasm.js');
  await glue.default({module_or_path: await readFile(new URL('./umf_core_wasm_bg.wasm', import.meta.url))});
  const api = await import('./umf-browser.js');
  return {
    ...api,
    ...Object.fromEntries(BYTE_OPERATIONS.map(name => [name, returnBuffer(api[name])])),
    ...Object.fromEntries(NATIVE_ONLY_OPERATIONS.map(name => [name, refuseNativeOnly(api.UmfError, name)])),
  };
}
