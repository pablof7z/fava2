//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;
use fava_primitives::RelayUrl;

use crate::FallbackRouter;

/// The router for `FavaBuilder`'s router list that covers what earlier routers leave uncovered,
/// with these relays as its starting relay list: `FallbackRouter::build(relays)`.
#[fava_uniffi::export(name = "fallbackRouter")]
fn uniffi_fallback_router(relays: Vec<RelayUrl>) -> Arc<PreparedRouter> {
    Arc::new(FallbackRouter::build(relays))
}

#[cfg(test)]
mod tests;
