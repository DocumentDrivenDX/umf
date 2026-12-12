// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs the shared conformance cases through an installed @documentdrivendx/umf-core, in Node or Bun.
// Copy it into the consumer directory, so the package resolves the way it does for a user, then:
//   node check-npm-runtime.mjs <wasm|native> <path to fixtures/metamodel/current-conformance.json>
import assert from 'node:assert/strict';
import {readFile,readdir} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';

const [expected,fixture]=process.argv.slice(2);
assert(['wasm','native'].includes(expected)&&fixture,'usage: check-npm-runtime.mjs <wasm|native> <conformance fixture>');
const name='@documentdrivendx/umf-core';
const entry=import.meta.resolve(name);
assert.match(entry,/\/dist\/umf-node\.js$/);
const started=performance.now();
const umf=await import(name);
const startMs=Math.round(performance.now()-started);

// The refusal is also how a caller can tell which engine answered.
if(expected==='wasm')assert.throws(()=>umf.createPostgresqlSqlEngine(),error=>error instanceof umf.UmfError&&error.code==='WASM_CAPABILITY_UNAVAILABLE'
 &&error.message==="createPostgresqlSqlEngine is not available in UMF's WASM build, which is what UMF uses on Windows; run it on Linux or an Apple silicon Mac.");
else assert.equal(typeof umf.createPostgresqlSqlEngine().importSql,'function');

const corpus=JSON.parse(await readFile(fixture,'utf8'));
assert.equal(corpus.currentVersion,umf.CURRENT_CORE_VERSION);
const plain=value=>JSON.parse(JSON.stringify(value));
const differences=[];
const checking=performance.now();
for(const item of corpus.cases){
 const registry=new umf.Registry();
 if(item.registry)registry.register({id:item.registry.id,version:item.registry.version,coreVersion:umf.CURRENT_CORE_VERSION,description:'Synthetic callback conformance',schema:true,semantics:'Trusted callback probe',scopes:[item.registry.scope],capabilities:{validation:'semantic',directions:[],evidence:[]}},
  (payload,context)=>[{code:'BASELINE_CALLBACK',path:context.path,message:`${context.document.id}:${context.scope}:${payload.kind}`,severity:'warning'}]);
 try{assert.deepEqual(plain(umf.validateDocument(item.document,registry)),plain({valid:item.valid,complete:item.complete,diagnostics:item.diagnostics}));}
 catch(error){differences.push(`${item.id}: ${error.message}`);}
}
const checkMs=Math.round(performance.now()-checking);
assert.deepEqual(differences,[]);
assert(corpus.cases.length>0);

// Both engines report Rust errors with the public error class and return ordinary objects.
const emptyModule={umf:umf.CURRENT_CORE_VERSION,id:'d',vocabularies:{},modules:[{id:'m',namespace:'',elements:[],extensions:{}}]};
assert.throws(()=>umf.compileActionRule(emptyModule,{id:'incomplete'},{language:'umf.actions.rules',version:'1',expression:'{}',references:[]},'pre'),
 error=>error instanceof umf.UmfError&&error.code==='ACTION_STRUCTURE');
const field=umf.declareCoreElementKind({...emptyModule,modules:[{id:'m',namespace:'',elements:[{id:'f',kind:'field',extensions:{}}]}]},{module:'m',element:'f'},'field');
assert.throws(()=>umf.declareCoreRecordType(field,field),error=>error instanceof umf.UmfError&&error.code==='CORE_RECORD_TYPE_KIND');
assert.equal(Object.getPrototypeOf(umf.parseAccessTemporal('date','2000-02-29')),Object.prototype);
assert(Buffer.isBuffer(umf.writeDescriptorSet(umf.readDescriptorSet(new Uint8Array()))));

// The package's other two entries load on the same engine.
const loader=await import(`${name}/loader-contract`);
assert.equal(loader.createValidator().compile({type:'object',required:['ok']})({}),false);
const runtime=await import(`${name}/runtime/wasm`);
assert.equal((await runtime.initializeWasm()).copyJson({ok:true}).ok,true);

const addons=(await readdir(new URL('.',entry))).filter(file=>file.endsWith('.node'));
console.log(JSON.stringify({status:'passed',host:process.versions.bun?`bun ${process.versions.bun}`:`node ${process.versions.node}`,platform:`${process.platform}-${process.arch}`,engine:expected,cases:corpus.cases.length,addonsInstalled:addons,startMs,checkMs,dist:fileURLToPath(new URL('.',entry))}));
