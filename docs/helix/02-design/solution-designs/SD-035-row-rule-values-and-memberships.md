---
ddx:
  id: SD-035
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-006
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-087
      kind: informed_by
    - id: CONTRACT-912
      kind: informed_by
    - id: SD-034
      kind: informed_by
---

# SD-035: Row rules on field values, membership lookups and refusal codes

**Status:** proposed, for the owner's review. Nothing is implemented. The `where`
rule and the classifier can start. The spike of 2026-12-23 ran the native proofs of
section 8 on PostgreSQL 18.6 and Lakebase 18.7: P2 to P6 pass, and P1 corrected this
design's account of the cycle refusal. The memberships slice still waits for the
harness runs that promote it. If accepted, the normative text in sections 3 to 5 moves into CONTRACT-081.

UMF's pure-function rule, the binding forms, the C ABI, the fixture format and
runner, the single failure classifier and the retirement of parallel code are
decided in [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md). This design follows it and adds only what is specific to row rules.

## 1. Problem

A downstream Python host served a studio application's records (teams, team
members, apps, app versions) as UMF tables from one Python process, each call run
as the person under UMF row rules. The run (2026-12-23) worked, and it found three
things the tables vocabulary cannot say. The studio's apps are UMF documents, and
their access rules have to become UMF row rules for the host to serve them without
the studio's own JavaScript.

| Gap | What the studio does | Why UMF cannot express it | Evidence |
| --- | --- | --- | --- |
| Rules on a field's value | Only a team's admins and builders register apps (`mayManage`, `buildsIn`); only a share whose level is `editor` may edit an app (`mayEdit`) | `RowRule` has `deny`, `allow`, `owner`, `memberOf`, `memberOfRole`, `any`, `all`, `via` and `related`. None compares a field with a value. `Expr` can, but only in checks and index predicates | CONTRACT-081, "Typed expressions and row rules"; `spec/extensions/tables/schema.json` `$defs.rowRule` |
| Membership seen by members | A team is seen by its members, and a member row is seen by the other members of that team | Seeing a member row depends on member rows. That is a cycle in the policy graph, refused with `TABLES_POLICY_CYCLE` | `crates/umf-codegen/src/tables/mod.rs:3646` (`inspect_policies`), `:4129` (`visit_policy_graph`); `tests/table-authoring/row-scope.test.ts:40` |
| Refusals with a reason | "Give the team a name"; "another team has this name" | Checks and indexes carry no code or message, and the reason a caller gets is decided in Python, in five places | `$defs.check`, `$defs.index`; `python/umf_access/src/umf_access/unified/native_binding.py:18`, `operation_values.py:430`, `generated_binding.py:200`, `native_actions.py:724`, `:949` |

In the proof, every team member could register and edit apps, a person saw only
their own member row, and the refusals were Python.

### What PostgreSQL refuses, and what the build refuses

PostgreSQL refuses only a cycle among SELECT policies: when one relation's SELECT
policy reaches, through other SELECT policies, the same relation again, the query
fails with "infinite recursion detected in policy" (SQLSTATE 42P17). An earlier
draft said an insert rule on `team` that reads `team_member`, with a `team_member`
SELECT rule that reads `team`, also fails with 42P17. The spike (P1) showed it does
not: on PostgreSQL 18.6 and Lakebase 18.7 that shape runs, and the person's insert
is refused with 42501 because the check finds no member row.

UMF's `TABLES_POLICY_CYCLE` counts every command's rule, so it refuses both shapes.
For a SELECT cycle the refusal turns a run-time 42P17 into a build-time error. For
an insert-edge cycle it is a design choice, stricter than PostgreSQL, and this
design keeps it unchanged: relaxing it would admit sources whose behaviour depends
on which rows already exist, and no studio rule needs such a cycle. It changes
nothing the studio sees, because the studio's rules (section 4) have no cycle of
either shape. Relaxing the refusal to SELECT cycles only would be its own change.

## 2. What UMF does and what the host does

UMF adds pure functions only, each an operation in the core's one dispatch
(ADR-010 decision 3).

| Function | Input | Output | Change |
| --- | --- | --- | --- |
| Inspect a tables source | source document | diagnostics, completeness | Knows `where`, `memberships`, `memberIn`, `refusal`, `trim`, `length` |
| Compile a deployment | source, deployment configuration | bundle (DDL, policies, lookup functions, grants) and a separate refusal table | Emits the new rules' SQL and the refusal table |
| Classify a native failure | SQLSTATE, constraint name, refusal table | an ADR-010 failure name with code, message and `retryable`; `constraint`, `code`, `message` from the refusal table when declared | New |

