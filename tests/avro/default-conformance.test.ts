// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {importAvroSchema,inspectAvro,editAvroNode,exportAvroSchema,validateDocument,avroRegistry} from '../../src/index-node-v4';

const record=(field:string)=>`{"type":"record","name":"R","fields":[${field}]}`;
const codes=(validation:{diagnostics:{code:string}[]})=>validation.diagnostics.map(d=>d.code);

test('US-007 default conformance: a union default matching the first branch stays complete and editable',()=>{
 const doc=importAvroSchema(record('{"name":"id","type":["null","int"],"default":null}'),{id:'union-default'});
 const inspected=inspectAvro(doc);
 expect(inspected.valid).toBe(true);
 // CONTRACT-007 reserves AVRO_VALIDATOR_LIMIT for avsc-compiler failures; a first-branch default compiles.
 expect(inspected.complete).toBe(true);
 expect(codes(inspected)).not.toContain('AVRO_VALIDATOR_LIMIT');
 // The conservative edit gate must not reject the document merely because its type is a union with a default.
 const edited=editAvroNode(doc,'/fields/0/type','["null","long"]');
 expect(JSON.parse(exportAvroSchema(edited)).fields[0]!.type).toEqual(['null','long']);
});

test('US-007 default conformance: a mistyped primitive default keeps the report incomplete and blocks edits',()=>{
 const doc=importAvroSchema(record('{"name":"id","type":"int","default":"nope"}'),{id:'bad-int-default'});
 const inspected=inspectAvro(doc);
 expect(inspected.valid).toBe(true);
 expect(inspected.complete).toBe(false);
 expect(codes(inspected)).toContain('AVRO_VALIDATOR_LIMIT');
 expect(inspected.diagnostics.some(d=>d.code==='AVRO_VALIDATOR_LIMIT'&&d.path.endsWith('/fields/0/default'))).toBe(true);
 expect(()=>editAvroNode(doc,'/fields/0/default','3')).toThrow('All present semantics');
});

test('US-007 default conformance: an enum default outside its symbols is incomplete, an in-bounds one stays complete',()=>{
 const enumField=(symbol:string)=>`{"name":"s","type":{"type":"enum","name":"E","symbols":["A","B"]},"default":${JSON.stringify(symbol)}}`;
 const outside=inspectAvro(importAvroSchema(record(enumField('C')),{id:'bad-enum-default'}));
 expect(outside.valid).toBe(true);
 expect(outside.complete).toBe(false);
 expect(codes(outside)).toContain('AVRO_VALIDATOR_LIMIT');
 const inside=inspectAvro(importAvroSchema(record(enumField('A')),{id:'ok-enum-default'}));
 expect(inside.valid).toBe(true);
 expect(inside.complete).toBe(true);
 expect(codes(inside)).not.toContain('AVRO_VALIDATOR_LIMIT');
});

test('US-007-AC3 default conformance: an in-range int default keeps the report complete',()=>{
 const doc=importAvroSchema(record('{"name":"n","type":"int","default":7}'),{id:'in-range-int-default'});
 const inspected=inspectAvro(doc);
 expect(inspected.valid).toBe(true);
 expect(inspected.complete).toBe(true);
 expect(codes(inspected)).not.toContain('AVRO_VALIDATOR_LIMIT');
 const edited=editAvroNode(doc,'/fields/0/default','8');
 expect(JSON.parse(exportAvroSchema(edited)).fields[0]!.default).toBe(8);
});

test('CONTRACT-007 admission runs the semantic validator: nonconforming defaults surface instead of dropping semantics',()=>{
 const doc=importAvroSchema(record('{"name":"id","type":"int","default":"nope"}'),{id:'admission-defaults'});
 const checked=validateDocument(doc,avroRegistry());
 expect(checked.valid).toBe(true);
 expect(codes(checked)).toContain('AVRO_VALIDATOR_LIMIT');
 // Present semantics were validated by the admitted callback, so nothing is left silently unchecked.
 expect(codes(checked)).not.toContain('SEMANTICS_UNCHECKED');
});