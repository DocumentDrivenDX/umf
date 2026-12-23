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

# SD-035: Row rules on field values, membership lookups and declared preconditions

**Status:** proposed, for the owner's review. Nothing is implemented. Section 9
lists the questions the owner must answer before any slice starts. If accepted, the
normative text in sections 3 to 6 moves into CONTRACT-081.

## 1. Problem

A downstream Python host served a studio application's records (teams, team
members, apps, app versions) as UMF tables, from one Python process, with each call
run as the person under UMF row rules. The run (2026-12-23) worked, and it found
three things the row rules cannot say. The studio's apps are UMF documents, and its
access rules have to become UMF row rules for the host to serve them without the
studio's own JavaScript.

| Gap | What the studio does | Why UMF cannot express it | Evidence |
| --- | --- | --- | --- |
| Rules on a field's value | Only a team's admins and builders register apps (`mayManage`, `buildsIn`); only a share whose level is `editor` may edit an app (`mayEdit`) | `RowRule` has `deny`, `allow`, `owner`, `memberOf`, `memberOfRole`, `any`, `all`, `via` and `related`. None compares a field with a value. `Expr` can, but only in checks and index predicates | CONTRACT-081, "Typed expressions and row rules"; `spec/extensions/tables/schema.json` `$defs.rowRule` |
| Membership seen by members | A team is seen by its members, and a member row is seen by the other members of that team | Seeing a member row depends on member rows. That is a cycle in the policy graph, and UMF refuses it with `TABLES_POLICY_CYCLE` | `crates/umf-codegen/src/tables/mod.rs:3646` (`inspect_policies`), `:4129` (`visit_policy_graph`); `tests/table-authoring/row-scope.test.ts:40` |
| Preconditions with messages | A team name unique without regard to case; "Give the team a name"; a team keeps at least one admin | Indexes take Fields only, checks have no message, and a rule across rows has no form. The host wrote all three in Python | `$defs.index`, `$defs.check`; `python/umf_access/src/umf_access/unified/native_binding.py:18` maps SQLSTATE to a reason with no constraint |

In the proof, every team member could therefore register and edit apps, a person
saw only their own member row, adding a member went through the batch actor with a
Python check of the caller, and the three preconditions were Python.

### Why the cycle refusal is right today

The refusal counts every command's rule, not only SELECT rules. That matches
PostgreSQL: while the rewriter expands one relation's policies, including WITH
CHECK for an insert, a subquery that reaches the same relation again is refused
with "infinite recursion detected in policy". So an insert rule on `team` that
reads `team_member`, with a `team_member` SELECT rule that reads `team`, fails at
run time even though neither SELECT rule reads its own table. The refusal turns a
run-time error into a build-time one. This design keeps it and adds a form that has
no cycle by construction (section 4). The rewriter behavior is from reading
PostgreSQL's `rewriteHandler.c`; section 7 has the fixture that proves it natively.

## 2. Proposal in one paragraph

Add a row rule `where` that applies a typed `Expr` to the row the rule is on. Add
module-level `memberships`: a declared lookup of "the keys of the member rows that
name me", served by one generated, fixed-body function per membership, and a row
rule `memberIn` that tests a row's fields against it. The lookup reads only rows the
person could already read, and it reads no other table, so it cannot recurse. Add
refusal codes and messages to checks and unique indexes, a case-folded index key,
`trim` and `length` in `Expr`, and one cross-row invariant, `atLeast`, for the
last-admin rule.

## 3. Rule `where`

### Source

```json
{"kind":"where","expr":{"op":"in",
  "arg":{"op":"field","field":{"module":"teams","element":"member_role"}},
  "values":[{"string":"admin"},{"string":"builder"}]}}
```

`expr` is the existing `Expr`. It MUST be boolean, and it references only Fields of
the Record the rule applies to: the table's own Record at top level, the target
Record inside `related`, and the last step's Record inside `via`. Literal domains
follow the existing rules: no coercion, no normalization, SQL null logic retained.
The expression counts toward the module's node budget (4096) and depth (16).

### Meaning

| Command | Applied to |
| --- | --- |
| SELECT, DELETE | The old row (USING) |
| INSERT | The new row (WITH CHECK) |
| UPDATE | Both, as for every rule today. A person allowed to update a draft row cannot leave it in another state the rule refuses |

With the signed-identity profile, `where` starts with the person's verification,
as `allow` does (CONTRACT-087, "Row rules"). A bad identity makes it false.

### The studio's rules

`mayManage` and `buildsIn` on the `app` insert rule, through the existing `related`:

