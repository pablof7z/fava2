//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `fava.profile(key)` gives a key's profile as a live value that is `nil` until a kind 0 is
//! known; a `Profile` is read field by field. The generated function is `package`-visible
//! (`fava_uniffi` names the rule) and `swift/FavaProfile.swift` is the one public read door.

use std::sync::Arc;

use fava::Fava;
use fava_event_builder::EventBuilder;
use fava_primitives::PublicKey;

use crate::{FavaProfile, Profile};

fava_uniffi::live!(
    /// A key's newest profile, live: `nil` until a kind 0 of the key is known.
    LiveProfile, Option<Profile>
);

/// The newest kind 0 of `key` as a live profile (`Fava::profile`). Holding the returned object, or
/// the `Observed` over it, keeps the subscription to the key's kind 0 open.
#[fava_uniffi::export(name = "packageProfile")]
fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(fava.profile(key).start().live())
}

#[fava_uniffi::export]
impl Profile {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self::new())
    }

    #[uniffi::method(name = "setName")]
    fn uniffi_set_name(&self, name: String) -> Arc<Self> {
        Arc::new(self.clone().set_name(name))
    }

    #[uniffi::method(name = "setPicture")]
    fn uniffi_set_picture(&self, picture: String) -> Arc<Self> {
        Arc::new(self.clone().set_picture(picture))
    }

    #[uniffi::method(name = "draft")]
    fn uniffi_draft(&self) -> Arc<EventBuilder> {
        Arc::new(self.clone().into())
    }

    /// The name to draw: `display_name`, else `name`, skipping empty text; `nil` when neither
    /// has any, so the app draws its own placeholder.
    #[uniffi::method(name = "nameToShow")]
    fn uniffi_name_to_show(&self) -> Option<String> {
        self.name_to_show()
    }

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
