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

**Status:** proposed, for the owner's review. Nothing is implemented. Acceptance
waits for the native proofs in section 8, on PostgreSQL 18 and on one Lakebase
project. If accepted, the normative text in sections 3 to 5 moves into CONTRACT-081.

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

### Why the cycle refusal is right

The refusal counts every command's rule, not only SELECT rules. That matches
PostgreSQL as read in `rewriteHandler.c`: while the rewriter expands one relation's
policies, WITH CHECK included, a subquery that reaches the same relation again is
refused with "infinite recursion detected in policy" (SQLSTATE 42P17). So an insert
rule on `team` that reads `team_member`, with a `team_member` SELECT rule that reads
`team`, fails at run time although neither SELECT rule reads its own table. This
design keeps the refusal and adds a form that has no cycle by construction. Not
verified by a run; it is proof P1 in section 8.

## 2. What UMF does and what the host does

UMF adds pure functions only, each an operation in the core's one dispatch
(ADR-010 decision 3).

| Function | Input | Output | Change |
| --- | --- | --- | --- |
| Inspect a tables source | source document | diagnostics, completeness | Knows `where`, `memberships`, `memberIn`, `refusal`, `trim`, `length` |
| Compile a deployment | source, deployment configuration | bundle (DDL, policies, lookup functions, grants) and a separate refusal table | Emits the new rules' SQL and the refusal table |
| Classify a native failure | SQLSTATE, constraint name, refusal table | `reason`, plus `constraint`, `code`, `message` when declared | New |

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

**The first admin.** A new team has no admin, so no person rule can admit its first
member row. The host's team-creation action inserts the team as the person and the
creator's admin row under the batch audience, in one transaction. The batch rule
admits only admin rows. No person rule admits a self-insert, so a creator who is
later removed cannot add themselves back (case `removed-creator-readds-self`). An
earlier draft admitted the creator through `related(team, owner(team_by))`; that let
a removed creator return, and it is withdrawn.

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
already select. A membership's `where` cannot use `related`, `via`, `memberIn` or a
group rule (`TABLES_MEMBERSHIP_SHAPE`).

### Lowering on PostgreSQL 18 and Lakebase

The deployment configuration gains `ruleRole`, a non-login role the host creates,
required when the source declares memberships (`TABLES_RULE_ROLE`). It cannot be
the owner role: the owner is subject to `FORCE ROW LEVEL SECURITY` on every table,
and giving it a `USING (TRUE)` policy would undo what forcing says about it.
Installation refuses a `ruleRole` that can log in, has superuser, BYPASSRLS,
CREATEROLE or replication, is a member of any role, owns anything other than the
lookup functions, or equals another configured role.

To make `ruleRole` the functions' owner, the installing role (the owner role) must
hold membership in `ruleRole` with `SET TRUE, INHERIT FALSE`, and `ruleRole` needs
`CREATE` on the install schema, which PostgreSQL requires of a new owner. `ruleRole`
holds `SELECT` on exactly the person, key and `where` columns of each membership
table. The guard compares exactly that set. Whether Lakebase allows the membership
and the ownership transfer is proof P5.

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
ALTER FUNCTION s.umf_member_team_admins(text) OWNER TO rule_role;
REVOKE ALL ON FUNCTION s.umf_member_team_admins(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION s.umf_member_team_admins(text) TO person_role;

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
function is proof P4.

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

### Other targets

| Target | `where` | `memberIn` |
| --- | --- | --- |
| Lakebase | As PostgreSQL, after proofs P1 to P5 pass there | Same |
| Unity Catalog Delta tables | Refuse | Refuse |
| Cloudflare D1 (`worker-owner/1`) | Refuse | Refuse |

Unity Catalog row filters are read-side only and have no `WITH CHECK` (CONTRACT-063,
Non-Normative Notes; SD-008 section 3), and UMF has no Unity Catalog lowering of row
rules. Both kinds refuse there with the source path.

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

The classifier takes the SQLSTATE and constraint name the host read from the
driver's error, and the refusal table, and returns `reason` (today's vocabulary:
`DENIED`, `CONFLICT`, `PRECONDITION_FAILED`, `INVALID`, `LIMIT_EXCEEDED`, `BUSY` and
the rest) with `constraint`, `code` and `message` when the constraint is declared.
Native text never reaches the caller. ADR-010 decision 4 makes this the one
classifier for every design; this section fixes its input, its output and the
refusal table that row rules add.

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
| `keyForms` and `casefold` unique keys | Deferred | The case-insensitive team name stays a check in the host until a fold operation exists in `Expr` and Lakebase's version is known (proof P6). When built, it is an `Expr` op in an index key, not a parallel array |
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

