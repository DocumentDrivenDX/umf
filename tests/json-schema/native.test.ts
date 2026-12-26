// SPDX-License-Identifier: MIT OR Apache-2.0
// @covers US-002-AC1
// The behaviour of each CONTRACT-002 rule is in fixtures/json-schema/*.cases.json. These checks compare
// exported schemas with an independent third-party validator, which the shared fixture corpus cannot call.
import {test,expect} from 'bun:test';
import Ajv2020 from 'ajv/dist/2020';
import {importJsonSchema,exportJsonSchema,editJsonSchemaNode} from '../../src/index-node-v4';
import order from "../../fixtures/json-schema/order.schema.json";
const options={id:'native-test',baseUri:'https://example.test/order'};

test('an edited native export is enforced by an independent validator',()=>{
 const edited=editJsonSchemaNode(importJsonSchema(JSON.stringify(order),options),'/properties/amount/minimum','10');
 const ajv=new Ajv2020({strict:false});
 expect(ajv.compile(JSON.parse(exportJsonSchema(edited)))({id:'A',amount:5,lines:[]})).toBe(false);
});

test('nested identity cases agree with an independent validator',()=>{
 const separate={$defs:{a:{$id:'https://e.test/a/',$defs:{x:{$id:'c'}}},b:{$id:'https://e.test/b/',$defs:{x:{$id:'c'}}}}};
 expect(new Ajv2020({strict:false}).compile(separate)({})).toBe(true);
 for(const schema of [
  {$ref:'https://e.test/a',$defs:{x:{$id:'https://e.test/a',type:'string'},y:{$id:'https://e.test/a#',type:'number'}}},
  {$ref:'https://e.test/d/c',$defs:{a:{$id:'https://e.test/d/',$defs:{b:{$id:'c',type:'string'}}},d:{$id:'https://e.test/d/c',type:'number'}}},
  {$id:'https://e.test/d/s',$ref:'c',$defs:{b:{$id:'c',type:'string'},d:{$id:'https://e.test/d/c',type:'number'}}},
 ])expect(()=>new Ajv2020({strict:false}).compile(schema)).toThrow('resolves to more than one schema');
});
