//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;
use fava_primitives::RelayUrl;

use crate::OutboxRouter;

/// The router for `Fava`'s router list that routes through authors' relay lists, asking
/// `indexers` for them: `OutboxRouter::build(indexers)`.
#[fava_uniffi::export(name = "outboxRouter")]
fn uniffi_outbox_router(indexers: Vec<RelayUrl>) -> Arc<PreparedRouter> {
    Arc::new(OutboxRouter::build(indexers))
}
