//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `fava.follows(authors)` gives the keys the authors' contact lists name as the value a filter's
//! `authors` takes: `Filter().authors(fava.follows(.live(fava.currentPubkey())))`. The generated
//! function is `package`-visible (`fava_uniffi` names the rule); `swift/FavaFollows.swift` is the
//! one public door. Editing a follow list is not projected.

use std::sync::Arc;

use fava::Fava;
use fava::uniffi::{PublicKeyQuery, PublicKeyValues};

use crate::FavaFollows;

/// The keys named by the current kind-3 contact lists of `authors` (`Fava::follows`).
#[fava_uniffi::export(name = "packageFollows")]
fn uniffi_follows(fava: &Arc<Fava>, authors: PublicKeyValues) -> PublicKeyValues {
    PublicKeyValues::Query(PublicKeyQuery::new(fava.follows(authors)))
}

#[cfg(test)]
mod tests;
