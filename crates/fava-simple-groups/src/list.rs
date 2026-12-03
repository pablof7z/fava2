use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_primitives::{Decrypted, Event, RelayUrl, Tag};

use crate::{KIND_SIMPLE_GROUP_LIST, SimpleGroup};

/// A kind-10009 saved-simple-groups list with public and encrypted rows.
#[derive(Clone, Debug)]
pub struct List(fava_nip51::List);

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}

impl List {
    /// Starts an empty saved-simple-groups list.
    pub fn new() -> Self {
        Self(fava_nip51::List::new().kind(KIND_SIMPLE_GROUP_LIST))
    }

    /// Adds one public group row per selected relay.
    pub fn add_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self.0.add_item(group_tag(group, relay));
        }
        self
    }

    /// Removes matching public group rows, including rows carrying a group name.
    pub fn remove_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self.0.remove_item(group_tag(group, relay));
        }
        self
    }

    /// Adds one encrypted group row per selected relay.
    pub fn add_private_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self.0.add_private_item(group_tag(group, relay));
        }
        self
    }

    /// Removes matching encrypted group rows.
    pub fn remove_private_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self.0.remove_private_item(group_tag(group, relay));
        }
        self
    }

    /// Adds a public relay row.
    pub fn add_relay(self, relay: &RelayUrl) -> Self {
        Self(self.0.add_item(relay_tag(relay)))
    }

    /// Removes matching public relay rows.
    pub fn remove_relay(self, relay: &RelayUrl) -> Self {
        Self(self.0.remove_item(relay_tag(relay)))
    }

    /// Adds an encrypted relay row.
    pub fn add_private_relay(self, relay: &RelayUrl) -> Self {
        Self(self.0.add_private_item(relay_tag(relay)))
    }

    /// Removes matching encrypted relay rows.
    pub fn remove_private_relay(self, relay: &RelayUrl) -> Self {
        Self(self.0.remove_private_item(relay_tag(relay)))
    }

    /// Saved groups from public rows and known decrypted rows, one group per row.
    pub fn groups(&self) -> Vec<SimpleGroup> {
        self.rows().iter().filter_map(group_from_tag).collect()
    }

    /// Relay-browser entries from public rows and known decrypted rows.
    pub fn relays(&self) -> Vec<RelayUrl> {
        self.rows()
            .iter()
            .filter(|tag| tag.kind() == "r")
            .filter_map(Tag::content)
            .filter_map(|text| RelayUrl::parse(text).ok())
            .collect()
    }

    fn rows(&self) -> Vec<Tag> {
        self.0
            .tags()
            .iter()
            .cloned()
            .chain(self.0.private_items().into_iter().flatten())
            .collect()
    }
}

impl EventBuilderExt for List {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        self.0.event_builder_mut()
    }

    fn event_builder(&self) -> &EventBuilder {
        self.0.event_builder()
    }
}

impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        Self(fava_nip51::List::from(event).kind(KIND_SIMPLE_GROUP_LIST))
    }
}

impl From<Event> for List {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

impl From<&Decrypted> for List {
    fn from(event: &Decrypted) -> Self {
        Self(fava_nip51::List::from(event).kind(KIND_SIMPLE_GROUP_LIST))
    }
}

impl From<List> for EventBuilder {
    fn from(list: List) -> Self {
        list.0.into()
    }
}

fn group_tag(group: &SimpleGroup, relay: &RelayUrl) -> Tag {
    Tag::custom("group", [group.id(), relay.as_str()])
}

fn relay_tag(relay: &RelayUrl) -> Tag {
    Tag::custom("r", [relay.as_str()])
}

pub(crate) fn group_from_tag(tag: &Tag) -> Option<SimpleGroup> {
    let row = tag.as_slice();
    if tag.kind() != "group" {
        return None;
    }
    SimpleGroup::new(row.get(1)?.clone(), [row.get(2)?.as_str()]).ok()
}
