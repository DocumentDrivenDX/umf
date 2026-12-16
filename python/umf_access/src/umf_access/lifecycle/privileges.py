# SPDX-License-Identifier: MIT OR Apache-2.0
"""Source-reparsed native table ACLs and dedicated-schema preconditions.

No grant is repaired in place and no external/PUBLIC privilege is revoked.
Hosts must arrange those preconditions; successful observations do not grant
runtime or migration admission.
"""
from __future__ import annotations

from typing import Any
from uuid import uuid4

from .catalog import (
    _UNTOLERATED,
    CatalogError,
    _all,
    _execute,
    _installation,
    _one,
    _q,
    _tolerated_grantees,
)
from .head_view import HEAD, _verify_head_view
from .ledger_schema import HISTORY, _verify_history_schema
from .outcome_schema import OUTCOMES, _verify_outcomes
from .roles import _verify_native_role_scope
from .tolerated_names import valid_tolerated_extensions, valid_tolerated_names

_TABLE_ACL = """SELECT x.grantor,x.grantee,x.privilege_type,x.is_grantable
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace,
LATERAL pg_catalog.aclexplode(COALESCE(c.relacl,pg_catalog.acldefault('r',c.relowner))) x
WHERE n.nspname=%s AND c.relname=%s"""+_UNTOLERATED+' ORDER BY 1,2,3,4'

_COLUMN_ACL = """SELECT a.attname,x.grantor,x.grantee,x.privilege_type,x.is_grantable
FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace,
LATERAL pg_catalog.aclexplode(a.attacl) x
WHERE n.nspname=%s AND c.relname=%s AND a.attnum>0 AND NOT a.attisdropped"""+_UNTOLERATED+' ORDER BY 1,2,3,4,5'

_EXTERNAL = """SELECT
pg_catalog.has_database_privilege(%s::pg_catalog.oid,pg_catalog.current_database(),'CREATE') OR
EXISTS(SELECT FROM pg_catalog.pg_namespace n WHERE n.nspname<>%s AND
 n.nspname!~'^pg_' AND n.nspname<>'information_schema' AND
 pg_catalog.has_schema_privilege(%s::pg_catalog.oid,n.oid,'CREATE')) OR
EXISTS(SELECT FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
 WHERE n.nspname<>%s AND n.nspname!~'^pg_' AND n.nspname<>'information_schema'
 AND CASE WHEN c.relkind IN ('r','p','v','m','f') THEN
 (pg_catalog.has_table_privilege(%s::pg_catalog.oid,c.oid,'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER,MAINTAIN')
 OR pg_catalog.has_any_column_privilege(%s::pg_catalog.oid,c.oid,'SELECT,INSERT,UPDATE,REFERENCES')) ELSE FALSE END) OR
EXISTS(SELECT FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
 WHERE n.nspname<>%s AND n.nspname!~'^pg_' AND n.nspname<>'information_schema'
 AND CASE WHEN c.relkind='S' THEN pg_catalog.has_sequence_privilege(%s::pg_catalog.oid,c.oid,'USAGE,SELECT,UPDATE') ELSE FALSE END) OR
EXISTS(SELECT FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
 WHERE n.nspname!~'^pg_' AND n.nspname<>'information_schema'
 AND pg_catalog.has_function_privilege(%s::pg_catalog.oid,p.oid,'EXECUTE')
 AND ({tolerable}) IS NOT TRUE AND ({member}) IS NOT TRUE) OR
EXISTS(SELECT FROM pg_catalog.pg_foreign_server s WHERE pg_catalog.has_server_privilege(%s::pg_catalog.oid,s.oid,'USAGE')) OR
EXISTS(SELECT FROM pg_catalog.pg_foreign_data_wrapper f WHERE pg_catalog.has_foreign_data_wrapper_privilege(%s::pg_catalog.oid,f.oid,'USAGE')) OR
EXISTS(SELECT FROM pg_catalog.pg_largeobject_metadata l WHERE pg_catalog.has_largeobject_privilege(%s::pg_catalog.oid,l.oid,'SELECT,UPDATE'))"""

