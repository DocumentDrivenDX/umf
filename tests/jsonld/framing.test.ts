// SPDX-License-Identifier: MIT OR Apache-2.0
import semanticTypeReferenceSchema from '../../spec/core/semantic-type-reference.schema.json';
import {test,expect} from 'bun:test';
import {parseNativeJson} from '../../src/model/native-json';
import {createHash} from 'node:crypto';
import Ajv2020 from 'ajv/dist/2020';
import jsonld from 'jsonld';
import core from '../../spec/core/schema.json';
import schema from '../../spec/extensions/jsonld/framing-schema.json';
import {equalCompactJsonLdText} from '../../scripts/jsonld-compare';
import {importJsonLdDocument,exportJsonLdDocument,proposeJsonLdFraming,proposeJsonLdNodeEdit,readDocument,writeDocument} from '../../src/index-node-v4';
const validate=new Ajv2020({strict:false,validateFormats:false}).addSchema(semanticTypeReferenceSchema).addSchema(core).compile(schema);
// Recorded diagnostics and exports came from the previous processor. No contract promises message
// prose or export layout, so diagnostics compare by code and exports by exact JSON equality.
const codes=(diagnostics:any[])=>diagnostics.map(({code,path,severity})=>({code,path,severity}));
const sameExport=async(document:any,path:string)=>expect(equalCompactJsonLdText(exportJsonLdDocument(document),await Bun.file(path).text())).toBe(true);
test('US-026-AC10/11: complete pinned frame corpus, archives and native discrepancies',async()=>{
 const sources=await Bun.file('native/jsonld/framing-sources/manifest.json').json(),cases=(await Bun.file('fixtures/jsonld/framing/results.json').json()).cases,oracle=(await Bun.file('fixtures/jsonld/framing/oracle-results.json').json()).results;
 expect(sources.commit).toBe('3bf782ba9a40dd1b143435abe386d38df64f2b47');expect(sources.files).toHaveLength(271);for(const file of sources.files)expect(createHash('sha256').update(await Bun.file(file.path).bytes()).digest('hex')).toBe(file.sha256);
 expect(cases).toHaveLength(92);expect(oracle).toHaveLength(92);expect(cases.map((c:any)=>c.id)).toEqual(sources.cases.map((c:any)=>c['@id'].slice(1)));let candidates=0;
 for(const c of cases){const raw=await Bun.file(c.path).text();expect(createHash('sha256').update(raw).digest('hex')).toBe(sources.files.find((s:any)=>s.path===c.path).sha256);const d=importJsonLdDocument(raw,c.inputs),r=await proposeJsonLdFraming(d,c.options);expect(validate(r)).toBe(true);expect(r.source).toEqual(d);expect(r.frame).toEqual(parseNativeJson(c.options.frame));expect(r.status).toBe(c.positive&&!['t0010','tg005','tg008'].includes(c.id)?'candidate':'blocked');expect(r.resourcesUsed).toEqual(c.resourcesUsed);expect(codes(r.diagnostics)).toEqual(codes(c.diagnostics));
 if(r.candidate){candidates++;expect(equalCompactJsonLdText(exportJsonLdDocument(r.candidate),await Bun.file(c.expectedPath).text())).toBe(true);}
 for(const format of ['json','yaml'] as const){expect(exportJsonLdDocument(readDocument(writeDocument(r.source,format),format))).toBe(raw);if(r.candidate)await sameExport(readDocument(writeDocument(r.candidate,format),format),c.exports.find((e:any)=>e.format===format).path);}}
 expect(candidates).toBe(86);expect(oracle.filter((o:any)=>(o.native==='accepted')!==(o.umf==='candidate')).map((o:any)=>o.id)).toEqual(['t0069','tg005','tg008']);expect(oracle.filter((o:any)=>o.exports?.some((e:any)=>!e.nativeEqual)).map((o:any)=>o.id)).toEqual([]);
},120000);
test('US-026-AC10/11: exact values, views, edits, invalid unmatched frames and opaque controls',async()=>{
 const cases=await Bun.file('native/jsonld/examples/framing-cases.json').json(),saved=(await Bun.file('fixtures/jsonld/framing/authored/results.json').json()).results,oracle=(await Bun.file('fixtures/jsonld/framing/authored/oracle-results.json').json()).results;expect(cases).toHaveLength(26);expect(saved).toHaveLength(26);expect(oracle).toHaveLength(26);
 for(const c of cases){const inputs={id:c.id,baseIRI:'https://example.org/source',...c.inputs},options={lossPolicy:'report',...c.options},d=importJsonLdDocument(c.source,inputs),r=await proposeJsonLdFraming(d,options),e=saved.find((s:any)=>s.id===c.id),n=oracle.find((s:any)=>s.id===c.id);expect(validate(r)).toBe(true);expect(r.source).toEqual(d);expect(r.frame).toEqual(parseNativeJson(c.options.frame));expect(r.complete).toBe(false);expect(r.status).toBe(c.blocked?'blocked':'candidate');expect(codes(r.diagnostics)).toEqual(codes(e.diagnostics));expect(r.resourcesUsed).toEqual(e.resourcesUsed);
 for(const format of ['json','yaml'] as const)expect(exportJsonLdDocument(readDocument(writeDocument(r.source,format),format))).toBe(c.source);
 if(c.blocked){expect(r.candidate).toBeUndefined();expect(n.native).toBe(c.expectedNative??(c.id==='loss-reject'?'accepted':'rejected'));continue;}
 expect(equalCompactJsonLdText(exportJsonLdDocument(r.candidate!),c.expected)).toBe(true);expect(n.native).toBe(c.id==='opaque-pattern-control'?'rejected':'accepted');if(n.native==='accepted')expect(n.expectedEqual).toBe(c.id!=='default-graph');else expect(n.error).toContain('invalid @type in frame');expect(r.diagnostics.some(d=>d.code==='JSONLD_FRAMING')).toBe(true);
 for(const out of e.exports)await sameExport(readDocument(writeDocument(r.candidate!,out.format),out.format),out.path);
 if(c.edit){const edited=await proposeJsonLdFraming(proposeJsonLdNodeEdit(d,c.edit.pointer,c.edit.text).document,options);expect(equalCompactJsonLdText(exportJsonLdDocument(edited.candidate!),c.editedExpected)).toBe(true);expect(n.editedEqual).toBe(true);for(const out of e.edits)await sameExport(readDocument(writeDocument(edited.candidate!,out.format),out.format),out.path);}expect(exportJsonLdDocument(d)).toBe(c.source);
 }
});
test('US-026-AC10: framing option validation, unknown representation and context isolation',async()=>{
 const d=importJsonLdDocument('{"urn:p":"x"}',{id:'guard',baseIRI:'https://example.org/'});for(const options of [{lossPolicy:'report'},{frame:'{}'},{frame:'{}',lossPolicy:'report',explicit:null},{frame:'{}',lossPolicy:'report',embed:'@link'},{frame:'{}',lossPolicy:'report',frameDefault:1}])await expect(proposeJsonLdFraming(d,options as any)).rejects.toThrow();
 for(const embed of [true,false]){const r=await proposeJsonLdFraming(d,{frame:'{}',lossPolicy:'report',embed});expect(r.status).toBe('candidate');expect(r.framingOptions.embed).toBe(embed?'@once':'@never');}
 const unknown=structuredClone(d);(unknown.modules[0]!.elements[0]!.extensions['umf.jsonld'] as any).future={semantic:'kept'};const r=await proposeJsonLdFraming(unknown,{lossPolicy:'report',frame:'{}'});expect(r.status).toBe('blocked');expect(r.source).toEqual(unknown);expect(r.candidate).toBeUndefined();
 for(const term of ['first','second']){const input=importJsonLdDocument('{"urn:p":"x"}',{id:'isolation',baseIRI:'https://example.org/',contexts:[{url:'https://example.org/context',text:JSON.stringify({'@context':{[term]:'urn:p'}})}]}),r=await proposeJsonLdFraming(input,{lossPolicy:'reject',frame:'{"@context":"https://example.org/context"}'});expect(r.status).toBe('candidate');expect(r.resourcesUsed).toEqual(['https://example.org/context']);expect(exportJsonLdDocument(r.candidate!)).toContain('"'+term+'":"x"');}
});
test('US-026-AC10: untrusted reference chains and repeated embedding stop at a limit',async()=>{
 const framing=(count:number,properties:string[],embed:'@once'|'@always')=>proposeJsonLdFraming(importJsonLdDocument(JSON.stringify(Array.from({length:count},(_,i)=>({'@id':'urn:n'+i,...Object.fromEntries(properties.map(p=>[p,{'@id':'urn:n'+(i+1)}]))}))),{id:'bounds',baseIRI:'https://example.org/'}),{frame:'{"@id":"urn:n0"}',lossPolicy:'report',embed});
 await expect(framing(500,['urn:p'],'@once')).rejects.toThrow('depth limit');
 await expect(framing(30,['urn:p','urn:q'],'@always')).rejects.toThrow('work limit');
},120000);

