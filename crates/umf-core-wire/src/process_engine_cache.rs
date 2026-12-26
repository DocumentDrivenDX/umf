// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::{Arc, OnceLock};

use umf_core::{Context, Engine, EngineError, ResourceSet, Utf16};

thread_local! {
    static ADMITTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

static ENGINE: OnceLock<(ResourceSet, Arc<Engine>, u64)> = OnceLock::new();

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
        }
    }
    let witness = (eligible && ENGINE.get().is_none()).then(|| resources.clone());
    let before_work = catalog.charged_work();
    let before_steps = catalog.constraint_steps();
    let engine = build(resources, catalog)?;
    ADMITTED.with(|count| count.set(count.get() + 1));
    let engine = Arc::new(engine);
    if let Some(witness) = witness.filter(|_| catalog.constraint_steps() == before_steps) {
        let work = catalog.charged_work() - before_work;
        let _ = ENGINE.set((witness, Arc::clone(&engine), work));
    }
    Ok(engine)
}

#[doc(hidden)]
pub fn admitted() -> u64 {
    ADMITTED.with(|count| count.get())
}

/// Panics while holding the cached process engine, when one has been admitted.
#[cfg(feature = "test-panic")]
pub fn raise_test_panic() -> ! {
    let _held = ENGINE.get().map(|(_, engine, _)| Arc::clone(engine));
    panic!("injected panic");
}
