// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect,test} from 'bun:test';
import {compileTableDeployment,verifyTableDeployment} from '../../src/index-node-v4';
import {temporalSource} from '../unified/table-temporal-fixture';

const configuration={module:'demo',schema:'demo_schema',ownerRole:'demo_owner',personRole:'demo_person',batchRole:'demo_batch',groupRoles:{}};

test('numeric deployment stores unconstrained numeric and refuses a value that would round',()=>{
 const source=temporalSource(),result=compileTableDeployment({text:JSON.stringify(source),configuration});
 expect(result.status).toBe('compiled');if(result.status!=='compiled')throw Error(JSON.stringify(result));
 expect(verifyTableDeployment(result.bundle)).toEqual(result.bundle);
 const sql=result.bundle.steps.map(s=>s.sql).join('\n');
 expect(sql).toContain('"amount" pg_catalog."numeric"');
 expect(sql).not.toContain('pg_catalog."numeric"(10,2)');
 expect(sql).toContain('"amount" = "amount"::pg_catalog.numeric(10,2)');
 expect(result.bundle.expectedCatalog.columns.find(c=>c.name==='amount')?.typeMod).toBe(-1);
});

test('millisecond timestamptz deployment stores unconstrained timestamptz and refuses extra fraction digits',()=>{
 const source=temporalSource(),column=source.modules[0].extensions['umf.tables'].tables[0].columns.find((c:any)=>c.name==='at');
 column.nativeType={kind:'timestamptz',precision:3};
 const result=compileTableDeployment({text:JSON.stringify(source),configuration});
 expect(result.status).toBe('compiled');if(result.status!=='compiled')throw Error(JSON.stringify(result));
 const sql=result.bundle.steps.map(s=>s.sql).join('\n');
 expect(sql).toContain('"at" pg_catalog."timestamptz"');
 expect(sql).not.toContain('"at" pg_catalog."timestamptz"(3)');
 expect(sql).toContain('"at" = "at"::pg_catalog.timestamptz(3)');
 expect(result.bundle.expectedCatalog.columns.find(c=>c.name==='at')?.typeMod).toBe(-1);
});
