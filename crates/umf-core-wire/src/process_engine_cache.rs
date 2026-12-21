// SPDX-License-Identifier: MIT OR Apache-2.0
//! Process-wide reuse of the engine admitted from the single trusted resource
//! set.
//!
//! The bundled native bindings each ship one trusted resource set, so the
//! first eligible successful construction wins the slot and every later
//! structurally equal request shares that engine; any other resource set
//! builds cold per call. Warm hits replay the recorded construction work so
//! totals, results, and error behaviour match a cold rebuild, and failed or
//! instruction-consuming constructions are never published. Controlled,
//! observed, or differently limited contexts stay cold, mirroring the rules of
//! [`umf_core::resource_cache`].

use std::sync::{Arc, OnceLock};

use umf_core::{Context, Engine, EngineError, ResourceSet, Utf16};

thread_local! {
    /// Engines actually admitted on this thread; a test hook for reuse
    /// regressions, initialised fresh for every test thread.
    static ADMITTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// `(witness, engine, work)` of the one shared engine: the resources it was
/// admitted from, the engine, and the work its admission charged.
static ENGINE: OnceLock<(ResourceSet, Arc<Engine>, u64)> = OnceLock::new();

/// Return the shared engine when it was admitted from exactly these resources
/// and the caller is an unobserved ordinary cooperative construction
/// (`eligible`); otherwise build through `build`. A warm hit replays the
/// original construction work so totals, results, and error behaviour match a
/// cold rebuild.
pub(crate) fn get_or_build(
    resources: ResourceSet,
    eligible: bool,
    catalog: &mut Context<'_>,
    build: impl FnOnce(ResourceSet, &mut Context<'_>) -> Result<Engine, EngineError>,
) -> Result<Arc<Engine>, EngineError> {
    if eligible {
        if let Some((witness, engine, work)) = ENGINE.get() {
            if *witness == resources && catalog.charged_work().checked_add(*work).is_some() {
                catalog.charge_work_u64(*work, Utf16::default())?;
                return Ok(Arc::clone(engine));
            }
            // Overflow keeps the constructor's own error origin.
        }
    }
    // Only the first eligible build may win the slot; concurrent or later
    // builders simply return their own engine.
    let witness = (eligible && ENGINE.get().is_none()).then(|| resources.clone());
    let before_work = catalog.charged_work();
    let before_steps = catalog.constraint_steps();
    let engine = build(resources, catalog)?;
    ADMITTED.with(|count| count.set(count.get() + 1));
    let engine = Arc::new(engine);
    // Never omit semantic instructions or publish a failing construction.
    if let Some(witness) = witness.filter(|_| catalog.constraint_steps() == before_steps) {
        let work = catalog.charged_work() - before_work;
        let _ = ENGINE.set((witness, Arc::clone(&engine), work));
    }
    Ok(engine)
}

/// Engines admitted on this thread since it started. A test hook for
/// engine-reuse regressions; not part of the stable surface.
#[doc(hidden)]
pub fn admitted() -> u64 {
    ADMITTED.with(|count| count.get())
}