# Operator-named tolerated functions (CONTRACT-081 "Tolerated platform
# functions"). One predicate, used both to exempt a function inside `_EXTERNAL`
# and to prove every listed name still qualifies, so the exemption and the
# exclusion are decided on the same catalog rows in one statement. It states
# what is allowed; anything else is refused:
#   * the canonical `regprocedure` text is in the list (`p`, `n` are the
#     pg_proc and pg_namespace rows) and the function is outside the install
#     schema;
#   * it is a function returning event_trigger, written in plpgsql, whose
#     handler refuses to run such a function except as an event trigger;
#   * its only function settings, if any, are search_path;
#   * PUBLIC holds EXECUTE, and no ACL entry other than PUBLIC reaches a
#     configured role, directly or through any role membership;
#   * no configured role or checked person owns it or is a member of its owner.
# `_EXTERNAL` exempts only `IS TRUE`, so an unknown answer (no plpgsql language row)
# still counts as external authority.
# What it does not pin: the body, and which role outside the configured roles
# owns it. CONTRACT-081 states that the operator trusts those.
# Names are compared with `regprocedure::text`, which omits the schema of a
# function visible on the search_path. That is safe only because every entry
# point first requires `current_schemas(false) == ['pg_catalog']` (see
# `_installation_verified` and `head.py`); a native test pins it.
# The last two conditions are shared with the extension rule below.
# Parameters: owners refused (configured roles and checked principals), configured roles.
_PUBLIC_ONLY = """NOT EXISTS(SELECT FROM pg_catalog.pg_roles r WHERE r.rolname=ANY(%s::pg_catalog.text[])
  AND pg_catalog.pg_has_role(r.oid,p.proowner,'MEMBER'))
 AND EXISTS(SELECT FROM pg_catalog.aclexplode(COALESCE(p.proacl,pg_catalog.acldefault('f',p.proowner))) x
  WHERE x.grantee=0 AND x.privilege_type='EXECUTE')
 AND NOT EXISTS(SELECT FROM pg_catalog.aclexplode(COALESCE(p.proacl,pg_catalog.acldefault('f',p.proowner))) x,
  pg_catalog.pg_roles r WHERE x.grantee<>0 AND r.rolname=ANY(%s::pg_catalog.text[])
  AND pg_catalog.pg_has_role(r.oid,x.grantee,'MEMBER'))"""
# Parameters: names, install schema, then those of `_PUBLIC_ONLY`.
_TOLERABLE = """(p.oid::pg_catalog.regprocedure::pg_catalog.text = ANY(%s::pg_catalog.text[])
 AND n.nspname<>%s AND p.prokind='f'
 AND p.prorettype='pg_catalog.event_trigger'::pg_catalog.regtype::pg_catalog.oid
 AND p.prolang=(SELECT l.oid FROM pg_catalog.pg_language l WHERE l.lanname='plpgsql')
 AND NOT EXISTS(SELECT FROM pg_catalog.unnest(p.proconfig) AS s(setting)
  WHERE pg_catalog.split_part(s.setting,'=',1)<>'search_path')
 AND """ + _PUBLIC_ONLY + ')'
# Operator-named extensions (CONTRACT-081 "Tolerated extensions"). A function `p` is exempt when
# it is a member (pg_depend type 'e') of a listed extension that no configured role owns or
# belongs to the owner of, runs with its caller's rights, lies outside the install schema, and
# meets `_PUBLIC_ONLY`. Membership is read on every check, so an extension update needs no change
# of the list. Parameters: install schema, names, refused owners, then those of `_PUBLIC_ONLY`.
_EXTENSION_OWNER = """NOT EXISTS(SELECT FROM pg_catalog.pg_roles r WHERE r.rolname=ANY(%s::pg_catalog.text[])
  AND pg_catalog.pg_has_role(r.oid,e.extowner,'MEMBER'))"""
_MEMBER = """(NOT p.prosecdef AND n.nspname<>%s AND EXISTS(SELECT FROM pg_catalog.pg_depend d
  JOIN pg_catalog.pg_extension e ON e.oid=d.refobjid
  WHERE d.classid='pg_catalog.pg_proc'::pg_catalog.regclass AND d.objid=p.oid AND d.deptype='e'
  AND d.refclassid='pg_catalog.pg_extension'::pg_catalog.regclass
  AND e.extname=ANY(%s::pg_catalog.text[]) AND """ + _EXTENSION_OWNER + ') AND ' + _PUBLIC_ONLY + ')'
