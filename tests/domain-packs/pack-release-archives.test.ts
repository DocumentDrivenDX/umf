// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {originals} from '../../scripts/assets/originals';

const root='spec/domain-packs/legal-appellate';
const pdfPaths=Object.values((await Bun.file(root+'/pack.json').json()).sources as Record<string,any>).filter(s=>s.format==='pdf').map(s=>root+'/'+s.reference);
const courtOriginals=await originals(pdfPaths);
async function build(output:string,env:Record<string,string|undefined>){
 const child=Bun.spawn(['bun','scripts/build-domain-pack-releases.ts','--output',output],{stdout:'pipe',stderr:'pipe',env:{...process.env,...env}});
 const [,stderr]=await Promise.all([new Response(child.stdout).text(),new Response(child.stderr).text()]);
 return {code:await child.exited,stderr};
}

test('archive builder refuses when a court original is unavailable and names how to obtain it',async()=>{
 const dir=await mkdtemp(join(tmpdir(),'umf-pack-archives-'));
 try{
  // An empty cache and no download permission: the originals are not in the tree, so nothing can supply them.
  const result=await build(join(dir,'out'),{UMF_PACK_ASSET_CACHE:join(dir,'empty-cache'),UMF_PACK_ASSET_DOWNLOAD:undefined});
  expect(result.code).not.toBe(0);
  expect(result.stderr).toContain('Pack originals are not available for a complete export');
  expect(result.stderr).toContain(root+'/sources/castillo.pdf');
  expect(result.stderr).toContain('scripts/domain-pack-assets.ts');
  expect(result.stderr).toContain('UMF_PACK_ASSET_DOWNLOAD');
  expect(await Bun.file(join(dir,'out','release.json')).exists()).toBe(false);
 }finally{await rm(dir,{recursive:true,force:true});}
},120000);

test.skipIf(courtOriginals.absent.length>0)('archive builder packs the verified court originals',async()=>{
 const dir=await mkdtemp(join(tmpdir(),'umf-pack-archives-'));
 try{
  const out=join(dir,'out'),result=await build(out,{});
  expect(result.stderr).toBe('');expect(result.code).toBe(0);
  const release=await Bun.file(join(out,'release.json')).json();
  expect(release.bundles.map((b:any)=>b.id)).toEqual(['legal-appellate','public-company-intelligence']);
  const sums=await Bun.file(join(out,'SHA256SUMS')).text();
  for(const bundle of release.bundles){
   const bytes=await Bun.file(join(out,bundle.reference)).arrayBuffer();
   expect(bytes.byteLength).toBe(bundle.bytes);
   expect(new Bun.CryptoHasher('sha256').update(bytes).digest('hex')).toBe(bundle.sha256);
   expect(sums).toContain(bundle.sha256+'  '+bundle.reference);
  }
  // Every court original is in the archive at its declared place.
  const listing=Bun.spawnSync(['python3','-c','import sys,zipfile\nprint("\\n".join(zipfile.ZipFile(sys.argv[1]).namelist()))',join(out,release.bundles[0].reference)]).stdout.toString().split('\n');
  for(const path of pdfPaths)expect(listing).toContain('legal-appellate-'+release.bundles[0].version+'/'+path.slice(root.length+1));
 }finally{await rm(dir,{recursive:true,force:true});}
},300000);
