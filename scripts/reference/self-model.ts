// SPDX-License-Identifier: MIT OR Apache-2.0
import {join} from 'node:path';
import type {SelfModelCatalog} from '../../docs/helix/05-deploy/reference/model';
import {rustReferenceSelfModel} from '../metamodel/rust';
import {sourceText,read,json} from './io';

export const modelPath='spec/metamodel/umf.yaml';

export async function expectedSelfModel():Promise<SelfModelCatalog['document']>{
 return (await loadSelfModel()).document;
}

export async function loadSelfModel(){
 const [modelText,manifest]=await Promise.all([sourceText(modelPath),read('spec/metamodel/generated/manifest.json')]);
 return rustReferenceSelfModel(modelText,manifest) as SelfModelCatalog;
}

export async function buildSelfModel(stage:string){
 const catalog=await loadSelfModel();
 await Bun.write(join(stage,'metamodel.json'),json(catalog));
 await Bun.write(join(stage,'umf.yaml'),await sourceText(modelPath));
 await Bun.write(join(stage,'umf.json'),json(catalog.document));
}
if(import.meta.main){const catalog=await loadSelfModel();console.log(catalog.document.id);}
