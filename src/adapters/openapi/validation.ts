// SPDX-License-Identifier: MIT OR Apache-2.0
export function standaloneOpenapiObjectSchema(schema:unknown):any {
 if(Array.isArray(schema))return schema.map(standaloneOpenapiObjectSchema);
 if(schema&&typeof schema==='object')return Object.fromEntries(Object.entries(schema).map(([key,value])=>key==='$dynamicRef'&&value==='#meta'?['$ref','#/$defs/schema']:[key,standaloneOpenapiObjectSchema(value)]));
 return schema;
}
