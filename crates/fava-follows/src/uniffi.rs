//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `follows` gives the query that goes in a filter's `authors` as
//! `.query(follows(fava, authors))`. Editing a follow list is not projected.

use std::sync::Arc;

use fava::{Fava, PublicKeyQuery, PublicKeyValues};

/// The keys named by the current kind-3 contact lists of `authors` (`follows`).
#[fava_uniffi::export(name = "follows")]
fn uniffi_follows(fava: &Arc<Fava>, authors: PublicKeyValues) -> Arc<PublicKeyQuery> {
    PublicKeyQuery::new(crate::follows(fava, authors))
}

#[cfg(test)]
mod tests;