_EXTENSIONS = """SELECT pg_catalog.count(*) FROM pg_catalog.pg_extension e
WHERE e.extname=ANY(%s::pg_catalog.text[]) AND """ + _EXTENSION_OWNER
_EXTERNAL = _EXTERNAL.replace('{tolerable}', _TOLERABLE).replace('{member}', _MEMBER)
_TOLERATED = """SELECT pg_catalog.count(*) FROM pg_catalog.pg_proc p
JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
WHERE n.nspname!~'^pg_' AND n.nspname<>'information_schema' AND """ + _TOLERABLE


def _tolerated_functions(configuration: dict[str, Any]) -> list[str]:
    """The operator's allow-list, bound by the configuration digest; empty when absent.

    When present it must satisfy `valid_tolerated_names`, the compiler's rules (an
    explicit empty list is refused, not read as absent).
    """
    if 'toleratedFunctions' not in configuration:
        return []
    names = configuration['toleratedFunctions']
    if type(names) is not list or not valid_tolerated_names(names):
        raise CatalogError('tolerated-function-invalid')
    return names


def _configured_roles(configuration: dict[str, Any]) -> list[str]:
    roles = [configuration[k] for k in ('ownerRole','personRole','batchRole')]
    roles.extend(configuration.get('groupRoles', {}).values())
    return roles


def _tolerated_query(configuration: dict[str, Any], principals: tuple[str, ...]) -> tuple[str, tuple[Any, ...]] | None:
    names = _tolerated_functions(configuration)
    if not names:
        return None
    return _TOLERATED, _tolerable_parameters(configuration, names, principals)


def _tolerable_parameters(configuration: dict[str, Any], names: list[str], principals: tuple[str, ...]) -> tuple[Any, ...]:
    roles = _configured_roles(configuration)
    return (names, configuration['schema'], [*roles, *principals], roles)


def _tolerated_extensions(configuration: dict[str, Any]) -> list[str]:
    """The operator's extension list, bound by the configuration digest; empty when absent."""
    if 'toleratedExtensions' not in configuration:
        return []
    names = configuration['toleratedExtensions']
    if type(names) is not list or not valid_tolerated_extensions(names):
        raise CatalogError('tolerated-extension-invalid')
    return names


def _extension_query(configuration: dict[str, Any], principals: tuple[str, ...]) -> tuple[str, tuple[Any, ...]] | None:
    names = _tolerated_extensions(configuration)
    return (_EXTENSIONS, (names, [*_configured_roles(configuration), *principals])) if names else None


def _verify_tolerated_extensions(connection: Any, configuration: dict[str, Any], principals: tuple[str, ...], code: str) -> None:
    query = _extension_query(configuration, principals)
    if query is not None and _one(connection,*query) != (len(_tolerated_extensions(configuration)),):
        raise CatalogError(code)


def _external_parameters(role_id: Any, configuration: dict[str, Any], principals: tuple[str, ...]) -> tuple[Any, ...]:
    """`principals` are the checked people; like the configured roles, they may own nothing the lists accept."""
    roles = _configured_roles(configuration)
    owners = [*roles, *principals]
    return (role_id,configuration['schema'],role_id,configuration['schema'],role_id,role_id,
            configuration['schema'],role_id,role_id,
            *_tolerable_parameters(configuration, _tolerated_functions(configuration), principals),
            configuration['schema'],_tolerated_extensions(configuration),owners,owners,roles,
            role_id,role_id,role_id)


def _verify_tolerated_functions(connection: Any, configuration: dict[str, Any], principals: tuple[str, ...], code: str) -> None:
    query = _tolerated_query(configuration, principals)
    if query is not None and _one(connection,*query) != (len(_tolerated_functions(configuration)),):
        raise CatalogError(code)


