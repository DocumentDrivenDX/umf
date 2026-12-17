// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {importSparkSchema,exportSparkSchema,inspectSpark,readDocument,writeDocument} from '../../src/index-node-v4';

const cases=await Bun.file('fixtures/spark/schema-cases.json').json();

test('US-017-AC1 full corpus: 47 native schema cases preserve source through both UMF serializations',()=>{
 let passed=0;for(const c of cases){if(['array-default','map-default'].includes(c.id)){expect(()=>importSparkSchema(JSON.stringify(c.input),{id:c.id})).toThrow();continue;}
 const doc=importSparkSchema(JSON.stringify(c.input),{id:c.id});expect(inspectSpark(doc).complete).toBe(false);for(const format of ['json','yaml'] as const)expect(exportSparkSchema(readDocument(writeDocument(doc,format),format))).toBe(exportSparkSchema(doc));passed++;}expect(passed).toBe(47);
},300000);
