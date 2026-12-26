// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {copyJson} from '../../src/model/json';
import {Registry} from '../../src/index-node-v4';
import type {ExtensionPackage} from '../../src/model/types';
import type {ExtensionKindRuntime,KindRegistration} from '../../src/registry/kind-runtime';

const packages=(await Promise.all(['delta-definition','semantic-types','tables','security','iceberg-table','lakeview'].map(name=>Bun.file(`spec/extensions/${name}/package.json`).json()))) as ExtensionPackage[];

function counted(runtime:ExtensionKindRuntime,incremental:boolean){
 const calls={listKinds:0,admitRegistration:0,admittedLengths:[] as number[]};
 const wrapped:ExtensionKindRuntime={
  ...runtime,
  listKinds:(registry)=>{calls.listKinds++;return runtime.listKinds(registry);},
  admitRegistration:incremental?(registry:KindRegistration[])=>{calls.admitRegistration++;calls.admittedLengths.push(registry.length);return runtime.admitRegistration!(registry);}:undefined,
 };
 return {calls,registry:new Registry(wrapped)};
}

function refusal(action:()=>unknown){
 try{action();return null;}catch(error){const e=error as {code?:string;message?:string;path?:string};return {code:e.code,message:e.message,path:e.path};}
}

test('registering N packages admits each once instead of rebuilding the registry N times',()=>{
 const {calls,registry}=counted(new Registry().kindRuntime,true);
 for(const manifest of packages)registry.register(manifest);
 expect(calls.listKinds).toBe(0);
 expect(calls.admitRegistration).toBe(packages.length);
 expect(calls.admittedLengths).toEqual(packages.map((_,index)=>index+1));
});

test('incremental admission refuses exactly as a full rebuild does',()=>{
 const conflicting=copyJson(packages[1]) as unknown as ExtensionPackage;
 (conflicting as {id:string}).id='umf.conflicting';
 (conflicting.schema as {type?:string}).type='string';
 const malformed=copyJson(packages[1]) as unknown as ExtensionPackage;
 (malformed as {id:string}).id='umf.malformed';
 delete (malformed as {scopes?:unknown}).scopes;
 for(const candidate of [conflicting,malformed,packages[0]!]){
  const runs=[true,false].map(incremental=>{
   const {calls,registry}=counted(new Registry().kindRuntime,incremental);
   for(const manifest of packages)registry.register(manifest);
   return {calls,outcome:refusal(()=>registry.register(candidate))};
  });
  const [incremental,full]=runs;
  expect(incremental!.calls.listKinds).toBe(0);
  expect(full!.calls.admitRegistration).toBe(0);
  expect(full!.calls.listKinds).toBe(incremental!.calls.admitRegistration);
  expect(full!.calls.listKinds).toBeGreaterThan(packages.length-1);
  const outcomes=runs.map(run=>run.outcome);
  expect(outcomes[0]).not.toBeNull();
  expect(outcomes[0]).toEqual(outcomes[1]!);
 }
},120000);
