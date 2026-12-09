"""Source-level native v5 acceptance for an isolated generated-read fixture.

The fixture root and DSN are supplied explicitly. The script inserts synthetic
`fixture-note-v5-*` rows and removes that prefix in a finally block.
"""
import argparse, asyncio, json, sys, time
import hashlib
from pathlib import Path
from contextlib import asynccontextmanager
import psycopg
from psycopg import sql
from umf_access.generated import AllowedConnectionFieldProfile, GeneratedConnectionRoute, GeneratedCursorScope, GeneratedForwardConnectionRequest, GeneratedNativeTableBinding
from umf_access.unified import AsyncSession, GeneratedNativeError, SessionIdentity, SessionPolicy
from umf_access_generated_executor import ExecutionScope, GeneratedFiles, GeneratedManifest, TargetBinding, TrustedArtifactRef, GeneratedReadAtom, prepare_generated

parser=argparse.ArgumentParser()
parser.add_argument('--fixture-root', default='/private/tmp/umf-v5-pg18-candidate-20261104')
parser.add_argument('--dsn', default='host=/private/tmp/umf-v5-pg18-socket-20261104 port=55441 user=erik dbname=postgres')
parser.add_argument('--actor-role', default='generated_actor_1ac43739')
args=parser.parse_args()
ROOT=Path(args.fixture_root); AP=ROOT/'artifact'; DSN=args.dsn; ACTOR=args.actor_role
manifest=GeneratedManifest.from_json((AP/'manifest.json').read_bytes()); receipt=json.loads((AP/'receipt.json').read_bytes()); trust=json.loads((AP/'trusted-artifact.json').read_bytes()); tv=json.loads((ROOT/'target.json').read_bytes()); target=TargetBinding(tv['id'],tv['profile'],tv['version'],tv['bindingDigest']); files=GeneratedFiles.from_mapping({str(p.relative_to(AP)):p.read_bytes() for p in AP.rglob('*') if p.is_file() and p.name not in {'manifest.json','receipt.json','trusted-artifact.json'}}); trusted=TrustedArtifactRef(trust['artifactId'],trust['artifactDigest'],trust['receiptDigest'],receipt['payloadDigest'],trust['sourceDigest'],trust['targetBindingDigest'],tuple((p,d) for p,d in trust['inventory']),trust['issuer'],trust['buildId']); executor=prepare_generated(manifest,files,trusted,target); algebra=json.loads(executor.read_algebra_json); rt=algebra['roots']['demo/Note']; fieldouts={x['fieldId']:x for x in rt['forwardConnection']['fieldOutputs']}; profile=AllowedConnectionFieldProfile.from_body({'version':'umf.allowed-connection-fields/1','scalarCodecProfile':'fixture.scalar-codec/1','fields':[{'fieldId':fid,'sourceField':rt['fields'][fid]['sourceField'],'output':fieldouts[fid]['output'],'scalar':fieldouts[fid]['output']['carrier'],'nullable':fieldouts[fid]['output']['nullable']} for fid in sorted(fieldouts)]}); reference=json.loads((ROOT/'installation-reference.json').read_bytes()); cfg=executor.native_table.native_source['configuration']; identity=SessionIdentity('person','fixture-user'); policy=SessionPolicy({'fixture-user':ACTOR},{},cfg['schema'],catalog_only=True)
assert trust['artifactDigest']=='fe6f110152f29ada612498692791e348858d60a0c18df7f3a7fd4380cf3c9553'
assert trust['sourceDigest']=='856c0e5907aa16c77769e7ad75536b7b06bfe2fb7690a547a32f51249931dbbd'
assert target.binding_digest=='29c582cde106cb8d611865fb1ea60bc570d0d0cb97b33b319a075fd06142949a'
print(json.dumps({'python':sys.version.split()[0],'psycopg':psycopg.__version__,'artifactDigest':trust['artifactDigest'],'sourceDigest':trust['sourceDigest'],'targetBindingDigest':target.binding_digest,'referenceDigest':reference['referenceDigest'],'headDigest':reference['headDigest']},sort_keys=True))
lease_counts={'opened':0,'closed':0}
native_sql_execution_counts={'forward':0,'prior':0}
native_sql_kinds=set()