```json
{"kind":"related","record":{"module":"teams","element":"TeamMember"},
 "matches":[{"source":{"module":"teams","element":"app_team"},
             "target":{"module":"teams","element":"member_team"}}],
 "rule":{"kind":"all","rules":[
   {"kind":"owner","field":{"module":"teams","element":"member_principal"}},
   {"kind":"where","expr":{"op":"in","arg":{"op":"field","field":{"module":"teams","element":"member_role"}},
                           "values":[{"string":"admin"},{"string":"builder"}]}}]}}
```

`mayEdit` on the `app` update rule is the same shape over `Share` with
`share_level` equal to `editor`. A published-only read is `where` alone on the
table's own row. Section 4 gives a cheaper form for the membership-shaped rules.

### Lowering

`policy_sql` (`crates/umf-codegen/src/deployment/mod.rs:3095`) gains a `where`
branch that renders the expression with the existing `expression_sql` (`:2793`)
against the rule's alias. Literals are encoded as exact typed SQL literals, as checks
are today; no value becomes SQL syntax. The function above renders as:

```sql
(m.member_principal COLLATE "C" = CURRENT_USER::text COLLATE "C"
 AND m.member_role IN ('admin', 'builder'))
```

inside the correlated `EXISTS` that `related` already emits. Weft is unchanged:
it compiles commands, and the commands run under these policies. A `where` miss on
an UPDATE or DELETE USING clause skips the row, which UMF already reports as a
missing row; a WITH CHECK miss is SQLSTATE 42501, reported as `DENIED`.

`where` adds no edge to the policy graph, because it reads no table.

## 4. Memberships and `memberIn`

### Source

```json
"memberships":[
 {"id":"team_members","record":{"module":"teams","element":"TeamMember"},
  "person":{"module":"teams","element":"member_principal"},
  "keys":[{"module":"teams","element":"member_team"}]},
 {"id":"team_admins","record":{"module":"teams","element":"TeamMember"},
  "person":{"module":"teams","element":"member_principal"},
  "keys":[{"module":"teams","element":"member_team"}],
  "where":{"op":"eq","left":{"op":"field","field":{"module":"teams","element":"member_role"}},
           "right":{"op":"literal","value":{"string":"admin"}}}}]
```

```json
{"kind":"memberIn","membership":"team_members",
 "matches":[{"source":{"module":"teams","element":"team_id"},
             "target":{"module":"teams","element":"member_team"}}]}
```

A membership names a Record with a native table in this module, a required text
`person` Field, one to four required `keys` and an optional `where` over that
Record's Fields only. `memberIn` is true when the person has a member row whose
keys equal the row's `source` Fields and whose `where` holds. `matches` covers every
key exactly once. A module declares at most 32 memberships.

The table below also uses `team_builders` (role `admin` or `builder`) and
`app_editors` (over `Share`, level `editor`), declared the same way.

### The studio's rules with it

| Table | Command | Rule |
| --- | --- | --- |
| `team` | select | `any[owner(team_by), memberIn(team_members, team_id)]` |
| `team_member` | select | `any[owner(member_principal), memberIn(team_members, member_team)]` |
| `team_member` | insert, update, delete | `memberIn(team_admins, member_team)`, plus the creator's first admin row (below) |
| `app` | insert | `all[owner(app_owner), memberIn(team_builders, app_team)]` |
| `app` | update | `memberIn(app_editors, app_id)` over `Share` with `share_level = 'editor'` |

The second row is the rule the proof could not write. The first admin row is
`all[owner(member_principal), where(member_role = 'admin'), related(team,
member_team→team_id, owner(team_by))]`: the person who created the team may add
themselves as its admin. That reads `team`, whose rule reads the membership lookup,
not `team_member`, so there is no cycle. As written, a creator who is later removed can add
themselves back while they remain `team_by`; a source that must prevent it adds a
`where` on a team state field, or moves the first admin row into the action that
creates the team.

### Why it cannot recurse

1. The lookup is a function whose body is one fixed `SELECT` over the membership's
   table, filtered by the person and the `where`. It reads no other table and calls
   no other generated function except the identity function named in the lowering below.
2. It is `SECURITY DEFINER`. PostgreSQL never inlines such a function, so its query
   is planned on its own, not inside the policy expansion that called it.
3. Inside it, the membership table's policies for the function's owner apply. That
   owner is a dedicated role, `ruleRole` (see the lowering below), with one fixed
   policy, `USING (TRUE)`, that reads nothing.
4. In the policy graph, `memberIn` adds no edge. A `related` or `via` rule still
   adds its edge, and a cycle of those still refuses with `TABLES_POLICY_CYCLE`.

