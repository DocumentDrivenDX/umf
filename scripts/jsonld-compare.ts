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

type Context = Map<string, NativeJson>;
type Resources = Map<string, NativeJson>;
type Shape =
 | {kind:'atom'|'blank'; value:string}
 | {kind:'ordered'|'unordered'; items:Shape[]};

function atom(value:unknown):Shape {
 return {kind:'atom',value:JSON.stringify(value)};
}

function applyContext(context:Context, definition:NativeJson, resources:Resources):Context {
 if(definition.kind==='null')return new Map();
 if(definition.kind==='array')return definition.items.reduce((current,item)=>applyContext(current,item,resources),context);
 if(definition.kind==='string'){
  const remote=resources.get(definition.value);
  if(!remote)return context;
  const remaining=new Map(resources);
  remaining.delete(definition.value);
  return applyContext(context,remote,remaining);
 }
 return definition.kind==='object'?new Map([...context,...Object.entries(definition.members)]):context;
}

function termField(term:NativeJson|undefined,key:string):NativeJson|undefined {
 return term?.kind==='object'?term.members[key]:undefined;
}

function stringValue(value:NativeJson|undefined):string|undefined {
 return value?.kind==='string'?value.value:undefined;
}

function identifier(key:string,context:Context):string {
 const term=context.get(key);
 return stringValue(term)||stringValue(termField(term,'@id'))||key;
}

function flattenShape(node:NativeJson,context:Context,resources:Resources,key='',ordered=false,ids=false):Shape {
 if(node.kind==='string'){
  if(ids&&node.value.startsWith('_:'))return {kind:'blank',value:node.value};
  return atom(canonical(node,key));
 }
 if(node.kind==='array')return {kind:ordered?'ordered':'unordered',items:node.items.map(item=>flattenShape(item,context,resources,key,false,ids))};
 if(node.kind!=='object')return atom(canonical(node));
 const local=node.members['@context'];
 if(local)context=applyContext(context,local,resources);
 const entries=Object.entries(node.members);
 const type=entries.find(([term])=>identifier(term,context)==='@type')?.[1];
 const jsonValue=type?.kind==='string'&&identifier(type.value,context)==='@json';
 return {kind:'unordered',items:entries.map(([term,value])=>{
  const property=identifier(term,context);
  const definition=context.get(term);
  const coercion=stringValue(termField(definition,'@type'));
  const container=termField(definition,'@container');
  const list=stringValue(container)==='@list'||(container?.kind==='array'&&container.items.some(item=>stringValue(item)==='@list'));
  const scoped=termField(definition,'@context');
  const valueContext=scoped?applyContext(context,scoped,resources):context;
  const name:Shape=term.startsWith('_:')?{kind:'blank',value:term}:atom(term);
  const content=property==='@context'||(property==='@value'&&jsonValue)||coercion==='@json'
   ?atom(canonical(value,'',true))
   :flattenShape(value,valueContext,resources,property,property==='@list'||list,
     property==='@id'||property==='@type'||coercion==='@id'||coercion==='@vocab');
  return {kind:'ordered',items:[name,content]};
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

/** Flattening comparison with a single bijection across blank IDs, types and properties. */
export function equalFlattenedJsonLdText(a:string,b:string,contexts:readonly {url:string;text:string}[]=[]):boolean {
 const resources=new Map(contexts.map(({url,text})=>{
  const document=parseNativeJson(text);
  return [url,document.kind==='object'&&document.members['@context']||document] as const;
 }));
 const left=flattenShape(parseNativeJson(a),new Map(),resources);
 const right=flattenShape(parseNativeJson(b),new Map(),resources);
 return !matchShape(left,right,new Map()).next().done;
}
