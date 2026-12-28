// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {checkEvidence} from './helpers/evidence';

test('tracked evidence is compared, and rewritten only on request',async()=>{
 const directory=await mkdtemp(join(tmpdir(),'umf-evidence-')),path=join(directory,'results.json'),previous=process.env.UMF_UPDATE_EVIDENCE;
 try{
  delete process.env.UMF_UPDATE_EVIDENCE;
  await Bun.write(path,'old\n');
  await checkEvidence(path,'old\n');
  await expect(checkEvidence(path,'new\n')).rejects.toThrow('is stale');
  expect(await Bun.file(path).text()).toBe('old\n');
  process.env.UMF_UPDATE_EVIDENCE='1';
  await checkEvidence(path,'new\n');
  expect(await Bun.file(path).text()).toBe('new\n');
 }finally{
  if(previous===undefined)delete process.env.UMF_UPDATE_EVIDENCE;else process.env.UMF_UPDATE_EVIDENCE=previous;
  await rm(directory,{recursive:true,force:true});
 }
});
