use fava::{By, Fava, Filter, LatestQuery, LiveQuery, SortedQuery, SubscribeBuilder};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, Tag};

use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA, SimpleGroup,
    SimpleGroupMetadata, simple_group_filter,
};

/// An administrator and their relay-defined role labels.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct SimpleGroupAdmin {
    pub pubkey: PublicKey,
    pub roles: Vec<String>,
}

/// A simple group's administrator roster from one kind-39001 state event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupAdmins {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub admins: Vec<SimpleGroupAdmin>,
}

impl SimpleGroupAdmins {
    /// Decodes a kind-39001 administrator event with a nonempty `d` tag.
    /// Malformed `p` rows are skipped and empty `""` role cells are stripped while preserving
    /// non-empty role order. A valid event with zero valid `p` rows decodes as `Some` with an
    /// empty `admins` list.
    pub fn from_event(event: &Event) -> Option<Self> {
        if event.kind != KIND_SIMPLE_GROUP_ADMINS || !has_nonempty_group_id(event) {
            return None;
        }
        let admins = event
            .tags
            .iter()
            .filter(|tag| tag.kind() == "p")
            .filter_map(|tag| {
                let pubkey = PublicKey::from_hex(tag.content()?).ok()?;
                let mut roles = Vec::new();
                for role in tag.as_slice()[2..].iter().filter(|role| !role.is_empty()) {
                    if !roles.iter().any(|existing: &String| existing == role) {
                        roles.push(role.clone());
                    }
                }
                Some(SimpleGroupAdmin { pubkey, roles })
            })
            .collect();
        Some(Self {
            event_id: event.id,
            relay_pubkey: event.pubkey,
            admins,
        })
    }
}

/// A simple group's member roster from one kind-39002 state event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupMembers {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub members: Vec<PublicKey>,
}

impl SimpleGroupMembers {
    /// Decodes a kind-39002 member event with a nonempty `d` tag.
    /// Malformed `p` rows are skipped. A valid event with zero valid `p` rows decodes as `Some`
    /// with an empty `members` list.
    pub fn from_event(event: &Event) -> Option<Self> {
        if event.kind != KIND_SIMPLE_GROUP_MEMBERS || !has_nonempty_group_id(event) {
            return None;
        }
        let members = event
            .tags
            .iter()
            .filter(|tag| tag.kind() == "p")
            .filter_map(|tag| PublicKey::from_hex(tag.content()?).ok())
            .collect();
        Some(Self {
            event_id: event.id,
            relay_pubkey: event.pubkey,
            members,
        })
    }
}

fn has_nonempty_group_id(event: &Event) -> bool {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "d")
        .find_map(Tag::content)
        .is_some_and(|id| !id.is_empty())
}

impl SimpleGroup {
    /// Describes a content read on this group's relays. `configure` receives a fresh group-ID
    /// filter and supplies the desired kinds, limits and other constraints. Start the returned
    /// ordinary builder to read; its settings, callbacks and lifetime are the native ones.
    pub fn content_subscribe(
        &self,
        fava: &Fava,
        configure: impl FnOnce(Filter) -> Filter,
    ) -> SubscribeBuilder {
        fava.subscribe(configure(simple_group_filter(self.id())))
            .only_on_relays(self.relays().iter().cloned())
    }

    /// Per-relay lazy metadata reads (`kind: 39000`, `#d: [self.id()]`) in the handle's supplied
    /// relay order. Each query asks and admits only its paired relay without consulting routers
    /// or checking NIP-11 relay keys, and tracks the single newest matching event by
    /// `(created_at, id)`. Nothing starts until [`LatestQuery::start`].
    pub fn metadata(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)> {
        self.per_relay_state(
            fava,
            KIND_SIMPLE_GROUP_METADATA,
            SimpleGroupMetadata::from_event,
        )
    }

    pub(crate) fn metadata_query(&self, fava: &Fava) -> SortedQuery<SimpleGroupMetadata> {
        fava.subscribe(
            Filter::new()
                .kinds(KIND_SIMPLE_GROUP_METADATA)
                .identifier(self.id()),
        )
        .only_on_relays(self.relays().iter().cloned())
        .flat_map(SimpleGroupMetadata::from_event)
        .sorted(By::Newest)
    }

    /// Per-relay lazy administrator reads (`kind: 39001`, `#d: [self.id()]`) in the handle's
    /// supplied relay order. Same relay-isolation, laziness, and newest-event semantics as
    /// [`metadata`](Self::metadata).
    pub fn admins(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)> {
        self.per_relay_state(
            fava,
            KIND_SIMPLE_GROUP_ADMINS,
            SimpleGroupAdmins::from_event,
        )
    }

    /// Per-relay lazy member reads (`kind: 39002`, `#d: [self.id()]`) in the handle's supplied
    /// relay order. Same relay-isolation, laziness, and newest-event semantics as
    /// [`metadata`](Self::metadata).
    pub fn members(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)> {
        self.per_relay_state(
            fava,
            KIND_SIMPLE_GROUP_MEMBERS,
            SimpleGroupMembers::from_event,
        )
    }

    fn per_relay_state<T: Send + Sync + 'static>(
        &self,
        fava: &Fava,
        kind: u16,
        decode: fn(&Event) -> Option<T>,
    ) -> Vec<(RelayUrl, LatestQuery<T>)> {
        self.relays()
            .iter()
            .map(|relay| {
                let query = fava
                    .subscribe(Filter::new().kinds(kind).identifier(self.id()))
                    .only_on_relays([relay.clone()])
                    .latest(decode);
                (relay.clone(), query)
            })
            .collect()
    }
}

/// Typed group metadata discovered on one relay as `(relay_pubkey, metadata)`.
/// The first key is the metadata event's `pubkey`.
pub fn simple_groups_on(
    fava: &Fava,
    relay: RelayUrl,
) -> LiveQuery<(PublicKey, SimpleGroupMetadata)> {
    simple_group_directory(fava, relay, None).flat_map(|event| {
        SimpleGroupMetadata::from_event(event).map(|metadata| (event.pubkey, metadata))
    })
}

/// A relay-wide metadata source for a paged feed; decode each event with
/// [`SimpleGroupMetadata::from_event`]. Only the selected relay is asked and admitted.
pub fn simple_group_directory(
    fava: &Fava,
    relay: RelayUrl,
    limit: Option<usize>,
) -> SubscribeBuilder {
    let filter = Filter::new().kinds(KIND_SIMPLE_GROUP_METADATA);
    let filter = match limit {
        Some(limit) => filter.limit(limit),
        None => filter,
    };
    fava.subscribe(filter).only_on_relays([relay])
}
