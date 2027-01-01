// SPDX-License-Identifier: MIT OR Apache-2.0
// The TypeScript interface to umf-app: the Node engine and the WebAssembly wrapper run the app fixtures through one operations module.
import {expect,test} from 'bun:test';
import {readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';
// @ts-expect-error The package entry is plain ESM; its typings are exercised by the declaration check.
import * as node from '../bindings/core/node/index.js';
// @ts-expect-error The wrapper is plain ESM; its typings are exercised by the declaration check.
import * as wasm from '../bindings/core/wasm/index.js';
import {createRequire} from 'node:module';

const addon=createRequire(import.meta.url)('../bindings/core/node/umf_core_node.node');
const root=join(import.meta.dir,'..','fixtures','app');
const cases=(readdirSync(root,{recursive:true}) as string[]).filter(name=>name.endsWith('.cases.json')).sort()
 .flatMap(file=>JSON.parse(readFileSync(join(root,file),'utf8')).cases.filter((c:any)=>c.kind==='operation').map((c:any)=>({name:`${file}#${c.id}`,...c})));
const engines:Record<string,any>={node:node.createAppEngine(),wasm:wasm.createAppEngine(addon)};

for(const [label,engine] of Object.entries(engines)){
 test(`${label}: the engine offers every app operation`,()=>{
  expect(Object.keys(engine).sort()).toEqual(['bind','checks','derive','evaluate','interpret','lower','preview','samples','validate']);
 });
 test(`${label}: every app fixture case returns what it expects`,()=>{
  expect(cases.length).toBeGreaterThan(0);
  const failures:string[]=[];
  for(const c of cases){
   const observed=engine[c.operation.replace('app/','')](c.input);
   const expected=c.expect.result!==undefined?c.expect.result:c.expect.diagnostics.map((d:any)=>`${d.code}@${d.path}`);
   const actual=c.expect.result!==undefined?observed:observed.diagnostics.map((d:any)=>`${d.code}@${d.path}`);
   if(!Bun.deepEquals(actual,expected,true))failures.push(c.name);
  }
  expect(failures).toEqual([]);
 });
 test(`${label}: a request that is not an object is refused`,()=>{
  expect(()=>engine.evaluate([])).toThrow(TypeError);
 });
}