def register_native_sql(prepared):
 native_sql_kinds.add((prepared._bound.sql,'forward'))
 native_sql_kinds.add((prepared._bound.previous_sql,'prior'))

def instrument_native_sql(native_session):
 original=native_session.control_cursor
 @asynccontextmanager
 async def counted_control_cursor(_session,native):
  async with original(native) as cursor:
   class CountingCursor:
    def __getattr__(self,name): return getattr(cursor,name)
    async def execute(self,*args,**kwargs):
     if args and type(args[0]) is str:
      for statement,kind in native_sql_kinds:
       if args[0]==statement: native_sql_execution_counts[kind]+=1
     return await cursor.execute(*args,**kwargs)
   yield CountingCursor()
 native_session.control_cursor=counted_control_cursor.__get__(native_session,AsyncSession)
@asynccontextmanager
async def connect(_):
 c=await psycopg.AsyncConnection.connect(DSN)
 lease_counts['opened']+=1
 try: yield c
 finally: await c.close(); lease_counts['closed']+=1
session=AsyncSession(connect,policy); data_session=AsyncSession(connect,policy); instrument_native_sql(data_session); cursor_scope=GeneratedCursorScope('fixture-app','a'*64,'b'*64,'Query.notes',profile.digest); note_route=GeneratedConnectionRoute('demo','Note',cursor_scope,profile); binding=GeneratedNativeTableBinding.from_generated(session,executor.native_table,reference,executor,cursor_secret=b'c'*32,outcome_secret=b'o'*32,target=target,connection_routes={'Query.notes':note_route}); owner_eq=next(i for i,v in rt['predicates'].items() if v['fieldId']=='demo/owner' and v['operator']=='eq'); id_eq=next(i for i,v in rt['predicates'].items() if v['fieldId']=='demo/id' and v['operator']=='eq'); owner_filter=GeneratedReadAtom(owner_eq,({'string':ACTOR},))
def scope(tag): return ExecutionScope(object(),identity,tag,time.monotonic()+120,'lease-'+tag,api_digest='b'*64,consistency='request-snapshot/1')
async def page(tag, *, after=None, first=1, fields=('demo/id','demo/owner'), where=owner_filter):
 sc=scope(tag); req=GeneratedForwardConnectionRequest('Query.notes','demo','Note',fields,where,first,after); prepared=binding.prepare_forward_connection(req,identity=identity,scope=sc)
 register_native_sql(prepared)
 async with binding.open_request(identity,sc,data_session=data_session) as held: return await held.execute_forward_connection(prepared)