Transitive membership (teams of teams, groups of groups) is not supported. There is
no `WITH RECURSIVE` anywhere.

### What it may reveal

The lookup returns only the keys of the person's own member rows. The build MUST
refuse a membership whose table's person SELECT rule does not include
`owner(person)` as the rule itself or as a direct member of its top-level `any`
(`TABLES_MEMBERSHIP_DISCLOSURE`). Then the lookup returns nothing the person cannot
already select. A membership's `where` cannot use `related`, `via`, `memberIn` or a
group rule (`TABLES_MEMBERSHIP_SHAPE`).

### Lowering on PostgreSQL 18 and Lakebase

The deployment configuration gains `ruleRole`, a non-login role the host creates,
required only when the source declares memberships or invariants. Installation
refuses a `ruleRole` that can log in, has superuser, BYPASSRLS, CREATEROLE or
replication, is a member of any role, or equals another configured role. It owns the
lookup functions and holds `SELECT` on exactly the person, key and `where` columns of
each membership table.

```sql
CREATE POLICY "umf_rule_read" ON s.team_member AS PERMISSIVE FOR SELECT
  TO rule_role USING (TRUE);
GRANT SELECT (member_team, member_principal, member_role) ON s.team_member TO rule_role;

CREATE FUNCTION s.umf_member_team_admins(person text)
  RETURNS TABLE (k1 text)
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
```

**Who the person is inside the function.** Inside a `SECURITY DEFINER` function
`CURRENT_USER` is the owner, so the policy passes `CURRENT_USER` in, evaluated in
the person's context. The function also requires the argument to equal the `role`
setting, which `SET ROLE` sets and a person role cannot change to another person,
because person roles are granted `personRole` with `SET FALSE`. That check only
narrows: a direct call naming someone else returns no rows, and so does a session
that entered the person without `SET ROLE`. It does not make the
setting a source of authority, which CONTRACT-081 refuses. With the signed-identity
profile the function takes no argument and filters by `(SELECT
s.umf_identity_person())`; `ruleRole` gets `EXECUTE` on that one function.

**Cost.** The call is uncorrelated, so PostgreSQL evaluates it once per statement
as a hashed subplan, and each row is a hash probe. The build MUST refuse a
membership with no declared index whose leading Fields are `person` and then the
keys (`TABLES_MEMBERSHIP_INDEX`), so the one lookup is an index range scan. The
result is as large as the person's own membership list, which the fixture bounds
in section 7. The same holds under CONTRACT-087's rule that each identity call is an
uncorrelated subquery.

**Lifecycle checks.** The functions, their owner, settings, grants and bodies, and
the `ruleRole` policy and grants are part of the compiled bundle and are compared
at installation and on every guard, exactly as CONTRACT-087's identity functions
are. The external-authority check exempts them by native id and nothing else. They
are generated from source; an author cannot supply a body, so CONTRACT-081's
refusal of author `SECURITY DEFINER` workarounds stands.

### Databricks

