//! The Swift projection of this crate, compiled with the `uniffi` feature.

use crate::Transport;

/// A transport Swift can hold: a Rust transport that its crate hands out as an
/// `Arc<dyn AnyTransport>`.
///
/// A transport crate implements it with an empty `impl AnyTransport for MyTransport {}`; the
/// transport behind it is the one `Transport` implementation, and Swift calls nothing on it.
#[uniffi::export]
pub trait AnyTransport: Transport {}
