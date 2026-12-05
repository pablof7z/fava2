//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! An [`EventBuilder`] is an object whose setters return a changed copy (`Arc<Self> -> Arc<Self>`).
//! A [`Publishable`] is the enum itself: `.builder(EventBuilder)` or `.event(Event)`.

use std::sync::Arc;

use fava_primitives::{Event, PublicKey, Timestamp};

use crate::EventBuilder;

// `Publishable::Builder` holds the builder by value.
fava_uniffi::by_value!(EventBuilder);

/// A setter of [`EventBuilder`], as a method that returns the changed copy.
macro_rules! step {
    ($($(#[$meta:meta])* $name:literal $function:ident($($argument:ident: $type:ty),*) => $setter:ident;)+) => {
        #[fava_uniffi::export]
        impl EventBuilder {
            $(
                $(#[$meta])*
                #[uniffi::method(name = $name)]
                fn $function(&self, $($argument: $type),*) -> Arc<Self> {
                    Arc::new(self.clone().$setter($($argument),*))
                }
            )+
        }
    };
}

step! {
    "kind" uniffi_kind(kind: u16) => kind;
    "setContent" uniffi_set_content(content: String) => set_content;
    "tagPubkey" uniffi_tag_pubkey(pubkey: PublicKey) => tag_pubkey;
    "createdAt" uniffi_created_at(created_at: Timestamp) => created_at;
}

#[fava_uniffi::export]
impl EventBuilder {
    /// A draft with empty content, no tags, and every other field unset.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self::new())
    }

    /// A reply to `parent`, tagged for its kind.
    #[uniffi::constructor(name = "reply")]
    fn uniffi_reply(parent: &Arc<Event>) -> Arc<Self> {
        Arc::new(Self::reply(parent))
    }

    /// A NIP-18 repost of `target`: kind 6 for a kind 1 note, kind 16 otherwise.
    #[uniffi::constructor(name = "repost")]
    fn uniffi_repost(target: &Arc<Event>) -> Arc<Self> {
        Arc::new(Self::repost(target))
    }

    #[uniffi::method(name = "tagEvent")]
    fn uniffi_tag_event(&self, event: &Arc<Event>) -> Arc<Self> {
        Arc::new(self.clone().tag_event(event))
    }
}
