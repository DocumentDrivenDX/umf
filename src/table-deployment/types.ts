// SPDX-License-Identifier: MIT OR Apache-2.0
import type {Diagnostic} from '../model/types';
import type {TableDeclaration,TableLifecyclePayload,TableRef} from '../extensions/tables/types';
export interface TableDeploymentConfiguration {
 module:string;schema:string;ownerRole:string;personRole:string;batchRole:string;
 groupRoles:Record<string,string>;
 /** Host-asserted extensions whose payloads do not change the generated DDL (CONTRACT-081). */
 independentExtensions?:{id:string;version:string}[];
 /** Operator-named platform functions whose PUBLIC EXECUTE the native privilege check tolerates: exact, sorted `schema.function(argument types)` names (CONTRACT-081). */
 toleratedFunctions?:string[];
 /** Operator-named platform roles whose privileges on the installation's own objects are ignored: exact, sorted role names (CONTRACT-081). */
 toleratedGrantees?:string[];
 /** Operator-named extensions whose PUBLIC-executable member functions are accepted: exact, sorted extension names (CONTRACT-081). */
 toleratedExtensions?:string[];
}
export interface TableDeploymentStep {
 id:string;kind:'table'|'foreignKey'|'index'|'policy'|'grant'|'comment';sourcePath:string;
 transaction:'required';sql:string;
}
export interface TableColumnExpectation {
 table:string;name:string;field:TableRef;sourcePath:string;
 typeSchema:'pg_catalog';typeName:string;typeMod:number;
 nullable:boolean;collation:'C'|null;identity:''|'a'|'d';
 definitionSql:string;
}
export interface TableConstraintExpectation {table:string;id:string;name:string;definitionSql:string}
export interface TableIndexExpectation extends TableConstraintExpectation {unique:boolean}
export interface TableDeploymentBundle {
 version:'umf.table-deployment/0.1'|'umf.table-deployment/0.2';canonicalization:'RFC8785';
 source:{format:'json'|'yaml';utf8:string};sourceDigest:string;
 configuration:TableDeploymentConfiguration;configurationDigest:string;
 module:string;profile:'postgresql18/0.1';
 steps:TableDeploymentStep[];
 expectedCatalog:{comments?:{table:string;column?:string;text:string}[];tables:TableDeclaration[];columns:TableColumnExpectation[];keys:(TableConstraintExpectation&{primary:boolean;columns:string[]})[];checks:TableConstraintExpectation[];foreignKeys:(TableConstraintExpectation&{targetKey:string})[];indexes:TableIndexExpectation[]};
 seedSets:TableLifecyclePayload['seedSets'];
 bundleDigest:string;nativeQualified:false;
}
export type TableDeploymentResult={status:'compiled';bundle:TableDeploymentBundle;diagnostics:[]}|{status:'blocked';diagnostics:Diagnostic[]};
export interface TableDeploymentRequest {text:string;format?:'json'|'yaml';configuration:unknown}

export type JsonPatchOperation={op:'add'|'replace'|'test';path:string;value:import('../model/types').Json}|{op:'remove';path:string}|{op:'move'|'copy';from:string;path:string};
export type JsonPatchResult={present:true;value:import('../model/types').Json}|{present:false};
