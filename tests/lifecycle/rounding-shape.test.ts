// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {createHash} from 'node:crypto';
import canonicalize from 'canonicalize';
import {compileTableDeployment,compileTableMigration,discoverTableMigrationChanges,verifyTableDeployment,verifyTableMigration} from '../../src/index-node-v4';
// Compiled before numeric(p,s) and timestamptz(p<6) columns became unconstrained.
import previous from './rounding-shape-deployment.json';
import {relatedSource} from '../unified/table-related-fixture';
// Its notes policy reaches parents through a relationship (`via`), so no rule names parent_id.
import related from './rounding-shape-policy-deployment.json';
import earlier from './rounding-shape-plan.json';

const compileSame=()=>{
 const result=compileTableDeployment({text:previous.source.utf8,configuration:previous.configuration});
 if(result.status!=='compiled')throw new Error(JSON.stringify(result));
 return result.bundle;
};

test('a deployment bundle with the earlier rounding columns still verifies and migrates from the same source',()=>{
 const before=previous as any,next=compileSame();
 expect(verifyTableDeployment(before)).toEqual(before);
 expect(next.steps.map(step=>step.sql).join('\n')).toContain('DEFAULT CURRENT_TIMESTAMP(3)');
 const tampered=structuredClone(before);tampered.expectedCatalog.columns[0].name='other';
 expect(()=>verifyTableDeployment(tampered)).toThrow();

 const changes=discoverTableMigrationChanges(before,next) as any[];
 const reviewedChanges=changes.map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker);
 const result=compileTableMigration({id:'unconstrain',predecessor:{id:'installed',digest:'a'.repeat(64)},previous:before,next,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges}});
 if(result.status!=='compiled')throw new Error(JSON.stringify(result));
 const sql=result.plan.steps.map(step=>step.sql).join('\n');
 expect(sql).toContain('ALTER COLUMN "amount" TYPE pg_catalog."numeric" USING');
 expect(sql).toContain('ALTER COLUMN "history" TYPE pg_catalog."timestamptz"[] USING');
 expect(sql).toContain('ALTER COLUMN "seen_at" SET DEFAULT CURRENT_TIMESTAMP(3)');
 expect(sql).toContain('"amount" = "amount"::pg_catalog.numeric(8,2)');
 expect(verifyTableMigration(result.plan)).toEqual(result.plan);

 expect(sql).toContain('ALTER COLUMN "history" SET DEFAULT ARRAY[]::pg_catalog."timestamptz"[]');
 // A plan whose target keeps the earlier shape has to be re-planned.
 expect(()=>verifyTableMigration(earlier as any)).toThrow('re-plan');
 expect(()=>verifyTableMigration({...result.plan,next:before})).toThrow('exact source recompilation');
 const back=discoverTableMigrationChanges(next,before) as any[];
 const reverse=compileTableMigration({id:'reconstrain',predecessor:{id:'unconstrain',digest:'a'.repeat(64)},previous:next,next:before,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges:back.map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker)}});
 if(reverse.status!=='blocked')throw new Error(JSON.stringify(reverse));
 expect(reverse.diagnostics[0]!.message).toContain('re-plan');
});

test('a malformed earlier plan is refused as malformed even under a matching digest',()=>{
 const rehash=(change:(plan:any)=>void)=>{
  const plan=structuredClone(earlier) as any;change(plan);delete plan.digest;
  return {...plan,digest:createHash('sha256').update(canonicalize(plan)!).digest('hex')};
 };
 expect(()=>verifyTableMigration(rehash(()=>{}))).toThrow('re-plan');
 for(const change of [(plan:any)=>{delete plan.steps[0].sql;},(plan:any)=>{plan.steps[0].transaction='sometimes';},(plan:any)=>{plan.seedExecution=null;}])
  expect(()=>verifyTableMigration(rehash(change))).toThrow('differs from exact source recompilation');
});

test('a column named only by resolved policy SQL refuses the type change',()=>{
 const before=related as any,result=compileTableDeployment({text:before.source.utf8,configuration:before.configuration});
 if(result.status!=='compiled')throw new Error(JSON.stringify(result));
 const reviewedChanges=(discoverTableMigrationChanges(before,result.bundle) as any[]).map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker);
 const plan=compileTableMigration({id:'unconstrain',predecessor:{id:'installed',digest:'a'.repeat(64)},previous:before,next:result.bundle,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges}});
 if(plan.status!=='blocked')throw new Error(JSON.stringify(plan));
 expect(plan.diagnostics[0]!.message).toContain('notes.parent_id: the installed row policy SQL names "parent_id"');
});

test('integer widening compiles when a policy names only another column of the same name',()=>{
 const configuration={module:'demo',schema:'related_schema',ownerRole:'related_owner',personRole:'related_person',batchRole:'related_batch',groupRoles:{}};
 // notes.person widens while the notes policy reads memberships.person.
 const compile=(kind:'int4'|'int8')=>{
  const source=relatedSource() as any,module=source.modules[0];
  module.elements.push({id:'notePerson',kind:'field',scalarType:'integer',cardinality:'one',nullability:'absent-allowed',extensions:{}});
  module.elements.find((e:any)=>e.id==='Note').members.push({module:'demo',element:'notePerson'});
  module.extensions['umf.tables'].tables[0].columns.push({field:{module:'demo',element:'notePerson'},name:'person',nativeType:{kind}});
  const result=compileTableDeployment({text:JSON.stringify(source),configuration});if(result.status!=='compiled')throw new Error(JSON.stringify(result));
  return result.bundle;
 };
 const before=compile('int4'),next=compile('int8');
 expect(before.steps.some(step=>step.kind==='policy'&&step.sql.includes('"person"'))).toBe(true);
 const reviewedChanges=(discoverTableMigrationChanges(before,next) as any[]).map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker);
 const plan=compileTableMigration({id:'widen',predecessor:{id:'installed',digest:'a'.repeat(64)},previous:before,next,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges}});
 if(plan.status!=='compiled')throw new Error(JSON.stringify(plan));
 expect(plan.plan.steps.some(step=>step.sql.includes('ALTER COLUMN "person" TYPE'))).toBe(true);
});