| Target | `where` | `memberIn` |
| --- | --- | --- |
| Lakebase (the Databricks App host's database) | As PostgreSQL | As PostgreSQL. Lakebase's PostgreSQL version, `SECURITY DEFINER` and role behavior are not verified (section 9, Q6) |
| Unity Catalog Delta tables | Refuse | Refuse |
| Cloudflare D1 (`worker-owner/1`) | Refuse | Refuse |

Unity Catalog row filters are read-side only and have no `WITH CHECK`
(CONTRACT-063, Non-Normative Notes; SD-008 section 3). UMF has no Unity Catalog
lowering of row rules today, and this design does not add one. A filter function
could test `where` and a membership subquery for reads, but who that function runs
as, and whether a filtered membership table can be read inside another table's
filter, are not verified. The first release refuses both kinds there with the
source path, as it refuses every other row rule.

## 5. Declared preconditions

Today a unique or check violation reaches the caller as `CONFLICT` or
`PRECONDITION_FAILED` with no reason. CONTRACT-081's error table already promises a
"typed reason". This section supplies it.

### Codes and messages on constraints

```json
{"id":"team_name_present","name":"team_name_present",
 "expression":{"op":"gt","left":{"op":"length","arg":{"op":"trim","arg":{"op":"field","field":{"module":"teams","element":"team_name"}}}},
               "right":{"op":"literal","value":{"integerToken":"0"}}},
 "refusal":{"code":"team_name_required","message":"Give the team a name"}}
```

Checks and unique indexes gain an optional `refusal:{code,message}`. `code` matches
`^[a-z][a-z0-9_]{0,62}$`; `message` is 1 to 512 characters of text for people, in
the source's language. The runtime reads the SQLSTATE and the native constraint
name from the error's diagnostics and passes them, with the compiled bundle, to one
classifier in the core, which returns the reason it returns today with `constraint`,
`code` and `message` (section 6.1). That is a new outcome version,
`umf.table-outcome/0.3`. An undeclared constraint returns the reason alone, as now.
Native text never reaches the caller.

### Case-folded unique keys

```json
{"id":"team_name_unique","name":"team_name_unique","fields":[{"module":"teams","element":"team_name"}],
 "keyForms":["casefold"],"unique":true,"include":[],
 "refusal":{"code":"team_name_taken","message":"Another team has this name"}}
```

`keyForms` parallels `fields`, each `exact` (the default) or `casefold`. `casefold`
renders `pg_catalog.casefold(c COLLATE pg_catalog.pg_unicode_fast)`, PostgreSQL
18's full Unicode case folding with the built-in provider, which does not depend
on the operating system's locale. It applies to string Fields only, and a read that
must use the index has to fold the same way (a later read-side `casefold` op;
out of scope here). PostgreSQL 17 and D1 refuse it.

### `trim` and `length`

`{op:"trim",arg}` removes leading and trailing Unicode `White_Space` code points,
rendered as `btrim` with that fixed set written out, not a locale class.
`{op:"length",arg}` counts code points. Both take strings only.

### The last-admin rule: `atLeast`

```json
"invariants":[{"id":"team_keeps_an_admin","kind":"atLeast","count":1,
  "record":{"module":"teams","element":"TeamMember"},
  "group":{"foreignKey":"member_team_fk"},
  "where":{"op":"eq","left":{"op":"field","field":{"module":"teams","element":"member_role"}},
           "right":{"op":"literal","value":{"string":"admin"}}},
  "refusal":{"code":"last_admin","message":"A team needs at least one admin"}}]
```

Every group (the rows sharing one value of the foreign key) whose parent row still
exists keeps at least `count` rows matching `where`. It renders as a deferred
constraint trigger, `AFTER UPDATE OR DELETE ... DEFERRABLE INITIALLY DEFERRED FOR
EACH ROW`, whose `SECURITY DEFINER` function is owned by `ruleRole`. For the old
row's group it takes `pg_advisory_xact_lock` on a key derived from the schema,
invariant and group values, then counts with a new statement snapshot, and raises
SQLSTATE 23514 with the invariant's id as the constraint name if the count is below
`count` and the parent exists. Deleting the team, with its member rows cascading,
passes.

The lock serializes changes to one group, so two admins demoting each other at the
same time cannot both commit under READ COMMITTED; the second waits, then counts
after the first commits. Under REPEATABLE READ the second would count with its old
snapshot and both would commit, so the function raises when the isolation level is
REPEATABLE READ. SERIALIZABLE is safe through PostgreSQL's own conflict detection.
The function returns only an error, never rows, so it reveals nothing the caller can
read beyond "this change would leave the group below the count".

`atLeast` is the only invariant kind proposed. A general aggregate constraint is
not.

### Where operation-specific preconditions go

A rule that must hold for every writer, batch work included, belongs on the table
as above. A precondition of one operation (for example "only while the app is in
draft" on one action) belongs in the action as a CONTRACT-912 `assert` with
`expect`, which already reports a typed outcome. Table invariants do not replace
action assertions.

## 6. Compatibility and versioning

| Item | Change |
| --- | --- |
| `umf.tables` | Stays `0.1.0`. `where` and `memberIn` are new `RowRule` branches; `memberships`, `invariants`, `refusal`, `keyForms` are new optional members; `trim` and `length` are new `Expr` branches. This is the rule the JSON additions followed (CONTRACT-081, "JSON, arrays and index access"). An older inspector reports the members as unknown (incomplete) or the branches as invalid; neither compiles |
| `postgresql18/0.1` | Unchanged for sources without the additions: their bundles are byte-for-byte what they are today. A source with them compiles only on a compiler that knows them |
| Deployment configuration | New optional `ruleRole`, required when memberships or invariants are declared (`TABLES_RULE_ROLE`) |
| Outcomes | `umf.table-outcome/0.3` adds `constraint`, `code`, `message`. `/0.2` callers are unchanged; a host opts in |
| Generated clients | Generated TypeScript and Python clients gain the refusal code as a typed member on `CONFLICT` and `PRECONDITION_FAILED`. Older clients keep their published wire contract |
| Installed databases | Adding a membership, invariant or `where` rule to an installed module is a forward migration that replaces the affected policies and creates the functions and triggers. The migration planner must learn these steps; until it does, it refuses them (Q5) |
| Signed identity | Supported. `memberOf` and `memberOfRole` stay refused under that profile, as now |
| Interfaces | Implemented once in the Rust core (`umf-codegen`); the Python and TypeScript interfaces gain typed members only (section 6.1) |

No existing rule changes meaning, and the cycle refusal is unchanged.

### 6.1 One core, one interface per language

**The rule.** UMF has one implementation, its Rust core. Each language reaches it
through its own interface, and only through that one: Python through the Python
interface, a package with native Rust binaries; TypeScript, in Bun, Node and
browsers, through the TypeScript interface, a package with WebAssembly binaries;
and Go, a required future interface, through a Go package that uses cgo over a C
ABI to the native core, linked as a static library. No
language calls another language's interface. No interface
reimplements the core's logic. The spec is the authority over the core and the
interfaces: this design's normative text, once moved into CONTRACT-081, and its
fixtures. ADR-006 is the existing decision for Rust as the core.

Everything this design adds lives in the core's tables inspector and deployment
compiler (`crates/umf-codegen`). The interfaces gain typed members and nothing
else. The design needs no language to call into another.

| Interface | Reaches the core today through | Matches the rule |
| --- | --- | --- |
| Python (`umf-core` wheel; `umf_codegen` over it) | PyO3 native binaries | Yes |
| TypeScript in browsers | WebAssembly (`src/index-browser-v4.ts:206`, `:214`) | Yes |
| TypeScript in Bun and Node | The native addon `umf-core-node` (`src/index-node-v4.ts:214`; AGENTS.md: "Bun tests need the native addon") | No; see the deviations |
| Go | Nothing; there is no Go interface yet | Decided: cgo over a C ABI to the native core, static library, JSON in and JSON out. Not yet built |

**Deviations in this design's area, with a plan:**

| Code | What it is | Plan |
| --- | --- | --- |
| The Bun and Node path through the native addon | A second binary form of the TypeScript interface | Out of this design's scope to change. The fixtures run through it while it exists and through the WebAssembly package, so both are held to the same results. Whether Bun and Node move to the WebAssembly package is Q10 |
| SQLSTATE-to-reason mapping in `python/umf_access/src/umf_access/unified/native_binding.py:18`, `operation_values.py:430` and `generated_binding.py:200` | Python logic, written three times, that decides a public reason | Slice 4 adds refusal codes here, so it must not add a fourth Python decision. The core exports one classifier that takes the SQLSTATE, the constraint name and the compiled bundle and returns the reason with `constraint`, `code` and `message`; the three Python copies call it. Python keeps only reading the fields from the driver's error |
| The rest of `umf_access`, a pure Python runtime that executes table commands | Python logic beyond a thin interface | Not changed by this design; noted because the native cases run through it (section 7). Q12 |
| `src/extensions/tables/types.ts` | Hand-written TypeScript types for the source (`TableRowRule`, `TableExpression`) | Types, not logic; they gain the new branches. Generating them from `spec/extensions/tables/schema.json` would remove the hand copy (Q11) |
| `src/extensions/tables/rust-default.ts`, `src/table-deployment/rust-default.ts`, `src/table-authoring/rust-default.ts` | Interface wrappers: call the core, map its errors | Keep; they are the interface |

**What this design needs so Go can expose it without reimplementing it.** Every
entry point this design adds or changes is a pure function of JSON text to JSON
text, with no callbacks, host objects, clocks or I/O:

| Entry point | Input | Output |
| --- | --- | --- |
| Inspect a tables source (existing, extended) | source document | diagnostics, completeness |
| Compile a deployment (existing, extended) | source, deployment configuration | bundle: DDL steps, functions, policies, triggers, refusal table |
| Classify a native failure (new) | SQLSTATE, constraint name, bundle | reason, `constraint`, `code`, `message` |

That shape crosses the C ABI the Go interface uses (UTF-8 JSON buffers in and out,
and a function that frees what the core returned) without any per-language logic. At
run time PostgreSQL enforces the rules itself, so a Go host needs from the core
only the classifier at run time, besides compiling and installing the bundle. Until a
Go interface exists, a Go host gets the rules' enforcement from the installed
database but no refusal codes; it must not decode the refusal table itself, which
would be a Go reimplementation. The design adds no entry point that would need more.

**The Go interface, decided.** Go reaches the core through cgo over a C ABI to the
native Rust core, linked as a static library, with JSON in and JSON out. A
WebAssembly module run by a Go runtime was considered and rejected; WebAssembly is
for the TypeScript interface only. This design specifies the entry points above,
not the Go package itself.

| Risk of cgo and a static library | Plan |
| --- | --- |
| One static library per platform (Linux x86_64 and aarch64, macOS arm64, as the wheels are today) to build, sign and ship | Build them in the same release workflow as the wheels, from the same tagged core, and publish them with checksums beside the Go module |
| Cross compilation: cgo needs a C toolchain for each target, so a plain `GOOS`/`GOARCH` build no longer works | Build each library on its native runner or with a pinned cross linker, and document the supported targets; refuse other targets at build time rather than falling back |
| CI matrix grows by the Go interface on each platform | Run the shared fixtures (`inspection-cases.json`, `vectors-0.1.json`, and `native-cases.json` on Linux with PostgreSQL 18) through the Go interface on every supported platform, as the Python interface is run |
| The C ABI becomes a second public surface whose memory ownership can be misused | Keep it to JSON-in, JSON-out functions plus one free function, versioned with the core, and test it under a sanitizer in CI |

A disagreement between an interface and the core, or between either and the spec,
is a bug in the interface or in the spec. Where the spec text admits two readings,
the text is fixed first, then the fixture, then the code.

## 7. Conformance fixtures

All under `fixtures/table-lifecycle/row-rules/`, fabricated data only. The files
are plain JSON with expected results, independent of any interface, and every
interface runs them, to show each one is faithful to the core and the spec (section 6.1).

| File | Content | Rust core | Python interface | TypeScript interface, WebAssembly (browser, and Bun) | TypeScript, Bun/Node addon while it exists | Go interface (cgo), when it exists |
| --- | --- | --- | --- | --- | --- |
| `teams.json` | One source: `Team`, `TeamMember` (role `admin`, `builder`, `viewer`), `App`, `Share` (level `viewer`, `editor`), the memberships and rules of section 4, the constraints and invariant of section 5 | input | input | input | input | input |
| `inspection-cases.json` | Edits of `teams.json` (JSON Pointer and value) with the exact expected diagnostics | `crates/umf-codegen/tests` | `python/tests` through `umf_codegen` | `scripts/table-lifecycle-browser.ts`, plus a Bun run over the WebAssembly package | `tests/binding/tables.test.ts` | a Go test over the same file |
| `vectors-0.1.json` | The exact policy, function and trigger SQL for `teams.json` | yes | yes | yes | yes | yes |
| `native-cases.json` | People, seed rows, and per case the person, the identity profile, the SQL text and parameters, and the expected rows, SQLSTATE and UMF reason. No case names a Python or TypeScript API, so any interface with a PostgreSQL driver can run it | n/a | new `tests/lifecycle/row-rules-native.py` in CI's PostgreSQL 18 job, beside `prepared-native.py` | n/a | n/a | possible: the cases are SQL and expected results |

`native-cases.json` runs through the Python interface only, because only it has a
runtime that executes table commands against PostgreSQL in UMF's CI; the TypeScript
interface does not run them and does not call Python to do so. The SQL comes from
the core, which the TypeScript interface is checked against through
`vectors-0.1.json`, so equal vectors carry the native result to it.

**What runs on more than one interface today, for comparison.** `fixtures/actions/cases.json`
runs in Bun and in Chromium (`tests/actions/case-corpus.ts`), through the Rust
action selectors over the addon and over WebAssembly. `fixtures/actions-tx` runs
only in a Rust unit test, and Python checks its schemas. `fixtures/signed-identity/vectors-0.1.json`
runs in Python. `fixtures/table-lifecycle/legal/owner-via.json` runs in the Python
native oracle. No row-rule fixture runs through every interface today; this corpus would be
the first.

### Inspection cases

| Case | Edit | Expected |
| --- | --- | --- |
| `where-valid` | none | no diagnostics, complete |
| `where-literal-domain` | `member_role` compared with `{integerToken:"1"}` | `TABLES_EXPRESSION_TYPE` |
| `where-foreign-field` | top-level `where` on `app` names `member_role` | `TABLES_EXPRESSION_SCOPE` |
| `where-not-boolean` | `expr` is a bare field | `TABLES_EXPRESSION_TYPE` |
| `related-self-cycle` | `team_member` select is `related(TeamMember, member_team→member_team, owner)` | `TABLES_POLICY_CYCLE` (unchanged) |
| `insert-edge-cycle` | `team` insert reads `team_member` through `related`; `team_member` select reads `team` | `TABLES_POLICY_CYCLE` (unchanged) |
| `membership-breaks-cycle` | the previous case with `team_member` select as `memberIn(team_members)` | no diagnostics |
| `membership-disclosure` | `team_member` select without `owner(member_principal)` | `TABLES_MEMBERSHIP_DISCLOSURE` |
| `membership-where-related` | membership `where` replaced by a `related` | `TABLES_MEMBERSHIP_SHAPE` |
| `membership-no-index` | drop the `(member_principal, member_team)` index | `TABLES_MEMBERSHIP_INDEX` |
| `membership-optional-key` | `member_team` absent-allowed | `TABLES_MEMBERSHIP_SHAPE` |
| `member-in-partial-match` | `memberIn` matches no key | `TABLES_MEMBERSHIP_SHAPE` |
| `no-rule-role` | configuration without `ruleRole` | `TABLES_RULE_ROLE` at compile |
| `refusal-code-shape` | `code` is `Last Admin` | `TABLES_REFUSAL` |
| `casefold-non-string` | `keyForms:["casefold"]` on an integer Field | `TABLES_INDEX_KEY_FORM` |
| `invariant-no-foreign-key` | `group` names no foreign key of the Record | `TABLES_INVARIANT_SHAPE` |
| `older-inspector` | inspect `teams.json` with the 0.10.24 inspector | invalid or incomplete, never compiled |
| `d1-refuses` / `unity-refuses` | compile for D1 or Unity Catalog | unsupported, with the rule's path |

### Native cases

People: `admin`, `builder`, `viewer` (members of team T1), `outsider`, `editor` and
`reader` (shares on app A1 with levels `editor` and `viewer`).

| Case | Statement | Expected |
| --- | --- | --- |
| `builder-registers-app` | `builder` inserts an app in T1 | committed |
| `admin-registers-app` | `admin` inserts an app in T1 | committed |
| `viewer-registers-app` | `viewer` inserts an app in T1 | `DENIED` |
| `outsider-registers-app` | `outsider` inserts an app in T1 | `DENIED` |
| `editor-edits-app` | `editor` updates A1 | one row changed |
| `reader-edits-app` | `reader` updates A1 | no row changed, reported as today's missing-row outcome |
| `member-sees-team` | `viewer` selects teams | T1 only |
| `member-sees-peers` | `viewer` selects members of T1 | three rows |
| `outsider-sees-nothing` | `outsider` selects teams and members | none |
| `admin-adds-member` | `admin` inserts a member of T1 | committed |
| `builder-adds-member` | `builder` inserts a member of T1 | `DENIED` |
| `builder-promotes-self` | `builder` sets own role to `admin` | no row changed |
| `insert-sees-old-snapshot` | `outsider` inserts an admin row for themselves in T1 | `DENIED`: the lookup does not see the row being inserted |
| `creator-first-admin` | a person creates T2, then inserts their own admin row | both committed |
| `lookup-direct-other-person` | `viewer` calls the lookup naming `admin` | no rows |
| `lookup-once-per-statement` | `EXPLAIN (ANALYZE)` of `viewer` selecting apps over 1,000 teams | one function scan with `loops=1`; index scan on the membership index |
| `no-recursion-error` | every statement in this file | no SQLSTATE 42P17 |
| `postgres-refuses-insert-edge-cycle` | hand-written policies outside UMF: `team` insert reads `team_member`, `team_member` select reads `team`; a person inserts a team | SQLSTATE 42P17, which is why the build refuses `insert-edge-cycle` |
| `bad-identity` | signed-identity profile, tampered value | no rows; inserts `DENIED` |
| `team-name-taken` | insert team `ALPHA` when `alpha` exists | `CONFLICT`, `team_name_unique`, `team_name_taken` |
| `team-name-blank` | insert team `"  "` | `PRECONDITION_FAILED`, `team_name_present`, `team_name_required` |
| `demote-last-admin` | `admin`, the only admin, sets own role to `builder` | `PRECONDITION_FAILED`, `last_admin` |
| `delete-last-admin` | delete the only admin row | `PRECONDITION_FAILED`, `last_admin` |
| `delete-team` | delete T1 with members cascading | committed |
| `concurrent-demotions` | two admins of T3 demote each other in two sessions | exactly one commits; the other `last_admin` |
| `repeatable-read-refused` | the demotion under REPEATABLE READ | refused with a fixed message |

## 8. Sizes

Estimates from reading, for one engineer who knows the tables compiler.

| Slice | Work | Size |
| --- | --- | --- |
| 1 | `where`: schema, inspector, `policy_sql`, signed-identity prefix, D1 and Unity refusals, TypeScript types, inspection and native cases | 1 week |
| 2 | Memberships and `memberIn`: schema, inspector (disclosure, shape, index), `ruleRole` admission, function and policy generation, lifecycle comparison and exemption, both identity profiles, native cases | 2 to 3 weeks |
| 3 | Migration steps for slices 1, 2 and 4 on installed modules | 1 to 2 weeks |
| 4 | `refusal`, `keyForms`, `trim`, `length`, outcome `/0.3`, the core's failure classifier and the three Python callers, generated client types | 1.5 to 2 weeks |
| 5 | `atLeast`: trigger generation, locking, isolation refusal, concurrency case | 1.5 to 2 weeks |

Slice 1 alone unblocks `mayManage`, `buildsIn` and `mayEdit`. Slices 1 and 2
unblock the studio's member visibility and member writes as rules. About 7.5 to 10.5
weeks for all five.

## 9. Questions for the owner

| # | Question | Recommendation |
| --- | --- | --- |
| Q1 | Call the new rule `where` (matching actions' `where`) or something narrower such as `fieldIn`? | `where`, on the existing `Expr`. A narrower kind would grow back into `Expr` |
| Q2 | A dedicated `ruleRole`, or the owner role, for the lookups and invariant triggers? The owner role would need a `USING (TRUE)` policy on member tables, weakening what `FORCE ROW LEVEL SECURITY` says about it | A dedicated `ruleRole` |
| Q3 | Under the per-person profile, accept the `role` setting as a narrowing check inside the lookup? The alternative is to support memberships only with the signed-identity profile | Accept it as narrowing only, gated by `lookup-direct-other-person` passing natively. The proof host uses per-person roles today |
| Q4 | Require a declared index for each membership, or generate it? | Require it. UMF emits no index the source did not declare |
| Q5 | Must the first release migrate installed modules to these rules, or only fresh installs? | Migrations in the first release (slice 3). The studio's tables already exist |
| Q6 | Is Lakebase in scope for the first release's native proof? Its PostgreSQL version decides `casefold` | Yes for `where` and memberships, run on a Lakebase project; `casefold` only where PostgreSQL 18 is confirmed |
| Q7 | Should memberships match group rows (`memberOf`) as well as the person? The proof's model has group principals in member rows | Not in the first release; person only. Groups need SD-034's group model first |
| Q8 | Messages: one language per source, or keyed by locale? | One language per source plus the stable `code`; clients localize by code |
| Q9 | Order | Slice 1, then 2 and 3, then 4, then 5 |
| Q10 | Bun and Node reach the core through the native addon today, not the WebAssembly package the rule names. Move them to WebAssembly, or keep the addon as a second binary form of the same TypeScript interface? | Out of this design's scope. Until decided, run every fixture through both, so the two cannot drift |
| Q11 | Keep the hand-written TypeScript source types, or generate them from the schema? | Keep them for this design and add the branches; generate them in a separate change |
| Q12 | `umf_access` is a pure Python runtime with its own logic. Is it a thin interface to be moved into the core over time, or an accepted host runtime? | Out of this design's scope. This design adds no logic to it beyond calling the core's classifier |
| Q13 | This design reads the rule as: no hand-written implementation of table rules in any language, kept in parallel with the core. Is that the intent? | Yes, as ADR-006 decides |

## 10. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| One table per role (`team_admin`, `team_builder`) | Duplicates membership; a role change becomes a delete and an insert across tables; the last-admin rule spans tables |
| A native role per team and role, used with `memberOf` | Needs CREATEROLE at run time, which CONTRACT-081 forbids for runtime roles, and role churn per team |
| `memberOfRole` | It is one global in-app role, not a role within a team |
| Lift the cycle refusal and let PostgreSQL decide | PostgreSQL refuses at run time with "infinite recursion detected in policy"; the build would admit sources that cannot run |
| Author-written `SECURITY DEFINER` helpers through `toleratedFunctions` | CONTRACT-081 refuses author definer workarounds; UMF cannot verify their bodies |
| A second, denormalized peer table kept by triggers or a batch hook | A second copy of membership that can drift, and a write path to protect |
| Recursive closure for nested teams | Unbounded cost per statement; not needed by the studio |
| Filter in the host after reading | Loses database enforcement, which is the point of serving each call as the person |
| Preconditions as Python in the host | Every host writes them again, batch work escapes them, and the browser cannot check them |
| Only action `assert` for invariants | Applies to one action; table commands and batch writes skip it |
