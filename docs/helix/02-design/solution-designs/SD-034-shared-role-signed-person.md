---
ddx:
  id: SD-034
  type: solution-design
  activity: design
  status: accepted
  authoring:
    home: repo
  links:
    - id: ADR-008
      kind: informed_by
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: SPIKE-010
      kind: informed_by
    - id: TD-056
      kind: informed_by
---

# SD-034: Shared database role with a signed person

**Status:** accepted by the owner on 2026-12-21, with the weaker isolation that
section 8 ("What is lost") states. Slices 1 to 4 (section 11) are built and
released in 0.10.23, so a new installation can select the profile; the profile
carries no support claim until the evidence in section 8 exists. Slice 5 is not
built: `memberOf` and `memberOfRole` are refused under this profile. Slices 6 and 7 follow as section
11 says. The owner has answered the questions in section 12, the last on 2026-12-22. The
decision is [ADR-008](../adr/ADR-008-shared-role-signed-person.md) and the exact
rules are in [CONTRACT-087](../contracts/CONTRACT-087-signed-identity.md).

## 1. The model

| Term | Meaning |
| --- | --- |
| Host | The server process that signs people in and calls UMF |
| Role | PostgreSQL's word for an account |
| Owner role | The role that owns the tables. Nobody signs in as it |
| Runtime role | The role in effect while a person's request runs. One role, many people |
| Batch role | The role for the application's own work, with no person present |
| In-app role | A name the application uses for what someone may do, such as `editor`. It is not a database role |
| Signed identity | The host's statement of who this transaction is for, with a signature |

The tables already belong to one owner role, and that does not change. What
belongs to individuals today is *access*: each person has a database role that
inherits the rights of the configured `personRole`. In the new model nobody has
one. The runtime role is `personRole` itself.

For each transaction the host:

1. switches to the runtime role;
2. states the person, their in-app roles and their groups, signed;
3. runs the operation.

The host binds groups from the identity store to in-app roles. A new member of a
group needs no preparation in the database.

## 2. What "owner" means for a row

"Owner" has two meanings, and they now separate completely.

- **Owner of a table** is a database role. It can change the table.
- **Owner of a row** is text in a column. It names a person, as the host states
  them. It is not a database account and gives no database rights.

A rule with `kind: owner` compares that column with the signed person, byte for
byte. The `currentPrincipal` value, which a command can write into a row, becomes
the signed person too. So a row still shows which individual made it.

The host chooses the text that names a person. It must never be reused for
someone else, so it is the identity store's permanent id and not an email address.
The owner confirmed this on 2026-12-21: the host uses the identity store's user id
for people from the store, and an id it mints itself, under a different prefix, for
people it admits by invitation. UMF treats the subject as opaque text and compares
it byte for byte. When a person leaves, their rows keep their name and stay unreachable to
others under the owner rule.

**Rows owned by an individual today** hold the name of that person's database
role. New installations have none. Existing ones keep working unchanged under the
per-person model. They move only through the conversion in section 9.

## 3. The signed identity

**Who signs.** The host, after it has authenticated the person.

**What is signed.** The key's name, the kind (person or batch), the person, their
in-app roles, their groups, the schema, the database connection, the transaction's
start time, the transaction's number on that connection and an expiry.

**How it travels.** In a transaction-local PostgreSQL setting named
`umf.identity`.

**How it is verified.** Functions in the installation's schema recompute the
signature and check every member. Row rules call those functions. The functions
run with the owner role's rights, so they can read the key while the runtime role
cannot.

**The signature.** HMAC-SHA-256, a standard way to sign with a shared secret key.
PostgreSQL's built-in `sha256` is enough to compute it, so no extension is needed.

**Bound to one transaction.** The host asks the database for its connection number,
the transaction's start time and its *virtual transaction id* (a number PostgreSQL
gives every transaction on a connection, readable in read-only transactions), then
signs them. The start time alone is not enough: it is the time the client's message
arrived, so several transactions sent in one message share it. Without this, a value seen once works
again until it expires. Other SQL could even leave it on the connection, and the
next request that forgot to state a person would run as the previous one. With the
binding, the rules deny both attempts and UMF's session check refuses them.

