// SPDX-License-Identifier: MIT OR Apache-2.0
/** The trusted renderer runs off the UI thread. Only data crosses this boundary;
 * its fixed-schema validation and native runtime do not execute in the page. */
const worker=globalThis as unknown as {onmessage:(event:MessageEvent)=>void;postMessage:(value:unknown)=>void};
// The core starts its WebAssembly engine while the renderer module loads. The message handler
// is installed first, so a request posted during that start waits for it and is not dropped.
const renderer=import('@documentdrivendx/umf-visual/renderers/lini');
renderer.catch(()=>{});
worker.onmessage=async event=>{
 const {id,document,runtimeBaseUrl}=event.data;
 if(!Number.isSafeInteger(id)||typeof runtimeBaseUrl!=='string')return;
 try{worker.postMessage({id,result:await (await renderer).renderLiniPresentation(document,{runtimeBaseUrl})});}
 catch(error){worker.postMessage({id,error:error instanceof Error?error.message:String(error)});}
};
