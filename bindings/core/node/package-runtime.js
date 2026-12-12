// SPDX-License-Identifier: MIT OR Apache-2.0
// Chooses the engine behind the installed package's Node and Bun entry (ADR-006, amendment of 2026-12-12).
// The SDK build bundles this file into dist, next to the engine files it imports by relative path.
import {readFile} from 'node:fs/promises';
import {refuseIntelMac} from '../wasm/intel-mac.js';

/**
 * 'wasm' on Windows, which has no native addon, and 'native' everywhere else. A missing or broken addon on a
 * native platform is an error there, never a reason to use WASM. UMF_INTERNAL_FORCE_WASM=1 exists only so that
 * tests can run the Windows route on Linux; it is not a supported setting.
 */
export function selectRuntime(platform = process.platform, arch = process.arch, env = process.env) {
  refuseIntelMac(platform, arch);
  return platform === 'win32' || env.UMF_INTERNAL_FORCE_WASM === '1' ? 'wasm' : 'native';
}

/** The loader-contract validator for the same engine. Call it after umf-node.js, which prepares the WASM module. */
export function loadLoaderContractValidator() {
  return selectRuntime() === 'native' ? import('./loader-contract-validator.node.js') : import('./loader-contract-validator.js');
}

/** Public operations the WASM build does not have. The SDK build fails if this list is not exact. */
export const NATIVE_ONLY_OPERATIONS = Object.freeze(['createPostgresqlSqlEngine']);

/** Stand-in for a native-only operation: it refuses before it looks at its arguments. */
export function refuseNativeOnly(UmfError, operation) {
  return {[operation]() {
    throw new UmfError('WASM_CAPABILITY_UNAVAILABLE', `${operation} is not available in UMF's WASM build, which is what UMF uses on Windows; run it on Linux or an Apple silicon Mac.`);
  }}[operation];
}

/** The native addon returns bytes as Buffer; the browser build, having no Buffer, returns Uint8Array. */
const BYTE_OPERATIONS = ['exportProtobufDescriptorSet', 'writeDescriptorSet'];
function returnBuffer(operation) {
  return {[operation.name](input) {
    const bytes = operation(input);
    return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }}[operation.name];
}

/** Load the selected engine and return the complete public API. */
export async function loadPublicApi() {
  if (selectRuntime() === 'native') return import('./umf-node-native.js');
  // The browser bundle imports this same glue module. Initializing it from disk first means the bundle finds a
  // ready engine and never tries to fetch a file URL, which Node cannot do.
  const glue = await import('./umf_core_wasm.js');
  await glue.default({module_or_path: await readFile(new URL('./umf_core_wasm_bg.wasm', import.meta.url))});
  const api = await import('./umf-browser.js');
  return {
    ...api,
    ...Object.fromEntries(BYTE_OPERATIONS.map(name => [name, returnBuffer(api[name])])),
    ...Object.fromEntries(NATIVE_ONLY_OPERATIONS.map(name => [name, refuseNativeOnly(api.UmfError, name)])),
  };
}