| Owner | Does |
| --- | --- |
| The host | Connects, installs the bundle under its administrative authority, runs statements and transactions, writes the first admin row in its team-creation action, passes each native failure to the classifier and returns its answer |
| Weft | Compiles commands and actions to statements, unchanged. The commands run under the policies this design generates |
| PostgreSQL | Enforces every rule |

UMF runs nothing, keeps no state and opens no connection. [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) amends the
CONTRACT-081 scope sentence and DB-001 accordingly; this design does not.

## 3. Rule `where`

```json
{"kind":"where","expr":{"op":"eq",
  "left":{"op":"field","field":{"module":"teams","element":"app_state"}},
  "right":{"op":"literal","value":{"string":"published"}}}}
```

`expr` is the existing `Expr`. It MUST be boolean and references only Fields of the
Record the rule applies to: the table's own Record at top level, the target Record
inside `related`, the last step's Record inside `via`. Literal domains follow the
existing rules: no coercion, no normalization, SQL null logic retained. It counts
toward the module's node budget (4096) and depth (16).

| Command | Applied to |
| --- | --- |
| SELECT, DELETE | The old row (USING) |
| INSERT | The new row (WITH CHECK) |
| UPDATE | Both, as for every rule today |

With the signed-identity profile, `where` starts with the person's verification, as
`allow` does (CONTRACT-087, "Row rules").

**Lowering.** `policy_sql` (`crates/umf-codegen/src/deployment/mod.rs:3095`) gains
a `where` branch that renders the expression with `expression_sql` (`:2793`)
against the rule's alias. Literals are exact typed SQL literals, as in checks; no
value becomes SQL syntax. `where` reads no table and adds no edge to the policy
graph. A USING miss skips the row; a WITH CHECK miss is SQLSTATE 42501.

**One form for membership-shaped rules.** `mayManage`, `buildsIn` and `mayEdit` are
all "the person has a member row with this value". `related(..., all[owner,
where])` can express them before memberships exist, but once section 4 lands,
`memberIn` is the canonical form and the fixtures use only it. `where` alone is for
rules on the row's own fields, such as "published apps are readable".

## 4. Memberships and `memberIn`

### Source

```json
"memberships":[
 {"id":"team_admins","record":{"module":"teams","element":"TeamMember"},
  "person":{"module":"teams","element":"member_principal"},
  "keys":[{"module":"teams","element":"member_team"}],
  "where":{"op":"eq","left":{"op":"field","field":{"module":"teams","element":"member_role"}},
           "right":{"op":"literal","value":{"string":"admin"}}}}]
```

```json
{"kind":"memberIn","membership":"team_admins",
 "matches":[{"source":{"module":"teams","element":"member_team"},
             "target":{"module":"teams","element":"member_team"}}]}
```

A membership names a Record with a native table in this module, a required text
`person` Field, one to four required `keys` and an optional `where` over that
Record's Fields only. `memberIn` is true when the person has a member row whose
keys equal the row's `source` Fields and whose `where` holds. `matches` covers every
key exactly once, and each source Field has the same scalar carrier as its key. A
module declares at most 32 memberships.

### The studio's rules

| Table | Command | Rule |
| --- | --- | --- |
| `team` | select | `memberIn(team_members, team_id)` |
| `team_member` | select | `any[owner(member_principal), memberIn(team_members, member_team)]` |
| `team_member` | insert, update, delete (person) | `memberIn(team_admins, member_team)` |
| `team_member` | insert (batch) | `where(member_role = 'admin')` |
| `app` | insert | `all[owner(app_owner), memberIn(team_builders, app_team)]` |
| `app` | update | `memberIn(app_editors, app_id)` |

`team_members` has no `where`; `team_builders` has role `admin` or `builder`;
`app_editors` is over `Share` with level `editor`, keyed by `share_app`.

