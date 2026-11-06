//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `profile` gives a key's profile as a live value that is `nil` until a kind 0 is known; a
//! `Profile` is read field by field. Editing a profile is not projected.

use std::sync::Arc;

use fava::Fava;
use fava_primitives::PublicKey;

use crate::Profile;

fava_uniffi::live!(
    /// A key's newest profile, live: `nil` until a kind 0 of the key is known.
    LiveProfile, Option<Profile>
);

/// The newest kind 0 of `key` as a live profile (`profile`). Holding the returned object, or the
/// `Observed` over it, keeps the subscription to the key's kind 0 open.
#[fava_uniffi::export(name = "profile")]
fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(crate::profile(fava, key))
}

#[fava_uniffi::export]
impl Profile {
    #[uniffi::method(name = "name")]
    fn uniffi_name(&self) -> Option<String> {
        self.name()
    }

    #[uniffi::method(name = "displayName")]
    fn uniffi_display_name(&self) -> Option<String> {
        self.display_name()
    }

    #[uniffi::method(name = "about")]
    fn uniffi_about(&self) -> Option<String> {
        self.about()
    }

    #[uniffi::method(name = "picture")]
    fn uniffi_picture(&self) -> Option<String> {
        self.picture()
    }

    #[uniffi::method(name = "banner")]
    fn uniffi_banner(&self) -> Option<String> {
        self.banner()
    }

    #[uniffi::method(name = "website")]
    fn uniffi_website(&self) -> Option<String> {
        self.website()
    }

    #[uniffi::method(name = "nip05")]
    fn uniffi_nip05(&self) -> Option<String> {
        self.nip05()
    }

    #[uniffi::method(name = "lud16")]
    fn uniffi_lud16(&self) -> Option<String> {
        self.lud16()
    }
}

#[cfg(test)]
mod tests;