def seed_rows():
 with psycopg.connect(DSN,autocommit=True) as c:
  c.execute(sql.SQL('DELETE FROM {}.notes WHERE id LIKE %s').format(sql.Identifier(cfg['schema'])),('fixture-note-v5-%',))
  c.execute(sql.SQL("INSERT INTO {}.notes (id,owner,enabled,attempts,amount,day,observed,guid,payload) VALUES (%s,%s,TRUE,7,12.50,DATE '2026-11-04',TIMESTAMPTZ '2026-11-04 12:34:56+00','00000000-0000-0000-0000-000000000001'::uuid,%s) ON CONFLICT (id) DO UPDATE SET owner=EXCLUDED.owner,payload=EXCLUDED.payload").format(sql.Identifier(cfg['schema'])),('fixture-note-v5-a',ACTOR,'small-a'))
  for suffix in ('b','c'):
   c.execute(sql.SQL("INSERT INTO {}.notes (id,owner,enabled,attempts,amount,day,observed,guid,payload) VALUES (%s,%s,TRUE,7,12.50,DATE '2026-11-04',TIMESTAMPTZ '2026-11-04 12:34:56+00','00000000-0000-0000-0000-000000000001'::uuid,%s) ON CONFLICT (id) DO UPDATE SET owner=EXCLUDED.owner").format(sql.Identifier(cfg['schema'])),('fixture-note-v5-'+suffix,ACTOR,'small-'+suffix))
  for index in range(80):
   long_id=f"fixture-note-v5-budget-{index:03d}-"+('x'*79_900)
   c.execute(sql.SQL("INSERT INTO {}.notes (id,owner,enabled,attempts,amount,day,observed,guid,payload) VALUES (%s,%s,TRUE,7,12.50,DATE '2026-11-04',TIMESTAMPTZ '2026-11-04 12:34:56+00','00000000-0000-0000-0000-000000000001'::uuid,'small') ON CONFLICT (id) DO UPDATE SET owner=EXCLUDED.owner").format(sql.Identifier(cfg['schema'])),(long_id,ACTOR))
  c.execute(sql.SQL("INSERT INTO {}.notes (id,owner,enabled,attempts,amount,day,observed,guid,payload) VALUES (%s,%s,TRUE,7,12.50,DATE '2026-11-04',TIMESTAMPTZ '2026-11-04 12:34:56+00','00000000-0000-0000-0000-000000000001'::uuid,%s) ON CONFLICT (id) DO UPDATE SET owner=EXCLUDED.owner,payload=EXCLUDED.payload").format(sql.Identifier(cfg['schema'])),('fixture-note-v5-overflow',ACTOR,'x'*(8_500_000)))