**The first admin, and team creation.** A new team has no admin, so no person rule
can admit its first member row. The rule, shared with SD-911 and SD-038: the team
row is written as the person (by the person's `tx/2` statements, or a plain host
insert), and the creator's admin row is a host operation under the batch audience,
marked `bootstrap` (SD-038's `app.lower` marks it), in the same transaction, which
the host owns. The admin-row insert is never part of a single-principal `tx/2`
action, and a `tx/2` effect carries no audience of its own. The batch rule admits
only admin rows. No person rule admits a self-insert, so a creator who is later
removed cannot add themselves back (case `removed-creator-readds-self`). An earlier
draft admitted the creator through `related(team, owner(team_by))`; that let a
removed creator return, and it is withdrawn.

**Insert without `RETURNING`.** The `team` select rule is `memberIn` only, and at
the team insert no member row exists yet. PostgreSQL applies SELECT policies to the
rows an `INSERT ... RETURNING` returns, so the person's team insert must not return
the row; the host already holds the key it generated. Which insert form Weft emits
for a table whose select rule does not admit the new row is open for Weft; case
`creator-inserts-team` records both forms. This is from PostgreSQL's documentation,
not a run.

### Why it cannot recurse

1. The lookup is a function whose body is one fixed `SELECT` over the membership's
   table, filtered by the person and the `where`. It reads no other table and calls
   nothing but, under signed identity, `umf_identity_person()`.
2. It is `SECURITY DEFINER`, and PostgreSQL does not inline such functions, so its
   query is planned on its own, not inside the policy expansion that called it.
3. Inside it, the membership table's policies for the function's owner apply. That
   owner is `ruleRole`, whose one policy on the table is `USING (TRUE)`.
4. `memberIn` adds no edge to the policy graph. `related` and `via` still do, and a
   cycle of those still refuses.

Transitive membership (teams of teams) is not supported. Nothing uses `WITH
RECURSIVE`. Points 2 and 3 are proofs P2 and P3 in section 8.

### What it may reveal

The lookup returns only the keys of the person's own member rows. The build MUST
refuse a membership whose table's person SELECT rule does not include
`owner(person)` as the rule itself or as a direct member of its top-level `any`
(`TABLES_MEMBERSHIP_DISCLOSURE`), so the lookup returns nothing the person cannot
already select. A membership's `where` is an `Expr` over its own Record's Fields, so a `related`, `via`, `memberIn` or
group rule there fails schema validation (`EXTENSION_STRUCTURE`). An optional key, a partial match and a carrier
mismatch are `TABLES_MEMBERSHIP_SHAPE`.

### Lowering on PostgreSQL 18 and Lakebase

The deployment configuration gains `ruleRole`, a non-login role the host creates,
required when the source declares memberships (`TABLES_RULE_ROLE`). It cannot be
the owner role: the owner is subject to `FORCE ROW LEVEL SECURITY` on every table,
and giving it a `USING (TRUE)` policy would undo what forcing says about it.
Installation refuses a `ruleRole` that can log in, has superuser, BYPASSRLS,
CREATEROLE or replication, is a member of any role, owns anything other than the
lookup functions, or equals another configured role.

To make `ruleRole` the functions' owner, the installing role (the owner role) must
hold membership in `ruleRole` with `SET TRUE, INHERIT FALSE`. `ruleRole` needs
`USAGE` and `CREATE` on the install schema (PostgreSQL requires `CREATE` of a new
owner), granted by the schema's owner, and `SELECT` on exactly the person, key and
`where` columns of each membership table. The guard compares exactly that set.

The installation runs in this order: create the function as the owner role;
`REVOKE ALL ... FROM PUBLIC` and `GRANT EXECUTE ... TO personRole`; then `ALTER
FUNCTION ... OWNER TO ruleRole`. After the transfer the owner role no longer owns the
function, and a later revoke or grant is a silent no-op. The resulting ACL is
`ruleRole=X/ruleRole, personRole=X/ruleRole`.

On Lakebase (proof P5, 18.7):

- The installer session has `BYPASSRLS` and is not subject to row security. Every
  person-facing check, in the harness and in the host, runs after `SET ROLE
  <person>`, which drops the attribute. A host that serves people on the installer
  login without `SET ROLE` reads every row.
- The role that created `ruleRole` holds `ADMIN` on it (no `SET`, no `INHERIT`). The
  row is the creator's own, and the guard refuses it; see "The creator's row".
- `GRANT CREATE ON SCHEMA` issued by anyone but the schema owner grants nothing, and
  the ownership transfer then fails with `permission denied for schema`.

**The creator's row.** The role that creates `ruleRole` keeps `ADMIN` on it, and with
that it can grant itself `ruleRole` between two runs of the guard and read every
membership row. On PostgreSQL 18.6 the row `CREATE ROLE` leaves is `ADMIN` only, granted
by the bootstrap superuser. The creator cannot remove it: `REVOKE ADMIN OPTION FOR
ruleRole FROM creator` run by the creator only warns that the creator granted nothing,
because the grantor of the row is the bootstrap superuser. Only
`REVOKE <ruleRole> FROM <creator>`, run by the bootstrap superuser, removes the row.
`REVOKE ADMIN OPTION FOR <ruleRole> FROM <creator>`, even as the superuser, does not: it
leaves a row in `pg_auth_members` with `admin_option`, `set_option` and `inherit_option`
all false, which is not the owner's row and which the guard still refuses. A `ruleRole`
created by a superuser has no creator row at all (`pg_auth_members` holds no row for it),
which is the simplest host step. After `REVOKE <ruleRole> FROM <creator>` the creator's
`GRANT ruleRole` fails with 42501 (cases
`creator-admin-grants-itself-the-rule-role`, `creator-cannot-revoke-its-own-admin-row`
and `revoked-creator-cannot-grant-the-rule-role`). A bundle runs as the owner role and
cannot revoke the row, so removing it is a host step at the time it creates `ruleRole`,
next to the owner's membership, and not a bundle step. The host does one of two things,
then `GRANT <ruleRole> TO <ownerRole> WITH SET TRUE, INHERIT FALSE`: create `ruleRole` as a
superuser, or run `REVOKE <ruleRole> FROM <creator>` as the bootstrap superuser. Verified
on 18.6: the full `REVOKE` leaves zero rows, the `ADMIN OPTION FOR` form leaves one
all-false row, and a superuser-created role has zero rows.

The guard therefore accepts one membership in `ruleRole`, the owner's, and refuses every
`ADMIN` row, from any grantor (`rule-role-invalid`). This leaves no standing privilege
and one code path, at the price that a host which cannot revoke the creator's row, such
as Lakebase where the grantor is not the bootstrap superuser, fails closed until it can.
The guard reads the catalog at the moment it runs, so a host runs it when it starts,
and again after anything that can change roles; running it is the host's job, not
UMF's. Lakebase remains unproven.

Keys keep the key Field's native type. One key compares with `IN`; two to four keys
compare as a row:

```sql
CREATE POLICY "umf_rule_read" ON s.team_member AS PERMISSIVE FOR SELECT
  TO rule_role USING (TRUE);
GRANT SELECT (member_team, member_principal, member_role) ON s.team_member TO rule_role;

CREATE FUNCTION s.umf_member_team_admins(person text)
  RETURNS TABLE (k1 uuid)
  LANGUAGE sql STABLE PARALLEL RESTRICTED SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
AS $umf$
  SELECT m.member_team FROM s.team_member AS m
  WHERE m.member_principal COLLATE "C" = person COLLATE "C"
    AND person COLLATE "C" = pg_catalog.current_setting('role') COLLATE "C"
    AND m.member_role = 'admin'
$umf$;
REVOKE ALL ON FUNCTION s.umf_member_team_admins(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION s.umf_member_team_admins(text) TO person_role;
ALTER FUNCTION s.umf_member_team_admins(text) OWNER TO rule_role;

CREATE POLICY ... ON s.team_member FOR INSERT TO person_role
  WITH CHECK (member_team IN (SELECT k1 FROM s.umf_member_team_admins(CURRENT_USER::text)));

-- a two-key membership
... WITH CHECK ((org_id, project_id) IN (SELECT k1, k2 FROM s.umf_member_project_leads(CURRENT_USER::text)));
```

**Two signatures, one per identity profile.** Inside a `SECURITY DEFINER` function
`CURRENT_USER` is the owner, so under per-person roles the policy passes
`CURRENT_USER` in, evaluated in the person's context. The function also requires
the argument to equal the `role` setting, which `SET ROLE` sets and a person role
cannot change to another person, since person roles hold `personRole` with
`SET FALSE`. That check only narrows: a direct call naming someone else returns no
rows, and so does a session that entered the person without `SET ROLE`. It does not
make a setting a source of authority, which CONTRACT-081 refuses. Under signed
identity the person comes from the verified value inside the function, so it takes
no argument and filters by `(SELECT s.umf_identity_person())`; `ruleRole` gets
`EXECUTE` on that one function. That the `role` setting survives inside a definer
function is proof P4, which passed on both targets.

**Cost.** The call is uncorrelated, so PostgreSQL evaluates it once per statement
as a hashed subplan, and each row is a hash probe. The build MUST refuse a
membership with no declared index whose leading Fields are `person` and then the
keys (`TABLES_MEMBERSHIP_INDEX`), so the lookup is an index range scan over the
person's own memberships. A plan-shape check (`EXPLAIN (ANALYZE)` showing one
function scan) runs nightly with the native proofs, not in the conformance corpus.

