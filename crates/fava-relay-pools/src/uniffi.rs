//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! The pool is only its builder, which `Fava` completes: `FavaRelayPools::builder(transport)` is
//! the constructor, and `req_debounce` returns the builder changed.

use std::sync::Arc;
use std::time::Duration;

use fava_relay::{AnyTransport, Transport};

use crate::{FavaRelayPools, FavaRelayPoolsBuilder};

#[fava_uniffi::export]
impl FavaRelayPoolsBuilder {
    /// Begins a pool over `transport`, which supplies every relay's connection:
    /// `FavaRelayPools::builder(transport)`.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(transport: Arc<dyn AnyTransport>) -> Arc<Self> {
        let transport: Arc<dyn Transport> = transport;
        Arc::new(FavaRelayPools::builder(transport))
    }

    /// How long each relay holds new subscriptions for others to join before it writes them.
    #[uniffi::method(name = "reqDebounce")]
    fn uniffi_req_debounce(&self, req_debounce: Duration) -> Arc<Self> {
        Arc::new(self.clone().req_debounce(req_debounce))
    }
}
