//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! An [`EventBuilder`] is an object whose setters return a changed copy (`Arc<Self> -> Arc<Self>`).
//! A [`Publishable`] is the enum itself: `.builder(EventBuilder)` or `.event(Event)`.

use std::sync::Arc;

use fava_primitives::{Event, ParseError, PublicKey, Tag, Timestamp};

use crate::{Content, ContentPart, EventBuilder};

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

    /// Sets ordered text and mention fragments, writing both the URI and its recipient tag.
    #[uniffi::method(name = "setContentParts")]
    fn uniffi_set_content_parts(
        &self,
        parts: Vec<ContentPart>,
    ) -> Result<Arc<Self>, Arc<fava_nip19::Error>> {
        let content = Content::from_parts(parts).map_err(Arc::new)?;
        Ok(Arc::new(self.clone().set_content(content)))
    }

    /// Appends external tag rows verbatim. An empty row is rejected before changing the draft.
    #[uniffi::method(name = "addTags")]
    fn uniffi_add_tags(&self, rows: Vec<Vec<String>>) -> Result<Arc<Self>, Arc<ParseError>> {
        let tags = rows
            .into_iter()
            .map(Tag::parse)
            .collect::<Result<Vec<_>, _>>()
            .map_err(Arc::new)?;
        Ok(Arc::new(self.clone().add_tags(tags)))
    }

    #[uniffi::method(name = "tagEvent")]
    fn uniffi_tag_event(&self, event: &Arc<Event>) -> Arc<Self> {
        Arc::new(self.clone().tag_event(event))
    }
}