The extra question is cheap. On an ordinary read it fits into the statement that
already makes the transaction read-only, rewritten as a `SELECT`. A write, and a
read that needs a repeatable-read snapshot, need one more statement: PostgreSQL
refuses to set the isolation level from inside a query.

**Expiry.** The expiry counts from the database's start time, so a difference
between the two machines' clocks does not matter. It limits how long a long
transaction can keep using old groups. A rule checks it when the first row reaches
the rule, and UMF's session checks it before each operation.

### When the value is wrong

The bad cases are: not stated or empty; not signed, changed, or signed with another
key; expired; from another connection or transaction; a person's value under the
batch role, or the reverse.

| Who asks | Result |
| --- | --- |
| A UMF call | Error, before the operation runs |
| SQL that bypasses UMF, reading | No rows |
| SQL that bypasses UMF, writing | No rows changed; an insert is refused |

**Why the rules do not raise the error themselves.** PostgreSQL runs a row rule only
when it has a row to check, and it may compare indexed values before the rule runs.
If the rule raised an error, a query with no valid identity would get an error
exactly when a matching row exists, and zero rows otherwise. Ranges of values would
then reveal other people's data step by step. So a rule treats a bad identity as
"no access", and every query without a valid identity sees the same empty answer.

UMF's session verifies the value **before every operation**, through a separate
function that does raise. So no UMF call returns zero rows because the identity was
bad. SQL that bypasses UMF gets zero rows silently. Such SQL is not trusted anyway,
and an error would give it more than silence.

Two signals remain, as with any PostgreSQL row rule, for anyone who can run SQL as
the runtime role: a query that finds a row takes a little longer than one that finds
none, and `EXPLAIN ANALYZE` reports rows removed by the rule. Both exist today for
every person role.

### Cost

The rule must wrap each call as `(SELECT function())`. PostgreSQL then verifies
once per rule and query, not once per row. The difference is large: called per row,
a big table takes hundreds of times longer. The functions must also be marked
`PARALLEL RESTRICTED`; the default marking stops PostgreSQL from using several
workers for any query on the table. A test must check the plan and count the calls.

Measured on 2026-12-22 with slice 2, on local PostgreSQL 18 over a Unix socket (an
18-core laptop), with the model of the native tests: 200,000 rows, 200 for each of
1,000 people, no index on the owner column, eight clients running for 15 seconds
each. The shared profile was compared with a per-person installation of the same
model; its clients logged in as the person, so they sent no role switch, which a
host sharing one login would add.

| Work in one transaction | Shared profile | Per-person |
| --- | --- | --- |
| Count the person's rows (a full scan) | 968 a second; median 8.3 ms, 95th percentile 8.9 ms | 774 a second; median 9.9 ms, 95th percentile 14.7 ms |
| Read one row by key | 4,083 a second; median 1.9 ms, 95th percentile 2.7 ms | 8,527 a second; median 0.9 ms, 95th percentile 1.4 ms |
| Only switch role, read the transaction's facts and state the value | 4,949 a second; median 1.6 ms | Not needed |

Verifying adds nothing measurable to a scan: each rule runs its two functions once
per query, as `InitPlan`s, and with parallel costs lowered the plan runs in parallel
workers. The shared count was even faster here because, with default settings, the
per-person planner chose a parallel plan, which loses under eight busy clients, and
the shared planner did not. The cost is in the three statements the host sends
before the first query of each transaction: about 1 ms a transaction here, or half
the throughput of a one-row read. Slice 3 sends the role switch, the session settings
and the facts in one statement, so that one extra round trip is left besides stating
the value and the check.

## 4. The key

| Question | Answer |
| --- | --- |
| Where is it? | In the host's secret store, and in a table in the installation's schema |
| Who can read the table? | The owner role and its members, superusers, and roles with the built-in `pg_read_all_data` right. Each of them can sign as the batch identity and as any person |
| Who cannot? | The runtime role, the batch role and the host's database login |
| Is it shared? | No. Each installation has its own key, separate from the keys for cursors and saved results |
| How is it changed? | Add the new key, switch the host, remove the old one. At most two are active |

The stored form is as sensitive as the key. It is also in database backups and
copies, so a restored copy needs a new key before use. PostgreSQL can write the
values of statements to its own log, including bound parameters, when statement
logging is on. UMF writes every key, the first one at installation included, only
from a session whose settings cannot log bound parameters, and refuses otherwise.
A managed service may not let the installer change those settings, so UMF checks
them instead of setting them.

