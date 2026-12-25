// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {copyJson,withCatalogResourceProfile,LIMITS} from '../src/model/json';
import {inspectExtensionKinds as inspectThroughRegistry} from '../src/model/extension-kinds';
import {readJsonValue} from '../src/model/serialization';
import {copyJson as nativeCopyJson,inspectExtensionKinds,readDocument,validateDocument,writeDocument,writeJsonValue} from '../src/index-node-v4';
import conformance from '../fixtures/metamodel/catalog-scope-conformance.json';
const catalogDocument=({records,fieldsPerRecord,members,fieldProperties}:{records:number;fieldsPerRecord:number;members:boolean;fieldProperties:object}):any=>({
 umf:'0.10.0',id:'catalog',vocabularies:{},modules:[{id:'m',namespace:'m',elements:Array.from({length:records},(_,record)=>{
  const ids=Array.from({length:fieldsPerRecord},(_,field)=>`r${record}f${field}`);
  return [{id:`r${record}`,kind:'record',extensions:{},...(members&&{members:ids.map(element=>({module:'m',element}))})},
   ...ids.map(id=>({...fieldProperties,id,kind:'field',extensions:{}}))];
 }).flat()}],
});
test('catalog opt-in retains the ordinary profile and restores it on success and failure',()=>{
 const data=Array.from({length:100_001},()=>null);const text=JSON.stringify(data);
 expect(()=>copyJson(data)).toThrow(/structural limit/);
 expect(withCatalogResourceProfile(()=>copyJson(data))).toEqual(data);
 expect(withCatalogResourceProfile(()=>readJsonValue(text,'json'))).toEqual(data);
 expect(()=>copyJson(data)).toThrow(/structural limit/);
 expect(()=>withCatalogResourceProfile(()=>{throw Error('abort')})).toThrow('abort');
 expect(()=>copyJson(data)).toThrow(/structural limit/);
 expect(LIMITS.maxValues).toBe(100_000);
});
test('catalog profile remains finite and preserves original parser refusal semantics',()=>{
 expect(()=>withCatalogResourceProfile(()=>copyJson(Array.from({length:1_000_000},()=>null)))).toThrow(/structural limit/);
 for(const text of ['{"a":1,"a":2}','{"a":9007199254740993}','{"a":0.10000000000000001}'])
  expect(()=>withCatalogResourceProfile(()=>readJsonValue(text,'json'))).toThrow();
 expect(()=>withCatalogResourceProfile(()=>readJsonValue('a: &x [1]\nb: *x','yaml'))).toThrow();
 expect(()=>withCatalogResourceProfile(()=>readJsonValue('['.repeat(130)+'0'+']'.repeat(130),'json'))).toThrow();
 expect(()=>withCatalogResourceProfile(()=>readJsonValue(' '.repeat(4_000_001),'json'))).toThrow();
});

test('catalog framed JSON retains escaped-key, numeric and opaque metadata semantics',()=>{
 const valid=['null','true','1.25','1e2','{"__proto__":{"future":[true,null,"é"]}}','["x\\\"y",{},[]]'];
 for(const text of valid)expect(withCatalogResourceProfile(()=>readJsonValue(text,'json'))).toEqual(readJsonValue(text,'json'));
 for(const text of ['{"a":0,"\\u0061":1}','[1,]','{"a":}','01','1e999','1e-999','9007199254740993','0.10000000000000001'])
  expect(()=>withCatalogResourceProfile(()=>readJsonValue(text,'json'))).toThrow();
 expect(withCatalogResourceProfile(()=>readJsonValue('-0','json'))).toBe(-0);
 expect(withCatalogResourceProfile(()=>readJsonValue('9007199254740992','json'))).toBe(2**53);
 const deep='['.repeat(100)+'0'+']'.repeat(100);expect(withCatalogResourceProfile(()=>readJsonValue(deep,'json'))).toEqual(readJsonValue(deep,'json'));
});
test('catalog opt-in reaches the public native copy and write utilities',()=>{
 const data=Array.from({length:100_001},()=>null);
 expect(()=>nativeCopyJson(data)).toThrow(/limit/);
 expect(withCatalogResourceProfile(()=>nativeCopyJson(data))).toEqual(data);
 expect(()=>nativeCopyJson(data)).toThrow(/limit/);
 expect(()=>writeJsonValue(data,'json')).toThrow(/limit/);
 const written=withCatalogResourceProfile(()=>writeJsonValue(data,'json'));
 expect(typeof written).toBe('string');
 expect(JSON.parse(written)).toEqual(data);
});
for(const item of conformance.cases)test('catalog scope conformance: '+item.id,()=>{
 const document=catalogDocument(item),validate=()=>validateDocument(document);
 const run=()=>item.catalogScope?withCatalogResourceProfile(validate):validate();
 if(item.refusal===null)expect(run()).toMatchObject({valid:true,complete:true});
 else expect(run).toThrow(expect.objectContaining({code:'LIMIT',message:item.refusal}));
},120_000);
test('catalog opt-in reaches public document reading, writing and extension-kind inspection',()=>{
 const document:any={umf:'0.10.0',id:'catalog',vocabularies:{},modules:[],future:Array(100_001).fill(null)},text=JSON.stringify(document);
 expect(()=>readDocument(text,'json')).toThrow(expect.objectContaining({code:'LIMIT'}));
 expect(()=>writeDocument(document,'json')).toThrow(expect.objectContaining({code:'LIMIT'}));
 for(const inspect of [inspectExtensionKinds,inspectThroughRegistry]){
  expect(()=>inspect(document)).toThrow(expect.objectContaining({code:'LIMIT'}));
  expect(withCatalogResourceProfile(()=>inspect(document)).entries).toEqual([]);
 }
 withCatalogResourceProfile(()=>{
  expect(readDocument(text,'json')).toEqual(document);
  expect(JSON.parse(writeDocument(document,'json'))).toEqual(document);
 });
},30_000);
