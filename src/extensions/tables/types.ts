// SPDX-License-Identifier: MIT OR Apache-2.0
import type {CoreLiteral} from '../../model/schema-literals';
import type {Json,Validation} from '../../model/types';
export interface TableRef {module:string;element:string}
export interface TableKeyRef {record:TableRef;key:string}
export type TableScalarNativeType={kind:'boolean'|'text'|'int2'|'int4'|'int8'|'float4'|'float8'|'date'|'uuid'|'bytea'|'jsonb'}|{kind:'timestamp'|'timestamptz';precision?:number}|{kind:'varchar'|'char';length:number}|{kind:'numeric';precision:number;scale:number};
/** A one-dimensional PostgreSQL array column holding one core array or set Field. */
export type TableNativeType=TableScalarNativeType|{kind:'array';element:TableScalarNativeType};
export type TableDefault={kind:'literal';value:CoreLiteral}|{kind:'currentTimestamp'}|{kind:'randomUuid'};
export interface TableColumn {field:TableRef;name:string;nativeType:TableNativeType;default?:TableDefault;generated?:{kind:'identity';generation:'always'|'byDefault'};immutable?:boolean}
export type TableExpression={op:'field';field:TableRef}|{op:'literal';value:CoreLiteral}|{op:'eq'|'ne'|'lt'|'le'|'gt'|'ge';left:TableExpression;right:TableExpression}|{op:'and'|'or';args:TableExpression[]}|{op:'not'|'isNull';arg:TableExpression}|{op:'in';arg:TableExpression;values:CoreLiteral[]};
export interface TableRelationshipRef {module:string;id:string}
export interface TableRelationshipStep extends TableRelationshipRef {direction:'forward'|'inverse'}
export type TableRowRule={kind:'deny'|'allow'}|{kind:'owner'|'memberOf';field:TableRef}|{kind:'memberOfRole';role:string}|{kind:'any'|'all';rules:TableRowRule[]}|{kind:'via';path:TableRelationshipStep[];rule:TableRowRule}|{kind:'where';expr:TableExpression}|{kind:'memberIn';membership:string;matches:{source:TableRef;target:TableRef}[]}|{kind:'related';record:TableRef;matches:{source:TableRef;target:TableRef}[];rule:TableRowRule};
/** A person's rows in a membership table: `person` names the member and `keys` are what the membership grants. */
export interface TableMembership {id:string;record:TableRef;person:TableRef;keys:TableRef[];where?:TableExpression}
export type TableCommand='select'|'insert'|'update'|'delete';
export type TableCommandRules=Record<TableCommand,TableRowRule>;
export interface TablePolicy {mode:'native-rls';person:TableCommandRules;batch:TableCommandRules}
/** `method` defaults to btree; `directions` gives one btree direction per key field; `where` makes a partial index. */
export interface TableIndex {id:string;name:string;fields:TableRef[];unique:boolean;include:TableRef[];method?:'btree'|'gin';operatorClasses?:('array_ops'|'jsonb_ops'|'jsonb_path_ops')[];directions?:('asc'|'desc')[];where?:TableExpression}
export interface TableCheck {id:string;name:string;expression:TableExpression}
export interface TableForeignKey {id:string;name:string;fields:TableRef[];target:TableKeyRef;onUpdate:'restrict'|'noAction'|'cascade'|'setNull';onDelete:'restrict'|'noAction'|'cascade'|'setNull';deferrable:false|'immediate'|'deferred';relationship?:TableRelationshipRef}
export interface TableDeclaration {id:string;record:TableRef;name:string;columns:TableColumn[];fillfactor?:number;indexes:TableIndex[];checks:TableCheck[];foreignKeys:TableForeignKey[];policy:TablePolicy}
export interface TableFieldValue {field:TableRef;value:CoreLiteral}
export interface TableSeedRow {table:string;values:TableFieldValue[]}
export interface TableSeedSet {id:string;rows:TableSeedRow[];conflict:'error'|'ignore'}
export interface TableLifecyclePayload {profile:'postgresql18/0.1';tables:TableDeclaration[];seedSets:TableSeedSet[];commands:unknown[];memberships?:TableMembership[]}

