// SPDX-License-Identifier: MIT OR Apache-2.0
//! Process-wide reuse of engines admitted from identical trusted resources.
//!
//! Every native route decodes and admits the same five catalog resources on
//! every call. Each entry here belongs to one content witness: an engine is
//! shared only with structurally equal resource sets, warm hits replay the
//! recorded construction work, and failed or instruction-consuming
//! constructions are never published. Controlled, observed, or differently
//! limited contexts stay cold and rebuild per call, mirroring the rules of
//! [`umf_core::resource_cache`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use umf_core::{Context, Engine, EngineError, ResourceSet, Utf16};

/// Distinct resource sets retained for reuse; the oldest evicts first.
const CAPACITY: usize = 8;

struct Entry {
    witness: ResourceSet,
    engine: Arc<Engine>,
    work: u64,
}

static CACHE: OnceLock<Mutex<VecDeque<Entry>>> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
static PUBLISHED: AtomicU64 = AtomicU64::new(0);
static EVICTED: AtomicU64 = AtomicU64::new(0);

fn cache() -> &'static Mutex<VecDeque<Entry>> {
    CACHE.get_or_init(Default::default)
}

fn lock() -> Result<std::sync::MutexGuard<'static, VecDeque<Entry>>, EngineError> {
    cache()
        .lock()
        .map_err(|_| EngineError::new("RUNTIME", Utf16::default(), "Engine cache is unavailable"))
}

fn same_witness(left: &ResourceSet, right: &ResourceSet) -> bool {
    left.core_schema == right.core_schema
        && left.reference_schema == right.reference_schema
        && left.package_schema == right.package_schema
        && left.constraints == right.constraints
        && left.domain_policy == right.domain_policy
}

/// Return the engine previously admitted from exactly these resources when the
/// caller is an unobserved ordinary cooperative construction (`eligible`);
/// otherwise build through `build`. Warm hits replay the original construction
/// work so totals, results, and error behaviour match a cold rebuild.
pub(crate) fn get_or_build(
    resources: ResourceSet,
    eligible: bool,
    catalog: &mut Context<'_>,
    build: impl FnOnce(ResourceSet, &mut Context<'_>) -> Result<Engine, EngineError>,
) -> Result<Arc<Engine>, EngineError> {
    if eligible {
        let hit = lock()?
            .iter()
            .find(|entry| same_witness(&entry.witness, &resources))
            .map(|entry| (Arc::clone(&entry.engine), entry.work));
        if let Some((engine, work)) = hit {
            if catalog.charged_work().checked_add(work).is_some() {
                HITS.fetch_add(1, Ordering::Relaxed);
                catalog.charge_work_u64(work, Utf16::default())?;
                return Ok(engine);
            }
            // Overflow keeps the constructor's own error origin.
        }
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    let witness = eligible.then(|| ResourceSet {
        core_schema: resources.core_schema.clone(),
        reference_schema: resources.reference_schema.clone(),
        package_schema: resources.package_schema.clone(),
        constraints: resources.constraints.clone(),
        domain_policy: resources.domain_policy.clone(),
    });
    let before_work = catalog.charged_work();
    let before_steps = catalog.constraint_steps();
    let engine = build(resources, catalog)?;
    // Never omit semantic instructions or publish a failing construction.
    let Some(witness) = witness.filter(|_| catalog.constraint_steps() == before_steps) else {
        return Ok(Arc::new(engine));
    };
    let work = catalog.charged_work() - before_work;
    let engine = Arc::new(engine);
    PUBLISHED.fetch_add(1, Ordering::Relaxed);
    let mut cache = lock()?;
    cache.push_back(Entry {
        witness,
        engine: Arc::clone(&engine),
        work,
    });
    while cache.len() > CAPACITY {
        cache.pop_front();
        EVICTED.fetch_add(1, Ordering::Relaxed);
    }
    Ok(engine)
}

/// `(hits, misses, published, evicted)` since process start. A test hook for
/// engine-reuse regressions; not part of the stable surface.
#[doc(hidden)]
pub fn counts() -> (u64, u64, u64, u64) {
    (
        HITS.load(Ordering::Relaxed),
        MISSES.load(Ordering::Relaxed),
        PUBLISHED.load(Ordering::Relaxed),
        EVICTED.load(Ordering::Relaxed),
    )
}