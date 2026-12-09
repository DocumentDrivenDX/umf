import assert from 'node:assert/strict';
import {importJsonSchema as tsImport, inspectJsonSchema as tsInspect} from '/Users/erik/.codex/worktrees/rust-binding-spike/umf/src/adapters/json-schema/index.ts';
import {createJsonSchemaEngine} from '/private/tmp/umf-json-schema-ap-node-package/index.js';
import {createHash} from 'node:crypto';
import {readFile, writeFile} from 'node:fs/promises';
const engine = createJsonSchemaEngine();
const baseUri = 'https://schemas.example.test/additional-properties.json';
const cases = [
  ['additional-properties-false', '{"type":"object","properties":{"known":{"type":"string"}},"additionalProperties":false}'],
  ['additional-properties-schema-valued', '{"type":"object","properties":{"known":{"type":"string"}},"additionalProperties":{"type":"integer","minimum":1}}'],
  ['nested-additional-properties-false', '{"type":"object","properties":{"child":{"type":"object","additionalProperties":false}}}'],
  ['nested-additional-properties-schema-valued', '{"type":"object","properties":{"child":{"type":"object","additionalProperties":{"type":"integer","minimum":1}}}}'],
  ['unsupported-schema-keyword-remains-incomplete', '{"type":"object","additionalProperties":{"pattern":"x"}}'],
];
const results = cases.map(([id,schema]) => {
  const ts = tsInspect(tsImport(schema, {id:`urn:umf:r8:${id}`, baseUri}));
  const native = engine.inspectJsonSchema({umf:'0.10.0',id:`urn:umf:r8:${id}`,vocabularies:{'umf.json-schema':{version:'0.1.0'}},modules:[{id:'schema',namespace:baseUri,elements:[{id:'schema',extensions:{'umf.json-schema':{dialect:'https://json-schema.org/draft/2020-12/schema',baseUri,root:engine.parseNativeJson(schema),resources:{}}}}]}]});
  const summarize = value => ({valid:value.valid,complete:value.complete,diagnostics:value.diagnostics.map(({code,path,severity})=>({code,path,severity}))});
  if (!id.startsWith('unsupported-')) assert.deepEqual(summarize(native), summarize(ts), id);
  return {id,typescript:summarize(ts),rustNode:summarize(native)};
});
assert(results.slice(0,4).every(item => item.typescript.valid && item.typescript.complete && item.typescript.diagnostics.length === 0));
assert(!results[4].rustNode.complete && results[4].rustNode.diagnostics.some(item => item.code === 'JSON_SCHEMA_VALIDATOR_LIMIT'));
const record = {format:'umf.r8-json-schema-additional-properties-node/1',status:'pass',runtime:{bun: Bun.version,node:process.version},cases:results};
await writeFile('/private/tmp/umf-json-schema-additional-properties-node.json',JSON.stringify(record,null,2)+'\n');
console.log(JSON.stringify({cases:results.length,pass:true},null,2));
