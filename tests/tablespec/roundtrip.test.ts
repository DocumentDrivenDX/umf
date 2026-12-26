// SPDX-License-Identifier: MIT OR Apache-2.0
// The behaviour of each CONTRACT-030 rule is in fixtures/tablespec/*.cases.json. These checks cover the
// TypeScript host: UMF document serialization around the operations and isolation of returned trees.
import {test,expect} from 'bun:test';
import {importTableSpec,exportTableSpec,getTableSpecColumn,editTableSpecColumn,readDocument,writeDocument} from '../../src/index-node-v4';
test('CONTRACT-030 host documents survive JSON and YAML serialization and returned trees are copies',async()=>{
 const source=await Bun.file('native/tablespec/sources/examples/providers.yaml').text(),d=importTableSpec(source,{id:'providers',format:'yaml'});
 for(const format of ['json','yaml'] as const)expect(exportTableSpec(readDocument(writeDocument(d,format),format))).toBe(source);
 const column=getTableSpecColumn(d,0);if(column.kind==='object')column.members.future={kind:'string',value:'changed'};
 expect(exportTableSpec(d)).toBe(source);
 const edited=editTableSpecColumn(d,0,{description:{kind:'string',value:'Edited'}});
 for(const format of ['json','yaml'] as const)expect(readDocument(writeDocument(edited,format),format)).toEqual(edited);
 expect(exportTableSpec(d)).toBe(source);
});
