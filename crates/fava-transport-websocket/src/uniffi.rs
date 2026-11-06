//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_relay::AnyTransport;

use crate::WebSocketTransport;

impl AnyTransport for WebSocketTransport {}

/// The production WebSocket transport: `WebSocketTransport::new()`.
#[fava_uniffi::export(name = "webSocketTransport")]
fn uniffi_web_socket_transport() -> Arc<dyn AnyTransport> {
    Arc::new(WebSocketTransport::new())
}