Acceptance waits for these, run on PostgreSQL 18 and on one Lakebase project by a
short spike before slice 1 starts. Until then each is from reading.

| Proof | What it shows | Case |
| --- | --- | --- |
| P1 | PostgreSQL refuses an insert-edge cycle with 42P17, so the build's refusal is needed | `postgres-refuses-insert-edge-cycle` |
| P2 | A `SECURITY DEFINER` lookup in a policy that reads the policy's own table raises no 42P17 | `member-sees-peers`, `no-recursion-error` |
| P3 | The `ruleRole` policy is the only one applied inside the lookup | `lookup-direct-other-person`, `outsider-sees-nothing` |
| P4 | `current_setting('role')` inside a definer function returns the `SET ROLE` value | `lookup-direct-other-person` |
| P5 | Lakebase allows the owner role's `SET` membership in `ruleRole`, the ownership transfer, and `CREATE` on the schema for `ruleRole` | install on Lakebase |
| P6 | Lakebase's PostgreSQL version (`SELECT version()`) | recorded with the spike |

If P2 to P4 fail on either target, memberships are withdrawn and member visibility
stays as the proof left it; `where` and refusal codes do not depend on them.

## 9. Conformance fixtures

All under `fixtures/table-lifecycle/row-rules/`, fabricated data only, in ADR-010's
fixture format (operation, input, expected result or diagnostic codes) and run by
its one runner through every interface. The tables below describe each case by its
edit of `teams.json` for readability; the committed case holds the full input.

| File | Content | Needs a database |
| --- | --- | --- |
| `teams.json` | One source: `Team`, `TeamMember` (role `admin`, `builder`, `viewer`; `member_team` is a uuid), `App` (with `app_state`), `Share` (level `viewer`, `editor`), a two-key `ProjectLead` membership, the memberships and rules of section 4, the constraints of section 5 | No |
| `inspection-cases.json` | Edits of `teams.json` (JSON Pointer and value) with the exact expected diagnostics | No |
| `vectors-0.1.json` | The exact policy, function and grant SQL, and the refusal table, for `teams.json` | No |
| `classify-cases.json` | SQLSTATE, constraint name and refusal table, with the expected classifier output | No |
| `native-cases.json` | People, seed rows, and per case the person, identity profile, SQL text and parameters, and the expected rows, SQLSTATE and classifier output | Yes. Run by whoever owns the connection: the acceptance spike, and the host's own tests |

### Inspection cases