**Lifecycle checks.** The functions, their owner, settings, grants and bodies, and
the `ruleRole` policies and grants are part of the bundle and are compared at
installation and by every guard, as CONTRACT-087's identity functions are. The
external-authority check exempts them by native id and nothing else. They are
generated from source; an author cannot supply a body, so CONTRACT-081's refusal of
author `SECURITY DEFINER` workarounds stands.

**Who owns generated definer functions.** One rule for every generated `SECURITY
DEFINER` function: it is part of the bundle, compared by every guard, never supplied
by an author, and owned by the owner role, unless it reads a table under forced row
security, in which case it is owned by `ruleRole`. Today that means CONTRACT-087's
identity functions (owner role) and these lookups (`ruleRole`). Proof P5 showed
Lakebase allows the second.

### Other targets

| Target | `where` | `memberIn` |
| --- | --- | --- |
| Lakebase | As PostgreSQL (proofs P2 to P5 passed on 18.7) | Same, with the installation notes above |
| Unity Catalog Delta tables | Not applicable: no lowering exists | Not applicable |
| Cloudflare D1 (`worker-owner/1`) | Refuse | Refuse |

Unity Catalog row filters are read-side only and have no `WITH CHECK` (CONTRACT-063,
Non-Normative Notes; SD-008 section 3), and UMF has no Unity Catalog lowering of row
rules, so there is no compile path to refuse and no fixture case for it. A future
Unity Catalog lowering would have to refuse both kinds.

