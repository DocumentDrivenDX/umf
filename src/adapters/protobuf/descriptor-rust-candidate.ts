// SPDX-License-Identifier: MIT OR Apache-2.0
import { UmfError } from '../../model/errors';
import type { DescriptorNode } from './descriptor-types';

export function createReadDescriptorSetRustCandidate(
  engine: { readDescriptorSet(binary: Uint8Array): unknown },
  isNativeUmfCoreError: (error: unknown) => boolean,
): (binary: Uint8Array) => DescriptorNode {
  return function readDescriptorSetRustCandidate(binary: Uint8Array): DescriptorNode {
    if (binary.length > 4_000_000) {
      throw new UmfError('LIMIT', 'Descriptor input exceeds limit');
    }
    try {
      if (!ArrayBuffer.isView(binary)) {
        throw new TypeError('Expected ArrayBuffer for the first argument.');
      }
      const bytes = snapshotViewBytes(binary);
      return engine.readDescriptorSet(bytes) as DescriptorNode;
    } catch (error) {
      if (error instanceof UmfError) throw error;
      if (isNativeUmfCoreError(error)) {
        const native = error as {code: string; message: string; path?: string};
        throw new UmfError(native.code, native.message, native.path ?? '');
      }
      if (error && typeof error === 'object' && typeof (error as {code?: unknown}).code === 'string') {
        const diagnostic = error as {code: string; message?: unknown; path?: unknown};
        throw new UmfError(diagnostic.code, String(diagnostic.message ?? error), typeof diagnostic.path === 'string' ? diagnostic.path : '');
      }
      throw new UmfError('PROTOBUF_BINARY', String(error));
    }
  };
}

function snapshotViewBytes(view: ArrayBufferView): Uint8Array {
  const dataViewPrototype = DataView.prototype;
  const typedArrayPrototype = Object.getPrototypeOf(Uint8Array.prototype);
  let getters = dataViewPrototype;
  try {
    Object.getOwnPropertyDescriptor(dataViewPrototype, 'byteLength')!.get!.call(view);
  } catch {
    getters = typedArrayPrototype;
  }
  const get = (key: 'buffer' | 'byteOffset' | 'byteLength') =>
    Object.getOwnPropertyDescriptor(getters, key)!.get!.call(view);
  const byteLength = get('byteLength') as number;
  if (getters === dataViewPrototype) {
    if (byteLength !== 0) throw new TypeError('Non-empty DataView admission is outside the candidate profile');
    return new Uint8Array();
  }
  if (!(view instanceof Uint8Array)) throw new TypeError('Non-Uint8 typed-array admission is outside the candidate profile');
  const buffer = get('buffer') as ArrayBuffer;
  const byteOffset = get('byteOffset') as number;
  return new Uint8Array(buffer, byteOffset, byteLength).slice();
}