A managed PostgreSQL service may grant its own roles rights on every new table. The
installer removes those grants from the key table and then checks who can still
read it. Any other reader stops the installation unless the operator names that
role in a separate list. The general `toleratedGrantees` list does not cover the
key.

The owner role owns the key table and the functions. A separate role for the key
would add little, because the owner role can already replace the rules.

## 5. Rules

| Rule | Today | Shared model |
| --- | --- | --- |
| `owner` | Column equals the database role | Column equals the signed person |
| `memberOfRole` | Person's role belongs to a configured database role | The signed in-app roles include the name |
| `memberOf` | Row names a configured database role the person belongs to | Row names a group in the signed groups |
| `allow` | Always true | True after the identity is verified |
| `deny` | Always false | Unchanged |

Every rule except `deny` verifies the identity first, including `allow`.
Otherwise an `allow` rule would work with no person stated. A bad identity makes
the rule false, as section 3 explains.

In-app roles are signed by the host and are not bound to groups in the database
configuration. A change of binding then needs no migration. The configuration lists
the in-app role names, so a misspelled name in a rule is refused at build time.

**The batch role.** Batch rules often allow everything. The host's login can switch
to the batch role, so other SQL on the connection could too. Batch rules must
therefore verify a signed identity of kind `batch`, from the first release on. A
person's value does not satisfy them. A separate login for batch work is a good
second barrier: it removes the batch role from the connection that serves people.

## 6. Sessions

**Many people, one role.** Today `SessionPolicy` refuses two people with the same
role. The shared model gets its own policy type, which names one runtime role and
one batch role and has no list of people. The old type keeps its refusal.

**End-of-transaction check.** UMF already checks at the end that the role and
settings did not change. It will also check that `umf.identity` is exactly the value
it set. A value changed and changed back cannot have shown another person's rows,
because the other value had no signature.

**One identity per transaction.** If the caller owns the transaction and opens UMF
several times in it, every use must state the same person. Two valid values in one
transaction could be swapped.

**Read-only transactions** work. Stating and verifying an identity writes nothing.

**Page cursors** stay tied to the person, and now also to the signed in-app roles
and groups. A change of groups ends the paging with an error, as today. The cursor
scope and the policy-scope digest take the kind, subject, roles and groups as the
same sorted JSON arrays that were signed, never as one joined string.

## 7. Saved results

UMF saves the result of each write under a key from the caller, so a retry does not
run twice. The saved row is protected by the number of the database role. With one
shared role, everybody's rows would carry the same number, and the rule would show
them to everyone.

The shared model stores the kind and the person instead, and its rule compares them
with the signed identity. The lookup key already contains the person; the role
number is dropped from it.

Saved results have no expiry today. That stays.

A retry after the person's groups changed is refused, as today. It is never run
again. The host should sign only groups the application uses, so that unrelated
changes do not cause this.

## 8. Keeping the documents honest

UMF's documents refuse a caller-set setting as proof of identity:

- [SPIKE-010](../spikes/SPIKE-010-security-result-coverage.md): "a caller-settable
  session parameter cannot become trusted context".
- [TD-056](../technical-designs/TD-056-security-bindings.md): client-written
  settings "cannot choose another subject".
