// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {assertJsonDataEqual} from '../../scripts/core-ideals/json-data-assert';
import {ordersModel,generateOrdersConsumers,compileOrdersTransform} from '../../scripts/examples/orders-consumers';
import {projectAvroToJsonSchema,projectTableSpecToAvro} from '../../src/index-node-v4';
const projectors={projectAvroToJsonSchema,projectTableSpecToAvro};
import {readDocument,writeDocument,editTableSpecColumn,exportTableSpec,exportOpenapiDocument,getDddDefinition} from '../../src/index-node-v4';
import {createValidator} from '../../src/validation/schema';

test('CONTRACT-036 seven authored consumers retain mixed native context across both UMF formats',async()=>{
 const ajv=createValidator(false);
 for(const path of ['core/schema','core/element-selection.schema','extensions/ddd/schema','projections/tablespec-avro.schema','projections/avro-json-schema.schema','examples/orders-consumers.schema'])ajv.addSchema(await Bun.file('spec/'+path+'.json').json());
 const check=ajv.getSchema('urn:umf:example:orders-consumers:1')!;
 const cases=[];
 for(const unknown of [false,true]){
  const source=ordersModel(unknown),bundle=generateOrdersConsumers(source,projectors);
  expect(check(bundle)).toBe(true);expect(bundle.context.source).toEqual(source);expect(bundle.context.selection.length).toBe(6);expect(bundle.context.sourceValidation.complete).toBe(false);
  expect(bundle.form.fields.map(f=>f.scalarType)).toEqual(['string','integer','boolean']);
  expect(bundle.visualization.edges.length).toBe(4);expect(bundle.pipeline.steps.at(-1)!.id).toBe('deliver-proposal');
  for(const format of ['json','yaml'] as const){
   const decoded=readDocument(writeDocument(source,format),format),regenerated=generateOrdersConsumers(decoded,projectors);
   expect(regenerated).toEqual(bundle);expect(exportTableSpec(regenerated.context.source)).toBe(exportTableSpec(source));expect(exportOpenapiDocument(regenerated.context.source)).toBe(exportOpenapiDocument(source));expect(getDddDefinition(regenerated.context.source,'sales','Order')).toEqual(getDddDefinition(source,'sales','Order'));
  }
  if(unknown)expect(bundle.context.source.extensions!['example.future']).toEqual(source.extensions!['example.future']);
  const {run}=compileOrdersTransform(source,projectors),rows=[{order_id:'A-雪',quantity:0,active:false},{order_id:'B',quantity:2147483647,active:true},{order_id:'C',quantity:-2147483648,active:false}].map(run);
  expect(rows.every(r=>r.status==='accepted')).toBe(true);cases.push({unknown,source,bundle,rows});
 }
 // Tests must not rewrite tracked evidence. The oracle scripts read the committed fixture, so the generated output must equal it.
 // Refresh it deliberately with UMF_ORDERS_CONSUMERS_FIXTURE=fixtures/validation/orders-consumers.json.
 const generated=JSON.stringify({scope:'Authored mixed-model demonstrator; no general merge, domain enforcement, or delivery',cases},null,2)+'\n',refresh=process.env.UMF_ORDERS_CONSUMERS_FIXTURE;
 if(refresh)await Bun.write(refresh,generated);
 // CoreJSON object member order carries no meaning. Compare all admitted
 // values and array positions; retained native source strings remain exact.
 else assertJsonDataEqual(JSON.parse(generated),await Bun.file('fixtures/validation/orders-consumers.json').json());
},30_000);

test('CONTRACT-036 executable row transform rejects loss, coercion and overflow; snapshots remain isolated',()=>{
 const source=ordersModel(true),{bundle,run}=compileOrdersTransform(source,projectors),good={order_id:'A-01',quantity:3,active:true};
 expect(run(good)).toEqual({status:'accepted',source:good,output:{orderId:'A-01',quantity:3,isActive:true}});
 for(const row of [{...good,extra:1},{quantity:3,active:true},{...good,quantity:2147483648},{...good,quantity:-2147483649},{...good,quantity:1.2},{...good,active:'true'},{...good,order_id:null},null,[]])expect(run(row).status).toBe('rejected');
 for(const quantity of [-2147483648,2147483647])expect(run({...good,quantity}).status).toBe('accepted');
 // Native length and domain positivity are deliberately not asserted by the DTO validator.
 expect(run({...good,order_id:'x'.repeat(41),quantity:-1}).status).toBe('accepted');
 expect(bundle.validator.avro.issues.some(i=>i.code==='TEXT_REFINEMENTS')).toBe(true);
 bundle.transform.fields[0]!.source='mutated';source.modules[0]!.elements[0]!.name='mutated';expect(run(good).status).toBe('accepted');
 let invoked=false;expect(()=>run({get order_id(){invoked=true;return 'A';}})).toThrow();expect(invoked).toBe(false);
 for(const [quantity,keyword] of [[NaN,'type'],[Infinity,'maximum'],[2**53,'maximum']] as const){
  const row={...good,quantity},result=run(row);
  const failure=expect.stringContaining(`"keyword":"${keyword}"`);
  expect(result).toMatchObject({status:'rejected',source:row,errors:[failure,failure]});
  expect(result).not.toHaveProperty('output');
 }
 expect(run({...good,quantity:-0})).toEqual({status:'accepted',source:{...good,quantity:-0},output:{orderId:'A-01',quantity:-0,isActive:true}});
});

test('CONTRACT-036 safe native metadata edits propagate while inconsistent sources fail',()=>{
 const source=ordersModel(true),edited=editTableSpecColumn(source,0,{description:{kind:'string',value:'Updated <label> & context'}}),bundle=generateOrdersConsumers(edited,projectors);
 expect(bundle.form.fields[0]!.description).toBe('Updated <label> & context');expect(bundle.humanDocumentation).toContain('Updated <label> & context');expect(bundle.validator.avro.nativeSchema).toContain('Updated <label> & context');
 expect(bundle.context.source.extensions!['example.future']).toEqual(source.extensions!['example.future']);
 expect(generateOrdersConsumers(source,projectors).form.fields[0]!.description).toBe('External order identifier');
 edited.modules[0]!.elements[0]!.scalarType='boolean';expect(()=>generateOrdersConsumers(edited,projectors)).toThrow();
 const labelSource=ordersModel();labelSource.modules.find(m=>m.id==='sales')!.elements.find(e=>e.id==='Order')!.name='<script>alert(1)</script>';
 const svg=generateOrdersConsumers(labelSource,projectors).visualization.svg;expect(svg).toContain('&lt;script&gt;');expect(svg).not.toContain('<script>');
},30_000);
