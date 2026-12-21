// SPDX-License-Identifier: MIT OR Apache-2.0
import {parseNativeJson,type NativeJson} from '../src/model/native-json';
function decimal(s:string){const [mantissa,e='0']=s.toLowerCase().split('e'),negative=mantissa!.startsWith('-'),[whole,fraction='']=mantissa!.replace('-','').split('.');let digits=(whole!+fraction).replace(/^0+/,''),exponent=BigInt(e)-BigInt(fraction.length);while(digits.endsWith('0')){digits=digits.slice(0,-1);exponent++;}return digits?[negative,digits,exponent.toString()]:[negative,'0','0'];}
function canonical(n:NativeJson,key='',literal=false):unknown {
 if(n.kind==='number')return ['number',decimal(n.value)];if(n.kind==='null')return ['null'];if(n.kind==='boolean')return ['boolean',n.value];if(n.kind==='string')return ['string',!literal&&key==='@language'?n.value.toLowerCase():n.value];
 if(n.kind==='array'){const values=n.items.map(v=>canonical(v,'',literal));return ['array',literal||key==='@list'?values:values.sort((a,b)=>JSON.stringify(a).localeCompare(JSON.stringify(b)))];}
 return ['object',Object.keys(n.members).sort().map(k=>[k,canonical(n.members[k]!,k,literal||(k==='@value'&&n.members['@type']?.kind==='string'&&n.members['@type'].value==='@json'))])];
}
/** JSON-LD unordered arrays, ordered lists/JSON literals, exact decimal values and scoped language equality. */
export function equalJsonLdText(a:string,b:string){return JSON.stringify(canonical(parseNativeJson(a)))===JSON.stringify(canonical(parseNativeJson(b)));}

/** Strict compact JSON comparison: aliases cannot hide ordered lists or opaque JSON arrays. */
export function equalCompactJsonLdText(a:string,b:string){return JSON.stringify(canonical(parseNativeJson(a),'',true))===JSON.stringify(canonical(parseNativeJson(b),'',true));}

type Shape =
 | {kind:'atom'|'blank'; value:string}
 | {kind:'ordered'|'unordered'; items:Shape[]};

function atom(value:unknown):Shape {
 return {kind:'atom',value:JSON.stringify(value)};
}

function expandedShape(node:NativeJson,key=''):Shape {
 if(node.kind==='string'&&(key==='@id'||key==='@type')&&node.value.startsWith('_:')){
  return {kind:'blank',value:node.value};
 }
 if(node.kind==='array')return {
  kind:key==='@list'?'ordered':'unordered',
  items:node.items.map(item=>expandedShape(item,key==='@type'?key:'')),
 };
 if(node.kind!=='object')return atom(canonical(node,key));
 const type=node.members['@type'];
 return {kind:'unordered',items:Object.entries(node.members).map(([term,value])=>{
  const name:Shape=term.startsWith('_:')?{kind:'blank',value:term}:atom(term);
  const literal=term==='@context'||(term==='@value'&&type?.kind==='string'&&type.value==='@json');
  return {kind:'ordered',items:[name,literal?atom(canonical(value,'',true)):expandedShape(value,term)]};
 })};
}

type BlankMap = Map<string,string>;

function* matchShape(a:Shape,b:Shape,blanks:BlankMap):Generator<BlankMap> {
 if(a.kind==='atom'){
  if(b.kind==='atom'&&a.value===b.value)yield blanks;
 }else if(a.kind==='blank'){
  if(b.kind!=='blank')return;
  if(blanks.has(a.value)){
   if(blanks.get(a.value)===b.value)yield blanks;
  }else if(![...blanks.values()].includes(b.value)){
   yield new Map(blanks).set(a.value,b.value);
  }
 }else if((b.kind==='ordered'||b.kind==='unordered')&&a.kind===b.kind&&a.items.length===b.items.length){
  yield* matchItems(a.items,b.items,a.kind==='ordered',blanks);
 }
}

function* matchItems(a:Shape[],b:Shape[],ordered:boolean,blanks:BlankMap):Generator<BlankMap> {
 if(a.length===0){
  yield blanks;
  return;
 }
 for(let i=0;i<(ordered?1:b.length);i++){
  for(const mapping of matchShape(a[0]!,b[i]!,blanks)){
   yield* matchItems(a.slice(1),[...b.slice(0,i),...b.slice(i+1)],ordered,mapping);
  }
 }
}

/** Preserve every array position in compact output. Expanded output permits a blank-node bijection. */
export function equalFlattenedJsonLdText(a:string,b:string):boolean {
 const left=parseNativeJson(a),right=parseNativeJson(b);
 if(left.kind!=='array'||right.kind!=='array')return equalCompactJsonLdText(a,b);
 return !matchShape(expandedShape(left),expandedShape(right),new Map()).next().done;
}
