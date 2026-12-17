// SPDX-License-Identifier: MIT OR Apache-2.0
import {createHash} from 'node:crypto';
import {copyJson} from '../../src/model/json';
import {exactJsonNumberToken} from '../../src/model/internal/json-number';
import {UmfError,type Json} from '../../src/model/types';

function stringifyReferenceJson(value:Json,canonical=false):string {
 if(typeof value==='number')return exactJsonNumberToken(value);
 if(Array.isArray(value))return '['+value.map(item=>stringifyReferenceJson(item,canonical)).join(',')+']';
 if(value!==null&&typeof value==='object'){
  const keys=Object.keys(value);
  if(canonical)keys.sort();
  return '{'+keys.map(key=>JSON.stringify(key)+':'+stringifyReferenceJson(value[key]!,canonical)).join(',')+'}';
 }
 return JSON.stringify(value);
}

/** JSON text escapes NUL and lone surrogates before PostgreSQL sees UTF-8 text. */
export const encodeReferenceJson=(value:unknown):string=>stringifyReferenceJson(copyJson(value));
/** Only store-owned encoder output crosses this boundary; domain admission still runs after decoding. */
export function decodeReferenceJson(text:string):Json {const value=copyJson(JSON.parse(text));if(text!==encodeReferenceJson(value)&&text!==encodeReferenceIdentity(value))throw new UmfError('REFERENCE_REPRESENTATION','Stored JSON is not exact encoder output');return value;}
/** Canonical object order, retained array/value order and exact UTF-16 string identity. */
export const encodeReferenceIdentity=(value:unknown):string=>stringifyReferenceJson(copyJson(value),true);
export const referenceIdentityDigest=(identity:string):string=>createHash('sha256').update(identity).digest('hex');
