// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {classifyPostgresqlFacets,classifyPostgresqlField,classifyPostgresqlKeys,classifyPostgresqlNullability,classifyPostgresqlCardinality,findPostgresqlCatalogRelation,getPostgresqlColumnMetadata,importPostgresqlCatalogCapture} from '../../src/index-node-v4';
import {backend} from '../../native/postgresql/runtime';
import {postgresqlAvailabilitySource} from '../../scripts/core-ideals/nullability-postgresql-cases';

const nullabilityFixture=await Bun.file('fixtures/validation/nullability-postgresql-native.json').json();
const baseNative=nullabilityFixture.nativeSource as string;
const facetsFixture=await Bun.file('fixtures/validation/facets-postgresql-constraints-native.json').json();
const keysNativeSource=await Bun.file('fixtures/validation/key-postgresql-catalog-capture.json').text();
const keysProof=await Bun.file('fixtures/validation/key-postgresql-discovery-native.json').json();
const keysQuery=await Bun.file('native/postgresql/keys/query.sql').text();
const cardinalityFixture=await Bun.file('fixtures/validation/cardinality-postgresql-catalog-native.json').json();

function ambiguousCapture(mutate:(relations:any[],relation:any)=>void){
 const capture=JSON.parse(baseNative);
 const relation=capture.snapshot.relations.find((r:any)=>r.schema==='availability'&&r.name==='positive');
 const column=`/snapshot/relations/${capture.snapshot.relations.indexOf(relation)}/columns/${relation.columns.findIndex((c:any)=>c.name==='value')}`;
 mutate(capture.snapshot.relations,relation);
 return {nativeSource:JSON.stringify(capture),column};
}

function duplicateRelation(relations:any[],relation:any){relations.push(structuredClone(relation));}
function duplicateColumn(relations:any[],relation:any){
 relation.constraints=[];
 const value=structuredClone(relation.columns.find((c:any)=>c.name==='value'));
 value.notNull=true;
 value.position=99;
 relation.columns.push(value);
}

function refused(run:()=>unknown,code:string,message:string){
 let thrown:any;
 try{run()}catch(e){thrown=e}
 expect(thrown).toBeDefined();
 expect(String(thrown?.message)).toContain(message);
 expect(thrown?.code).toBe(code);
}

test('An unambiguous catalog capture still classifies fields and nullability',()=>{
 const {source,column}=postgresqlAvailabilitySource(baseNative,'required');
 const receipt=classifyPostgresqlNullability(source,{column,nativeSource:baseNative,mode:'strict',scope:'stored-relation',carrier:'sql-null'});
 expect(receipt.status).toBe('classified');expect(receipt.mapping.nullability).toBe('required');
});

test('Field classification refuses a duplicated qualified relation instead of answering from one observation',()=>{
 const {nativeSource,column}=ambiguousCapture(duplicateRelation);
 const doc=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-field-relation'});
 refused(()=>classifyPostgresqlField(doc,{nativeSource,column,mode:'strict'}),'POSTGRESQL_CATALOG_AMBIGUOUS','Duplicate qualified relation observations');
 refused(()=>findPostgresqlCatalogRelation(doc,{schema:'availability',name:'positive'}),'POSTGRESQL_CATALOG_AMBIGUOUS','Duplicate qualified relation observations');
});

test('Field classification refuses a repeated column name inside one qualified relation',()=>{
 const {nativeSource,column}=ambiguousCapture(duplicateColumn);
 const doc=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-field-column'});
 refused(()=>classifyPostgresqlField(doc,{nativeSource,column,mode:'strict'}),'POSTGRESQL_CATALOG_AMBIGUOUS','Duplicate column name within qualified relation');
});

test('Nullability classification refuses ambiguous captures in strict mode',()=>{
 for(const [mutate,message] of [[duplicateRelation,'Duplicate qualified relation observations'],[duplicateColumn,'Duplicate column name within qualified relation']] as const){
  const {nativeSource,column}=ambiguousCapture(mutate);
  const source=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-nullability'});
  refused(()=>classifyPostgresqlNullability(source,{column,nativeSource,mode:'strict',scope:'stored-relation',carrier:'sql-null'}),'POSTGRESQL_CATALOG_AMBIGUOUS',message);
 }
});

