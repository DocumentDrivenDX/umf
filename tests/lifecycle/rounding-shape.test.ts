// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {compileTableDeployment,compileTableMigration,discoverTableMigrationChanges,verifyTableDeployment,verifyTableMigration} from '../../src/index-node-v4';
// Compiled before numeric(p,s) and timestamptz(p<6) columns became unconstrained.
import previous from './rounding-shape-deployment.json';
// Its notes policy reaches parents through a relationship (`via`), so no rule names parent_id.
import related from './rounding-shape-policy-deployment.json';
// Compiled by the earlier compiler: notes.person widens while a policy reads memberships.person.
import widening from './historical-widening-plan.json';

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
 // An unchanged declaration does not move back to rounding storage.
 const back=discoverTableMigrationChanges(next,before) as any[];
 const reverse=compileTableMigration({id:'reconstrain',predecessor:{id:'unconstrain',digest:'a'.repeat(64)},previous:next,next:before,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges:back.map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker)}});
 expect(reverse.status).toBe('blocked');
});

test('policy-name refusal covers a new storage cast and leaves earlier plans verifiable',()=>{
 expect(widening.steps.some(step=>step.sql.includes('ALTER COLUMN "person" TYPE'))).toBe(true);
 expect(widening.previous.steps.some(step=>step.kind==='policy'&&step.sql.includes('"person"'))).toBe(true);
 expect(verifyTableMigration(widening)).toEqual(widening as any);
 const before=related as any,result=compileTableDeployment({text:before.source.utf8,configuration:before.configuration});
 if(result.status!=='compiled')throw new Error(JSON.stringify(result));
 const reviewedChanges=(discoverTableMigrationChanges(before,result.bundle) as any[]).map(({oldValue:_old,newValue:_new,...marker})=>marker.kind==='change-column-type'?{...marker,conversion:'pg-cast-v1'}:marker);
 const plan=compileTableMigration({id:'unconstrain',predecessor:{id:'installed',digest:'a'.repeat(64)},previous:before,next:result.bundle,options:{version:'umf.table-migration-options/0.2',backfills:[],concurrentIndexes:[],validations:[],reviewedChanges}});
 if(plan.status!=='blocked')throw new Error(JSON.stringify(plan));
 expect(plan.diagnostics[0]!.message).toContain('notes.parent_id: the installed row policy SQL names "parent_id"');
});
