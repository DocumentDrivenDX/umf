#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
import json, hashlib, copy, sys
def jcs(v): return json.dumps(v, sort_keys=True, separators=(',', ':'), ensure_ascii=False)
def h(s): return hashlib.sha256(s.encode() if isinstance(s,str) else s).hexdigest()
def dig(o, member): return h(jcs({k:v for k,v in o.items() if k!=member}))
SRC='{"tables":[]}'
def program():
    p={"dbapiSql":"SELECT 1 WHERE $1","nativeDescriptionSql":"SELECT 1","dbapiParameterOrder":["id"],
       "parameterSources":[{"kind":"input","name":"id"}],"outputs":[{"name":"n"}],
       "result":{"kind":"one","maxRows":1},"obligations":[],"transport":"dbapi","version":"weft.table-operation/0.1"}
    p["programDigest"]=dig(p,"programDigest"); return p
def entry(kind,shapes,decl):
    e={"kind":kind,"declaration":decl,"shapes":shapes}; e["entryDigest"]=dig(e,"entryDigest"); return e
def seal(a):
    a["artifactDigest"]=dig(a,"artifactDigest"); return a
def build():
    cfg={"schema":"app"}
    dep={"version":"umf.table-deployment/0.1","canonicalization":"RFC8785","source":{"format":"json","utf8":SRC},
         "sourceDigest":h(SRC),"configuration":cfg,"configurationDigest":h(jcs(cfg)),"module":"app","steps":[]}
    dep["bundleDigest"]=h(jcs(dep))
    binding={"modelJson":SRC,"modelSha256":dep["sourceDigest"],"schema":"app",
             "nativeLifecycle":{"version":"umf.table-lifecycle/0.1","module":"app","configurationDigest":dep["configurationDigest"],"deploymentDigest":dep["bundleDigest"]}}
    op=entry("query",{"fixed":program()},{"version":"umf.table-operation/0.1","id":"get"})
    rs={"declaration":{"id":"rs"},"nodes":{"root":program()},"sourceDigest":dep["sourceDigest"]}
    rs["entryDigest"]=dig(rs,"entryDigest")
    mod={"deployment":dep,"binding":binding,"lifecycle":{"tables":[]},"operations":{"get":op},"readSets":{"rs":rs}}
    a={"version":"umf.prepared-tables/1","target":{"profile":"postgresql18","major":18},
       "issuer":{"umfVersion":"0.10.24","weftVersion":"0.4.59","codegenResourceDigest":h("r")},
       "operationProfile":"weft.table-operation-module/0.2","modules":{"app":mod}}
    return seal(a)
base=build()
ref={"app":{k:base["modules"]["app"]["deployment"][k] for k in ("bundleDigest","sourceDigest","configurationDigest")}}
expect={"target":base["target"],"operationProfile":base["operationProfile"]}
def case(id,art,pin=None,text=None,exp=None,refs=None,result=None,codes=None,path=None):
    inp={"artifact":text if text is not None else jcs(art),"trustedDigest":pin or art["artifactDigest"],
         "expect":exp or expect,"references":refs if refs is not None else ref}
    c={"kind":"operation","id":id,"operation":"preparedTables/admit","input":inp}
    if result is not None: c["expect"]={"result":result}
    else: c["expect"]={"diagnostics":[{"code":codes,"path":path}]}
    return c
def mut(fn, reseal=True):
    a=copy.deepcopy(base); fn(a)
    return seal(a) if reseal else a
M=lambda a:a["modules"]["app"]
cases=[]
def result_of(art):
    m=art["modules"]["app"]
    return {"artifactDigest":art["artifactDigest"],"modules":{"app":{"bundle":m["deployment"],"binding":m["binding"],"lifecycle":m["lifecycle"],"configuration":m["deployment"]["configuration"],
 "bundleDigest":m["deployment"]["bundleDigest"],"sourceDigest":m["deployment"]["sourceDigest"],"configurationDigest":m["deployment"]["configurationDigest"],
 "operations":{"get":{k:m["operations"]["get"][k] for k in ("kind","entryDigest","shapes")}},"readSets":{"rs":{"entryDigest":m["readSets"]["rs"]["entryDigest"]}}}}}
cases.append(case("admit-valid",base,result=result_of(base)))
def frac(a):
    M(a)["operations"]["get"]["declaration"]["scale"]=0.5
    e=M(a)["operations"]["get"]; e["entryDigest"]=dig(e,"entryDigest")
