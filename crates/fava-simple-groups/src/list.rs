use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_primitives::{Decrypted, Event, RelayUrl, Tag, Timestamp};

use crate::{KIND_SIMPLE_GROUP_LIST, SimpleGroup};

/// A kind-10009 saved-simple-groups list with public and encrypted rows.
#[derive(Clone, Debug)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    uniffi(name = "SimpleGroupList")
)]
pub struct List(fava_nip51::List);

/// A saved group and the optional display name on its list row.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct SavedSimpleGroup {
    pub group: SimpleGroup,
    pub name: Option<String>,
}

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

    // Leave the normal publication timestamp unset unless the observed list is
    // already at or ahead of the current second. An explicit setter still wins.
    fn after(self, base: Timestamp) -> Self {
        if base < Timestamp::now() {
            return self;
        }
        match base.as_secs().checked_add(1) {
            Some(next) => self.created_at(Timestamp::from_secs(next)),
            None => self.refuse("saved group list timestamp is exhausted"),
        }
    }

    /// Adds one public group row per selected relay.
    pub fn add_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self.0.add_item_matching(group_tag(group, relay), |tag| {
                matches_group_row(tag, group.id(), relay)
            });
        }
        self
    }

    /// Removes matching public group rows, including rows carrying a group name.
    pub fn remove_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self
                .0
                .remove_items_matching(|tag| matches_group_row(tag, group.id(), relay));
        }
        self
    }

    /// Adds one encrypted group row per selected relay.
    pub fn add_private_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self
                .0
                .add_private_item_matching(group_tag(group, relay), |tag| {
                    matches_group_row(tag, group.id(), relay)
                });
        }
        self
    }

    /// Removes matching encrypted group rows.
    pub fn remove_private_group(mut self, group: &SimpleGroup) -> Self {
        for relay in group.relays() {
            self.0 = self
                .0
                .remove_private_items_matching(|tag| matches_group_row(tag, group.id(), relay));
        }
        self
    }

    /// Adds a public relay row.
    pub fn add_relay(self, relay: &RelayUrl) -> Self {
        Self(
            self.0
                .add_item_matching(relay_tag(relay), |tag| matches_relay_row(tag, relay)),
        )
    }

    /// Removes matching public relay rows.
    pub fn remove_relay(self, relay: &RelayUrl) -> Self {
        Self(
            self.0
                .remove_items_matching(|tag| matches_relay_row(tag, relay)),
        )
    }

    /// Adds an encrypted relay row.
    pub fn add_private_relay(self, relay: &RelayUrl) -> Self {
        Self(
            self.0
                .add_private_item_matching(relay_tag(relay), |tag| matches_relay_row(tag, relay)),
        )
    }

    /// Removes matching encrypted relay rows.
    pub fn remove_private_relay(self, relay: &RelayUrl) -> Self {
        Self(
            self.0
                .remove_private_items_matching(|tag| matches_relay_row(tag, relay)),
        )
    }

    /// Public saved groups from the event's tags, one group per readable row.
    pub fn groups(&self) -> Vec<SimpleGroup> {
        self.0.tags().iter().filter_map(group_from_tag).collect()
    }

    /// Public saved group rows, including their list-specific display names.
    pub fn entries(&self) -> Vec<SavedSimpleGroup> {
        self.0
            .tags()
            .iter()
            .filter_map(group_entry_from_tag)
            .collect()
    }

    /// Whether this list has an encrypted content string.
    pub fn has_private_content(&self) -> bool {
        !self.0.content().is_empty()
    }

    /// Encrypted saved groups, or `None` when encrypted rows are unknown (undecrypted or
    /// non-array plaintext).
    pub fn private_groups(&self) -> Option<Vec<SimpleGroup>> {
        Some(
            self.0
                .private_items()?
                .iter()
                .filter_map(group_from_tag)
                .collect(),
        )
    }

    /// Public relay-browser entries from the event's `r` tags.
    pub fn relays(&self) -> Vec<RelayUrl> {
        self.0.tags().iter().filter_map(relay_from_tag).collect()
    }

    /// Encrypted relay-browser entries, or `None` when encrypted rows are unknown (undecrypted or
    /// non-array plaintext).
    pub fn private_relays(&self) -> Option<Vec<RelayUrl>> {
        Some(
            self.0
                .private_items()?
                .iter()
                .filter_map(relay_from_tag)
                .collect(),
        )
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
        Self(fava_nip51::List::from(event).kind(KIND_SIMPLE_GROUP_LIST)).after(event.created_at)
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
            .after(event.event.created_at)
    }
}

impl From<List> for EventBuilder {
    fn from(list: List) -> Self {
        list.0.into()
    }
}

fn canonical_relay(relay: &RelayUrl) -> &str {
    let raw = relay.as_str();
    raw.strip_suffix('/')
        .filter(|trimmed| RelayUrl::parse(trimmed).ok().as_ref() == Some(relay))
        .unwrap_or(raw)
}

fn matches_group_row(tag: &Tag, id: &str, relay: &RelayUrl) -> bool {
    let row = tag.as_slice();
    row.first().map(String::as_str) == Some("group")
        && row.get(1).map(String::as_str) == Some(id)
        && row
            .get(2)
            .and_then(|raw| RelayUrl::parse(raw).ok())
            .as_ref()
            == Some(relay)
}

fn matches_relay_row(tag: &Tag, relay: &RelayUrl) -> bool {
    relay_from_tag(tag).as_ref() == Some(relay)
}

fn group_tag(group: &SimpleGroup, relay: &RelayUrl) -> Tag {
    Tag::custom("group", [group.id(), canonical_relay(relay)])
}

fn relay_tag(relay: &RelayUrl) -> Tag {
    Tag::custom("r", [canonical_relay(relay)])
}

fn relay_from_tag(tag: &Tag) -> Option<RelayUrl> {
    if tag.kind() != "r" {
        return None;
    }
    RelayUrl::parse(tag.content()?).ok()
}

pub(crate) fn group_from_tag(tag: &Tag) -> Option<SimpleGroup> {
    group_entry_from_tag(tag).map(|entry| entry.group)
}

fn group_entry_from_tag(tag: &Tag) -> Option<SavedSimpleGroup> {
    let row = tag.as_slice();
    if tag.kind() != "group" {
        return None;
    }
    let group = SimpleGroup::new(row.get(1)?.clone(), [row.get(2)?.as_str()]).ok()?;
    let name = row.get(3).filter(|name| !name.is_empty()).cloned();
    Some(SavedSimpleGroup { group, name })
}