const framed=async(source:unknown,frame:unknown,options:any={})=>{const r=await proposeJsonLdFraming(importJsonLdDocument(JSON.stringify(source),{id:'review',baseIRI:'https://example.org/'}),{frame:JSON.stringify(frame),lossPolicy:'report',...options});return {report:r,output:r.candidate?JSON.parse(exportJsonLdDocument(r.candidate)):undefined};};
const matchesReference=async(source:object,frame:object,compactArrays:boolean)=>{
 const expected=await jsonld().frame(structuredClone(source),structuredClone(frame),{base:'https://example.org/',compactArrays});
 const {output}=await framed(source,frame,{compactArrays});
 expect(output).toEqual(expected);
 return output;
};
test('US-026-AC10: node patterns match recursively',async()=>{
 const source=[{'@id':'urn:a','urn:knows':{'@id':'urn:c'}},{'@id':'urn:b','urn:knows':{'@id':'urn:d'}},{'@id':'urn:c','urn:name':'C'},{'@id':'urn:d','urn:other':'D'},{'@id':'urn:e','urn:knows':'literal'}];
 const {output}=await framed(source,{'urn:knows':{'urn:name':{}}});
 expect(output['@id']).toBe('urn:a');expect(output['@graph']).toBeUndefined();
});
test('US-026-AC10: null defaults never rewrite literal data',async()=>{
 const markers=['tag:umf.invalid,2026:null','tag:umf.invalid,2026:null-a','tag:umf.invalid,2026:null-b','@null','_:umf-null-a-0','_:umf-null-b-0'];
 const json={'@type':'@json','@value':{list:markers,'@id':markers[1]}};
 const {output}=await framed({'@id':'urn:s','urn:p':markers,'urn:j':json,'urn:r':{'@id':markers[1]}},{'@id':'urn:s','urn:q':{}});
 expect(output['urn:p']).toEqual(markers);expect(output['urn:j']).toEqual(json);expect(output['urn:r']).toEqual({'@id':markers[1]});expect(output['urn:q']).toBeNull();
});
test('US-026-AC10: absent ID containers use null defaults',async()=>{
 const context={id:'@id',missing:{'@id':'urn:missing','@container':'@id'},present:{'@id':'urn:present','@container':'@id'},coerced:{'@id':'urn:coerced','@type':'@id'}};
 const source={'@context':context,id:'urn:s',present:{'tag:umf.invalid,2026:null-a':{'urn:name':'kept'}}};
 const frame={'@context':context,id:'urn:s',missing:{},coerced:{}};
 const {output}=await framed(source,frame);
 expect(output).toEqual({...source,'urn:missing':null,coerced:null});
 const expandedArrays=await framed(source,frame,{compactArrays:false});
 expect(expandedArrays.output['@graph'][0]['urn:missing']).toEqual([]);
});
test('US-026-AC10: absent index and type containers keep bare null defaults on the full IRI',async()=>{
 const context={idx:{'@id':'urn:p','@container':'@index'},typ:{'@id':'urn:q','@container':'@type'}};
 const source={'@context':context,'@id':'urn:s','urn:other':'o'};
 const frame={'@context':context,'@id':'urn:s','urn:p':{},'urn:q':{}};
 const {output}=await framed(source,frame);
 expect(output).toEqual({'@context':context,'@id':'urn:s','urn:other':'o','urn:p':null,'urn:q':null});
 const expandedArrays=await framed(source,frame,{compactArrays:false});
 expect(expandedArrays.output['@graph'][0]).toEqual({'@id':'urn:s','urn:other':['o'],'urn:p':[],'urn:q':[]});
});
test('US-026-AC10: marker-like @none entries survive alongside an index default',async()=>{
 const context={
  missing:{'@id':'urn:missing','@container':'@index'},
  indexed:{'@id':'urn:indexed','@container':'@index'},
  raw:{'@id':'urn:raw','@type':'@json'},
 };
 const marker={'@none':'_:umf-null-a-0'};
 const payload={scalar:marker,array:{'@none':['_:umf-null-a-0']}};
 const source={'@context':context,'@id':'urn:s',indexed:marker,raw:payload};
 const frame={'@context':context,'@id':'urn:s',missing:{}};
 for(const compactArrays of [true,false]) await matchesReference(source,frame,compactArrays);
});
test('US-026-AC10: index and type defaults use property and type scoped contexts',async()=>{
 const context={
  types:{'@id':'@type','@container':'@set'},
  child:{'@id':'urn:child','@context':{none:'@none',indexed:{'@id':'urn:indexed','@container':'@index'}}},
  Kind:{'@id':'urn:Kind','@context':{typed:{'@id':'urn:typed','@container':'@type'}}},
 };
 const source={'@id':'urn:s','urn:child':{'@id':'urn:c','@type':'urn:Kind'}};
 const frame={'@context':context,'@id':'urn:s',child:{'@type':'Kind',indexed:{},typed:{}}};
 for(const compactArrays of [true,false]) await matchesReference(source,frame,compactArrays);
});
test('US-026-AC10: an index-set mapping does not force an absent property into an array',async()=>{
 const context={indexed:{'@id':'urn:indexed','@container':['@index','@set']}};
 const source={'@id':'urn:s','urn:label':'kept'};
 const frame={'@context':context,'@id':'urn:s',indexed:{}};
 const scalar=await matchesReference(source,frame,true);
 expect(scalar['urn:indexed']).toBeNull();
 await matchesReference(source,frame,false);
});
test('US-026-AC10: null defaults retain containers defined on fallback keys',async()=>{
 const context={
  'urn:indexed':{'@id':'urn:indexed','@container':'@index'},
  'urn:typed':{'@id':'urn:typed','@container':'@type'},
  'urn:indexSet':{'@id':'urn:indexSet','@container':['@index','@set']},
  'urn:graphIndex':{'@id':'urn:graphIndex','@container':['@graph','@index']},
  'urn:list':{'@id':'urn:list','@container':'@list'},
 };
 const source={'@id':'urn:s','urn:label':'kept'};
 const frame={'@context':context,'@id':'urn:s','urn:indexed':{},'urn:typed':{},'urn:indexSet':{},'urn:graphIndex':{},'urn:list':{}};
 for(const compactArrays of [true,false]){
  const output=await matchesReference(source,frame,compactArrays);
  const node=compactArrays?output:output['@graph'][0];
  expect(node['urn:indexed']).toEqual({'@none':compactArrays?null:[]});
  expect(node['urn:typed']).toEqual({'@none':compactArrays?null:[]});
  expect(node['urn:indexSet']).toEqual({'@none':[]});
  expect(node['urn:graphIndex']).toEqual({'@none':compactArrays?null:[]});
  expect(node['urn:list']).toEqual([]);
 }
});
test('US-026-AC10: null defaults respect vocab, prefixes, and competing coercions',async()=>{
 const context={
  '@vocab':'https://example.org/vocab#',
  ex:{'@id':'https://example.org/terms#','@prefix':true},
  indexed:{'@id':'https://example.org/vocab#missing','@container':'@index'},
  typed:{'@id':'https://example.org/terms#missing','@container':'@type'},
  map:{'@id':'urn:coerced','@container':'@index'},
  v:{'@id':'urn:coerced','@type':'@vocab'},
  idAlias:{'@id':'urn:coerced','@type':'@id'},
 };
 const source={'@id':'urn:s','urn:label':'kept'};
 const frame={'@context':context,'@id':'urn:s',indexed:{},typed:{},map:{}};
 const output=await matchesReference(source,frame,true);
 expect(output).toMatchObject({missing:null,'ex:missing':null,idAlias:null});
 await matchesReference(source,frame,false);
});
test('US-026-AC10: scoped ID containers preserve adjacent coerced default aliases',async()=>{
 const context={top:{'@id':'urn:missing','@type':'@id'},child:{'@id':'urn:child','@context':{
  top:null,
  missing:{'@id':'urn:missing','@container':'@id'},
  coerced:{'@id':'urn:coerced','@type':'@id'},
 }}};
 const child={'@id':'urn:c','urn:p':'kept'};
 const source={'@id':'urn:s','urn:child':child};
 const frame={'@context':context,'@id':'urn:s',top:{},child:{'@id':'urn:c',missing:{},coerced:{}}};
 const {output}=await framed(source,frame);
 expect(output).toEqual({'@context':context,'@id':'urn:s',top:null,child:{...child,'urn:missing':null,coerced:null}});
});
test('US-026-AC10: scoped keyword aliases preserve neighboring values and null defaults',async()=>{
 const context={child:{'@id':'urn:child','@context':{
  '@language':'en',v:'@value',i:'@id',q:{'@id':'urn:q','@container':'@id'},
 }}};
 const source={'@id':'urn:s','urn:child':{'@id':'urn:c','urn:p':{'@value':'kept','@language':'en'}}};
 const frame={'@context':context,'@id':'urn:s',child:{i:'urn:c',q:{},'urn:r':{}}};
 const {output}=await framed(source,frame);
 expect(output).toEqual({'@context':context,'@id':'urn:s',child:{i:'urn:c','urn:p':'kept','urn:q':null,'urn:r':null}});
 const arrays=await framed(source,frame,{compactArrays:false});
 expect(arrays.output['@graph'][0].child).toEqual([{i:'urn:c','urn:p':['kept'],'urn:q':[],'urn:r':[]}]);
});
test('US-026-AC10: exact exponent normalization for deduplication and matching',async()=>{
 const distinct=['1e999999999999999999999','1e-999999999999999999999','10e9223372036854775807','1e9223372036854775807'];
 const equivalents=['10E+0999999999999999999998','0.1e-999999999999999999998','1e9223372036854775808'];
 const source='{"@id":"urn:s","urn:p":['+[...distinct,...equivalents].join(',')+']}';
 const d=importJsonLdDocument(source,{id:'numbers',baseIRI:'https://example.org/'});
 const run=async(frame:string)=>exportJsonLdDocument((await proposeJsonLdFraming(d,{frame,lossPolicy:'report'})).candidate!).trimEnd();
 expect(await run('{"@id":"urn:s"}')).toBe('{"@id":"urn:s","urn:p":['+distinct.join(',')+']}');
 expect(await run('{"urn:p":{"@value":1e9223372036854775808}}')).toBe('{"@id":"urn:s","urn:p":10e9223372036854775807}');
});
test('US-026-AC10: default copies and matching scans are bounded',async()=>{
 const nodes=Array.from({length:100},(_,i)=>({'@id':'urn:n'+i,'urn:p':'v'}));
 await expect(framed(nodes,{'urn:p':{},'urn:q':{'@default':'x'.repeat(1_000_000)}})).rejects.toThrow('work limit');
 const types=(prefix:string,count:number)=>Array.from({length:count},(_,i)=>'urn:'+prefix+i);
 await expect(framed({'@id':'urn:s','@type':types('a',3000)},{'@type':types('b',3000)})).rejects.toThrow('work limit');
},120000);
test('US-026-AC10: frame context warnings obey lossPolicy',async()=>{
 const source={'@id':'urn:s','urn:p':'v'},frame={'@context':{ignored:'@notAKeyword'},'@id':'urn:s'};
 const reported=await framed(source,frame);expect(reported.report.status).toBe('candidate');expect(reported.report.diagnostics.map(d=>d.code)).toContain('JSONLD_EVENT');
 const rejected=await framed(source,frame,{lossPolicy:'reject'});expect(rejected.report.status).toBe('blocked');expect(rejected.report.candidate).toBeUndefined();
 const aliased=await framed(source,{'@context':{e:'@embed'},'@id':'urn:s',e:'@always'},{lossPolicy:'reject'});expect(aliased.report.status).toBe('candidate');
});
test('US-026-AC10: @once embeds a nested target once and leaves its back-reference',async()=>{
 const target={'@id':'urn:t','urn:name':'T','urn:back':{'@id':'urn:s'}};
 const source=[{'@id':'urn:s','urn:first':{'@id':'urn:t'},'urn:second':{'@id':'urn:t'}},target];
 const {output}=await framed(source,{'@id':'urn:s'},{embed:'@once'});
 expect(output).toEqual({'@id':'urn:s','urn:first':target,'urn:second':{'@id':'urn:t'}});
});
