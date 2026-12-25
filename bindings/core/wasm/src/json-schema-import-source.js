// SPDX-License-Identifier: MIT OR Apache-2.0
export const JSON_SCHEMA_IMPORT_SOURCE_LIMIT = 4_000_000;
export const JSON_SCHEMA_IMPORT_HOST_COERCION_PROFILE = 'nonstring-string-source-oracle-v1';

export function stageJsonSchemaSource(text) {
  if (typeof text === 'string') return {text, original: undefined, nonString: false};
  const original = text;

  if (text.length > JSON_SCHEMA_IMPORT_SOURCE_LIMIT) {
    const error = new TypeError('Non-string source exceeds the staged host-coercion profile limit');
    error.code = 'JSON_SCHEMA_HOST_INPUT_PROFILE';
    throw error;
  }

  let coerced;
  try { coerced = `${text}`; } catch { coerced = '{'; }

  if (coerced.length > JSON_SCHEMA_IMPORT_SOURCE_LIMIT) {
    const error = new TypeError('Coerced source exceeds the staged host-coercion profile limit');
    error.code = 'JSON_SCHEMA_HOST_INPUT_PROFILE';
    throw error;
  }
  if (coerced !== '{}' && coerced !== '{') {
    const error = new TypeError('Non-string source is outside the staged host-coercion source profile');
    error.code = 'JSON_SCHEMA_HOST_INPUT_PROFILE';
    throw error;
  }
  return {text: coerced, original, nonString: true};
}

export function finishJsonSchemaSourceObservation(staged) {
  if (!staged.nonString) return;
  void staged.original.length;
  throw new TypeError('source is not a string');
}