## 5. Refusal codes and the failure classifier

### Codes and messages on constraints

```json
{"id":"team_name_present","name":"team_name_present",
 "expression":{"op":"gt","left":{"op":"length","arg":{"op":"trim","arg":{"op":"field","field":{"module":"teams","element":"team_name"}}}},
               "right":{"op":"literal","value":{"integerToken":"0"}}},
 "refusal":{"code":"team_name_required","message":"Give the team a name"}}
```

Checks and unique indexes gain an optional `refusal:{code,message}`. `code` matches
`^[a-z][a-z0-9_]{0,62}$`; `message` is 1 to 512 characters, in the source's
language. Compilation emits a refusal table, mapping each constraint's native name
to its id, code and message, as its own artifact beside the bundle, so classifying a
failure does not parse the bundle.

### The classifier

The classifier is ADR-010's, decision 4: it takes the SQLSTATE and constraint name
the host read from the driver's error, and the refusal table, and returns one of the
names defined there, with a code, a message and a `retryable` flag. Native text
never reaches the caller. This design adds the refusal table: for a check or unique
index that declares `refusal`, the result's `constraint`, `code` and `message` come
from it. A check without a refusal code is not a declared precondition and
classifies as ADR-010 says.

The five Python copies listed in section 1 retire when the classifier lands; the
host calls the classifier instead. The outcome carriers keep their versions: the
classifier's output is a separate value the host attaches, so no receipt digest or
signature that binds `umf.table-outcome/0.2` (CONTRACT-087) changes.

### `trim` and `length`

`{op:"trim",arg}` removes leading and trailing Unicode `White_Space` code points,
rendered as `btrim` with that fixed set written out, not a locale class.
`{op:"length",arg}` counts code points. Both take strings only. D1 refuses them, as
it refuses checks; Unity Catalog has no table-check lowering in UMF and refuses
them.

## 6. Cut from this design

| Item | Decision | What covers the need meanwhile |
| --- | --- | --- |
| `atLeast` invariant (deferred trigger, advisory lock, isolation refusal) | Cut | The last-admin rule is an `assert` (CONTRACT-912) in the host's demote and remove actions, which run SERIALIZABLE under SD-911 |
| `keyForms` and `casefold` unique keys | Deferred | The case-insensitive team name stays a check in the host until a fold operation exists in `Expr` now that Lakebase is known to be PostgreSQL 18.7 (proof P6). When built, it is an `Expr` op in an index key, not a parallel array |
| Migrations of installed modules to the new rules | Deferred | Fresh installs only. No installed UMF-table database needs migrating today; the proof's resources were deleted |
| Interface-against-interface differential runs | Cut | Each interface runs the same data fixtures once |
| `older-inspector` case | Cut | Older tools fail closed by CONTRACT-081's precedent; no corpus case needed |
| A new outcome version `umf.table-outcome/0.3` | Cut | The classifier's output is a separate value (section 5) |

## 7. Compatibility and versioning

| Item | Change |
| --- | --- |
| `umf.tables` | Stays `0.1.0`. `where` and `memberIn` are new `RowRule` branches; `memberships` and `refusal` are new optional members; `trim` and `length` are new `Expr` branches. This follows the JSON additions' precedent (CONTRACT-081, "JSON, arrays and index access"): an older inspector reports them as unknown or invalid, and neither compiles |
| `postgresql18/0.1` | Unchanged for sources without the additions; their bundles are byte-for-byte what they are today |
| Deployment configuration | New optional `ruleRole`, required with memberships |
| Signed identity | Supported. `memberOf` and `memberOfRole` stay refused under that profile |
| Existing rules | No meaning changes; the cycle refusal is unchanged |

