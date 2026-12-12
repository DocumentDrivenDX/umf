// SPDX-License-Identifier: MIT OR Apache-2.0
import {afterAll,expect,test} from 'bun:test';
import {mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {selectRuntime} from '../bindings/core/node/package-runtime.js';
import {nodeEntrySource,writeNodeEntry} from '../scripts/sdk-node-entry';

const directories:string[]=[];
afterAll(()=>Promise.all(directories.map(directory=>rm(directory,{recursive:true,force:true}))));

/** A dist with stand-in engines, so the routing is tested without building Rust. */
async function stubDist(native=`export class UmfError extends Error{};export const engine=()=>'native';export const createPostgresqlSqlEngine=()=>'sql';export const exportProtobufDescriptorSet=()=>Buffer.from([1,255]);export const writeDescriptorSet=exportProtobufDescriptorSet;`){
 const dist=await mkdtemp(join(tmpdir(),'umf-node-entry-'));directories.push(dist);
 await writeFile(join(dist,'package.json'),'{"type":"module"}');
 await writeFile(join(dist,'umf_core_wasm_bg.wasm'),'stub-bytes');
 await writeFile(join(dist,'umf_core_wasm.js'),`export let ready;export default async({module_or_path})=>{ready=new TextDecoder().decode(module_or_path);};`);
 await writeFile(join(dist,'umf-browser.js'),`import {ready} from './umf_core_wasm.js';export class UmfError extends Error{constructor(code,message){super(message);this.code=code;}};export const engine=()=>'wasm:'+ready;export const exportProtobufDescriptorSet=()=>new Uint8Array([1,255]);export const writeDescriptorSet=exportProtobufDescriptorSet;`);
 await writeFile(join(dist,'umf-node-native.js'),native);
 await writeNodeEntry(dist);
 return dist;
}
async function load(host:'node'|'bun',dist:string,env:Record<string,string>={},before=''){
 const code=`${before};const api=await import(${JSON.stringify(pathToFileURL(join(dist,'umf-node.js')).href)});let sql;try{sql=api.createPostgresqlSqlEngine();}catch(error){sql={code:error.code,message:error.message,umf:error instanceof api.UmfError};}console.log(JSON.stringify({engine:api.engine(),sql,bytes:api.exportProtobufDescriptorSet().toString('hex'),names:Object.keys(api).sort()}));`;
 const file=join(dist,'probe.mjs');await writeFile(file,code);
 const child=Bun.spawn([host==='bun'?process.execPath:'node',file],{stdout:'pipe',stderr:'pipe',env:{...process.env,UMF_INTERNAL_FORCE_WASM:'',...env}});
 const [stdout,stderr,status]=await Promise.all([new Response(child.stdout).text(),new Response(child.stderr).text(),child.exited]);
 return {status,stderr,value:status===0?JSON.parse(stdout):undefined};
}
const platform=(name:string,arch:string)=>`Object.defineProperty(process,'platform',{value:${JSON.stringify(name)}});Object.defineProperty(process,'arch',{value:${JSON.stringify(arch)}})`;
const intel='Intel Macs are not supported by UMF; on an Apple silicon Mac, use the arm64 build of Node or Bun.';

test('Windows uses WASM, native platforms use the addon and Intel Macs are refused',()=>{
 expect(selectRuntime('win32','x64',{})).toBe('wasm');
 expect(selectRuntime('win32','arm64',{})).toBe('wasm');
 for(const [name,arch] of [['linux','x64'],['linux','arm64'],['darwin','arm64']] as const){
  expect(selectRuntime(name,arch,{})).toBe('native');
  expect(selectRuntime(name,arch,{UMF_INTERNAL_FORCE_WASM:'1'})).toBe('wasm');
 }
 for(const env of [{},{UMF_INTERNAL_FORCE_WASM:'1'}])expect(()=>selectRuntime('darwin','x64',env)).toThrow(intel);
});

test('the build refuses engines whose public names differ beyond the declared refusals',()=>{
 expect(()=>nodeEntrySource(['a','sql'],['a'],['sql'])).not.toThrow();
 expect(()=>nodeEntrySource(['a','b','sql'],['a'],['sql'])).toThrow('missing from WASM=[b]');
 expect(()=>nodeEntrySource(['a','sql'],['a','b'],['sql'])).toThrow('unexpected in WASM=[b]');
 expect(()=>nodeEntrySource(['a','sql'],['a','sql'],['sql'])).toThrow('unexpected in WASM=[sql]');
 expect(()=>nodeEntrySource(['a'],['a'],['sql'])).toThrow('refused but not public=[sql]');
});

for(const host of ['node','bun'] as const){
 test(`${host}: Windows and the forced route load WASM from disk and refuse native SQL`,async()=>{
  const dist=await stubDist();
  for(const result of [await load(host,dist,{},platform('win32','x64')),await load(host,dist,{UMF_INTERNAL_FORCE_WASM:'1'})]){
   expect(result.stderr).toBe('');
   expect(result.value).toEqual({engine:'wasm:stub-bytes',bytes:'01ff',names:['UmfError','createPostgresqlSqlEngine','engine','exportProtobufDescriptorSet','writeDescriptorSet'],sql:{code:'WASM_CAPABILITY_UNAVAILABLE',umf:true,
    message:"createPostgresqlSqlEngine is not available in UMF's WASM build, which is what UMF uses on Windows; run it on Linux or an Apple silicon Mac."}});
  }
 });
 test(`${host}: native platforms load the addon and a broken addon is not replaced by WASM`,async()=>{
  expect((await load(host,await stubDist(),{},platform('linux','x64'))).value).toMatchObject({engine:'native',sql:'sql'});
  const broken=await load(host,await stubDist(`export class UmfError extends Error{};export const engine=0,createPostgresqlSqlEngine=0,exportProtobufDescriptorSet=0,writeDescriptorSet=0;throw new Error('addon is broken');`),{},platform('darwin','arm64'));
  expect(broken.status).not.toBe(0);expect(broken.stderr).toContain('addon is broken');
 });
 test(`${host}: an Intel Mac stops with one sentence`,async()=>{
  const result=await load(host,await stubDist(),{},platform('darwin','x64'));
  expect(result.status).not.toBe(0);expect(result.stderr).toContain(intel);
 });
}
