// SPDX-License-Identifier: MIT OR Apache-2.0
/** Write the Node/Bun entry that picks the native addon or the WASM build (ADR-006, amendment of 2026-12-12). */
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import type {BunPlugin} from 'bun';
import {NATIVE_ONLY_OPERATIONS} from '../bindings/core/node/package-runtime.js';

/** The engines are separate files in dist; the selector must import them, not bundle them. */
const distEngines:BunPlugin={name:'dist-engines',setup(build){build.onResolve({filter:/^\.\/(?:umf-node-native|umf-browser|umf_core_wasm|loader-contract-validator(?:\.node)?)\.js$/},args=>({path:args.path,external:true}));}};
const exportsOf=(source:string)=>new Bun.Transpiler({loader:'js'}).scan(source).exports.sort();

/** One entry must serve both engines, so their public names may differ only by the operations WASM refuses. */
export function nodeEntrySource(native:readonly string[],wasm:readonly string[],nativeOnly:readonly string[]=NATIVE_ONLY_OPERATIONS):string{
 const missing=native.filter(name=>!wasm.includes(name)&&!nativeOnly.includes(name));
 const extra=wasm.filter(name=>!native.includes(name)||nativeOnly.includes(name));
 const stale=nativeOnly.filter(name=>!native.includes(name));
 if(missing.length||extra.length||stale.length)throw new Error(`SDK_NODE_ENTRY native and WASM public exports differ: missing from WASM=[${missing}] unexpected in WASM=[${extra}] refused but not public=[${stale}]`);
 return `import {loadPublicApi} from './package-runtime.js';\nexport const {\n${native.map(name=>` ${name},\n`).join('')}} = await loadPublicApi();\n`;
}

/** Bundle the selector into dist. Both Node entries, the package root and loader-contract, import it. */
export async function writePackageRuntime(dist:string,sourceRoot=process.cwd()):Promise<void>{
 const runtime=await Bun.build({entrypoints:[join(sourceRoot,'bindings/core/node/package-runtime.js')],outdir:dist,naming:'package-runtime.js',target:'node',format:'esm',plugins:[distEngines]});
 if(!runtime.success)throw new Error(runtime.logs.join('\n'));
}

/** Expects umf-node-native.js and umf-browser.js in dist; writes umf-node.js and package-runtime.js beside them. */
export async function writeNodeEntry(dist:string,sourceRoot=process.cwd()):Promise<void>{
 const [native,wasm]=await Promise.all(['umf-node-native.js','umf-browser.js'].map(async name=>exportsOf(await readFile(join(dist,name),'utf8'))));
 await writePackageRuntime(dist,sourceRoot);
 await writeFile(join(dist,'umf-node.js'),nodeEntrySource(native!,wasm!));
}
