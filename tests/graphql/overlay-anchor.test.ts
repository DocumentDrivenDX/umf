// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import {importGraphqlSchema,exportGraphqlSchema,inspectGraphql,getGraphqlAst,readDocument,writeDocument} from '../../src/index-node-v4';

// A document whose every declaration is a retained overlay statement leaves no
// parseable declaration behind; the discardable anchor rescues it and must not
// survive into the kept AST, and schema mode must refuse it with a plain
// declaration diagnostic instead of an Apollo end-of-input artifact.
const OVERLAY_ONLY='extend directive @foo @bar\n';

test('overlay-only documents retain their statements and round trip in fragment mode',()=>{
 const doc=importGraphqlSchema(OVERLAY_ONLY,{id:'overlay-only',mode:'fragment'});
 expect(inspectGraphql(doc).complete).toBe(false);
 const kinds=getGraphqlAst(doc).definitions.map((definition:{kind:string})=>definition.kind);
 expect(kinds).toEqual(['DirectiveExtension']);
 expect(exportGraphqlSchema(doc)).toBe(OVERLAY_ONLY);
 const back=readDocument(writeDocument(doc,'yaml'),'yaml');
 expect(exportGraphqlSchema(back)).toBe(OVERLAY_ONLY);
});

test('schema mode refuses overlay-only documents with a declaration diagnostic',()=>{
 let message='';
 try{importGraphqlSchema(OVERLAY_ONLY,{id:'overlay-schema-mode'});}catch(error){message=String(error);}
 expect(message).toContain('at least one SDL declaration');
 expect(message).not.toContain('Unexpected');
 expect(message).not.toContain('expected definition');
});

test('genuine syntax errors stay errors beside the anchor',()=>{
 expect(()=>importGraphqlSchema('type Query {\nextend directive @foo @bar\n',{id:'broken-beside-overlay'})).toThrow();
});

test('a source-defined scalar named like the anchor is never cleared or duplicated',()=>{
 const source='scalar __UmfOverlayDocumentAnchor\nextend directive @foo @bar\n';
 const doc=importGraphqlSchema(source,{id:'anchor-name-collision',mode:'fragment'});
 const definitions=getGraphqlAst(doc).definitions as {kind:string;name?:{value:string}}[];
 expect(definitions.map(definition=>definition.kind)).toEqual(['ScalarTypeDefinition','DirectiveExtension']);
 expect(definitions.filter(definition=>definition.name?.value==='__UmfOverlayDocumentAnchor')).toHaveLength(1);
 expect(exportGraphqlSchema(doc)).toBe(source);
});