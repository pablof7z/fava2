//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! Swift does not implement [`Signer`]: its futures are boxed and its encryption parts are
//! borrowed trait objects, and no Apple API is needed to sign Nostr events. A signer crate
//! projects its own signer as a Swift object, marks it [`AnySigner`] and returns it as an
//! `Arc<dyn AnySigner>`, which Swift holds as an `AnySigner` and hands to a place that takes a
//! `Signer` (`Session.signer`).

use crate::{SignError, Signer};

/// A signer Swift can hold: a Rust signer that its crate hands out as an `Arc<dyn AnySigner>`.
///
/// A signer crate implements it with an empty `impl AnySigner for MySigner {}`. The Rust signer
/// is the one `Signer` implementation behind it; Swift calls nothing on it.
#[uniffi::export]
pub trait AnySigner: Signer {}

#[fava_uniffi::export]
impl SignError {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}