# Counts the operator-named tolerated grantees that exist and that no application role is or belongs
# to: the grants of such a role would reach the application (`MEMBER` is true for the role itself).
# Parameters: names, application roles.
_GRANTEES = """SELECT pg_catalog.count(*) FROM pg_catalog.pg_roles t
WHERE t.rolname=ANY(%s::pg_catalog.text[]) AND NOT EXISTS(SELECT FROM pg_catalog.pg_roles r
 WHERE r.rolname=ANY(%s::pg_catalog.text[]) AND pg_catalog.pg_has_role(r.oid,t.oid,'MEMBER'))"""


def _grantee_query(configuration: dict[str, Any], principals: tuple[str, ...]) -> tuple[str, tuple[Any, ...]] | None:
    names = _tolerated_grantees(configuration)
    if not names:
        return None
    return _GRANTEES, (names, [*_configured_roles(configuration), *principals])


def _verify_tolerated_grantees(connection: Any, configuration: dict[str, Any], principals: tuple[str, ...], code: str) -> None:
    query = _grantee_query(configuration, principals)
    if query is not None and _one(connection,*query) != (len(_tolerated_grantees(configuration)),):
        raise CatalogError(code)


def _table_acl(connection: Any, source: dict[str, Any], table: dict[str, Any]) -> None:
    schema, grantees = source['configuration']['schema'], _tolerated_grantees(source['configuration'])
    columns = [c for c in source['expectedCatalog']['columns'] if c['table'] == table['id']]
    if any(c['identity'] for c in columns):
        raise CatalogError('identity-privileges-unqualified')
    original = _q(schema)+'.'+_q(table['name'])
    temporary = 'umf_verify_'+uuid4().hex
    reference = _q(schema)+'.'+_q(temporary)
    _execute(connection, 'CREATE TABLE '+reference+' ('+', '.join(c['definitionSql'] for c in columns)+')')
    table_steps = [s for s in source['steps'] if s['kind']=='table' and s['sql'].startswith('CREATE TABLE '+original+' (')]
    if len(table_steps) != 1:
        raise CatalogError('source-mismatch')
    path = table_steps[0]['sourcePath']
    marker = ' ON TABLE '+original+' '
    for step in source['steps']:
        if step['kind'] != 'grant' or not (step['sourcePath']==path or step['sourcePath'].startswith(path+'/policy/')):
            continue
        if step['sql'].count(marker) != 1:
            raise CatalogError('source-mismatch')
        before, after = step['sql'].split(marker)
        _execute(connection, before+' ON TABLE '+reference+' '+after)
    for statement in (_TABLE_ACL, _COLUMN_ACL):
        if _all(connection,statement,(schema,table['name'],grantees)) != _all(connection,statement,(schema,temporary,grantees)):
            raise CatalogError('privilege-mismatch')
    _execute(connection,'DROP TABLE '+reference)


def verify_native_privileges(connection: Any, bundle: dict[str, object], *,
                             person_roles: tuple[str, ...],
                             statement_timeout_ms: int = 30_000,
                             lock_timeout_ms: int = 5_000,
                             _approval_profile: dict[str, object] | None = None) -> dict[str, object]:
    """Verify source ACLs/selected roles; never admit operations or repair privileges.

    Root plugin roles have no data/routine authority outside the private schema.
    Actual people may access other plugins; their target-schema privileges must
    come through the exact source ACL and the qualified role boundary. Identity
    sequences remain unqualified. This is an administrative observation, not a
    lock against privileged role/ACL changes made outside the host protocol.
    """
    return _verify_native_privileges(
        connection, bundle, person_roles=person_roles,
        statement_timeout_ms=statement_timeout_ms, lock_timeout_ms=lock_timeout_ms,
        approval_profile=_approval_profile,
    )


