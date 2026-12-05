use fava::{By, Fava, Filter, LatestQuery, LiveQuery, SortedQuery, SubscribeBuilder};
use fava_primitives::{Event, PublicKey, RelayUrl};

use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA, SimpleGroup,
    SimpleGroupMetadata, simple_group_filter,
};

/// An administrator and their relay-defined role labels.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SimpleGroupAdmin {
    pub pubkey: PublicKey,
    pub roles: Vec<String>,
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

    /// Describes a lazy read of the newest metadata by `(created_at, id)` from the selected
    /// relays. Nothing starts until [`LatestQuery::start`]; the live value is `None` until
    /// metadata is known. Dropping the started handle keeps the read open while any clone of
    /// `.live()` is held.
    pub fn metadata(&self, fava: &Fava) -> LatestQuery<SimpleGroupMetadata> {
        fava.subscribe(
            Filter::new()
                .kinds(KIND_SIMPLE_GROUP_METADATA)
                .identifier(self.id()),
        )
        .only_on_relays(self.relays().iter().cloned())
        .latest(SimpleGroupMetadata::from_event)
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

    /// Administrator queries for each selected relay. Each value is
    /// `(relay_pubkey, admin)`, with the relay pubkey taken from the administrator event.
    /// The returned relay URL identifies which relay the query asks and admits.
    pub fn admins(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, SimpleGroupAdmin)>)> {
        self.relays()
            .iter()
            .map(|relay| {
                let query = fava
                    .subscribe(
                        Filter::new()
                            .kinds(KIND_SIMPLE_GROUP_ADMINS)
                            .identifier(self.id()),
                    )
                    .only_on_relays([relay.clone()])
                    .flat_map(admins);
                (relay.clone(), query)
            })
            .collect()
    }

    /// Member queries for each selected relay. Each value is `(relay_pubkey, member_pubkey)`.
    /// The first key is the roster event's `pubkey`. An absent event or an empty member list
    /// gives an empty set.
    pub fn members(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, PublicKey)>)> {
        self.relays()
            .iter()
            .map(|relay| {
                let query = fava
                    .subscribe(
                        Filter::new()
                            .kinds(KIND_SIMPLE_GROUP_MEMBERS)
                            .identifier(self.id()),
                    )
                    .only_on_relays([relay.clone()])
                    .flat_map(members);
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
    fava.subscribe(Filter::new().kinds(KIND_SIMPLE_GROUP_METADATA))
        .only_on_relays([relay])
        .flat_map(|event| {
            SimpleGroupMetadata::from_event(event).map(|metadata| (event.pubkey, metadata))
        })
}

fn admins(event: &Event) -> Vec<(PublicKey, SimpleGroupAdmin)> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .filter_map(|tag| {
            let key = PublicKey::from_hex(tag.content()?).ok()?;
            Some((
                event.pubkey,
                SimpleGroupAdmin {
                    pubkey: key,
                    roles: tag.as_slice()[2..]
                        .iter()
                        .filter(|role| !role.is_empty())
                        .cloned()
                        .collect(),
                },
            ))
        })
        .collect()
}

fn members(event: &Event) -> Vec<(PublicKey, PublicKey)> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .filter_map(|tag| PublicKey::from_hex(tag.content()?).ok())
        .map(|key| (event.pubkey, key))
        .collect()
}
