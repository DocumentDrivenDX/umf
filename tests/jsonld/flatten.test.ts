// SPDX-License-Identifier: MIT OR Apache-2.0
import semanticTypeReferenceSchema from '../../spec/core/semantic-type-reference.schema.json';
import {test,expect} from 'bun:test';
import {createHash} from 'node:crypto';
import Ajv2020 from 'ajv/dist/2020';
import core from '../../spec/core/schema.json';
import schema from '../../spec/extensions/jsonld/flatten-schema.json';
import {equalFlattenedJsonLdText} from '../../scripts/jsonld-compare';
import {importJsonLdDocument,exportJsonLdDocument,proposeJsonLdFlatten,proposeJsonLdNodeEdit,readDocument,writeDocument} from '../../src/index-node-v4';

const validate=new Ajv2020({strict:false,validateFormats:false}).addSchema(semanticTypeReferenceSchema).addSchema(core).compile(schema);
const formats=['json','yaml'] as const;

function roundTrip(document:Parameters<typeof exportJsonLdDocument>[0],format:typeof formats[number]) {
 return exportJsonLdDocument(readDocument(writeDocument(document,format),format));
}

async function checkExports(
 id:string,
 candidate:Parameters<typeof exportJsonLdDocument>[0],
 exports:{format:typeof formats[number];path:string}[],
) {
 const live=exportJsonLdDocument(candidate);
 expect(exports.map(e=>e.format)).toEqual([...formats]);
 for(const {format,path} of exports){
  expect(roundTrip(candidate,format)).toBe(live);
  expect(equalFlattenedJsonLdText(live,await Bun.file(path).text()),id+' '+format).toBe(true);
 }
 return live;
}

test('US-026-AC8: full pinned flatten corpus, archives, report schema and PyLD evidence',async()=>{
 const manifest=await Bun.file('native/jsonld/sources/flatten-manifest.jsonld').json();
 const sources=await Bun.file('native/jsonld/sources/manifest.json').json();
 const cases=(await Bun.file('fixtures/jsonld/flatten/results.json').json()).cases;
 const oracle=(await Bun.file('fixtures/jsonld/flatten/oracle-results.json').json()).results;
 expect(cases).toHaveLength(58);
 expect(cases.map((c:any)=>c.id)).toEqual(manifest.sequence.map((c:any)=>c['@id'].slice(1)));
 let candidates=0;
 for(const c of cases){
  const raw=await Bun.file(c.path).text();
  expect(createHash('sha256').update(raw).digest('hex')).toBe(sources.files.find((s:any)=>s.path===c.path).sha256);
  const d=importJsonLdDocument(raw,c.inputs),r=await proposeJsonLdFlatten(d,c.flattenOptions);
  expect(validate(r)).toBe(true);
  expect(r.source).toEqual(d);
  expect(r.status).toBe(c.positive?'candidate':'blocked');
  expect(r.resourcesUsed).toEqual(c.resourcesUsed);
  expect(r.diagnostics).toEqual(c.diagnostics);
  for(const format of formats)expect(roundTrip(r.source,format)).toBe(raw);
  if(!r.candidate)continue;

  candidates++;
  const live=await checkExports(c.id,r.candidate,c.exports);
  expect(c.expectedPath).toBeDefined();
  expect(equalFlattenedJsonLdText(live,await Bun.file(c.expectedPath).text()),c.id+' official').toBe(true);
  const native=oracle.find((o:any)=>o.id===c.id);
  if(c.id==='t0026')expect(native.native).toBe('rejected');
  else{
   expect(native.native).toBe('accepted');
   expect(native.exports.map((e:any)=>e.format)).toEqual([...formats]);
   for(const {format, nativeEqual, officialEqual} of native.exports){
    expect(nativeEqual,c.id+' '+format+' PyLD').toBe(!['t0014','t0038'].includes(c.id));
    expect(officialEqual,c.id+' '+format+' W3C evidence').toBe(true);
   }
  }
 }
 expect(candidates).toBe(57);
},120000);