async function facetsRefusal(mutate:(capture:any)=>void,message:string){
 const capture=JSON.parse(facetsFixture.sourceText as string);
 mutate(capture);
 const nativeSource=JSON.stringify(capture);
 const doc=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-facets'});
 for(const element of doc.modules.find((m:any)=>m.id==='postgresql.columns')!.elements)element.kind='field';
 const free=capture.snapshot.relations.find((r:any)=>!(r.constraints??[]).some((c:any)=>c.kind==='c')&&r.columns?.length);
 const column=`/snapshot/relations/${capture.snapshot.relations.indexOf(free)}/columns/0`;
 let thrown:any;
 try{await classifyPostgresqlFacets(doc,{column,nativeSource,supplement:JSON.stringify(facetsFixture.capture),mode:'report',profile:'stored-value',datumFormat:'little-endian-datum64',obligation:'value-domain'},backend)}catch(e){thrown=e}
 expect(thrown).toBeDefined();
 expect(String(thrown?.message)).toContain(message);
 return thrown;
}

test('Facet classification refuses a repeated column name on a relation without CHECK constraints',async()=>{
 const thrown=await facetsRefusal(capture=>{
  const relation=capture.snapshot.relations.find((r:any)=>!(r.constraints??[]).some((c:any)=>c.kind==='c')&&r.columns?.length);
  const duplicate=structuredClone(relation.columns[0]);
  duplicate.position=99;
  relation.columns.push(duplicate);
 },'Duplicate column name within qualified relation');
 expect(thrown.code).toBe('POSTGRESQL_CATALOG_AMBIGUOUS');
});

test('Facet classification refuses a duplicated qualified relation',async()=>{
 const thrown=await facetsRefusal(capture=>{capture.snapshot.relations.push(structuredClone(capture.snapshot.relations[0]));},'Ambiguous relation identity');
 expect(thrown.code).toBe('POSTGRESQL_FACET_CATALOG');
});

test('Key classification refuses a repeated column name at a different position',async()=>{
 const capture=JSON.parse(keysNativeSource);
 const relation=capture.snapshot.relations.find((r:any)=>r.schema==='umf_key_probe'&&r.name==='binary');
 const duplicate=structuredClone(relation.columns.find((c:any)=>c.name==='value'));
 duplicate.position=99;
 relation.columns.push(duplicate);
 const nativeSource=JSON.stringify(capture);
 const supplement=JSON.stringify({profile:'umf-postgresql-key-observations-17-v1',serverVersion:170004,encoding:'UTF8',query:keysQuery,indexes:keysProof.indexes});
 const doc=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-keys'});
 let thrown:any;
 try{await classifyPostgresqlKeys(doc,{nativeSource,supplement,mode:'report',profile:'captured-stored-values'},backend)}catch(e){thrown=e}
 expect(thrown).toBeDefined();
 expect(thrown?.code).toBe('POSTGRESQL_CATALOG_AMBIGUOUS');
 expect(String(thrown?.message)).toContain('Duplicate column name within qualified relation');
});

test('Cardinality classification refuses a duplicated relation observation contributing no columns',()=>{
 const capture=JSON.parse(cardinalityFixture.captureSource);
 const ghost=structuredClone(capture.snapshot.relations[0]);
 ghost.columns=[];
 capture.snapshot.relations.push(ghost);
 const nativeSource=JSON.stringify(capture);
 const doc=importPostgresqlCatalogCapture(nativeSource,{id:'ambiguity-cardinality'});
 for(const element of doc.modules.find((m:any)=>m.id==='postgresql.columns')!.elements)element.kind='field';
 const column=getPostgresqlColumnMetadata(doc)[0]!.path;
 const request={column,nativeSource,supplement:JSON.stringify(cardinalityFixture.supplement),mode:'strict' as const,profile:'stored-value' as const};
 let thrown:any;
 try{classifyPostgresqlCardinality(doc,request)}catch(e){thrown=e}
 expect(thrown).toBeDefined();
 expect(thrown?.code).toBe('POSTGRESQL_CATALOG_AMBIGUOUS');
 expect(String(thrown?.message)).toContain('Duplicate qualified relation observations');
});