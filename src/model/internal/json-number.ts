// SPDX-License-Identifier: MIT OR Apache-2.0
import {UmfError} from '../errors';
// Compare decimal values without rounding, without expanding an exponent.
export function decimal(text: string): string {
  const match = /^([+-]?)(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/.exec(text);
  if (!match) throw new UmfError('NUMBER', 'Unsupported numeric spelling');
  const digits = ((match[2] || '') + (match[3] || '')).replace(/^0+/, '');
  if (!digits) return '0';
  const trimmed = digits.replace(/0+$/, '');
  const exponent = BigInt(match[4] || '0') - BigInt((match[3] || '').length) + BigInt(digits.length - trimmed.length);
  return `${match[1] === '-' ? '-' : ''}${trimmed}e${exponent}`;
}
/** Write a binary64 value as plain JSON without losing integer precision or zero sign. */
export function exactJsonNumberToken(value:number):string {
 if(!Number.isFinite(value))throw new UmfError('NUMBER','Non-finite number requires tagged encoding');
 if(Object.is(value,-0))return '-0';
 const shortest=String(value);
 if(Number.isInteger(value)&&!Number.isSafeInteger(value)){
  const exact=BigInt(value).toString();
  if(decimal(shortest)!==decimal(exact))return exact;
 }
 return shortest;
}

/** Binary64 identity token for canonical comparisons and digest preimages. */
export function canonicalNumberToken(value:number):string {
 if(Number.isFinite(value))return exactJsonNumberToken(value);
 if(!Number.isNaN(value))return String(value);
 const bits=new DataView(new ArrayBuffer(8));
 bits.setFloat64(0,value,false);
 return 'NaN:'+bits.getBigUint64(0,false).toString(16).padStart(16,'0');
}
/** Exact JSON-number admission for framed readers. */
export function assertExactJsonNumber(token:string):void {
 const value=Number(token);
 if(!Number.isFinite(value))throw new UmfError('NUMBER','Noninteroperable JSON number');
 // A nonzero mantissa underflowing to zero cannot preserve its meaning.
 if(value===0&&/[1-9]/.test(token.split(/[eE]/)[0]!))throw new UmfError('NUMBER','Parsing would change the decimal value');
 if(decimal(token)!==decimal(exactJsonNumberToken(value)))throw new UmfError('NUMBER','Parsing would change the decimal value');
}