def _verify_native_privileges(connection, bundle, *, person_roles, statement_timeout_ms,
                              lock_timeout_ms, installation=_installation,
                              approval_profile=None):
    with installation(connection,bundle,statement_timeout_ms=statement_timeout_ms,
                       lock_timeout_ms=lock_timeout_ms) as source:
        _verify_native_role_scope(connection, bundle, person_roles=person_roles,
                                  statement_timeout_ms=statement_timeout_ms,
                                  lock_timeout_ms=lock_timeout_ms, installation=installation)
        cfg=source['configuration']
        schema, owner = cfg['schema'],cfg['ownerRole']
        if any(column['identity'] for column in source['expectedCatalog']['columns']):
            raise CatalogError('identity-privileges-unqualified')
        owner_id=_one(connection,'SELECT oid FROM pg_catalog.pg_roles WHERE rolname=%s',(owner,))[0]
        schema_id=_one(connection,'SELECT oid FROM pg_catalog.pg_namespace WHERE nspname=%s',(schema,))[0]
        _verify_tolerated_functions(connection,cfg,person_roles,'tolerated-function-invalid')
        _verify_tolerated_grantees(connection,cfg,person_roles,'tolerated-grantee-invalid')
        _verify_tolerated_extensions(connection,cfg,person_roles,'tolerated-extension-invalid')
        for name in (owner,cfg['personRole'],cfg['batchRole']):
            oid=_one(connection,'SELECT oid FROM pg_catalog.pg_roles WHERE rolname=%s',(name,))[0]
            if _one(connection,_EXTERNAL,_external_parameters(oid,cfg,person_roles)) != (False,):
                raise CatalogError('external-authority-present')
        # Fresh scratch relations may not inherit grants absent from source.
        defaults=_all(connection,"""SELECT x.grantee,x.is_grantable FROM pg_catalog.pg_default_acl d,
LATERAL pg_catalog.aclexplode(d.defaclacl) x WHERE d.defaclrole=%s AND d.defaclnamespace IN (0,%s)
AND d.defaclobjtype IN ('r','S')""",(owner_id,schema_id))
        if any(grantee!=owner_id or grantable for grantee,grantable in defaults):
            raise CatalogError('default-privilege-mismatch')
        actual=_all(connection,"""SELECT x.grantor,x.grantee,x.privilege_type,x.is_grantable
FROM pg_catalog.pg_namespace n,LATERAL pg_catalog.aclexplode(COALESCE(n.nspacl,pg_catalog.acldefault('n',n.nspowner))) x
WHERE n.oid=%s"""+_UNTOLERATED+' ORDER BY 1,2,3,4',(schema_id,_tolerated_grantees(cfg)))
        expected=_all(connection,"""SELECT grantor,grantee,privilege_type,is_grantable
FROM pg_catalog.aclexplode(pg_catalog.acldefault('n',%s::pg_catalog.oid))""",(owner_id,))
        for name in (cfg['personRole'],cfg['batchRole']):
            oid=_one(connection,'SELECT oid FROM pg_catalog.pg_roles WHERE rolname=%s',(name,))[0]
            expected.append((owner_id,oid,'USAGE',False))
        if actual != sorted(expected):
            raise CatalogError('privilege-mismatch')
        inventory=_all(connection,"""SELECT c.relname FROM pg_catalog.pg_class c WHERE c.relnamespace=%s
AND c.relkind NOT IN ('i','I') ORDER BY c.relname""",(schema_id,))
        expected_inventory = [(t['name'],) for t in source['expectedCatalog']['tables']]
        if _verify_outcomes(connection,source):
            expected_inventory.append((OUTCOMES,))
        if _verify_history_schema(connection,source):
            expected_inventory.append((HISTORY,))
            if not _verify_head_view(connection,source):
                raise CatalogError('head-view-missing')
            expected_inventory.append((HEAD,))
        if approval_profile is not None:
            from .approval import APPROVAL_PROFILE, _verify_approval_relation

            if approval_profile != APPROVAL_PROFILE:
                raise CatalogError('approval-catalog-mismatch')
            if _verify_approval_relation(connection,source):
                expected_inventory.append((APPROVAL_PROFILE['relation'],))
        if inventory != sorted(expected_inventory):
            raise CatalogError('catalog-mismatch')
        for table in source['expectedCatalog']['tables']:
            _execute(connection,'LOCK TABLE '+_q(schema)+'.'+_q(table['name'])+' IN ACCESS EXCLUSIVE MODE')
        for table in source['expectedCatalog']['tables']:
            _table_acl(connection,source,table)
    return {'bundleDigest':source['bundleDigest'],'nativePrivilegesVerified':True,
            'verifiedPersonRoles':list(person_roles),'lifecycleAdmission':False}