test('US-026-AC8: precision, lists, graph merging, remote compaction, duplicates and copied edits',async()=>{
 const cases=await Bun.file('native/jsonld/examples/flatten-cases.json').json();
 const saved=(await Bun.file('fixtures/jsonld/flatten/authored/results.json').json()).results;
 const oracle=(await Bun.file('fixtures/jsonld/flatten/authored/oracle-results.json').json()).results;
 expect(cases).toHaveLength(14);
 expect(saved).toHaveLength(14);
 expect(oracle).toHaveLength(14);
 for(const c of cases){
  const inputs={id:c.id,baseIRI:'https://example.org/source',...c.inputs};
  const options={lossPolicy:'report',...c.options};
  const d=importJsonLdDocument(c.source,inputs),r=await proposeJsonLdFlatten(d,options);
  const e=saved.find((s:any)=>s.id===c.id),n=oracle.find((s:any)=>s.id===c.id);
  expect(validate(r)).toBe(true);
  expect(r.source).toEqual(d);
  expect(r.status).toBe(c.blocked?'blocked':'candidate');
  expect(r.diagnostics,c.id).toEqual(e.diagnostics);
  expect(r.resourcesUsed).toEqual(e.resourcesUsed);
  for(const format of formats)expect(roundTrip(r.source,format)).toBe(c.source);
  if(c.blocked){
   expect(r.candidate).toBeUndefined();
   expect(n.native).toBe(c.id==='loss-reject'?'accepted':'rejected');
   continue;
  }
  const live=await checkExports(c.id,r.candidate!,e.exports);
  expect(equalFlattenedJsonLdText(live,c.expected),c.id).toBe(true);
  if(c.id==='precise-duplicates')expect(live).not.toMatch(/9007199254740993\.0|333333333\.333333290|10e399|10e-401/);
  if(c.id==='signed-zero')expect(live).not.toContain('-0.0');
  expect(n.native).toBe('accepted');
  expect(n.expectedEqual).toBe(!['signed-zero','direction-distinction'].includes(c.id));
  if(c.edit){
   const edited=await proposeJsonLdFlatten(proposeJsonLdNodeEdit(d,c.edit.pointer,c.edit.text).document,options);
   const liveEdit=await checkExports(c.id,edited.candidate!,e.edits);
   expect(equalFlattenedJsonLdText(liveEdit,c.editedExpected)).toBe(true);
   expect(n.editedEqual).toBe(true);
  }
  expect(exportJsonLdDocument(d)).toBe(c.source);
 }
});

test('US-026-AC8: explicit options, null context, unknown preservation and isolated contexts',async()=>{
 const d=importJsonLdDocument('{"urn:p":"x"}',{id:'guard',baseIRI:'https://example.org/'});await expect(proposeJsonLdFlatten(d,{} as any)).rejects.toThrow('lossPolicy must be');await expect(proposeJsonLdFlatten(d,{lossPolicy:'report',compactArrays:1} as any)).rejects.toThrow();await expect(proposeJsonLdFlatten(d,{lossPolicy:'report',context:'{'})).rejects.toThrow();
 const a=await proposeJsonLdFlatten(d,{lossPolicy:'report'}),b=await proposeJsonLdFlatten(d,{lossPolicy:'report',context:'null'});expect(exportJsonLdDocument(a.candidate!)).toBe(exportJsonLdDocument(b.candidate!));expect(validate(b)).toBe(true);
 const unknown=structuredClone(d);(unknown.modules[0]!.elements[0]!.extensions['umf.jsonld'] as any).future={semantic:'kept'};const r=await proposeJsonLdFlatten(unknown,{lossPolicy:'report'});expect(r.status).toBe('blocked');expect(r.source).toEqual(unknown);expect(r.candidate).toBeUndefined();
 for(const term of ['first','second']){const input=importJsonLdDocument('{"urn:p":"x"}',{id:'isolation',baseIRI:'https://example.org/',contexts:[{url:'https://example.org/context',text:JSON.stringify({'@context':{[term]:'urn:p'}})}]}),r=await proposeJsonLdFlatten(input,{lossPolicy:'reject',context:'"https://example.org/context"'});expect(r.status).toBe('candidate');expect(r.resourcesUsed).toEqual(['https://example.org/context']);expect(exportJsonLdDocument(r.candidate!)).toContain('"'+term+'":"x"');}
});