| Case | Edit | Expected |
| --- | --- | --- |
| `valid` | none | no diagnostics, complete |
| `where-literal-domain` | `app_state` compared with `{integerToken:"1"}` | `TABLES_EXPRESSION_TYPE` |
| `where-foreign-field` | top-level `where` on `app` names `member_role` | `TABLES_EXPRESSION_SCOPE` |
| `where-not-boolean` | `expr` is a bare field | `TABLES_EXPRESSION_TYPE` |
| `related-self-cycle` | `team_member` select is `related(TeamMember, member_team→member_team, owner)` | `TABLES_POLICY_CYCLE` (unchanged) |
| `insert-edge-cycle` | `team` insert reads `team_member` through `related`; `team_member` select reads `team` | `TABLES_POLICY_CYCLE` (unchanged) |
| `membership-breaks-cycle` | the previous case with `team_member` select as `memberIn(team_members)` | no diagnostics |
| `membership-disclosure` | `team_member` select without `owner(member_principal)` | `TABLES_MEMBERSHIP_DISCLOSURE` |
| `membership-where-related` | a membership `where` replaced by a `related` | `TABLES_MEMBERSHIP_SHAPE` |
| `membership-no-index` | drop the `(member_principal, member_team)` index | `TABLES_MEMBERSHIP_INDEX` |
| `membership-optional-key` | `member_team` absent-allowed | `TABLES_MEMBERSHIP_SHAPE` |
| `member-in-partial-match` | the two-key `memberIn` matches one key | `TABLES_MEMBERSHIP_SHAPE` |
| `member-in-carrier` | a text source matched to the uuid key | `TABLES_MEMBERSHIP_SHAPE` |
| `no-rule-role` | configuration without `ruleRole` | `TABLES_RULE_ROLE` at compile |
| `refusal-code-shape` | `code` is `Name Taken` | `TABLES_REFUSAL` |
| `trim-non-string` | `trim` of an integer Field | `TABLES_EXPRESSION_TYPE` |
| `d1-refuses`, `unity-refuses` | compile for D1 or Unity Catalog | unsupported, with the rule's path |

### Classifier cases

| Case | Input | Expected |
| --- | --- | --- |
| `declared-check` | 23514, `team_name_present` | `PRECONDITION_FAILED`, `team_name_present`, `team_name_required`, the message |
| `declared-unique` | 23505, a declared unique index | `CONFLICT` with its code |
| `undeclared-unique` | 23505, an undeclared constraint | `CONFLICT` alone |
| `rls-with-check` | 42501, no constraint | `DENIED` |
| `serialization` | 40001 | `CONFLICT`, as the action executor reports it today |
| `unknown-sqlstate` | `XX000` | `BUSY` |

### Native cases

People: `admin`, `builder`, `viewer` (members of team T1), `outsider`, `editor` and
`reader` (shares on app A1 with levels `editor` and `viewer`).

| Case | Statement | Expected |
| --- | --- | --- |
| `builder-registers-app` | `builder` inserts an app in T1 | committed |
| `viewer-registers-app` | `viewer` inserts an app in T1 | 42501, `DENIED` |
| `outsider-registers-app` | `outsider` inserts an app in T1 | 42501, `DENIED` |
| `editor-edits-app` | `editor` updates A1 | one row changed |
| `reader-edits-app` | `reader` updates A1 | no row changed |
| `published-readable` | `outsider` selects a published app under a `where` select rule | one row |
| `member-sees-team` | `viewer` selects teams | T1 only |
| `member-sees-peers` | `viewer` selects members of T1 | three rows |
| `outsider-sees-nothing` | `outsider` selects teams and members | none |
| `admin-adds-member` | `admin` inserts a member of T1 | committed |
| `builder-adds-member` | `builder` inserts a member of T1 | 42501, `DENIED` |
| `builder-promotes-self` | `builder` sets own role to `admin` | no row changed |
| `insert-sees-old-snapshot` | `outsider` inserts an admin row for themselves in T1 | 42501, `DENIED` |
| `creator-first-admin` | batch audience inserts the creator's admin row of a new team T2 | committed |
| `batch-non-admin-row` | batch audience inserts a `viewer` row | 42501, `DENIED` |
| `removed-creator-readds-self` | T2's creator, removed by another admin, inserts an admin row for themselves | 42501, `DENIED` |
| `two-key-membership` | a project lead selects their project's rows | only those rows |
| `lookup-direct-other-person` | `viewer` calls the lookup naming `admin` | no rows |
| `no-recursion-error` | every statement in this file | no 42P17 |
| `postgres-refuses-insert-edge-cycle` | hand-written policies outside UMF: `team` insert reads `team_member`, `team_member` select reads `team`; a person inserts a team | 42P17 |
| `bad-identity` | signed-identity profile, tampered value | no rows; inserts 42501 |
| `team-name-blank` | insert team `"  "` | 23514, `PRECONDITION_FAILED`, `team_name_required` |

## 10. Sizes for the smallest studio slice