## 8. Acceptance gate: native proofs

A spike ran each proof by hand-written SQL on PostgreSQL 18.6 and on a throwaway
Lakebase project (18.7) on 2026-12-23; the log is on the pull request. P2 to P6
pass. P1 as first written failed, and the design's account of the cycle refusal
changed (section 1). Slice 1 (`where`) and the classifier did not depend on them.
The memberships slice is promoted on the harness runs below, which repeat these
cases from `native-cases.json`.

**Who runs them.** The database gates of
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) decision 4:
the one test-only harness in UMF's repository runs `native-cases.json`, and the
host's workers (batten workers) run it, with a stated corpus version, on PostgreSQL
18 and on a Lakebase project, and attach the logs to the PR that promotes the slice.
Promotion and selectability of the memberships slice wait for those runs, not for
approval of this design. Whether UMF's own CI also runs the harness is ADR-010's
open question.

| Proof | What it shows | Case | Result (2026-12-23) |
| --- | --- | --- | --- |
| P1 | PostgreSQL refuses a SELECT-to-SELECT policy cycle with 42P17, and does not refuse an insert-edge cycle | `postgres-refuses-select-cycle`, `postgres-accepts-insert-edge-cycle` | 42P17 for the SELECT cycle; the insert-edge case gave 42501, not 42P17 |
| P2 | A `SECURITY DEFINER` lookup in a policy that reads the policy's own table raises no 42P17 | `member-sees-peers`, `no-recursion-error` | Pass |
| P3 | The `ruleRole` policy is the only one applied inside the lookup | `lookup-direct-other-person`, `outsider-sees-nothing` | Pass |
| P4 | `current_setting('role')` inside a definer function returns the `SET ROLE` value | `lookup-direct-other-person` | Pass. Entering a person without `SET ROLE` was not exercised |
| P5 | Lakebase allows the owner role's `SET` membership in `ruleRole`, the schema grants and the ownership transfer | install on Lakebase | Pass, with the installation notes in section 4 |
| P6 | Lakebase's PostgreSQL version | recorded with the spike | `PostgreSQL 18.7` |

If P2 to P5 fail on either target, memberships are withdrawn and member visibility
stays as the proof left it; `where` and refusal codes do not depend on them.

## 9. Conformance fixtures

All under `fixtures/table-lifecycle/row-rules/`, fabricated data only, in ADR-010's
fixture format (operation, input, expected result or diagnostic codes) and run by
its one runner through every interface. The expected rows are written in the
cases, so this design needs no in-memory reference store. The tables below describe each case by its
edit of `teams.json` for readability; the committed case holds the full input.

| File | Content | Needs a database |
| --- | --- | --- |
| `teams.json` | One source: `Team`, `TeamMember` (role `admin`, `builder`, `viewer`; `member_team` is a uuid), `App` (with `app_state`), `Share` (level `viewer`, `editor`), a two-key `ProjectLead` membership, the memberships and rules of section 4, the constraints of section 5 | No |
| `inspection-cases.json` | Edits of `teams.json` (JSON Pointer and value) with the exact expected diagnostics | No |
| `vectors-0.1.json` | The exact policy, function and grant SQL, and the refusal table, for `teams.json` | No |
| `classify-cases.json` | SQLSTATE, constraint name and refusal table, with the expected classifier output | No |
| `native-cases.json` | People, seed rows, and per case the person, identity profile, SQL text and parameters, and the expected rows, SQLSTATE and classifier output | Yes. Run by the one database harness (section 8) |

### Inspection cases

| Case | Edit | Expected |
| --- | --- | --- |
| `valid` | none | no diagnostics, complete |
| `where-literal-domain` | `app_state` compared with `{integerToken:"1"}` | `TABLES_EXPRESSION_TYPE` and `TABLES_LITERAL`, as for a check |
| `where-foreign-field` | top-level `where` on `app` names `member_role` | `TABLES_EXPRESSION_SCOPE` |
| `where-not-boolean` | `expr` is a bare field | `TABLES_EXPRESSION_TYPE` |
| `related-self-cycle` | `team_member` select is `related(TeamMember, member_team→member_team, owner)` | `TABLES_POLICY_CYCLE` (unchanged) |
| `insert-edge-cycle` | `team` insert reads `team_member` through `related`; `team_member` select reads `team` | `TABLES_POLICY_CYCLE` (unchanged; stricter than PostgreSQL, section 1) |
| `membership-breaks-cycle` | the previous case with `team_member` select as `memberIn(team_members)` | no diagnostics |
| `membership-disclosure` | `team_member` select without `owner(member_principal)` | `TABLES_MEMBERSHIP_DISCLOSURE` |
| `membership-where-related` | a membership `where` replaced by a `related` | `EXTENSION_STRUCTURE` |
| `membership-no-index` | drop the `(member_principal, member_team)` index | `TABLES_MEMBERSHIP_INDEX` |
| `membership-optional-key` | `member_team` absent-allowed | `TABLES_MEMBERSHIP_SHAPE` |
| `member-in-partial-match` | the two-key `memberIn` matches one key | `TABLES_MEMBERSHIP_SHAPE` |
| `member-in-carrier` | a text source matched to the uuid key | `TABLES_MEMBERSHIP_SHAPE` |
| `no-rule-role` | configuration without `ruleRole` | `TABLES_RULE_ROLE` at compile |
| `refusal-code-shape` | `code` is `Name Taken` | `TABLES_REFUSAL` |
| `trim-non-string` | `trim` of an integer Field | `TABLES_EXPRESSION_TYPE` |
| `d1-refuses` | compile for D1 | unsupported, with the rule's path |

