# Test

[TP-001](test-plan.md) defines verification for core, native adapters,
projections, browser behavior and generated access. Story test plans specify
acceptance cases; [execution records](../04-build/evidence/) establish results
for particular sources, versions and subsets.

Run `bun run test` for the live suite and `bun run test:browser` for real
Chromium. Use the adapter or SDK evidence record for native tools, fixtures
and exact replay commands. Historical fixture snapshots are evidence inputs,
outside live test discovery.