async def run_acceptance():
 first=await page('page-1',first=1); assert first['edges'][0]['node']['fields']['demo/id']['string']=='fixture-note-1ac43739'; assert first['pageInfo']=={'hasNextPage':True,'hasPreviousPage':False}
 same_scope=scope('same-held-pair'); prepared_second=binding.prepare_forward_connection(GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/id',),owner_filter,1),identity=identity,scope=same_scope); prepared_third=binding.prepare_forward_connection(GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/owner',),owner_filter,1),identity=identity,scope=same_scope); register_native_sql(prepared_second); register_native_sql(prepared_third); before=dict(lease_counts)
 async with binding.open_request(identity,same_scope,data_session=data_session) as held:
  await held.execute_forward_connection(prepared_second); await held.execute_forward_connection(prepared_third)
 assert lease_counts['opened']-before['opened']==2 and lease_counts['closed']-before['closed']==2
 print('multiple fields reuse one RC/RR lease pair: pass')
 started=asyncio.Event(); never_release=asyncio.Event()
 cancel_scope=scope('cancel-barrier'); prepared_cancel=binding.prepare_forward_connection(GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/id',),owner_filter,1),identity=identity,scope=cancel_scope); register_native_sql(prepared_cancel); barrier_data=AsyncSession(connect,policy); instrument_native_sql(barrier_data); original_control_cursor=barrier_data.control_cursor; before=dict(lease_counts); no_frame=None
 @asynccontextmanager
 async def barrier_control_cursor(_native_session,native):
  async with original_control_cursor(native) as cursor:
   class BarrierCursor:
    def __getattr__(self,name): return getattr(cursor,name)
    async def execute(self,*args,**kwargs):
     await cursor.execute(*args,**kwargs)
     if args and args[0]==prepared_cancel._bound.sql:
      started.set()
      await never_release.wait()
   yield BarrierCursor()
 barrier_data.control_cursor=barrier_control_cursor.__get__(barrier_data,AsyncSession)
 try:
  async with binding.open_request(identity,cancel_scope,data_session=barrier_data) as held:
   task=asyncio.create_task(held.execute_forward_connection(prepared_cancel)); await started.wait(); task.cancel()
   try: no_frame=await task
   except asyncio.CancelledError: pass
 except GeneratedNativeError as error:
  assert error.code=='BUSY',error.code
 assert no_frame is None and lease_counts['opened']-before['opened']==2 and lease_counts['closed']-before['closed']==2
 print('controlled held-query cancellation drains both leases and returns no frame: pass')
 second=await page('page-2',after=first['edges'][0]['cursor'],first=1,fields=('demo/id',)); assert second['edges'][0]['node']['fields']['demo/id']['string']=='fixture-note-v5-a'; assert second['pageInfo']=={'hasNextPage':True,'hasPreviousPage':True}
 third=await page('page-3',after=second['edges'][0]['cursor'],first=1,fields=('demo/owner',)); assert third['edges'][0]['node']['fields']['demo/owner']['string']==ACTOR
 with psycopg.connect(DSN,autocommit=True) as c: c.execute(sql.SQL('DELETE FROM {}.notes WHERE id=%s').format(sql.Identifier(cfg['schema'])),('fixture-note-v5-a',))
 after_deleted=await page('after-deleted-anchor',after=second['edges'][0]['cursor'],first=1); assert after_deleted['edges'][0]['node']['fields']['demo/id']['string']=='fixture-note-v5-b'
 zero=await page('zero-first',after=after_deleted['edges'][0]['cursor'],first=0); assert zero['edges']==[] and zero['pageInfo']=={'hasNextPage':True,'hasPreviousPage':True}
 exact_last=GeneratedReadAtom(id_eq,({'string':'fixture-note-v5-c'},)); final_page=await page('terminal-page',first=1,where=exact_last); exhausted=await page('exhausted-page',after=final_page['edges'][0]['cursor'],first=1,where=exact_last); assert exhausted['edges']==[] and exhausted['pageInfo']=={'hasNextPage':False,'hasPreviousPage':True}
 print('first/lookahead/interior/deleted-anchor/first0: pass')
 print('exhausted page flags: pass')
 batch_identity=SessionIdentity('batch','fixture-batch'); batch_policy=SessionPolicy({}, {'fixture-batch':cfg['batchRole']}, cfg['schema'], catalog_only=True); batch_session=AsyncSession(connect,batch_policy); batch_binding=GeneratedNativeTableBinding.from_generated(batch_session,executor.native_table,reference,executor,cursor_secret=b'c'*32,outcome_secret=b'o'*32,target=target,connection_routes={'Query.notes':note_route}); batch_scope=ExecutionScope(object(),batch_identity,'cross-actor',time.monotonic()+30,'cross-actor-lease',api_digest='b'*64,consistency='request-snapshot/1')
 before_refusal=dict(lease_counts)
 try: batch_binding.prepare_forward_connection(GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/id',),owner_filter,1,first['edges'][0]['cursor']),identity=batch_identity,scope=batch_scope)
 except GeneratedNativeError as e: assert e.code=='INVALID_CURSOR',e.code
 else: raise AssertionError('cross-actor cursor unexpectedly admitted')
 other_app=GeneratedCursorScope('other-app','a'*64,'b'*64,'Query.notes',profile.digest); other_route=GeneratedConnectionRoute('demo','Note',other_app,profile); other_binding=GeneratedNativeTableBinding.from_generated(session,executor.native_table,reference,executor,cursor_secret=b'c'*32,outcome_secret=b'o'*32,target=target,connection_routes={'Query.notes':other_route}); other_scope=scope('cross-app')
 try: other_binding.prepare_forward_connection(GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/id',),owner_filter,1,first['edges'][0]['cursor']),identity=identity,scope=other_scope)
 except GeneratedNativeError as e: assert e.code=='INVALID_CURSOR',e.code
 else: raise AssertionError('cross-application cursor unexpectedly admitted')
 assert lease_counts==before_refusal
 print('cross-actor and cross-application cursor rejection: pass')
 admin=await psycopg.AsyncConnection.connect(DSN,autocommit=True)
 membership_query="SELECT pg_catalog.pg_get_userbyid(m.roleid),pg_catalog.pg_get_userbyid(m.member),pg_catalog.pg_get_userbyid(m.grantor),m.admin_option,m.inherit_option,m.set_option FROM pg_catalog.pg_auth_members AS m WHERE m.roleid=pg_catalog.to_regrole(%s) AND m.member=pg_catalog.to_regrole(%s)"
 person_role=cfg['personRole']; grant=await (await admin.execute(membership_query,(person_role,ACTOR))).fetchall()
 restore_recipe=('GRANT "'+person_role+'" TO "'+ACTOR+'" WITH ADMIN FALSE, INHERIT TRUE, SET FALSE GRANTED BY "erik"')
 assert grant==[(person_role,ACTOR,'erik',False,True,False)],grant
 revoked=False
 try:
  role_scope=scope('role-revoked-between-probes'); role_call=GeneratedForwardConnectionRequest('Query.notes','demo','Note',('demo/id',),owner_filter,1); role_prepared=binding.prepare_forward_connection(role_call,identity=identity,scope=role_scope); register_native_sql(role_prepared); role_data=AsyncSession(connect,policy); instrument_native_sql(role_data); statements=[]; original_control=role_data.control_cursor
  @asynccontextmanager
  async def count_control(_native_session,native):
   async with original_control(native) as cursor:
    class CountingCursor:
     def __getattr__(self,name): return getattr(cursor,name)
     async def execute(self,*args,**kwargs):
      nonlocal revoked
      if args and args[0] in {role_prepared._bound.sql,role_prepared._bound.previous_sql}: statements.append(args[0])
      result=await cursor.execute(*args,**kwargs)
      if args and args[0]==role_prepared._bound.sql:
       await admin.execute(sql.SQL('REVOKE {} FROM {}').format(sql.Identifier(person_role),sql.Identifier(ACTOR))); revoked=True
      return result
    yield CountingCursor()
  role_data.control_cursor=count_control.__get__(role_data,AsyncSession); no_result=None; role_error=None
  try:
   async with binding.open_request(identity,role_scope,data_session=role_data) as held:
    original_guard=held._current_guard; observations=0
    async def revoke_guard():
     nonlocal observations
     observations+=1
     return await original_guard()
    held._current_guard=revoke_guard
    try: no_result=await held.execute_forward_connection(role_prepared)
    except GeneratedNativeError as error: role_error=error
  except GeneratedNativeError as error: role_error=error
  assert no_result is None and role_error is not None and role_error.code=='DENIED' and observations==2
  assert statements==[role_prepared._bound.sql],statements
  print('live role-scope revocation between forward/prior refuses without partial frame: pass')
 finally:
  if revoked:
   await admin.execute(restore_recipe)
  restored=await (await admin.execute(membership_query,(person_role,ACTOR))).fetchall()
  assert restored==grant,(grant,restored)
  await admin.close()
 try:
  await page('cursor-expansion-limit',first=100,fields=('demo/owner',))
 except GeneratedNativeError as e:
  assert e.code=='LIMIT_EXCEEDED',e.code
  print('incremental cursor-expanded frame byte limit: pass')
 else: raise AssertionError('oversized cursor-expanded frame unexpectedly returned')
 try:
  await page('overflow',first=1,fields=('demo/payload',),where=GeneratedReadAtom(id_eq,({'string':'fixture-note-v5-overflow'},)))
 except GeneratedNativeError as e:
  assert e.code=='LIMIT_EXCEEDED',e.code
  print('server 8 MiB row guard: pass')
 else: raise AssertionError('oversized native row unexpectedly returned')
def restore_rows():
 with psycopg.connect(DSN,autocommit=True) as c:
  c.execute(sql.SQL('DELETE FROM {}.notes WHERE id LIKE %s').format(sql.Identifier(cfg['schema'])),('fixture-note-v5-%',))

async def main():
 try:
  seed_rows()
  await run_acceptance()
  assert lease_counts['opened']==lease_counts['closed'] and lease_counts['opened']%2==0,lease_counts
  print(json.dumps({'nativeLeasesOpened':lease_counts['opened'],'nativeLeasesClosed':lease_counts['closed'],'nativeSQLExecuteCalls':native_sql_execution_counts},sort_keys=True))
 finally:
  restore_rows()
  print('synthetic fixture rows restored: pass')

asyncio.run(main())
