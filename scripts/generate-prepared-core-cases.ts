// SPDX-License-Identifier: MIT OR Apache-2.0
import {readFileSync,writeFileSync} from 'node:fs';
import {tupleCases,tupleIdentity} from './core-key-tuple-cases';

const resources={
 coreSchema:'spec/core/schema.json',
 referenceSchema:'spec/core/semantic-type-reference.schema.json',
 packageSchema:'spec/core/extension-package.schema.json',
 constraints:'spec/metamodel/generated/core-constraints.json',
 domainPolicy:'spec/metamodel/generated/domain-policy.json',
};
const refusalCodes:Record<string,[string,string]>=JSON.parse(readFileSync('scripts/prepared-core-key-refusals.json','utf8'));

const keyCases=tupleCases().map((row:any)=>({
 kind:'operation',
 id:row.id,
 operation:'model/encodePreparedCoreKeyTupleHex',
 input:{registry:[],source:row.document,identity:tupleIdentity,values:row.values},
 expect:row.hex!==undefined
  ?{result:row.hex}
  :{diagnostics:[{code:refusalCodes[row.id]?.[0]??'UNSET',path:refusalCodes[row.id]?.[1]??'UNSET'}]},
}));

const frozen=JSON.parse(readFileSync('tests/rust-core/fixtures/r5-record-values/frozen-typescript.json','utf8'));
const recordCases=frozen.cases.map((row:any)=>{
 let expect:any;
 if(row.thrown)expect={diagnostics:[{code:row.thrown.code,path:row.thrown.path}]};
 else{const result={...row.result};delete result.source;expect={result};}
 return {kind:'operation',id:row.id,operation:'model/evaluatePreparedCoreRecordValues',input:{registry:[],source:row.source,identity:row.identity,values:row.values},expect};
});

const model=JSON.parse(readFileSync('fixtures/core/record-values-current.umf.json','utf8'));
const item={module:'fixture',element:'item'};
const label={module:'fixture',element:'label'};
const caption={module:'fixture',element:'caption'};
const withExtensions={...model,vocabularies:{future:{version:'1.0.0'}},extensions:{future:{native:['retained',null]}}};
const extras:[string,any,any][]=[
 ['extensions-populated',withExtensions,[{field:label,state:'present',value:{string:'Cog'}}]],
 ['caption-absent',model,[{field:label,state:'present',value:{string:'Cog'}},{field:caption,state:'absent'}]],
 ['caption-null',model,[{field:label,state:'present',value:{string:'Cog'}},{field:caption,state:'present',value:null}]],
 ['label-null',model,[{field:label,state:'present',value:null}]],
 ['label-wrong-carrier',model,[{field:label,state:'present',value:{integerToken:'1'}}]],
];
const extraExpect:Record<string,any>=JSON.parse(readFileSync('scripts/prepared-core-record-extras.json','utf8'));
for(const [id,source,values] of extras)recordCases.push({kind:'operation',id,operation:'model/evaluatePreparedCoreRecordValues',input:{registry:[],source,identity:item,values},expect:extraExpect[id]??{result:{}}});
const outputs:[string,string,unknown[]][]=[
 ['fixtures/key/prepared-key-tuple.cases.json','prepared-key-tuple',keyCases],
 ['fixtures/core/prepared-record-values.cases.json','prepared-record-values',recordCases],
];
const check=process.argv.includes('--check');
let stale=false;
for(const [path,corpus,cases] of outputs){
 const text=JSON.stringify({profile:'umf.fixtures/1',corpus,version:'1',resources,cases},null,1)+'\n';
 if(check){if(readFileSync(path,'utf8')!==text){console.error(`${path} is stale`);stale=true;}}
 else writeFileSync(path,text);
}
if(stale)process.exit(1);
