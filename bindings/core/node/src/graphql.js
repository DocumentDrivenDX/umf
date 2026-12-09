import {encodeWire,fromWire,resultError} from './wire.js';

export const GRAPHQL_PROFILE='umf.graphql-wire/1';

/** Bind the current public GraphQL API to the Rust wire engine and host callback bridge. */
export function createGraphqlOperations(addon,ErrorType=Error,controlDispatcher){
 if(typeof addon?.executeGraphqlWire!=='function'||typeof addon?.executeGraphqlEditWire!=='function')throw new TypeError('A Rust GraphQL wire engine is required');
 const run=(op,fields)=>{
  const request={profile:GRAPHQL_PROFILE,op:`graphql.${op}`,...fields};
  const wire=encodeWire(request);
  const response=JSON.parse(addon.executeGraphqlWire(wire,controlDispatcher));
  const error=resultError(response);
  if(error)throw new ErrorType(error.code,error.message,error.path);
  return fromWire(JSON.parse(response.wire));
 };
 const editGraphqlAst=(document,edit)=>{
  if(typeof edit!=='function')throw new TypeError('GraphQL AST editor must be callable');
  let callbackThrew=false,callbackError;
  const dispatcher=astWire=>{
   try{
    const ast=fromWire(JSON.parse(astWire));
    const edited=edit(ast);
    return encodeWire(edited);
   }catch(error){callbackThrew=true;callbackError=error;throw error;}
  };
  const request={profile:GRAPHQL_PROFILE,op:'graphql.editAstHost',document};
  const response=JSON.parse(addon.executeGraphqlEditWire(encodeWire(request),dispatcher,controlDispatcher));
  if(callbackThrew)throw callbackError;
  const error=resultError(response);
  if(error)throw new ErrorType(error.code,error.message,error.path);
  return fromWire(JSON.parse(response.wire));
 };
 return Object.freeze({
  profile:GRAPHQL_PROFILE,
  capabilities:Object.freeze({profile:GRAPHQL_PROFILE,sdl:true,ast:true,callbackEdits:true,complete:false}),
  importGraphqlSchema(source,options){const {id,mode}=options;return run('import',{source,id,...(mode===undefined?{}:{mode})});},
  inspectGraphql(document){return run('validate',{document});},
  exportGraphqlSchema(document){return run('export',{document});},
  getGraphqlAst(document){return run('getAst',{document});},
  editGraphqlAst,
  exportGraphqlBundle(document){return run('exportBundle',{document});},
 });
}
