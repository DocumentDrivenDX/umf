---
ddx:
  id: CONTRACT-087
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-008
      kind: informed_by
    - id: SD-034
      kind: informed_by
    - id: CONTRACT-079
      kind: references
    - id: CONTRACT-081
      kind: references
---

# CONTRACT-087: Signed identity for a shared database role

**Profile:** `umf.signed-identity/0.1`. **Requires:** `postgresql18/0.1` native
profile of [CONTRACT-081](CONTRACT-081-table-lifecycle.md).
**Status:** proposed. The owner paused it on 2026-12-18 and resumed it on
2026-12-21. Only slice 1 of
[SD-034](../solution-designs/SD-034-shared-role-signed-person.md) is merged: the
signer, the fixed examples and the verifying functions, used by nothing. The rest
is not built, the profile is not selectable, and nothing in UMF's behaviour for
installations changes. This text
establishes no native support.

## Scope

This profile is an alternative to one native role per person in CONTRACT-081 and
[CONTRACT-079](CONTRACT-079-unified-python-access.md). Both contracts apply
unchanged except where this one states a difference. Without the profile, every
compiled byte, check and refusal stays as it is.

It covers declared `umf.tables` operations on PostgreSQL. It does not implement
`umf.security` or qualify CONTRACT-063, and it does not change the Cloudflare D1
target. A PostgreSQL setting carries the identity and grants no authority. Only a
value that verifies under this contract identifies a person or a batch subject.

## Configuration

| Member | Rule |
| --- | --- |
| `identityProfile` | Exactly `umf.signed-identity/0.1`. Absence selects the per-person profile. There is no default and no fallback |
| `personRole`, `batchRole` | The native roles in effect. Distinct, non-login, with the role limits of CONTRACT-081 |
| `groupRoles` | MUST be `{}` |
| `applicationRoles` | Optional. Names that `memberOfRole` may use: 1 to 64, strictly ascending, each 1 to 63 UTF-8 bytes without control characters |
| `identityKeyReaders` | Optional. Exact names of native roles, outside this installation, that may read the key. Grammar, order and size follow `toleratedGrantees` |
| `identityHostLogin` | Required with the profile. The exact name of the host's login: not a configured role, a key reader, `PUBLIC` or a `pg_` role |
| `identityBatchLogin` | Optional. The exact name of a separate login for batch work, on the same terms, different from `identityHostLogin` |

The members are part of the retained configuration and its digests. A migration
whose configuration differs in them MUST refuse, except the conversion below. A
session and a bundle that select different profiles MUST refuse before a connection
is leased. Generation ingress (CONTRACT-081 G11) with this profile MUST refuse until
the combination is qualified.

The host's login has SET-only membership, without INHERIT or ADMIN, in the native
roles it uses. It MUST NOT reach the owner role. Installation checks take that login
by name, from `identityHostLogin`, and verify this; they take no list of people.
Batch work MAY use a separate login that holds only `batchRole` on the same terms; it
is supported and not required (SD-034 question 8, answered by the owner). With
`identityBatchLogin` named, the host's login holds only `personRole`.

Each named login MUST be able to log in, and neither it nor any role it reaches by
membership may have superuser, row-security bypass, role creation or replication; MUST hold exactly its roles, each directly with SET
only; MUST reach no configured role any other way; MUST reach no key reader; and no
role it reaches may read or change the key. Otherwise installation and inspection
refuse with `identity-login-invalid`.

The effective role of a person is `personRole` itself. CONTRACT-081 refuses that with
`person-identity-required`; this profile admits it, for `personRole` only, because the
signed identity and not the role names the person.

## Value

The value is `keyId "." signature "." body`.

- `keyId` matches `[a-z0-9_-]{1,32}`.
- `signature` is 64 lowercase hexadecimal characters: HMAC-SHA-256, under the named
  key, of the ASCII bytes `umf.signed-identity/0.1`, one line feed, `keyId`, one
  line feed, and the UTF-8 bytes of `body`.
- `body` is RFC 8785 JSON with exactly the members below.

