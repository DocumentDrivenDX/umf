// SPDX-License-Identifier: MIT OR Apache-2.0
import {inspectHandlerState,inspectionFailure,armCleanupCommandTimeout,settlementInspectionFailure,type CleanupInspectionReason} from './sandbox-state';
import {ReferenceHandlerLaunchOwner} from './launch-owner';
import {createHash} from 'node:crypto';
import {copyJson} from '../../src/model/json';
import {exactJsonNumberToken} from '../../src/model/internal/json-number';
import {UmfError} from '../../src/model/types';
import {createReferenceHandlerTimingEmitter,type ReferenceHandlerTimingObservation,type ReferenceHandlerTimingObserver} from './timing';

/** Host-only isolated runtime; trusted deployment admission lives in handlers.ts. */
export const referenceHandlerImage='mcr.microsoft.com/playwright@sha256:eff16c30e6f3f4af0a03fa4b706120d5e9b0891c344a27d64559aff5900a4a27';
export type ReferenceHandlerOperation='read'|'exists'|'linked'|'create'|'set'|'delete'|'link'|'unlink';
const confinement=['--pull=never','--network=none','--read-only','--user','65534:65534','--cap-drop=ALL','--security-opt=no-new-privileges','--pids-limit=32','--memory=128m','--memory-swap=128m','--cpus=1','--ipc=none','--log-driver=none','--entrypoint','/usr/bin/env'] as const;
const runtime=['-i','HOME=/nonexistent','PATH=/usr/local/bin:/usr/bin:/bin','/usr/bin/timeout','--signal=KILL','10s','node','--max-old-space-size=64'] as const;
export type ReferenceHandlerObservation={stage:'cleanup-diagnostic';container:string;reason:CleanupInspectionReason;initialState:{ExitCode:number;OOMKilled:boolean;Running:boolean}|null;finalState:{ExitCode:number;OOMKilled:boolean;Running:boolean}|null;elapsedMs:number;cleanupConfirmed:true}|{stage:'started';container:string}|{stage:'pending-cleanup';container:string;owner:string;cleanupConfirmed:false}|{stage:'finished';container:string;exitCode:number;oomKilled:boolean;cleanupConfirmed:true;initialState:{ExitCode:number;OOMKilled:boolean;Running:boolean}|null;attachExitCode:number|null;attachExitedBeforeInspect:boolean};
const operations=new Set<ReferenceHandlerOperation>(['read','exists','linked','create','set','delete','link','unlink']);
function protocolJson(value:unknown):string {
 return JSON.stringify(value,(_key,item)=>typeof item==='number'
  ? (JSON as typeof JSON & {rawJSON(token:string):unknown}).rawJSON(exactJsonNumberToken(item))
  : item);
}
// The isolated bootstrap mirrors the number encoding without loading host modules.
const bootstrap=String.raw`
const readline=require('node:readline');
const lines=readline.createInterface({input:process.stdin});
let configuration, pending, sequence=0;
process.stdout.write(JSON.stringify({kind:'ready',id:0,token:process.argv[1]})+'\n');
function emit(message){
 const line=JSON.stringify({...message,token:configuration.token},(_key,value)=>{
  if(typeof value!=='number')return value;
  if(!Number.isFinite(value))throw Error('Non-finite number requires tagged encoding');
  if(Object.is(value,-0))return JSON.rawJSON('-0');
  if(Number.isInteger(value)&&!Number.isSafeInteger(value))return JSON.rawJSON(BigInt(value).toString());
  return value;
 });
 process.stdout.write(line+'\n');
}
lines.on('line',async line=>{
 if(configuration){const response=JSON.parse(line);if(!pending||response.token!==configuration.token||response.id!==sequence)throw Error('Invalid supervisor response');const resolve=pending;pending=undefined;resolve(response);return;}
 configuration=JSON.parse(line);
 const gateway=Object.fromEntries(['read','exists','linked','create','set','delete','link','unlink'].map(operation=>[operation,async(...args)=>{
  if(pending)throw Error('Concurrent gateway calls are forbidden');
  const response=await new Promise(resolve=>{pending=resolve;emit({kind:'call',id:++sequence,operation,args});});
  if(!response.ok)throw Error('Gateway refused');return response.value;
 }]));
 try{const execute=new (Object.getPrototypeOf(async function(){}).constructor)('inputs','gateway',configuration.source);const outputs=await execute(configuration.inputs,gateway);if(pending)throw Error('Handler returned with an outstanding gateway call');emit({kind:'result',id:sequence+1,outputs});lines.close();process.stdin.destroy();}
 catch(error){emit({kind:'failure',id:sequence+1});process.exitCode=1;lines.close();process.stdin.destroy();}
});`;
export function referenceHandlerBuild(source:string):string{
 return createHash('sha256').update(JSON.stringify([referenceHandlerImage,confinement,runtime,bootstrap,source])).digest('hex');
}
export interface ReferenceHandlerProgram {id:string;version:string;build:string;source:string}
/** Each attempt owns a private stdin/stdout channel and only its own disposable container. */
export async function runReferenceHandler(program:ReferenceHandlerProgram,inputs:unknown,dispatch:(operation:ReferenceHandlerOperation,args:unknown[])=>unknown,timeoutMs=5000,observe?:(observation:ReferenceHandlerObservation)=>void,timingObserve?:ReferenceHandlerTimingObserver):Promise<unknown>{
 const timing=createReferenceHandlerTimingEmitter(timingObserve);timing('attempt-entered');
 program=copyJson(program) as unknown as ReferenceHandlerProgram;
 if(Object.keys(program).sort().join(',')!=='build,id,source,version'||typeof program.id!=='string'||!program.id||program.id.length>256||typeof program.version!=='string'||!program.version||program.version.length>256||typeof program.source!=='string'||program.source.length>65536||program.build!==referenceHandlerBuild(program.source))throw new UmfError('ACTION_HANDLER_PROFILE','Exact reviewed handler build required');
 if(!Number.isInteger(timeoutMs)||timeoutMs<1||timeoutMs>10000)throw new UmfError('LIMIT','Qualified handler time bound required');
 const copiedInputs=copyJson(inputs),token=crypto.randomUUID(),name='umf-actions-handler-'+crypto.randomUUID();
 timing('owner-acquire-start');const owner=await ReferenceHandlerLaunchOwner.acquire(name,{...process.env});timing('owner-acquire-complete');const dockerEnvironment=owner.environment,deadline=performance.now()+timeoutMs;timing('execution-deadline-start');
 timing('container-create-dispatched');const creator=Bun.spawn(['docker','create','--name',name,...confinement,'-i',referenceHandlerImage,...runtime,'-e',bootstrap,token],{stdin:'ignore',stdout:'pipe',stderr:'pipe',env:dockerEnvironment});
 const start=(cid:string)=>{timing('container-start-dispatched');return Bun.spawn(['docker','start','-a','-i',cid],{stdin:'pipe',stdout:'pipe',stderr:'pipe',env:dockerEnvironment});};
 let child:ReturnType<typeof start>|undefined,containerId:string|undefined;let stderr:Promise<void>=Promise.resolve();
 const abort=(code:string,message:string):never=>{throw new UmfError(code,message);};
 const protocolCopy=(value:unknown)=>{try{return copyJson(value);}catch(error){if(error instanceof UmfError&&error.code==='LIMIT')throw error;return abort('FRAME_ACCESS','Handler payload is outside qualified JSON profile');}};
 let timer:ReturnType<typeof setTimeout>|undefined;
 let active=true,naturalEof=false,attachExitCode:number|null=null,timeoutReported=false;
 const reportElapsedDeadline=()=>{if(!timeoutReported&&performance.now()>=deadline){timeoutReported=true;timing('execution-timeout');}};
 const withinDeadline=()=>{if(!active||performance.now()>=deadline){reportElapsedDeadline();active=false;abort('LIMIT','Handler absolute time bound exceeded');}};
 const timeout=new Promise<never>((_,reject)=>{timer=setTimeout(()=>{reportElapsedDeadline();active=false;creator.kill();child?.kill();reject(new UmfError('LIMIT','Handler time bound exceeded'));},timeoutMs);});
 const write=(value:unknown)=>{let line:string;try{line=protocolJson(value)+'\n';}catch{return abort('FRAME_ACCESS','Handler payload is outside qualified JSON profile');}if(line.length>131072)abort('LIMIT','Supervisor message exceeds bound');// A handler that closed its stdin (or exited) can no longer receive the response: a protocol failure, not a host crash.
 try{child!.stdin!.write(line);const flushed=child!.stdin!.flush();if(flushed instanceof Promise)flushed.catch(()=>{});}catch{abort('FRAME_ACCESS','Handler closed its protocol channel');}};
 // Drain stderr with a hard bound; do not retain or expose handler-controlled diagnostics.
 const execute=(async()=>{
  const [created,_diagnostics,creationExit]=await Promise.all([new Response(creator.stdout).text(),new Response(creator.stderr).text(),creator.exited]);if(creationExit!==0||!/^[0-9a-f]{64}\n?$/.test(created))abort('LIMIT','Handler creation acknowledgement unavailable');timing('container-create-acknowledged');const cid=created.trim();withinDeadline();await owner.acknowledge(cid);containerId=cid;withinDeadline();
  child=start(cid);void child.exited.then(code=>{attachExitCode=code;},()=>{});
  stderr=(async()=>{let size=0;for await(const chunk of child!.stderr as ReadableStream<Uint8Array>){size+=chunk.byteLength;if(size>65536)abort('LIMIT','Handler stderr exceeds bound');}})();
  const consume=(async()=>{
  try{observe?.(Object.freeze({stage:'started' as const,container:name}));}catch{/* Instrumentation must not change execution. */}withinDeadline();
  const decoder=new TextDecoder('utf-8',{fatal:true});const decode=(chunk?:Uint8Array,stream=false)=>{try{return decoder.decode(chunk,{stream});}catch{return abort('FRAME_ACCESS','Malformed UTF-8 handler protocol');}};let buffered='',total=0,sequence=0,result:unknown,finished=false,ready=false,reportedFailure=false;
  for await(const chunk of child!.stdout as ReadableStream<Uint8Array>){withinDeadline();total+=chunk.byteLength;if(total>1048576)abort('LIMIT','Handler channel exceeds bound');buffered+=decode(chunk,true);if(buffered.length>131072)abort('LIMIT','Handler message exceeds bound');
   let newline:number;while((newline=buffered.indexOf('\n'))>=0){withinDeadline();const line=buffered.slice(0,newline);buffered=buffered.slice(newline+1);let message:any,canonical:string;try{message=JSON.parse(line);canonical=protocolJson(message);}catch{return abort('FRAME_ACCESS','Malformed handler protocol');}
    if(!ready){if(!message||canonical!==line||Object.keys(message).sort().join(',')!=='id,kind,token'||message.kind!=='ready'||message.id!==0||message.token!==token)abort('FRAME_ACCESS','Authenticated bootstrap readiness required');ready=true;timing('protocol-ready');withinDeadline();write({source:program.source,inputs:copiedInputs,token});continue;}
    if(!active||finished||!message||Array.isArray(message)||canonical!==line||message.token!==token||message.id!==sequence+1)abort('FRAME_ACCESS','Unauthenticated or out-of-order handler protocol');
    if(message.kind==='call'){
     if(++sequence>256)abort('LIMIT','Handler operation bound exceeded');
     if(Object.keys(message).some(key=>!['kind','id','token','operation','args'].includes(key))||!operations.has(message.operation)||!Array.isArray(message.args))abort('FRAME_ACCESS','Undeclared handler gateway operation');
     const value=dispatch(message.operation,protocolCopy(message.args) as unknown[]);if(value&&typeof (value as {then?:unknown}).then==='function')abort('FRAME_ACCESS','Only synchronous bounded candidate gateway dispatch is qualified');withinDeadline();write({id:sequence,token,ok:true,...(value===undefined?{}:{value:copyJson(value)})});
    }else if(message.kind==='result'){
     if(Object.keys(message).some(key=>!['kind','id','token','outputs'].includes(key))||!Object.hasOwn(message,'outputs'))abort('FRAME_ACCESS','Exact handler result required');
     result=protocolCopy(message.outputs);finished=true;timing('handler-result-received');try{child!.stdin!.end();}catch{/* The handler may already have closed its side. */}
    }else if(message.kind==='failure'&&Object.keys(message).sort().join(',')==='id,kind,token'){
     // The bootstrap exits right after reporting failure. Drain to EOF like a result so cleanup inspects a settled
     // container: inspecting mid-exit can outlast the inspection budget and misreport the failure as LIMIT.
     reportedFailure=true;finished=true;try{child!.stdin!.end();}catch{/* The handler may already have closed its side. */}
    }else abort('FRAME_ACCESS','Handler failed or sent unknown protocol');
   }
  }
  naturalEof=true;buffered+=decode();if(buffered||!finished)abort('FRAME_ACCESS','Incomplete handler protocol');
  const exit=await child!.exited;withinDeadline();if(reportedFailure)abort('FRAME_ACCESS','Handler failed or sent unknown protocol');if(exit!==0)abort('FRAME_ACCESS','Handler exited unsuccessfully');return result;
  })();return (await Promise.all([consume,stderr]))[0];
 })();
 let result:unknown,failure:unknown,failed=false,observation:Extract<ReferenceHandlerObservation,{stage:'finished'}>|undefined;
 try{result=await Promise.race([execute,timeout]);}catch(error){failed=true;failure=error;}
 finally{
  active=false;if(timer)clearTimeout(timer);creator.kill();if(!naturalEof)child?.kill();timing('cleanup-started');
  if(!containerId){timing('cleanup-unconfirmed');try{observe?.(Object.freeze({stage:'pending-cleanup',container:name,owner:owner.record.owner,cleanupConfirmed:false}));}catch{}failed=true;failure=new UmfError('LIMIT','Creation ownership requires operator reconciliation');}
  else{
  // Inspect only this owned container, then force removal and independently
  // confirm absence. No auto-remove race can erase the native OOM observation.
  const clients=new Set<ReturnType<typeof Bun.spawn>>();let cleanupTimer:ReturnType<typeof setTimeout>|undefined;
  const cleanupDeadline=performance.now()+2000;let cancelled=false;
  const guard=()=>{if(cancelled||performance.now()>=cleanupDeadline)abort('LIMIT','Owned handler cleanup timed out');};
  const docker=async(args:string[],maximumMs=2000,optionalSettlement=false)=>{
   guard();const client=Bun.spawn(['docker',...args],{stdout:'pipe',stderr:'pipe',env:dockerEnvironment});clients.add(client);
   let commandTimer:ReturnType<typeof setTimeout>|undefined;
   try{const collected=Promise.all([new Response(client.stdout).text(),new Response(client.stderr).text(),client.exited]);
    const [stdout,stderr,exit]=await Promise.race([collected,new Promise<never>((_,reject)=>{commandTimer=armCleanupCommandTimeout(maximumMs,cleanupDeadline-performance.now(),optionalSettlement,error=>{client.kill();reject(error);});})]);
    guard();return {stdout:stdout.trim(),stderr,exit};
   }finally{if(commandTimer)clearTimeout(commandTimer);clients.delete(client);client.kill();}
  };
  const cleanup=(async()=>{
   let state:{ExitCode:number;OOMKilled:boolean;Running:boolean}|undefined,invalidState=false,inspectionReason:CleanupInspectionReason|undefined;
   const attachExitedBeforeInspect=attachExitCode!==null;
   try{const inspected=await docker(['inspect','--format','{{json .State}}',containerId!],500);
    const parsed=inspectHandlerState('initial',inspected);if('state'in parsed)state=parsed.state;else{inspectionReason=parsed.reason;if(inspected.exit===0||!failed)invalidState=true;}
   }catch(error){inspectionReason=inspectionFailure('initial',error);invalidState=true;}
   const initialState=state?{ExitCode:state.ExitCode,OOMKilled:state.OOMKilled,Running:state.Running}:null;
   // EOF can precede Docker's terminal-state publication. Preserve the protocol
   // failure while allowing native OOM state to settle; reserve half the existing
   // cleanup budget for removal and ownership release.
   // Docker may publish the killed exit before its OOM flag. Exit 137 alone
   // never proves OOM: retain the original failure unless native OOM is observed.
   const pendingNativeState=()=>state?.Running||(failed&&state?.ExitCode===137&&!state.OOMKilled);
   if(naturalEof&&!invalidState&&pendingNativeState()){
    const settleUntil=cleanupDeadline-1000;
    while(pendingNativeState()&&performance.now()<settleUntil){
     await new Promise(resolve=>setTimeout(resolve,Math.min(10,Math.max(0,settleUntil-performance.now()))));
     const remaining=settleUntil-performance.now();if(remaining<=0)break;
     try{const inspected=await docker(['inspect','--format','{{json .State}}',containerId!],remaining,true);
      const parsed=inspectHandlerState('settlement',inspected);
      if('reason'in parsed){inspectionReason=parsed.reason;invalidState=true;break;}
      state=parsed.state;
     }catch(error){
      // An optional final poll may exhaust its own settlement window. Keep the
      // last validated state; other inspection failures still fail closed.
      const reason=settlementInspectionFailure(error);if(reason===undefined)break;
      inspectionReason=reason;invalidState=true;break;
     }
    }
   }
   guard();await docker(['rm','-f',containerId!]);
   guard();const remaining=await docker(['container','ls','--all','--quiet','--filter','id='+containerId!]);
   if(remaining.exit!==0||remaining.stdout)abort('LIMIT','Owned handler removal could not be confirmed');
   await Promise.allSettled([stderr,child?.exited,creator.exited]);guard();
   await owner.release();guard();
   if(invalidState){try{observe?.(Object.freeze({stage:'cleanup-diagnostic' as const,container:name,reason:inspectionReason??'initial-error',initialState,finalState:state??null,elapsedMs:2000-(cleanupDeadline-performance.now()),cleanupConfirmed:true as const}));}catch{}abort('LIMIT','Owned handler state could not be verified');}
   observation={stage:'finished',container:name,exitCode:state?.Running?-1:state?.ExitCode??-1,oomKilled:state?.Running===false&&state.OOMKilled,cleanupConfirmed:true,initialState,attachExitCode,attachExitedBeforeInspect};
  })();
  try{await Promise.race([cleanup,new Promise<never>((_,reject)=>{cleanupTimer=setTimeout(()=>{cancelled=true;for(const client of clients)client.kill();reject(new UmfError('LIMIT','Owned handler cleanup timed out'));},Math.max(1,cleanupDeadline-performance.now()));})]);timing('cleanup-confirmed');}catch(error){timing('cleanup-unconfirmed');throw error;}finally{cancelled=true;child?.kill();if(cleanupTimer)clearTimeout(cleanupTimer);}

  }
 }
 if(observation){try{observe?.(Object.freeze({...observation}));}catch{/* Instrumentation must not change the completed attempt. */}}
 if(observation?.oomKilled)throw new UmfError('LIMIT','Native handler memory bound exceeded');
 if(failed)throw failure;
 return result;
}