The smallest slice that serves the studio's records on the host with these rules.
Rows 2, 3 and 7 belong to other designs (SD-911 and SD-037) and are sized there;
they are listed so the total is honest. Estimates from reading.

| # | Work | Owner | Size |
| --- | --- | --- | --- |
| 0 | Acceptance spike: proofs P1 to P6 on PostgreSQL 18 and Lakebase | UMF | 2 to 3 days |
| 1 | `where`: schema, inspector, `policy_sql`, signed-identity prefix, refusals, fixtures | UMF | 1 week |
| 2 | `tx/2` insert and assert as pure functions (SD-911) | UMF | 2 to 2.5 weeks |
| 3 | Statement program for exact-key effects, `insert/1` and `assert` | Weft | 1 to 1.5 weeks |
| 4 | Memberships and `memberIn`, fresh installs: inspector, `ruleRole` admission, function and policy generation, lifecycle comparison, both identity profiles, fixtures | UMF | 2 to 3 weeks |
| 5 | Refusal codes, refusal table, classifier, `trim`, `length`, fixtures; retiring the five Python copies | UMF | 1 to 1.5 weeks |
| 6 | The host calls rows 2 to 5: team creation with the batch admin row, the classifier on failures, the last-admin `assert` | Host | 1 to 2 weeks |
| 7 | Read sets per parent (SD-037) | UMF, Weft, host | 4 to 5 weeks, plus 3 to 5 days in the host |

This design's own rows (0, 1, 4, 5) are about 4.5 to 6 weeks. The whole slice is
about 12 to 15 weeks in UMF and Weft and 2 to 3 in the host.

## 11. Questions for the owner

Questions about interfaces, bindings and parallel code are in ADR-010. These are
specific to this design.

| # | Question | Recommendation |
| --- | --- | --- |
| Q1 | Call the rule `where` (matching actions' `where`) or something narrower such as `fieldIn`? | `where`, on the existing `Expr` |
| Q2 | A dedicated `ruleRole` for the lookups, with the installer's `SET` membership and `CREATE` on the schema it needs? | Yes. Who owns generated `SECURITY DEFINER` code (this, CONTRACT-087's identity functions, SD-911's receipt functions) should then be one rule across designs; ADR-010 does not settle it, so it stays open here |
| Q3 | Under per-person roles, accept the `role` setting as a narrowing check inside the lookup? | Yes, gated by proof P4 and `lookup-direct-other-person` on both targets |
| Q4 | Require a declared index for each membership, or generate it? | Require it; UMF emits no index the source did not declare |
| Q5 | Should memberships also match group rows (`memberOf`)? | Not now; person only, until SD-034's group model exists |
| Q6 | Messages: one language per source, or keyed by locale? | One language plus the stable `code`; clients localize by code |
| Q7 | The first admin row: written by the host's team-creation action under the batch audience (as proposed), or a team state field a person rule can test? | The batch audience in the action. It needs no extra field and closes the re-add hole |

## 12. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| One table per role (`team_admin`, `team_builder`) | Duplicates membership; a role change becomes a delete and an insert across tables |
| A native role per team and role, used with `memberOf` | Needs CREATEROLE at run time, which CONTRACT-081 forbids for runtime roles |
| `memberOfRole` | One global in-app role, not a role within a team |
| Lift the cycle refusal and let PostgreSQL decide | PostgreSQL refuses at run time with 42P17 |
| Author-written `SECURITY DEFINER` helpers through `toleratedFunctions` | CONTRACT-081 refuses author definer workarounds; UMF cannot verify their bodies |
| A denormalized peer table kept by triggers or a batch hook | A second copy of membership that can drift |
| The owner role owning the lookups | It would need a `USING (TRUE)` policy on member tables, undoing `FORCE ROW LEVEL SECURITY` for it |
| Admitting the creator's first admin row by a person rule on `team_by` | A removed creator could add themselves back |
| Filter in the host after reading | Loses database enforcement, the point of serving each call as the person |
| A table invariant (`atLeast`) for the last-admin rule | A trigger, a lock and an isolation refusal for one rule; an action `assert` covers it (section 6) |