| Member | Meaning |
| --- | --- |
| `kind` | `person` or `batch` |
| `subject` | 1 to 256 UTF-8 bytes without control characters. Compared byte for byte |
| `roles` | In-app role names: at most 64, strictly ascending. Empty for `batch` |
| `groups` | Group ids: at most 1024, strictly ascending, each 1 to 256 UTF-8 bytes without control characters. Empty for `batch` |
| `schema` | The install schema |
| `pid` | The backend process number, as decimal text |
| `started` | `extract(epoch from transaction_timestamp())::text` in the transaction |
| `vxid` | The `virtualtransaction` of the backend's own `virtualxid` lock in `pg_catalog.pg_locks` |
| `expires` | Whole seconds since the epoch, as decimal text |

The order of `roles` and `groups` is by UTF-8 bytes. The whole value is at most
65536 bytes. A signer MUST refuse input outside these limits and MUST NOT shorten,
normalize or drop anything. `expires` is `started` plus a lifetime of 1 to 300
seconds, rounded up; the default lifetime is 60. The signer uses the database's
`started`, not its own clock.

The subject MUST identify one person permanently within the installation. The host
MUST NOT reuse a subject or derive it from anything that can be reassigned. The host
authenticates the subject, roles and groups; none may come from a wire request.

## Key

A key has at least 32 random bytes, belongs to one installation and has no other
use. `umf_identity_keys` in the install schema holds its verification form, which is
as secret as the key. One or two keys are active.

- The owner role owns the table. After creating it, the installer MUST revoke every
  grant to any other role, and then prove who can read or change it.
- The proof covers direct, inherited, column and predefined-role access for every
  native role that is not a superuser, and counts every role it can reach by
  membership, with or without INHERIT, because SET ROLE needs membership only.
  Access by any role other than the owner role, its members, the predefined roles
  themselves, and the roles in `identityKeyReaders` and their members MUST refuse
  with `identity-key-exposed`. `toleratedGrantees` does not apply to this table.
- `personRole`, `batchRole`, the checked host login and their reachable roles MUST
  have no access. They cannot be listed in `identityKeyReaders`.
- Key material MUST NOT appear in a bundle, plan, witness, history, receipt,
  diagnostic or log written by UMF. It is sent as a bound parameter. Because
  PostgreSQL can log bound parameters, every key write, the first at installation
  included, MUST first read the session's logging settings and refuse with
  `identity-key-logged` if a statement, duration, sampled or error log line could
  carry the parameters.
- Any role that can read the key can sign as the batch identity and as any person.
  On a managed service the service's own administrative role may keep that access
  (on Lakebase, `databricks_superuser`); the operator then names it in
  `identityKeyReaders` and accepts that its members can sign.
- A key change inserts the new key, moves the signer, and then removes the old key.
  It changes no bundle or head. Removing a key refuses every value it signed.

## Verification

Functions in the install schema, owned by the owner role, verify the value. They are
`STABLE`, `PARALLEL RESTRICTED`, `SECURITY DEFINER`, with `search_path` fixed to
`pg_catalog, pg_temp`. `PUBLIC` has no `EXECUTE`. `personRole` and `batchRole` may
each execute only the functions their rules need.

Verification MUST, in this order:

1. refuse an absent or empty value;
2. compute the signature over the received bytes, and compare `sha256` of the
   computed and received signatures, so that an ordinary comparison does not reveal
   where they differ;
3. parse the body only after the signature matches, and refuse a body that is not a
   JSON object without raising. A body signed by an active key is no exception: before
   parsing, verification refuses any body that is not an object whose members are
   strings or lists of strings, with no white space, so that a signed number too large
   for `numeric` or deep nesting cannot make parsing raise;
4. require the exact member set, this schema, this backend, this transaction start
   and this virtual transaction id;
5. refuse when `expires` is 301 seconds or more after `started` (the longest lifetime
   a signer may give, rounded up), and when `clock_timestamp()` has reached `expires`;
