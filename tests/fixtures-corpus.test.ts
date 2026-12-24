// SPDX-License-Identifier: MIT OR Apache-2.0
// The WebAssembly interface's generic fixture loop: every operation case under fixtures/, through the shared dispatch.
import {expect,test} from 'bun:test';
import {readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';
// @ts-expect-error The loader helper is plain ESM and deliberately has no declaration surface.
import {loadDefaultWasmModule} from '../bindings/core/wasm/loader-node.js';
// @ts-expect-error The wire module's declaration file exposes only the decode side; the request encoder is typed below.
import {encodeRequestWire as encodeWire,fromWire} from '../bindings/core/wasm/src/wire.js';

const encodeRequestWire=encodeWire as (request:object)=>string;
const root=join(import.meta.dir,'..','fixtures');
const wasm=await loadDefaultWasmModule();
await wasm.default();
const call=(request:object):string=>wasm.executeRequestWire(encodeRequestWire(request),'cooperative',()=>{throw new Error('no host callbacks');});
const verdict=(testCase:any,observed:string)=>{
 const envelope=JSON.parse(call({op:'fixtures/compare',case:testCase,observed}));
 if(envelope.status!=='ok')throw new Error(`comparison refused: ${JSON.stringify(envelope)}`);
 return fromWire(JSON.parse(envelope.wire)) as {pass:boolean;differences:unknown[]};
};

test('every operation case passes',()=>{
 const files=(readdirSync(root,{recursive:true}) as string[]).filter(name=>name.endsWith('.cases.json')).sort();
 const failures:string[]=[];
 let ran=0;
 for(const file of files){
 const document=JSON.parse(readFileSync(join(root,file),'utf8'));
 for(let testCase of document.cases){
  if(testCase.kind!=='operation')continue;
  if(document.resources&&!testCase.resources)testCase={...testCase,resources:document.resources};
  const resources=Object.fromEntries(Object.entries(testCase.resources??{}).map(([name,path])=>[name,JSON.parse(readFileSync(join(root,'..',path as string),'utf8'))]));
  ran++;
  const report=verdict(testCase,call({op:testCase.operation,...testCase.input,...(testCase.resources?{resources}:{})}));
  if(!report.pass)failures.push(`${file}#${testCase.id}: ${JSON.stringify(report.differences)}`);
 }
 }
 expect(ran).toBeGreaterThan(0);
 expect(failures).toEqual([]);
});