/** Named operation declarations; interpretation never grants native authority. */
export type TableOperationValue={kind:'parameter';parameter:string}|{kind:'literal';value:CoreLiteral}|{kind:'currentTimestamp'}|{kind:'currentPrincipal'}|{kind:'sourceField';field:TableRef};
export type TableOperationPredicate={op:'all'}|{op:'related';table:string;matches:{source:TableRef;target:TableRef}[];where:TableOperationPredicate}|{op:'and';args:TableOperationPredicate[]}|{op:'or';args:TableOperationPredicate[]}|{op:'not';arg:TableOperationPredicate}|{op:'isNull';field:TableRef}|{op:'in';field:TableRef;values:TableOperationValue[]}|{op:'eq'|'ne'|'lt'|'le'|'gt'|'ge'|'startsWith';field:TableRef;value:TableOperationValue};
export interface TableOperationAssignment {field:TableRef;value:TableOperationValue}
export type TableOperationBody=
 |{kind:'query';language:'weft.pg-select/0.1';sql:string;outputs:{name:string;field:TableRef}[];maxRows:number}
 |{kind:'read';table:string;fields:TableRef[];where:TableOperationPredicate;orderBy:{field:TableRef;direction:'asc'|'desc'}[];result:'many'|'one'|'optional'|'page'|'count';maxRows:number;cursorKey?:string}
 |{kind:'insert';table:string;values:TableOperationAssignment[];returning:TableRef[];maxRows:1}
 |{kind:'insertFrom';table:string;source:{table:string;where:TableOperationPredicate};values:TableOperationAssignment[];returning:TableRef[];maxRows:number}
 |{kind:'update';table:string;where:TableOperationPredicate;values:TableOperationAssignment[];returning:TableRef[];maxRows:number}
 |{kind:'delete';table:string;where:TableOperationPredicate;returning:TableRef[];maxRows:number}
 |{kind:'upsert';table:string;conflictKey:string;values:TableOperationAssignment[];onConflict:'ignore'|'update';updateFields:TableRef[];returning:TableRef[];maxRows:1};
export interface TableOperationV1 {
 version:'umf.table-operation/0.1';id:string;
 parameters:{id:string;field:TableRef}[];
 body:TableOperationBody;
 consistency:'statement'|'transaction';
 replay:'none'|'caller-key-required'|'caller-key-optional';
 batch?:{maxItems:number};
}
export type RowExpression=
 |{op:'field';field:TableRef}
 |{op:'literal';value:CoreLiteral}
 |{op:'coalesce'|'concat';args:RowExpression[]}
 |{op:'add'|'subtract'|'multiply';left:RowExpression;right:RowExpression}
 |{op:'conditional';when:RowExpressionPredicate;then:RowExpression;else:RowExpression};
export type RowExpressionLiteralValue={kind:'literal';value:CoreLiteral};
export type RowExpressionPredicate={op:'all'}|{op:'and'|'or';args:RowExpressionPredicate[]}|{op:'not';arg:RowExpressionPredicate}|{op:'isNull';field:TableRef}|{op:'in';field:TableRef;values:RowExpressionLiteralValue[]}|{op:'eq'|'ne'|'lt'|'le'|'gt'|'ge'|'startsWith';field:TableRef;value:RowExpressionLiteralValue};
export interface RowExpressionAssignment {field:TableRef;value:{kind:'rowExpression';expression:RowExpression}}
export interface RowExpressionOperation {
 version:'umf.table-operation/0.2';id:string;parameters:[];consistency:'transaction';replay:'caller-key-required';
 body:{kind:'update';table:string;values:[RowExpressionAssignment];where:{op:'isNull';field:TableRef};returning:[];maxRows:number};
}
export type TableOperation=TableOperationV1|RowExpressionOperation;

export interface TableLifecycleInspection extends Validation {
 source?:Json;
 modules:{module:string;payload:TableLifecyclePayload}[];
 nativeQualified:false;
}