- [CONTRACT-081](../contracts/CONTRACT-081-table-lifecycle.md), generation ingress:
  "No new GUC grants authority." (GUC is PostgreSQL's internal name for a setting.)

All three stay as they are. In this design the setting grants nothing. Anyone may
set it. Any value without a valid signature means no access, and UMF calls
report it as an error. The signature is the
proof, and the setting only carries it.

TD-056 says a shared service login "requires a separately qualified trusted subject
context". SPIKE-010 says a later profile "must provide that implementation and
evidence". This design proposes such a context for `umf.tables` row rules. It does
not claim to satisfy `umf.security`, which those two documents govern.

**What evidence qualifies it.** All of these, on each supported PostgreSQL service:

1. Every bad value in section 3 is refused, by UMF's session and by the rules.
2. The runtime role, batch role and host login cannot read the key.
3. A value does not work in a later transaction, whether that begins after a commit,
   an error, a cancel or a connection reuse.
4. Other SQL cannot become another person or use the batch role.
5. The installed functions, rules and key table match the compiled source exactly.
6. Two independent implementations agree on fixed signing examples.

Until then the profile is described as proposed, with no support claim.

**What is lost.** We should say this plainly.

- The database no longer tells people apart by itself. If the host signs the wrong
  person, the database believes it.
- Code in the host process that can read the key can sign as anyone. A signing
  service outside the process hides the key, but such code could still ask it to
  sign. The owner decided on 2026-12-21 that the host process holds the key, loaded
  from its secret store at start; a separate signing service can come later without
  changing rows.
- PostgreSQL's own logs show the shared role, not the person. The person is in row
  columns and saved results.
- A person's access no longer ends by disabling a database account. It ends when the
  host stops signing for them. How soon that is, is the host's decision. For batten the
  owner decided on 2026-12-21: at the very next call for people the host records itself,
  and within 60 seconds for people admitted by a group the host reads from the identity
  store.

**What is gained.** Today the host's login can switch to every person's role, so any
SQL on its connection can become anyone. With the signature it cannot.

## 9. Existing installations

The owner decided on 2026-12-21 that existing installations are installed again
and not converted. The per-person profile stays supported and the default, so an
installation keeps the profile it was installed with. Slice 8 is not planned, and
the conversion below is kept only as the record of what one would need.

Conversion would do four things:

1. **Stop writes.** End the old sessions and settle every write with an unknown
   result. A retry that crosses the conversion would look for its saved result under
   a new key, miss it, and run the write twice.
2. **Translate stored names.** The operator supplies a list from each old role name
   to one person. UMF finds the affected columns: those used by `owner` rules, those
   written by `currentPrincipal`, and group columns used by `memberOf`. A name that
   is not in the list stops the conversion. UMF never guesses, and never merges two
   people.
3. **Keep the old saved results.** UMF also looks under the old key for converted
   people. A late retry then finds its old result and is refused, not run again.
4. **Switch the rules** in the same transaction, so the old and new rules are never
   mixed.

A column that is part of a Key or foreign key is refused at first. If anything
fails, the transaction rolls back and the old model is still in force. Old personal
roles are removed later, by the operator.

## 10. Changes outside this repository

The Weft compiler writes the SQL for commands, including the `currentPrincipal`
value. It writes `CURRENT_USER` today, which would store the shared role's name. Weft
must write the signed person instead. Until a Weft release does, the shared model
refuses a source that uses `currentPrincipal`. In the meantime a command that sets
an owner column takes it as a parameter. The host must pass the signed person, and
the rule's check on new rows refuses any other value.

The Cloudflare D1 target has no database roles and does not change.

## 11. Slices

The first four made one release, 0.10.23; before it, the profile could not be
selected. That release verifies batch rules too, so no release has unverified batch
rules. The owner decided on 2026-12-21 that it is one pre-release, made only after
slice 4 was merged and reviewed and the owner had seen the review's result. Slice 6 (Weft) waits until an
application needs group rules. Slice 7 starts with an early check by hand on a scratch
Lakebase project, which the owner allowed on 2026-12-21.

| Slice | Delivers | Tests that prove it |
| --- | --- | --- |
| 1. Signed value | Format, signer, fixed examples, verifying functions | Both implementations agree on every example. Not stated, changed, added group, wrong key, wrong key name, expired, other connection, other transaction (also several sent in one message, and `COMMIT AND CHAIN`) and wrong kind are each refused by the raising function and make the rule false. No value makes the rule function raise, including a correctly signed body that is not a JSON object. Names with commas, quotes and non-Latin letters survive exactly |
| 2. New installation | Configuration, `owner` and `allow` rules for people, verified batch rules, key table, catalog and access checks. Refuses `memberOf`, `memberOfRole` and `currentPrincipal` | Someone never prepared reaches only their rows; a row for someone else is refused. With no valid identity, direct SQL sees the same empty answer whether or not a matching row exists, for equality and range conditions on indexed columns. SQL in a person's transaction that switches to the batch role reads nothing; a signed batch identity works; a batch value does not work for person rules. The runtime role, batch role and login cannot read the key. An extra reader, changed function or extra grant stops the check. The plan verifies once per query and can still use parallel workers; the cost of verification, including reading the virtual transaction id from `pg_locks`, is measured on a busy server. Existing bundles are byte-identical |
| 3. Sessions | Signing in each driver, start and end checks, the session's login compared with the policy before signing, and the installed functions refusing a value on any login but the installed `identityHostLogin` (or `identityBatchLogin`), one identity per transaction, cursors, key change | Two people stay apart, also with one prepared statement. Every bad value is an error for a UMF call, also on an empty table. Nothing carries over after reuse, commit, error or cancel, or when SQL sets the value for the whole session. Read-only and snapshot transactions work. A second person in one transaction is refused. Nothing is signed on another login, and a policy naming a login the installation does not name gets no access. The old policy still refuses a shared role |
| 4. Saved results | New storage and key, per person and batch subject; UMF operations admitted on the shared roles | A retry runs once. Another person with the same key cannot see or replay the result, also with direct SQL. A UMF call with no person gets an error. No UMF operation runs end to end on the shared roles in UMF CI: CI has no Weft, and the generated bindings and their runtime still take only the per-person identity and `umf.table-outcome/0.1` receipts. The storage, its rules, the receipt values and the writer's steps are tested on their own. The end-to-end retry case waits for the consumer: batten runs it first |
| 5. Roles and groups | `memberOfRole` and `memberOf` | Stated groups decide; an unsigned extra group is refused; losing a group ends access in the next transaction; a role name not in the configuration is refused at build time |
| 6. Current person in rows | Weft release, then the refusal is lifted | Rows written singly, in a batch and by copy name the signed person. An older Weft is refused |
| 7. Managed service | A run on each managed service to be supported | The functions are allowed, the key has no unexpected reader, and slices 1 to 5 pass there |
| 8. Conversion (not planned: the owner chose to install again) | Section 9 | Old rows keep their owners. An unknown name changes nothing. A retry across the conversion does not write twice. A failure leaves the old model working |

## 12. Questions and the owner's answers

| Question | Answer |
| --- | --- |
| Tie the value to its transaction, or accept reuse until a short expiry? | **Answered by the owner on 2026-12-21: tie it.** A value works only in the one transaction it was made for, by connection, start time and virtual transaction id |
| Should a rule raise an error for a bad identity, or treat it as no access? | **Answered by the owner on 2026-12-22: no access.** A rule shows nothing for a missing or bad value and raises no error. An error only when a matching row exists would let SQL without an identity search other people's data. UMF calls still get the error, from the session check |
| Built-in `sha256`, or an extension? | **Answered by the owner on 2026-12-22: built-in.** The keyed hash is HMAC-SHA-256 built on PostgreSQL's own `sha256`, and it needs no extension. An extension that checks public-key signatures would be better in one way: the database would hold no secret. Add it as a second format if a service needs it |
| May a managed service restrict the functions, or let its own roles read the key? | **Settled for Lakebase by the hand check of 2026-12-22, whose result the owner accepted.** The functions install and work there, and the installer's revoke takes back the platform's grants on the key table, but the platform role `databricks_superuser`, which is not a PostgreSQL superuser, can still read the key. The operator names it in `identityKeyReaders`, and its members can then sign as anyone; the owner accepted this. Statement logging is off there and the installing identity cannot change it. Other services are not checked: slice 7 runs on each before any promise. Refuse an unexpected reader unless the operator names it |
| Does the per-person model stay? | **Answered by the owner on 2026-12-21: yes, as a supported profile, and it stays the default** |
| Should the host sign in-app roles, or should the database map groups to them? | **Answered by the owner on 2026-12-22: the host signs them.** The database maps no group to a role. A changed mapping then needs no migration. The host is already trusted to sign the groups |
| How long is a value valid? | **Answered by the owner on 2026-12-22: 60 seconds by default, never above 300.** An operator cannot raise the limit. The transaction binding does the main work. The limit matters for long transactions |
| Must batch work use a separate login? | **Answered by the owner on 2026-12-22: support it, do not require it.** The signature already stops stray SQL from reading through the batch role; a separate login also keeps that role off the people's connection |
| Should a retry work after the person's groups changed? | **Answered by the owner on 2026-12-22: no, keep today's refusal.** It is safe, because nothing runs twice. Look again if it is a nuisance in use |
| Conversion: rewrite old names, or let the host keep signing them? | **Falls away.** The owner chose on 2026-12-21 to install again instead of converting |
