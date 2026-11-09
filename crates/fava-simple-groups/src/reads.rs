use std::collections::{BTreeMap, BTreeSet};

use fava::{By, Fava, Filter, LiveQuery, SubscribeBuilder};
use fava_live::Live;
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

    /// Starts reading the newest metadata by `created_at` from the selected relays. The live
    /// value is `None` until metadata is known. Keeping a clone keeps the read open; dropping
    /// the last clone releases it through the ordinary query lifetime.
    pub fn metadata(&self, fava: &Fava) -> Live<Option<SimpleGroupMetadata>> {
        fava.subscribe(
            Filter::new()
                .kinds(KIND_SIMPLE_GROUP_METADATA)
                .identifier(self.id()),
        )
        .only_on_relays(self.relays().iter().cloned())
        .flat_map(SimpleGroupMetadata::from_event)
        .sorted(By::Newest)
        .start()
        .live()
        .map(|values| values.first().map(|(metadata, _)| metadata.clone()))
    }

    /// Administrator queries for each selected relay, with the signing key retained on each
    /// value. The returned relay URL identifies which relay the query asks and admits.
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

    /// Member queries for each selected relay. Each value pairs the state event's signing key
    /// with a member; an absent event or an empty member list gives an empty set.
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

/// Event subscriptions partitioned by relay: each relay is asked only for the group ids selected
/// on it. `configure` receives a fresh group filter for each relay and adds the desired kinds,
/// limits and other fields. Start each returned builder to read its events.
pub fn events_in<'a>(
    fava: &Fava,
    groups: impl IntoIterator<Item = &'a SimpleGroup>,
    configure: impl Fn(Filter) -> Filter,
) -> Vec<(RelayUrl, SubscribeBuilder)> {
    let mut by_relay: BTreeMap<RelayUrl, BTreeSet<String>> = BTreeMap::new();
    for group in groups {
        for relay in group.relays() {
            by_relay
                .entry(relay.clone())
                .or_default()
                .insert(group.id().to_owned());
        }
    }
    by_relay
        .into_iter()
        .map(|(relay, ids)| {
            let filter = configure(simple_group_filter(ids));
            let builder = fava.subscribe(filter).only_on_relays([relay.clone()]);
            (relay, builder)
        })
        .collect()
}

/// Typed group metadata discovered on one relay, paired with the state event's signing key.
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
                    roles: tag.as_slice()[2..].to_vec(),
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
