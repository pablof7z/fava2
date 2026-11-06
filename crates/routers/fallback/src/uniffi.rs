//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;
use fava_primitives::RelayUrl;

use crate::FallbackRouter;

/// The router for `Fava`'s router list that covers what earlier routers leave uncovered, with
/// these relays as its relay list.
///
/// Swift cannot ask `Fava` for the installed router to `add` relays to (`Fava::router` is generic,
/// A19), so the projection gives the starting list: it is `FallbackRouter::build()` followed by
/// `set(relays)` on the router the installed list holds.
#[fava_uniffi::export(name = "fallbackRouter")]
fn uniffi_fallback_router(relays: Vec<RelayUrl>) -> Arc<PreparedRouter> {
    Arc::new(PreparedRouter::new(move |_| {
        let router = FallbackRouter::new();
        router.set(relays.clone());
        router
    }))
}

#[cfg(test)]
mod tests;
