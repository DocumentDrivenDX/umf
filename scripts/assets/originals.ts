// SPDX-License-Identifier: MIT OR Apache-2.0
/** Pack originals that are kept outside this repository (the court documents of the
 * legal packs). Each pack manifest and the pack asset lock keep the file's SHA-256,
 * size, rights and upstream address. Host tools and tests ask for the bytes here.
 * The answer is a file in the tree, then the verified cache, then, only when
 * UMF_PACK_ASSET_DOWNLOAD is `local-use` or `redistribute`, the pinned address.
 * Every returned path was checked against the lock. A file that cannot be obtained
 * is reported as absent and never replaced; a present file with other bytes is an
 * error. Explicit host tooling only; never imported by the library. */
import {cp,mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname,join,relative,resolve,sep} from 'node:path';
import {loadLock,resolveAsset,type Asset,type AssetLock} from './store';
import {packLockSha256} from './pack-lock-pin';

const repository=resolve(import.meta.dir,'../..');
const cache=()=>resolve(repository,process.env.UMF_PACK_ASSET_CACHE??'.cache/pack-assets');
function rights():'local-use'|'redistribute'|undefined{
 const value=process.env.UMF_PACK_ASSET_DOWNLOAD;
 if(value===undefined||value==='')return undefined;
 if(value!=='local-use'&&value!=='redistribute')throw Error('UMF_PACK_ASSET_DOWNLOAD must be local-use or redistribute');
 return value;
}
let lock:Promise<AssetLock>|undefined;
const locked=()=>lock??=loadLock(join(import.meta.dir,'domain-packs.lock.json'),packLockSha256);

/** The lock's record for one repository-relative path. */
export async function lockedOriginal(path:string):Promise<Asset>{
 const asset=(await locked()).assets.find(a=>a.path===path);
 if(!asset)throw Error('No pack asset lock entry for '+path);
 return asset;
}
/** A verified local path for the original, or undefined when it is not available here. */
export async function original(path:string):Promise<string|undefined>{
 const assets=await locked(),asset=await lockedOriginal(path);
 try{return await resolveAsset(assets,asset,{cache:cache(),sourceRoot:repository});}
 catch(error){if(!(error instanceof Error)||!error.message.startsWith('ASSET offline asset missing'))throw error;}
 const selected=rights();if(!selected)return undefined;
 try{return await resolveAsset(assets,asset,{cache:cache(),download:true,rights:selected});}
 catch(error){console.warn(`Original not obtained from its pinned address: ${path} (${error instanceof Error?error.message:String(error)})`);return undefined;}
}
/** Resolve several originals; `absent` lists those not available here. */
export async function originals(paths:string[]){
 const present=new Map<string,string>(),absent:string[]=[];
 for(const path of paths){const file=await original(path);if(file)present.set(path,file);else absent.push(path);}
 if(absent.length)console.warn(`${absent.length} of ${paths.length} pack originals are not available here: ${absent.join(', ')}. See docs/helix/04-build/guides/on-demand-assets.md.`);
 return {present,absent};
}
/** A pack directory with its redistributable originals in place, for a complete export.
 * When every one is already beside the manifest the directory itself is returned.
 * Otherwise the pack is copied to a temporary directory and the verified originals
 * are added there. An original that cannot be obtained refuses: a complete export
 * must not quietly leave a declared source out. */
export async function packWithOriginals(packFile:string):Promise<{packFile:string;dispose:()=>Promise<void>}>{
 const directory=dirname(resolve(packFile)),pack=await Bun.file(packFile).json();
 const local=relative(repository,directory).split(sep).join('/');
 const wanted:string[]=[];
 for(const source of Object.values(pack.sources??{}) as any[]){
  const reference=source?.reference;
  if(typeof reference!=='string'||reference.includes(':')||source.kind!=='external'||source.license?.redistribution!=='allowed')continue;
  if(!await Bun.file(join(directory,reference)).exists())wanted.push(reference);
 }
 if(!wanted.length)return {packFile,dispose:async()=>{}};
 if(local.startsWith('..'))throw Error('Pack originals are missing and the pack is outside this repository: '+wanted.join(', '));
 const found=await originals(wanted.map(reference=>local+'/'+reference));
 if(found.absent.length)throw Error('Pack originals are not available for a complete export: '+found.absent.join(', ')+'. Obtain them with scripts/domain-pack-assets.ts or set UMF_PACK_ASSET_DOWNLOAD (docs/helix/04-build/guides/on-demand-assets.md).');
 const temp=await mkdtemp(join(tmpdir(),'umf-pack-originals-')),whole=join(temp,'pack');
 await cp(directory,whole,{recursive:true});
 for(const [path,file] of found.present)await cp(file,join(whole,path.slice(local.length+1)));
 return {packFile:join(whole,'pack.json'),dispose:()=>rm(temp,{recursive:true,force:true})};
}
