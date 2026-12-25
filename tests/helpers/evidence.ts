// SPDX-License-Identifier: MIT OR Apache-2.0
/** Fail when the tracked evidence at `path` differs from `produced`; rewrite it only when UMF_UPDATE_EVIDENCE is set. */
export async function checkEvidence(path:string,produced:string|Uint8Array):Promise<void>{
 if(process.env.UMF_UPDATE_EVIDENCE){await Bun.write(path,produced);return;}
 if(!Buffer.from(await Bun.file(path).bytes()).equals(Buffer.from(produced)))throw new Error(path+' is stale; regenerate with UMF_UPDATE_EVIDENCE=1 bun test '+Bun.main);
}