test('US-026-AC8: ID-only losses and retained declarations',async()=>{
 const inputs={id:'id-only',baseIRI:'https://example.org/'};
 for(const source of [
  '{"@id":"urn:lonely"}',
  '{"@context":{"g":"@graph","id":"@id"},"g":[{"id":"urn:lonely"}]}',
  '{"@included":{"@id":"urn:lonely"}}',
 ]) {
  const d=importJsonLdDocument(source,inputs);
  for(const lossPolicy of ['report','reject'] as const){
   const r=await proposeJsonLdFlatten(d,{lossPolicy});
   expect(validate(r)).toBe(true);
   expect(r.source).toEqual(d);
   expect(exportJsonLdDocument(r.source)).toBe(source);
   expect(r.diagnostics.filter(d=>d.code==='JSONLD_EVENT').map(d=>d.message)).toEqual([
    expect.stringContaining('ID-only node `urn:lonely`'),
   ]);
   if(lossPolicy==='report'){
    expect(r.status).toBe('candidate');
    expect(exportJsonLdDocument(r.candidate!)).toBe('[]\n');
   }else{
    expect(r.status).toBe('blocked');
    expect(r.candidate).toBeUndefined();
   }
  }
 }
 for(const [source,expected] of [
  ['{"@id":"urn:s","urn:p":{"@id":"urn:ref"}}','[{"@id":"urn:s","urn:p":[{"@id":"urn:ref"}]}]'],
  ['{"@included":[{"@id":"urn:s"},{"@id":"urn:s","urn:p":"value"}]}','[{"@id":"urn:s","urn:p":[{"@value":"value"}]}]'],
  ['{"@id":"urn:g","@graph":[{"@id":"urn:s","@type":"urn:Class"}]}','[{"@id":"urn:g","@graph":[{"@id":"urn:s","@type":["urn:Class"]}]}]'],
 ] as const){
  const r=await proposeJsonLdFlatten(importJsonLdDocument(source,inputs),{lossPolicy:'reject'});
  expect(r.status).toBe('candidate');
  expect(equalFlattenedJsonLdText(exportJsonLdDocument(r.candidate!),expected)).toBe(true);
 }
 const typed=await proposeJsonLdFlatten(importJsonLdDocument(
  '[{"@id":"urn:s","@type":["urn:T","_:b"]},{"@id":"urn:s","@type":["urn:U","urn:T","_:b"]},{"@id":"urn:g","@graph":[{"@id":"urn:s","@type":"urn:V"},{"@id":"urn:s","@type":"urn:W"}]}]',
  inputs,
 ),{lossPolicy:'reject'});
 expect(typed.status).toBe('candidate');
 expect(equalFlattenedJsonLdText(exportJsonLdDocument(typed.candidate!),
  '[{"@id":"urn:s","@type":["urn:T","urn:U","_:b0"]},{"@id":"urn:g","@graph":[{"@id":"urn:s","@type":["urn:V","urn:W"]}]}]',
 )).toBe(true);
 const compacted=await proposeJsonLdFlatten(importJsonLdDocument('{"urn:p":"x"}',inputs),{
  lossPolicy:'reject',context:'{"g":"@graph","p":"urn:p"}',
 });
 expect(JSON.parse(exportJsonLdDocument(compacted.candidate!)).g).toEqual([{'@id':'_:b0',p:'x'}]);
});

test('Flatten comparison keeps ordered aliases, opaque literals and blank identities',()=>{
 const compare=equalFlattenedJsonLdText;
 const context={T:{'@id':'urn:T','@context':{p:{'@id':'urn:p','@container':'@list'},data:{'@id':'urn:data','@type':'@json'}}}};
 const scoped=(p:number[],data:number[])=>JSON.stringify({'@context':context,'@graph':[{'@id':'urn:s','@type':'T',p,data:{nested:data}}]});
 expect(compare(scoped([1,2],[3,4]),scoped([2,1],[3,4]))).toBe(false);
 expect(compare(scoped([1,2],[3,4]),scoped([1,2],[4,3]))).toBe(false);
 expect(compare('{"@context":{"p":{"@id":"urn:p","@container":"@list"}},"p":[1,2]}','{"@context":{"p":{"@id":"urn:p","@container":"@list"}},"p":[2,1]}')).toBe(false);
 expect(compare('{"@context":{"p":{"@id":"urn:p","@type":"@json"}},"p":{"a":[1,2],"@language":"EN"}}','{"@context":{"p":{"@id":"urn:p","@type":"@json"}},"p":{"@language":"en","a":[1,2]}}')).toBe(false);
 expect(compare('[{"@id":"_:a","_:a":[{"@id":"_:b"},{"@value":"_:literal"}]},{"@id":"_:b","@type":["_:a"]}]','[{"@id":"_:y","@type":["_:x"]},{"@id":"_:x","_:x":[{"@value":"_:literal"},{"@id":"_:y"}]}]')).toBe(true);
 expect(compare('[{"@id":"_:a","_:a":[{"@id":"_:b"}]}]','[{"@id":"_:x","_:y":[{"@id":"_:y"}]}]')).toBe(false);
});