6. require the expected `kind`;
7. require the session user to be the installation's login for that kind: the
   `identityBatchLogin` for a batch value when the installation names one, otherwise
   the `identityHostLogin`. The installation writes these names into the function, so
   a value used on any other login gives no access, whatever logins a host's policy
   names.

There are two kinds of function:

- **Rule functions**, used by row rules. A refusal makes them return false, NULL or
  an empty list, so that the rule denies. They MUST NOT raise for any value of the
  setting. A rule that raised only when a matching row exists would reveal, to a
  caller without a valid identity, whether rows match its conditions.
- **The session function**, used only by the session check. A refusal raises
  SQLSTATE `28000` with a message that names the cause and contains no part of the
  value. The session reports it as a fixed UMF refusal without the native text.

Lifecycle checks MUST compare the functions, their settings, owner and grants, the
key table's shape and the rules with the compiled source. The external-authority
check exempts exactly these functions, by native id, and nothing else.

### Names, causes and fixed examples

| Object | Purpose | Executable by |
| --- | --- | --- |
| `umf_identity_keys(key_id, inner_pad, outer_pad)` | Verification form: HMAC's 64-byte inner and outer padded keys | Nobody but the owner role |
| `umf_identity_signature(key_id, body)` | The signature, from the built-in `sha256` | Owner role |
| `umf_identity_check(expected)` | Verification; returns a cause, or the body | Owner role |
| `umf_identity_person()`, `umf_identity_person_verified()`, `umf_identity_roles()`, `umf_identity_groups()` | Rule functions for people | `personRole` |
| `umf_identity_batch_verified()`, `umf_identity_batch()` | Rule functions for batch rules and saved results | `batchRole` |
| `umf_identity_session(expected)` | Session function; returns kind, subject, roles and groups | `personRole`, `batchRole` |

The session function raises `umf identity refused: <cause>`. The causes, in checking
order, are `not-stated`, `malformed`, `not-signed`, `wrong-schema`,
`wrong-transaction`, `expired`, `wrong-kind` and `wrong-login`. A signed body that is not a JSON
object with unique members of the exact types, or not in the shape step 3 names, is
`malformed`. An expiry beyond the longest lifetime is `expired`.

The fixed examples are `fixtures/signed-identity/vectors-0.1.json`. Each gives a key,
the inputs, the value and the signature. Every implementation of the signer MUST
reproduce each value, and the database MUST compute each signature.

The host reads the facts in one statement: `pg_backend_pid()`, the epoch of
`transaction_timestamp()` as text, and the backend's granted `virtualxid` lock. The
read-only variant also sets `transaction_read_only`.

The install schema's name MUST NOT contain `$umf$`, which quotes the function bodies.

## Row rules

| `RowRule` | Native meaning in this profile |
| --- | --- |
| `deny` | Unchanged |
| `allow` | Verified identity of the audience's kind |
| `owner` | Verified person, and column equal to `subject` under C collation |
| `memberOfRole` | Verified person, and `role` is in `roles`. A name not in `applicationRoles` refuses compilation |
| `memberOf` | Verified person, and the column equals a member of `groups` under C collation |
| `any`, `all`, `via`, `related` | Composed as in CONTRACT-081. Each table's own rule verifies again |

- Every rule except `deny` MUST start with the verification for its audience, joined
  to the rest with AND. This holds for USING and for WITH CHECK.
- Batch rules MUST require `kind` `batch`.
- Each function call MUST be an uncorrelated scalar subquery, so that the number of
  verifications does not grow with the number of rows.
- `currentPrincipal` evaluates to `subject`. A compiler that cannot emit this MUST
  refuse the operation. It MUST NOT emit the native role's name.

A bad identity makes every rule false. SQL that bypasses the session therefore
reads no rows and changes none, and an insert is refused, whether or not matching
rows exist. The error for a bad identity comes from the session check below.

Batch rules with this verification are part of the first release of the profile.
No release may admit an unverified batch rule other than `deny`.

## Session

