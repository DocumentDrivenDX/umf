// SPDX-License-Identifier: MIT OR Apache-2.0
/** Copy only the public renderer's declared runtime assets. Native implementation
 * and version selection remain owned by the released umf.visual package. */
import {copyFile,mkdir} from 'node:fs/promises';
import {dirname,join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
export const visualRuntimeFiles=['lini_wasm.js','lini_wasm_bg.wasm','runtime-manifest.json','LICENSE','licenses/manifest.json','licenses/google-sans.txt','licenses/google-sans-code.txt','licenses/phosphor.txt'] as const;
export function visualRuntimeAsset(name:typeof visualRuntimeFiles[number]){
 return fileURLToPath(import.meta.resolve('@documentdrivendx/umf-visual/renderers/lini/assets/'+name));
}
export async function copyVisualRuntime(destination:string){
 await mkdir(destination,{recursive:true});
 for(const name of visualRuntimeFiles){const target=join(destination,name);await mkdir(dirname(target),{recursive:true});await copyFile(visualRuntimeAsset(name),target);}
}
export async function visualPackageIdentity(){
 const entry=fileURLToPath(import.meta.resolve('@documentdrivendx/umf-visual/renderers/lini'));
 let directory=dirname(entry);
 while(directory!==dirname(directory)){
  const file=Bun.file(join(directory,'package.json'));
  if(await file.exists()){
   const metadata=await file.json();
   if(metadata.name!=='@documentdrivendx/umf-visual')throw Error('Unexpected visual renderer package identity');
   return {name:metadata.name as string,version:metadata.version as string,entrySha256:new Bun.CryptoHasher('sha256').update(await Bun.file(entry).bytes()).digest('hex')};
  }
  directory=dirname(directory);
 }
 throw Error('Missing public visual package metadata');
}
const repository=resolve(import.meta.dir,'..');
export const coreWasmPackage=join(repository,'bindings/core/wasm/pkg');
export const coreWasmFiles=['umf_core_wasm.js','umf_core_wasm_bg.wasm'] as const;
/** The released renderer imports the core by its public package name. A browser
 * bundle built in this checkout binds that name to this checkout's browser core and
 * loads the generated WASM glue from beside the bundle, so a page and its worker
 * share one core and one engine file. The host must serve `coreWasmFiles` there. */
export const workspaceCorePlugin={name:'workspace-core',setup(build:any){
 const facade=join(repository,'src/index-browser-v4.ts'),loader=join(repository,'bindings/core/wasm/loader.js');
 build.onResolve({filter:/^@umf\/core$/},()=>({path:facade}));
 build.onResolve({filter:/umf_core_wasm\.js$/},(args:any)=>{
  if((args.importer===facade&&args.path==='../bindings/core/wasm/pkg/umf_core_wasm.js')||(args.importer===loader&&args.path==='./pkg/umf_core_wasm.js'))return {path:'./umf_core_wasm.js',external:true};
 });
}};
