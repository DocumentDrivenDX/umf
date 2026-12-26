// SPDX-License-Identifier: MIT OR Apache-2.0
// The behaviour of each CONTRACT-030 rule is in fixtures/tablespec/*.cases.json. This check covers the
// TypeScript host: split bundles survive UMF document serialization before and after an edit.
import {test,expect} from 'bun:test';
import {importTableSpecBundle,exportTableSpecBundle,editTableSpecColumn,readDocument,writeDocument} from '../../src/index-node-v4';
const files={
 'table.yaml':'version: "1.0"\ntable_name: t\nfuture: 9007199254740993\n',
 'columns/z.yaml':'column:\n  name: z\n  data_type: INTEGER\n  derivation: {strategy: inline}\nderivation: {strategy: base_column}\nfutureSibling: true\n',
 'columns/a.yaml':'column: {name: a, data_type: VARCHAR, length: 80}\n',
 'notes.txt':'opaque future file\n',
};
test('CONTRACT-030 host split documents survive JSON and YAML serialization',()=>{
 const d=importTableSpecBundle(files,{id:'split'});
 for(const format of ['json','yaml'] as const)expect(exportTableSpecBundle(readDocument(writeDocument(d,format),format))).toEqual(files);
 const edited=editTableSpecColumn(d,1,{data_type:{kind:'string',value:'DECIMAL'}}),output=exportTableSpecBundle(edited);
 for(const format of ['json','yaml'] as const)expect(exportTableSpecBundle(readDocument(writeDocument(edited,format),format))).toEqual(output);
 expect(exportTableSpecBundle(d)).toEqual(files);
});
