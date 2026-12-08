# Transactional action conformance fixtures

These scenarios are proposed adapter inputs for `umf.actions.tx/2` and
`umf.actions.sets/1`. The fixture's generic step and action notation
describes the witness. Each executor adapter maps it to its native
declaration and invocation forms.

The adapter installs the initial state and declared action, performs
each step in array order, and compares the normalized outcome and state
after that step. The harness controls the clock. An administrative
setup step writes independently of the action under test. A binding in
`capture_message_id` records the first committed publication ID for
comparison with a later replay and with the actual staged outbox entry.

Run `submit-week.json` with a qualified same-store publication effect.
The first invocation fails before staging. It exercises rollback of
earlier writes, while the successful invocation exercises staging and
replay. A native failure-injection witness should also stage a message
before inducing rejection or abort and verify that the outbox rolls back.