### Classifier cases

| Case | Input | Expected |
| --- | --- | --- |
| `declared-check` | 23514, `team_name_present` | `PRECONDITION_FAILED`, `team_name_present`, `team_name_required`, the message, not retryable |
| `declared-unique` | 23505, a declared unique index | `CONFLICT` with its code, not retryable |
| `undeclared-unique` | 23505, an undeclared constraint | `CONFLICT` alone |
| `undeclared-check` | 23514, a check without `refusal` | `NATIVE_FAILURE`, not retryable |
| `rls-with-check` | 42501, no constraint | `DENIED` |
| `serialization` | 40001 | `RETRY`, retryable |
| `deadlock` | 40P01 | `RETRY`, retryable |
| `unknown-sqlstate` | `XX000` | `NATIVE_FAILURE`, not retryable |

### Native cases

Cases marked later slice need the batch admin row or the refusal table and are not yet in the fixture.
The fixture also holds `member-sees-team-apps`, `two-key-non-lead-sees-nothing`, `lookup-direct-own-person` and three
`signed-*` cases.

People: `admin`, `builder`, `viewer` (members of team T1), `outsider`, `editor` and
`reader` (shares on app A1 with levels `editor` and `viewer`).

| Case | Statement | Expected |
| --- | --- | --- |
| `builder-registers-app` | `builder` inserts an app in T1 | committed |
| `viewer-cannot-register-app` | `viewer` inserts an app in T1 | 42501, `DENIED` |
| `outsider-cannot-register-app` | `outsider` inserts an app in T1 | 42501, `DENIED` |
| `editor-updates-app` | `editor` updates A1 | one row changed |
| `viewer-update-skips-app` | `reader` updates A1 | no row changed |
| `published-readable` | `outsider` selects a published app under a `where` select rule | one row |
| `member-sees-team` | `viewer` selects teams | T1 only |
| `member-sees-peers` | `viewer` selects members of T1 | three rows |
| `outsider-sees-nothing` | `outsider` selects teams and members | none |
| `admin-adds-member` | `admin` inserts a member of T1 | committed |
| `builder-cannot-add-member` | `builder` inserts a member of T1 | 42501, `DENIED` |
| `builder-promotes-self` | `builder` sets own role to `admin` | no row changed |
| `insert-sees-old-snapshot` | `outsider` inserts, in one statement, an admin row for themselves and a viewer row in a team they have no row in | 42501, `DENIED` |
| `creator-inserts-team` (later slice) | a person inserts team T2, once without and once with `RETURNING` | committed without; 42501 with |
| `creator-first-admin` (later slice) | batch audience inserts the creator's admin row of a new team T2 | committed |
| `batch-non-admin-row` (later slice) | batch audience inserts a `viewer` row | 42501, `DENIED` |
| `removed-creator-readds-self` | T2's creator, whose admin row was removed, inserts an admin row for themselves | 42501, `DENIED` |
| `two-key-membership` | a project lead selects their project's rows | only those rows |
| `lookup-direct-other-person` | `viewer` calls the lookup naming `admin` | no rows |
| `no-recursion-error` | every statement in this file | no 42P17 |
| `postgres-refuses-select-cycle` | hand-written policies outside UMF: `team` select reads `team_member`, `team_member` select reads `team`; a person selects `team_member` or inserts a team | 42P17 |
| `postgres-accepts-insert-edge-cycle` | hand-written policies outside UMF: `team` insert reads `team_member`, `team_member` select reads `team`, `team` select `USING (TRUE)`; a person inserts a team with no member row | 42501, `DENIED`; no 42P17 |
| `bad-identity` | signed-identity profile, tampered value | no rows; inserts 42501 |
| `team-name-blank` (later slice) | insert team `"  "` | 23514, `PRECONDITION_FAILED`, `team_name_required` |

