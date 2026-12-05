use std::collections::BTreeSet;

use fava::{Fava, Filter, LiveQuery, SubscriptionSet, Values};
use fava_primitives::{Event, PublicKey, RelayUrl, identifier, public_keys};

use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, SimpleGroup, SimpleGroupMetadata,
};

/// Simple groups administered by `people` on the supplied group hosts. The matching person is
/// named by a `p` row in each host's current administrator state, not by its signing key.
pub fn simple_groups_admined_by(
    fava: &Fava,
    people: impl Values<PublicKey> + Clone,
    group_hosts: impl IntoIterator<Item = RelayUrl>,
) -> LiveQuery<(PublicKey, SimpleGroup)> {
    state_groups_on(fava, KIND_SIMPLE_GROUP_ADMINS, people.clone(), group_hosts)
        .intersect_by(people, |(person, _)| *person)
}

/// Simple groups whose published member state names `people`, on the supplied group hosts.
/// Hosts may disclose only part of their member list; this query follows their positive rows.
pub fn simple_groups_membered_by(
    fava: &Fava,
    people: impl Values<PublicKey> + Clone,
    group_hosts: impl IntoIterator<Item = RelayUrl>,
) -> LiveQuery<(PublicKey, SimpleGroup)> {
    state_groups_on(fava, KIND_SIMPLE_GROUP_MEMBERS, people.clone(), group_hosts)
        .intersect_by(people, |(person, _)| *person)
}

fn state_groups_on(
    fava: &Fava,
    kind: u16,
    people: impl Values<PublicKey>,
    group_hosts: impl IntoIterator<Item = RelayUrl>,
) -> LiveQuery<(PublicKey, SimpleGroup)> {
    let filter = Filter::new().kinds(kind).pubkeys(people);
    group_hosts
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|host| {
            let source = host.clone();
            fava.subscribe(filter.clone())
                .only_on_relays([host])
                .flat_map(move |event| state_groups(event, &source))
        })
        .fold(LiveQuery::empty(), LiveQuery::union)
}

fn state_groups(event: &Event, host: &RelayUrl) -> Vec<(PublicKey, SimpleGroup)> {
    let Some(id) = identifier(event).filter(|id| !id.is_empty()) else {
        return Vec::new();
    };
    let group = SimpleGroup {
        id,
        relays: vec![host.clone()],
    };
    public_keys(event)
        .into_iter()
        .map(|person| (person, group.clone()))
        .collect()
}

/// Metadata and content operations on an attributed query of simple-group handles. All query
/// composition, child lifetime and event selection are performed by the ordinary query owners.
pub trait SimpleGroupQueries {
    /// Enriches each `(person, group)` with the newest metadata from its selected relays.
    /// An unknown metadata value is `None`; the original person and handle remain selected.
    fn with_metadata(
        self,
        fava: &Fava,
    ) -> LiveQuery<(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)>;

    /// Describes one native content source per distinct selected handle. The caller's filter
    /// configuration is applied to a fresh group filter for each source. The consuming feed
    /// owns its heads, pages and lifetime; this method starts no source itself.
    fn content_subscriptions(
        self,
        fava: &Fava,
        configure: impl Fn(Filter) -> Filter + Send + Sync + 'static,
    ) -> SubscriptionSet<SimpleGroup>;
}

impl SimpleGroupQueries for LiveQuery<(PublicKey, SimpleGroup)> {
    fn with_metadata(
        self,
        fava: &Fava,
    ) -> LiveQuery<(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)> {
        let fava = fava.clone();
        self.bind_first(
            move |(_, group)| group.metadata_query(&fava),
            |(person, group), metadata| (*person, group.clone(), metadata.cloned()),
        )
    }

    fn content_subscriptions(
        self,
        fava: &Fava,
        configure: impl Fn(Filter) -> Filter + Send + Sync + 'static,
    ) -> SubscriptionSet<SimpleGroup> {
        let fava = fava.clone();
        self.flat_map(|(_, group)| [group.clone()])
            .subscriptions(move |group| group.content_subscribe(&fava, &configure))
    }
}