`SharedRolePolicy` names the person role, the batch role, the schema, the timeouts,
the host login, an optional batch login and a signer. It has no list of people. The
logins are the installation's `identityHostLogin` and `identityBatchLogin`. `SessionPolicy` is unchanged, including its
refusal of two people with one role. A shared session takes a kind, a subject, in-app
roles and groups, all supplied by the host.

For every lease the session MUST:

1. in one statement, written as a `SELECT` of `set_config`, set the role and the
   existing settings, all transaction-local, and obtain the session user, the backend
   number, the transaction start and the virtual transaction id. An adapter-owned read
   also makes the transaction read-only there; a read that sets a repeatable-read
   snapshot sets it in one statement before;
2. require the session user to be the named login, the batch login for a batch
   identity when one is named and otherwise the host login, before signing anything;
   then sign and set `umf.identity`, transaction-local;
3. call the session function before any other operation, and compare the returned
   kind, subject, roles and groups with those it stated. A bad identity is therefore
   an error for every UMF call, whatever the tables contain;
4. after the operation, require the role and existing settings to be unchanged and
   `umf.identity` to equal the exact value it set. This step does not repeat the
   expiry check;
5. in a caller-owned transaction, restore the previous value.

Any difference refuses and rolls the lease back. One transaction has one identity:
in a caller-owned transaction, a later lease with a different kind, subject, role
list or group list MUST refuse. It may sign the same identity again to extend the
expiry. One session object enforces this; a host that uses several in one
transaction MUST ensure it.

Nothing is written, so read-only transactions are supported. A cursor's scope binds
kind, subject, roles and groups, as the same sorted JSON arrays that were signed. Operation admission accepts the configured role of
the identity's kind as the principal, and the policy-scope digest binds that role's
scope together with the same four members.

## Saved results

The outcome table replaces `principal_oid` with `subject_kind` (`person` or `batch`)
and `subject` (1 to 256 UTF-8 bytes). Its primary key is
`(subject_kind, subject, key_digest)`. Its rules require the verified kind and subject
to equal the row's, for reads and writes: the person rule compares `subject` with
`umf_identity_person()`, the batch rule with `umf_identity_batch()`. Without a valid
value, both are NULL and no row is visible or writable. The audiences have SELECT
and INSERT only.

The slot digest binds the outcome version `umf.table-outcome/0.2`, schema, module,
kind, subject, operation and caller key. The native role is not part of it. The
receipt signature, its key derivation, the invocation and response digests and the
slot lock use `umf.table-outcome/0.2`,
kind and subject in place of the role number, so a receipt saved for one subject does
not authenticate for another.
All other outcome rules of CONTRACT-079 apply, including refusal when a found receipt
differs in inputs, source, head or scope.

## Conversion of an installation

An installation cannot change its identity profile. The owner chose on 2026-12-21
to install again instead of converting, so no conversion profile is planned. If one
is ever needed, it MUST:

- run only after writes have stopped, old sessions have ended and uncertain writes
  have been settled, under the exclusive lifecycle lock;
- take an exact one-to-one map from old native role name and host subject to new
  subject, and from old group role name to group id;
- find every column used by `owner` or `memberOf`, or assigned by
  `currentPrincipal`, and refuse on a value outside the map, a value that does not
  fit the column, or a column in a Key or foreign key;
- change the values, rules, configuration and outcome storage in one transaction;
- retain the old receipts and the facts needed to recompute an old slot. A write by a
  converted person MUST look up the old slot too. A receipt found there refuses the
  write. It is never treated as absent.

## Conformance

Support may be claimed only after CI exercises, on the named PostgreSQL version:

- fixed signing examples in two independent implementations;
- every refusal under Verification: an error through the session, and through direct
  SQL the same empty answer whether or not rows match, for equality and range
  conditions on indexed columns;
- reuse after commit, rollback, error, cancel, `COMMIT AND CHAIN`, several
  transactions sent in one client message, and a value set for the whole session;
- key access by every configured role and the host login;
- a person's transaction switched to the batch role;
- two subjects that use the same caller key;
- the number of verifications, and parallel plans, on a large table;
- byte identity of existing per-person bundles.

A managed service needs its own run.
