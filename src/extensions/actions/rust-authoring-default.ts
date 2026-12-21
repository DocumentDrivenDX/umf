// SPDX-License-Identifier: MIT OR Apache-2.0
import {UmfError,type Document,type Validation} from '../../model/types';
import {copyJson} from '../../model/json';
import {RegistryBase} from '../../registry/base';
import type {KindRegistration} from '../../registry/kind-runtime';
import {actionCallerSemanticValidator} from './native-semantic-owner';
import type {Action,ActionAssessment,ActionIdentity,ActionInspection,ActionExecutorProfile} from './types';

type Engine = {
 inspectActions(source:Document):unknown;
 declareAction(source:Document,module:string,action:Action):unknown;
 editAction(source:Document,identity:ActionIdentity,replacement:Action):unknown;
 assessAction(source:Document,identity:ActionIdentity,profile:ActionExecutorProfile):unknown;
};
type ValidateRegistry=(source:Document,registrations:KindRegistration[])=>Validation;
const CONTROL = new Set(['RESOURCE_LIMIT','CANCELLED','METER_FAILURE','CANCELLATION_CHECK_FAILURE','CLOCK_CAPABILITY_REQUIRED','DEADLINE','DEADLINE_EXCEEDED']);
function actionRegistryDiagnostics(source:Document,registry:RegistryBase,validateWithRuntime:ValidateRegistry) {
 if (!(registry instanceof RegistryBase)) throw new UmfError('ACTION_STRUCTURE','Explicit action semantic registration is required');
 const registrations=registry.registrations().map(registration=>{
  const semantics=actionCallerSemanticValidator(registration.semantics,registration.manifest);
  return {manifest:registration.manifest,...(registration.kinds===undefined?{}:{kinds:registration.kinds}),...(semantics?{semantics:semantics as NonNullable<KindRegistration['semantics']>}:{})};
 });
 const runtime=registry.kindRuntime;
 return (runtime?runtime.validateDocument(source,registrations):validateWithRuntime(source,registrations)).diagnostics;
}
function translate<T>(isNative:(error:unknown)=>boolean,operation:()=>T):T {
 try{return operation();}catch(error){
  if(!isNative(error))throw error;
  const native=error as {code?:unknown;message?:unknown;path?:unknown};
  if(typeof native.code!=='string'||!native.code.startsWith('ACTION_')&&!['LIMIT','INVALID_DOCUMENT','REFERENCE'].includes(native.code))throw error;
  throw new UmfError(native.code,String(native.message??''),typeof native.path==='string'?native.path:'');
 }
}
export function createActionAuthoringRustDefault(createEngine:()=>Engine,isNative:(error:unknown)=>boolean,validateWithRuntime:ValidateRegistry) {
 let engine:Engine|undefined;
 const get=()=>engine??=createEngine();
 const hostValid=(source:Document,registry:RegistryBase):void=>{
  const failure=actionRegistryDiagnostics(source,registry,validateWithRuntime).find(d=>d.severity==='error');
  if(failure)throw new UmfError(failure.code,failure.message,failure.path);
 };
 const mergeHostValidation=(inspection:ActionInspection,registry:RegistryBase):ActionInspection=>{
  const out=copyJson(inspection) as unknown as ActionInspection;
  // The native engine validates against its pinned resource manifest, so for umf.ddd content it
  // reports "version unavailable"/"separately interpreted profile" warnings even when the caller's
  // registry registered real DDD semantics that interpret the payload through the host validation
  // merged below. Reconcile only those two exact native diagnostics, and only for element content
  // an inspected action actually binds through `dddOperation` (the frozen explicit-ddd-binding case).
  // Any other registered semantics — including a no-op validator over another vocabulary — must not
  // silence unchecked meanings; CONTRACT-900 keeps every remaining diagnostic visible.
  const registrations=registry.registrations();
  const declaredVersion=(id:string):string|undefined=>{const entry=(out.source.vocabularies as Record<string,unknown>|undefined)?.[id];return entry&&typeof entry==='object'&&typeof (entry as {version?:unknown}).version==='string'?(entry as {version:string}).version:undefined;};
  const dddVersion=declaredVersion('umf.ddd');
  const dddInterpreted=dddVersion!==undefined&&registrations.some(registration=>registration.manifest.id==='umf.ddd'&&registration.manifest.version===dddVersion&&registration.semantics!==undefined);
  const dddBoundPaths=new Set<string>();
  if(dddInterpreted){
   const modules=(out.source.modules??[])as readonly {id?:unknown;elements?:readonly {id?:unknown}[];extensions?:Record<string,unknown>}[];
   modules.forEach((module,moduleIndex)=>{
    const actions=(module.extensions?.['umf.actions'] as {actions?:unknown}|undefined)?.actions;
    if(!Array.isArray(actions))return;
    for(const action of actions){
     const operation=(action as {dddOperation?:{module?:unknown;element?:unknown}}|null)?.dddOperation;
     if(!operation||typeof operation.module!=='string'||typeof operation.element!=='string')continue;
     const targetIndex=modules.findIndex(candidate=>candidate.id===operation.module);
     if(targetIndex<0)continue;
     const elementIndex=(modules[targetIndex]?.elements??[]).findIndex(element=>element.id===operation.element);
     if(elementIndex>=0)dddBoundPaths.add(`/modules/${targetIndex}/elements/${elementIndex}/extensions/umf.ddd`);
    }
   });
  }
  out.validation.diagnostics=out.validation.diagnostics.filter(diagnostic=>{
   if(!dddInterpreted||dddBoundPaths.size===0)return true;
   if(diagnostic.code==='UNKNOWN_EXTENSION'&&diagnostic.path==='/vocabularies/umf.ddd')return diagnostic.message!=='Exact extension version unavailable; content retained';
   return !(diagnostic.code==='ACTION_UNCHECKED'&&diagnostic.message==='Referenced native meaning requires a separately interpreted action profile'&&dddBoundPaths.has(diagnostic.path));
  });
  const existing=new Set(out.validation.diagnostics.map(d=>`${d.code}\0${d.path}\0${d.severity}`));
  for(const diagnostic of actionRegistryDiagnostics(out.source,registry,validateWithRuntime))if(!existing.has(`${diagnostic.code}\0${diagnostic.path}\0${diagnostic.severity}`))out.validation.diagnostics.push(diagnostic);
  out.validation.valid=!out.validation.diagnostics.some(d=>d.severity==='error');
  out.validation.complete=out.validation.valid&&!out.validation.diagnostics.some(d=>d.severity==='warning');
  return out;
 };
 const requireRegistry=(registry:RegistryBase)=>{
  if(!(registry instanceof RegistryBase)||!registry.get('umf.actions','0.1.0')?.semantics) throw new UmfError('ACTION_STRUCTURE','Explicit action semantic registration is required');
 };
 return Object.freeze({
  inspectActions:(source:Document,registry:RegistryBase)=>translate(isNative,()=>{requireRegistry(registry);return mergeHostValidation(get().inspectActions(source) as ActionInspection,registry);}),
  declareAction:(source:Document,module:string,action:Action,registry:RegistryBase)=>translate(isNative,()=>{requireRegistry(registry);hostValid(source,registry);const next=get().declareAction(source,module,action) as Document;hostValid(next,registry);return next;}),
  editAction:(source:Document,identity:ActionIdentity,replacement:Action,registry:RegistryBase)=>translate(isNative,()=>{requireRegistry(registry);hostValid(source,registry);const next=get().editAction(source,identity,replacement) as Document;hostValid(next,registry);return next;}),
  assessAction:(source:Document,identity:ActionIdentity,profile:ActionExecutorProfile,registry:RegistryBase)=>translate(isNative,()=>{requireRegistry(registry);hostValid(source,registry);const assessment=get().assessAction(source,identity,profile) as ActionAssessment;
   // Caller validators may report warnings exactly at declared obligations or their
   // dependencies; those warnings block declared compatibility like capability claims.
   const relevant=actionRegistryDiagnostics(source,registry,validateWithRuntime).filter(diagnostic=>diagnostic.severity==='warning'&&assessment.outcomes.some(outcome=>outcome.path!==''&&(diagnostic.path===outcome.path||diagnostic.path.startsWith(outcome.path+'/'))));
   if(!relevant.length)return assessment;
   return {...assessment,declaredCompatible:false,diagnostics:[...assessment.diagnostics,...relevant.filter(diagnostic=>!assessment.diagnostics.some(existing=>existing.code===diagnostic.code&&existing.path===diagnostic.path&&existing.severity===diagnostic.severity))]};
  }),
 });
}
