//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;

use crate::FallbackRouter;

/// The router for `Fava`'s router list that covers what earlier routers leave uncovered:
/// `FallbackRouter::build()`.
#[fava_uniffi::export(name = "fallbackRouter")]
fn uniffi_fallback_router() -> Arc<PreparedRouter> {
    Arc::new(FallbackRouter::build())
}
