use fava_event_builder::EventBuilder;
use fava_primitives::{Event, EventId, Tag};

use crate::SimpleGroup;

/// A kind-9 message in a simple group.
pub const KIND_SIMPLE_GROUP_CHAT: u16 = 9;

impl SimpleGroup {
    /// Starts a chat message for this group. Publish through this same handle.
    pub fn chat(&self) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_CHAT)
    }

    /// Starts a group chat reply carrying the parent event and its author.
    /// A single-host group supplies the relay hint; a second host is never guessed.
    pub fn chat_reply(&self, parent: &Event) -> EventBuilder {
        let relay = match self.relays() {
            [relay] => relay.as_str(),
            _ => "",
        };
        self.chat()
            .tag(Tag::custom(
                "e",
                [parent.id.to_hex(), relay.into(), parent.pubkey.to_hex()],
            ))
            .tag_pubkey(parent.pubkey)
    }
}

/// The first readable event reference of a group chat reply.
pub fn simple_group_chat_parent(message: &Event) -> Option<EventId> {
    if message.kind != KIND_SIMPLE_GROUP_CHAT {
        return None;
    }
    message
        .tags
        .iter()
        .filter(|tag| tag.kind() == "e")
        .find_map(|tag| EventId::from_hex(tag.content()?).ok())
}
