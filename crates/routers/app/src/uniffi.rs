//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;
use fava_primitives::RelayUrl;

use crate::AppRouter;

/// The router for `Fava`'s router list with these relays as its starting list:
/// `AppRouter::build(relays)`.
#[fava_uniffi::export(name = "appRouter")]
fn uniffi_app_router(relays: Vec<RelayUrl>) -> Arc<PreparedRouter> {
    Arc::new(AppRouter::build(relays))
}
