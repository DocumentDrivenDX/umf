// SPDX-License-Identifier: MIT OR Apache-2.0
// Runs the shared workflow decision vectors (crates/umf-core/tests/fixtures/workflow/decisions.json)
// against a workflow engine. The Rust and Python suites run the same file, so every host must
// produce identical results. Pure and host-neutral: it runs under Node, Bun and in a browser.

/** Call one vector on an engine object ({compileWorkflow, admitWorkflow, ...}). */
export function runVector(engine, profile, source, vector) {
  const { function: name, request } = vector;
  if (name === 'compileWorkflow') return engine.compileWorkflow(source, profile);
  if (typeof engine[name] !== 'function') throw new Error(`engine lacks ${name}`);
  return engine[name](source, profile, request);
}

/** Returns one message per case whose result differs from the vector's expectation. */
export function checkVectors(engine, vectors, sourceBytes) {
  const failures = [];
  for (const vector of vectors.cases) {
    const { file, profile } = vectors.sources[vector.source];
    const result = runVector(engine, profile, sourceBytes(file), vector);
    if (vector.expectMessage !== undefined) {
      const messages = vector.expectMessage;
      if (!vector.expectError) {
        failures.push(`${vector.name}: expectMessage needs expectError`);
      } else if (!Array.isArray(messages) || messages.some(part => typeof part !== 'string') || messages.length !== vector.expectError.length) {
        failures.push(`${vector.name}: expectMessage must be one string per expectError finding (${vector.expectError.length})`);
      } else if (!result.ok) {
        messages.forEach((part, i) => {
          if (!String(result.findings[i]?.message ?? '').includes(part)) {
            failures.push(`${vector.name}: expected a message containing ${JSON.stringify(part)}, got ${JSON.stringify(result)}`);
          }
        });
      }
    }
    if (vector.expectError) {
      const actual = result.ok ? null : result.findings.map(({ code, path }) => ({ code, path }));
      if (JSON.stringify(actual) !== JSON.stringify(vector.expectError)) {
        failures.push(`${vector.name}: expected findings ${JSON.stringify(vector.expectError)}, got ${JSON.stringify(result)}`);
      }
    } else if (canonical(result) !== canonical(vector.expect)) {
      failures.push(`${vector.name}: expected ${JSON.stringify(vector.expect)}, got ${JSON.stringify(result)}`);
    }
  }
  return failures;
}

function canonical(value) {
  return JSON.stringify(value, (_key, item) => item && typeof item === 'object' && !Array.isArray(item)
    ? Object.fromEntries(Object.keys(item).sort().map(key => [key, item[key]])) : item);
}
