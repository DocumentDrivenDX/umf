// SPDX-License-Identifier: MIT OR Apache-2.0
import {resolve,join} from 'node:path';
import {mkdir,cp,rm,copyFile,stat,readFile} from 'node:fs/promises';
import {collectWasmCargoInputHashes, provenanceBytes, releaseManifestBytes} from '../../../../scripts/rust-migration/r7/schema-browser-provenance';
import {copyVisualRuntime,visualRuntimeAsset,workspaceCorePlugin} from '../../../../scripts/visual-runtime-assets';
const source=import.meta.dir,site=resolve(source,'../microsite/dist'),repo=resolve(source,'../../../..');
const output=resolve(process.argv[2]??join(repo,'dist/schema-browser'));
const wasmBindgenPackage=process.env.UMF_SCHEMA_BROWSER_WASM_OUTPUT;
if(!wasmBindgenPackage)throw Error('Run `bun run build:schema-browser`; the source-bound Rust/WASM producer is required');
for(const filename of ['umf_core_wasm.js','umf_core_wasm_bg.wasm']){const input=join(wasmBindgenPackage,filename);let present=false;try{present=(await stat(input)).isFile();}catch{}if(!present)throw Error(`Schema-browser build is missing generated WASM input ${input}`);}
const wasmBytes=await readFile(join(wasmBindgenPackage,'umf_core_wasm_bg.wasm'));
if(wasmBytes.length<8||wasmBytes[0]!==0||wasmBytes[1]!==97||wasmBytes[2]!==115||wasmBytes[3]!==109||wasmBytes[4]!==1||wasmBytes[5]!==0||wasmBytes[6]!==0||wasmBytes[7]!==0)throw Error('Schema-browser build received an invalid WebAssembly module');
await rm(output,{recursive:true,force:true});await mkdir(join(output,'assets'),{recursive:true});
for(const filename of ['umf_core_wasm.js','umf_core_wasm_bg.wasm']){const input=join(wasmBindgenPackage,filename);await copyFile(input,join(output,filename));await copyFile(input,join(output,'assets',filename));}
await copyVisualRuntime(join(output,'assets/lini'));
await copyVisualRuntime(join(output,'lini'));
const visualWorker=await Bun.build({entrypoints:[join(source,'visual-worker.ts')],target:'browser',format:'esm',plugins:[workspaceCorePlugin],minify:true,metafile:true});
if(!visualWorker.success)throw Error(visualWorker.logs.join('\n'));
for(const base of [output,join(output,'assets')])await Bun.write(join(base,'visual-worker.js'),await visualWorker.outputs[0]!.text());
for(const name of ['package.json','README.md','LICENSE.md','LICENSE-MIT','LICENSE-APACHE','NOTICE','catalog.schema.json','HOST_CONTRACT.md','CHANGELOG.md'])await cp(join(source,name),join(output,name));
await cp(join(source,'examples'),join(output,'examples'),{recursive:true});
await cp(join(source,'explorer.css'),join(output,'assets/explorer.css'));await cp(join(source,'components.css'),join(output,'assets/components.css'));
const {staticValidators}=await import('./static-validators');const validators=join(output,'fixed-validators.js');await staticValidators(validators);
const plugin={name:'fixed-browser-profile',setup(build:any){
 build.onResolve({filter:/umf_core_wasm\.js$/},(args:any)=>{
  const loader=args.importer===join(repo,'bindings/core/wasm/loader.js')&&args.path==='./pkg/umf_core_wasm.js';
  const facade=args.importer===join(repo,'src/index-browser-v4.ts')&&args.path==='../bindings/core/wasm/pkg/umf_core_wasm.js';
  if(loader||facade)return {path:'./umf_core_wasm.js',external:true};
 });
 build.onLoad({filter:/schema-browser\/components\.ts$/},async(args:any)=>({contents:(await Bun.file(args.path).text())+`\nimport {createDocumentComparisonEngine} from ${JSON.stringify(join(repo,'bindings/core/wasm/index.js'))};\nconst rustComparisonWasm = await import(new URL('./umf_core_wasm.js', import.meta.url).href);\nif(typeof rustComparisonWasm.default!=='function')throw new Error('RUST_WASM_INITIALIZER_MISSING');\nawait rustComparisonWasm.default();\nconfigureDocumentComparisonEngine(createDocumentComparisonEngine(rustComparisonWasm,{snapshot:copyJson}));\n`,loader:'ts'}));
 build.onLoad({filter:/src\/validation\/schema\.ts$/},async()=>({contents:await Bun.file(validators).text(),loader:'js'}));
 build.onLoad({filter:/src\/model\/native-json\.ts$/},async()=>{let text=await Bun.file(join(repo,'src/model/native-json.ts')).text();text=text.replace(/import \{[^\n]+\} from 'yaml';/,"let parseDocument:any,isMap:any,isSeq:any,isScalar:any;export function configureYaml(y:any){({parseDocument,isMap,isSeq,isScalar}=y);}");const start=text.indexOf('export function parseNativeJson('),end=text.indexOf('export function renderTree(');text=text.slice(0,start)+"export {exactJson as parseNativeJson} from "+JSON.stringify(join(source,'exact-json.ts'))+";\n"+text.slice(end);return {contents:text,loader:'ts'};});
 build.onLoad({filter:/src\/model\/serialization\.ts$/},async()=>{let text=await Bun.file(join(repo,'src/model/serialization.ts')).text();text=text.replace(/import \{[^\n]+\} from 'yaml';/,"let parseDocument:any,isMap:any,isSeq:any,isScalar:any,isAlias:any,stringify:any;export function configureYaml(y:any){({parseDocument,isMap,isSeq,isScalar,isAlias,stringify}=y);}");text="import {exactJsonValue} from "+JSON.stringify(join(source,'exact-json.ts'))+";\n"+text;text=text.replace("if (format === 'json') {", "if (format === 'json') { return exactJsonValue(text);");return {contents:text,loader:'ts'};});
}};
const renderer=await Bun.build({entrypoints:[resolve(source,'../microsite/explorer.ts')],target:'browser',format:'esm',splitting:true,plugins:[plugin],minify:{whitespace:true,syntax:true,identifiers:false},metafile:true,outdir:join(output,'assets')});
if(!renderer.success)throw Error(renderer.logs.map(log=>String(log).slice(0,500)).join('\n'));
const {thirdPartyNotices}=await import('./notices');
const bundleInputs=[...new Set([renderer,visualWorker].flatMap(result=>Object.keys((typeof result.metafile==='string'?JSON.parse(result.metafile):result.metafile as any).inputs)))];
await Bun.write(join(output,'THIRD_PARTY_NOTICES.md'),await thirdPartyNotices(repo,bundleInputs)+'\n## Lini native runtime and bundled font/icon notices\n\n'+(await Promise.all((['LICENSE','licenses/google-sans.txt','licenses/google-sans-code.txt','licenses/phosphor.txt'] as const).map(async name=>'\n### '+name+'\n\n'+await Bun.file(visualRuntimeAsset(name)).text()))).join('\n'));
// Offline consumers do not need Google Fonts, a site logo, or public datasets.
const style=await Bun.file(join(source,'style.css')).text();
await Bun.write(join(output,'assets/style.css'),style);
const build=await Bun.build({entrypoints:[join(source,'index.ts')],target:'browser',format:'esm',outdir:output,minify:{whitespace:true,syntax:true,identifiers:false},plugins:[plugin]});
if(!build.success)throw Error(build.logs.join('\n'));
const types=Bun.spawn(['bun',join(repo,'node_modules/typescript/bin/tsc'),join(source,'index.ts'),'--ignoreConfig','--declaration','--emitDeclarationOnly','--skipLibCheck','--strict','--target','ES2022','--module','ESNext','--moduleResolution','Bundler','--outDir',join(output,'types')],{stdout:'inherit',stderr:'inherit'});
if(await types.exited)throw Error('Browser API declaration build failed.');
for(const name of ['index.d.ts','types.d.ts','components.d.ts','visual-model.d.ts','record-map.d.ts','lini-svg.d.ts','visual-client.d.ts'])await cp(join(output,'types/docs/helix/05-deploy/schema-browser',name),join(output,'types',name));for(const name of ['index.d.ts','types.d.ts','components.d.ts','visual-model.d.ts','record-map.d.ts','lini-svg.d.ts','visual-client.d.ts']){const path=join(output,'types',name);await Bun.write(path,(await Bun.file(path).text()).replace(/(from ['"])(\.\/[^'"]+)(['"])/g,'$1$2.js$3'));}await rm(join(output,'types/docs'),{recursive:true,force:true});await rm(join(output,'types/src'),{recursive:true,force:true});
const {shell}=await import('./shell');
await Bun.write(join(output,'assets/index.html'),`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>UMF schema browser</title><link rel="stylesheet" href="style.css"><link rel="stylesheet" href="explorer.css"></head><body>${shell}<script type="module" src="explorer.js"></script></body></html>`);
await Bun.write(join(output,'assets/schema-catalog.json'),JSON.stringify({version:1,entries:[]})+'\n');
await rm(validators);
const manifest:Record<string,string>={};for await(const file of new Bun.Glob('**/*').scan({cwd:join(output,'assets'),onlyFiles:true}))manifest[file]=new Bun.CryptoHasher('sha256').update(await Bun.file(join(output,'assets',file)).bytes()).digest('hex');await Bun.write(join(output,'asset-manifest.json'),JSON.stringify({version:1,assets:Object.fromEntries(Object.entries(manifest).sort())},null,2)+'\n');
const inputs:Record<string,string>={};for(const file of bundleInputs.sort()){const f=resolve(repo,file);if(await Bun.file(f).exists())inputs[f.startsWith(output)?'generated/'+f.slice(output.length+1):file]=new Bun.CryptoHasher('sha256').update(await Bun.file(f).bytes()).digest('hex');}for(const pattern of ['docs/helix/05-deploy/schema-browser/*','docs/helix/05-deploy/schema-browser/examples/**/*','spec/core/*.json','spec/extensions/**/*.json'])for await(const file of new Bun.Glob(pattern).scan({cwd:repo,onlyFiles:true})){inputs[file]=new Bun.CryptoHasher('sha256').update(await Bun.file(join(repo,file)).bytes()).digest('hex');}for(const file of ['docs/helix/05-deploy/microsite/demo.ts','scripts/check-core-authority.ts','scripts/build-schema-browser.ts','scripts/rust-migration/r7/schema-browser-provenance.ts','scripts/visual-runtime-assets.ts','.cargo/config.toml','Cargo.toml','Cargo.lock','bindings/core/wasm/Cargo.toml','crates/umf-core/Cargo.toml','crates/umf-core-wire/Cargo.toml'])inputs[file]=new Bun.CryptoHasher('sha256').update(await Bun.file(join(repo,file)).bytes()).digest('hex');Object.assign(inputs,await collectWasmCargoInputHashes(repo));const revision=Bun.spawnSync(['git','rev-parse','HEAD'],{cwd:repo}).stdout.toString().trim();const provenance={version:1,packageVersion:(await Bun.file(join(source,'package.json')).json()).version,revision,bun:Bun.version,lockfileSha256:new Bun.CryptoHasher('sha256').update(await Bun.file(join(repo,'bun.lock')).bytes()).digest('hex'),inputs:Object.fromEntries(Object.entries(inputs).sort()),assets:Object.fromEntries(Object.entries(manifest).sort())};await Bun.write(join(output,'provenance.json'),provenanceBytes(provenance));
const payload:Record<string,string>={};for await(const file of new Bun.Glob('**/*').scan({cwd:output,onlyFiles:true}))payload[file]=new Bun.CryptoHasher('sha256').update(await Bun.file(join(output,file)).bytes()).digest('hex');const releaseManifest=releaseManifestBytes(payload);await Bun.write(join(output,'release-manifest.json'),releaseManifest);await Bun.write(join(output,'SHA256SUMS'),Object.entries(payload).sort().map(([name,hash])=>hash+'  '+name).join('\n')+'\n');
console.log(`Reusable schema browser built at ${output}; no public catalog or source corpus bundled.`);
