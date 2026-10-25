use nostr::prelude::{Kind, PublicKey, Tag, Tags, Timestamp};

use crate::{Event, compute_id};

/// Builds an event's fields. [`finalize`](EventBuilder::finalize) fixes its author and id;
/// signing is a separate step the account's signer performs.
#[derive(Clone, Debug)]
pub struct EventBuilder {
    kind: Kind,
    content: String,
    tags: Vec<Tag>,
    created_at: Option<Timestamp>,
}

impl EventBuilder {
    /// Starts an event of `kind` with `content`.
    pub fn new(kind: Kind, content: impl Into<String>) -> Self {
        Self {
            kind,
            content: content.into(),
            tags: Vec::new(),
            created_at: None,
        }
    }

    /// Appends one tag.
    pub fn tag(mut self, tag: Tag) -> Self {
        self.tags.push(tag);
        self
    }

    /// Appends tags in order.
    pub fn tags(mut self, tags: impl IntoIterator<Item = Tag>) -> Self {
        self.tags.extend(tags);
        self
    }

    /// Sets `created_at`; the time of `finalize` otherwise.
    pub fn created_at(mut self, created_at: Timestamp) -> Self {
        self.created_at = Some(created_at);
        self
    }

    /// Sets the author and computes the id. The event has no signature yet.
    pub fn finalize(self, pubkey: PublicKey) -> Event {
        let created_at = self.created_at.unwrap_or_else(Timestamp::now);
        let tags = Tags::from_list(self.tags);
        Event {
            id: compute_id(&pubkey, &created_at, &self.kind, &tags, &self.content),
            pubkey,
            created_at,
            kind: self.kind,
            tags,
            content: self.content,
            sig: None,
        }
    }
}