fa=mut(frac)
cases.append(case("admit-valid-fractional-number",fa,result=result_of(fa)))
def add(id,code,path,art,**kw): cases.append(case(id,art,codes=code,path=path,**kw))
add("shape-not-json","PREPARED_TABLES_SHAPE","",base,text="{not json")
dup=jcs(base)[:-1]+',"version":"umf.prepared-tables/1"}'
add("shape-duplicate-member","PREPARED_TABLES_SHAPE","",base,text=dup)
add("shape-extra-member","PREPARED_TABLES_SHAPE","/extra",mut(lambda a:a.update(extra=1)))
add("shape-signature-reserved","PREPARED_TABLES_SHAPE","/signature",mut(lambda a:a.update(signature={})))
add("shape-missing-member","PREPARED_TABLES_SHAPE","/modules/app/readSets",mut(lambda a:M(a).pop("readSets")))
add("version-artifact","PREPARED_TABLES_VERSION","/version",mut(lambda a:a.update(version="umf.prepared-tables/2")))
add("version-operation-profile","PREPARED_TABLES_VERSION","/operationProfile",mut(lambda a:a.update(operationProfile="weft.table-operation-module/9")),exp={"target":base["target"],"operationProfile":"weft.table-operation-module/9"})
def pv(a): 
    p=M(a)["operations"]["get"]["shapes"]["fixed"]; p["version"]="weft.table-operation/9"; p["programDigest"]=dig(p,"programDigest"); e=M(a)["operations"]["get"]; e["entryDigest"]=dig(e,"entryDigest")
add("version-program","PREPARED_TABLES_VERSION","/modules/app/operations/get/shapes/fixed/version",mut(pv))
add("version-deployment","PREPARED_TABLES_VERSION","/modules/app/deployment/version",mut(lambda a:M(a)["deployment"].update(version="umf.table-deployment/9")))
add("digest-pin-differs","PREPARED_TABLES_DIGEST","/artifactDigest",base,pin=h("other"))
bad=mut(lambda a:a["issuer"].update(umfVersion="0.0.0"),reseal=False)
add("digest-artifact-recompute","PREPARED_TABLES_DIGEST","/artifactDigest",bad,pin=bad["artifactDigest"])
add("digest-bundle","PREPARED_TABLES_DIGEST","/modules/app/deployment/bundleDigest",mut(lambda a:M(a)["deployment"].update(module="other")))
def src(a): M(a)["deployment"]["source"]["utf8"]='{"tables":[1]}'; M(a)["deployment"]["bundleDigest"]=dig(M(a)["deployment"],"bundleDigest")
add("digest-source","PREPARED_TABLES_DIGEST","/modules/app/deployment/sourceDigest",mut(src))
def cfg(a): M(a)["deployment"]["configuration"]={"schema":"x"}; M(a)["deployment"]["bundleDigest"]=dig(M(a)["deployment"],"bundleDigest")
add("digest-configuration","PREPARED_TABLES_DIGEST","/modules/app/deployment/configurationDigest",mut(cfg))
add("digest-binding","PREPARED_TABLES_DIGEST","/modules/app/binding",mut(lambda a:M(a)["binding"].update(modelJson="{}")))
add("digest-entry","PREPARED_TABLES_DIGEST","/modules/app/operations/get/entryDigest",mut(lambda a:M(a)["operations"]["get"].update(kind="read")))
def prog(a): M(a)["operations"]["get"]["shapes"]["fixed"]["dbapiSql"]="SELECT 2"; e=M(a)["operations"]["get"]; e["entryDigest"]=dig(e,"entryDigest")
add("digest-program","PREPARED_TABLES_DIGEST","/modules/app/operations/get/shapes/fixed/programDigest",mut(prog))
add("profile-target","PREPARED_TABLES_PROFILE","/target",base,exp={"target":{"profile":"lakebase18","major":18},"operationProfile":base["operationProfile"]})
add("profile-operation-profile","PREPARED_TABLES_PROFILE","/target",base,exp={"target":base["target"],"operationProfile":"weft.table-operation-module/0.3"})
st=copy.deepcopy(ref); st["app"]["bundleDigest"]=h("older")
add("stale-digest","PREPARED_TABLES_STALE","/references/app/bundleDigest",base,refs=st)
add("stale-module-absent","PREPARED_TABLES_STALE","/references/other",base,refs={**ref,"other":ref["app"]})
cases=[c for c in cases if c]
import os, sys
OUT=os.path.join(os.path.dirname(os.path.abspath(__file__)),"..","fixtures","prepared-tables","admit.cases.json")
text=json.dumps({"profile":"umf.fixtures/1","corpus":"prepared-tables","version":"1","cases":cases},indent=1,ensure_ascii=False)+"\n"
if "--check" in sys.argv:
    if not os.path.exists(OUT) or open(OUT).read()!=text:
        sys.exit("fixtures/prepared-tables/admit.cases.json is stale. Run: python3 scripts/build-prepared-tables-fixture.py")
else:
    os.makedirs(os.path.dirname(OUT),exist_ok=True)
    open(OUT,"w").write(text)