## 10. The smallest slice and sizes

The first goal is a read-only declared app screen, on two tracks, with the `where`
rule first. Writes through `tx/2` and the rest of the `umf.app` interpreter follow.
The slice order is the owner's to confirm (section 11). Estimates are from reading;
rows owned by other designs are sized there and listed so the plan is whole.

**Track A: rules and reads.**

| # | Work | Design | Owner | Size |
| --- | --- | --- | --- | --- |
| A0 | Spike of P1 to P6: done 2026-12-23. The harness runs that promote A2 remain | this | batten workers | done; harness runs with A2 |
| A1 | `where`: schema, inspector, `policy_sql`, signed-identity prefix, refusals, fixtures | this | UMF | 1 week |
| A2 | Memberships and `memberIn`, fresh installs, after P2 to P5 | this | UMF | 2 to 3 weeks |
| A3 | Read sets per parent | SD-037 | UMF, Weft, host | as sized there |
| A4 | The classifier's read subset, pulled forward from writes: `DENIED`, `RETRY`, `NATIVE_FAILURE`, so a read through row rules reports its failures by ADR-010's names | this | UMF | 2 to 3 days |

**Track B: the declared screen.** The `umf.app` interpreter's `validate`,
`evaluate`, `lower` for access and read sets, and `derive` (SD-038 and ADR-009),
as sized there.

**Then writes.** Refusal codes, the refusal table, the classifier's write names
(`CONFLICT`, `PRECONDITION_FAILED`), `trim` and `length` (this design, about 1 week,
retiring the five Python copies); `tx/2`
insert and assert as functions (SD-911); Weft's statement programs; the host's team
creation with the batch admin row, the classifier on failures, the last-admin
`assert` (host, 1 to 2 weeks); then the interpreter's `bind`, `interpret` and checks.

The studio's own records screen needs only A1 after A0, because its page and its
team creation already run as host operations. This design's own work is about 4.5
to 6 weeks. The work ADR-010 decisions 3 and 4 need before any fixture can run (the
one dispatch through each interface, the runner and its comparison function) is
not sized in this design.

## 11. Decisions and questions

Questions about interfaces, bindings and parallel code are in ADR-010.

**Settled by this design, as recommended in review:**

| # | Decision |
| --- | --- |
| D1 | The rule is called `where`, on the existing `Expr` |
| D2 | Generated definer functions follow the ownership rule in section 4 (owner role, or `ruleRole` for tables under forced row security) |
| D3 | Under per-person roles the `role` setting is a narrowing check inside the lookup, confirmed by proof P4 on both targets and kept as the harness case `lookup-direct-other-person` |
| D4 | Each membership needs a declared index; UMF emits no index the source did not declare |
| D5 | Memberships match the person only, not group rows, until SD-034's group model exists |
| D6 | Messages are in one language per source, with a stable `code`; clients localize by code |
| D7 | The creator's admin row is a host operation under the batch audience, marked `bootstrap`, outside any single-principal `tx/2` action, as in section 4; shared with SD-911 and SD-038 |

**For the owner:**

| # | Question | Recommendation |
| --- | --- | --- |
| Q1 | The slice order in section 10: a read-only declared screen first on two tracks, then writes | Yes |

## 12. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| One table per role (`team_admin`, `team_builder`) | Duplicates membership; a role change becomes a delete and an insert across tables |
| A native role per team and role, used with `memberOf` | Needs CREATEROLE at run time, which CONTRACT-081 forbids for runtime roles |
| `memberOfRole` | One global in-app role, not a role within a team |
| Lift the cycle refusal and let PostgreSQL decide | PostgreSQL refuses SELECT cycles only at run time, with 42P17, and accepts insert-edge cycles whose result depends on existing rows |
| Author-written `SECURITY DEFINER` helpers through `toleratedFunctions` | CONTRACT-081 refuses author definer workarounds; UMF cannot verify their bodies |
| A denormalized peer table kept by triggers or a batch hook | A second copy of membership that can drift |
| The owner role owning the lookups | It would need a `USING (TRUE)` policy on member tables, undoing `FORCE ROW LEVEL SECURITY` for it |
| Admitting the creator's first admin row by a person rule on `team_by` | A removed creator could add themselves back |
| Filter in the host after reading | Loses database enforcement, the point of serving each call as the person |
| A table invariant (`atLeast`) for the last-admin rule | A trigger, a lock and an isolation refusal for one rule; an action `assert` covers it (section 6) |
