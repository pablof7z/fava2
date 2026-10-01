//! NIP-29 groups: values, codecs, live group state, and builders.
//!
//! Group lists are live values built from ordinary subscriptions. Operations
//! over selected groups capture an owned group set, while their results and
//! relay-authored state stay live. Accounts signs the builders and
//! Publications delivers them.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::sync::Arc;

use fava::{EventStoreError, Fava, LiveFilter, Scope, Sources, Subscription};
use fava_live::{Input, Live};
use fava_publications::{ConstructionError, EventBuilderExt, TagValue};
use nostr::nips::nip01::Coordinate;
use nostr::nips::nip19::{FromBech32, Nip19Coordinate, ToBech32};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag, Tag,
};

/// NIP-29 replaceable event kind containing group metadata.
pub const METADATA: Kind = Kind::Custom(39000);
/// NIP-29 replaceable event kind containing group administrators.
pub const ADMINS: Kind = Kind::Custom(39001);
/// NIP-29 replaceable event kind containing group members.
pub const MEMBERS: Kind = Kind::Custom(39002);
/// NIP-29 replaceable event kind containing group roles.
pub const ROLES: Kind = Kind::Custom(39003);
/// NIP-29 replaceable event kind containing active participants.
pub const PARTICIPANTS: Kind = Kind::Custom(39004);
/// NIP-29 replaceable event kind containing pinned references.
pub const PINS: Kind = Kind::Custom(39005);

/// One NIP-29 group ID across its selected fixed hosts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SimpleGroup {
    pub id: String,
    pub relays: Vec<RelayUrl>,
}

impl SimpleGroup {
    /// Parses the selected relay strings and retains the supplied group ID.
    /// Each host remains independently authoritative for its group state.
    pub fn new<S: AsRef<str>>(
        id: &str,
        relays: impl IntoIterator<Item = S>,
    ) -> Result<Self, nostr::error::Error> {
        use nostr::error::{Error, ErrorKind};
        if id.is_empty() {
            return Err(Error::with_static_message(
                ErrorKind::Invalid,
                "empty group id",
            ));
        }
        let hosts = selected_hosts(
            relays
                .into_iter()
                .map(|relay| RelayUrl::parse(relay.as_ref()))
                .collect::<Result<Vec<_>, _>>()?,
        );
        if hosts.is_empty() {
            return Err(Error::with_static_message(
                ErrorKind::Invalid,
                "no group relays",
            ));
        }
        Ok(Self {
            id: id.to_owned(),
            relays: hosts,
        })
    }
}

fn selected_hosts(relays: Vec<RelayUrl>) -> Vec<RelayUrl> {
    let mut selected = Vec::new();
    for relay in relays {
        if !selected.contains(&relay) {
            selected.push(relay);
        }
    }
    selected
}

/// NIP-29's typed group value participates in the same ordinary builder tag
/// operation as core Fava references. Other NIP-29 rows remain explicit raw
/// tags because their vocabulary is intentionally open.
impl TagValue for SimpleGroup {
    /// Converts this group into its NIP-29 `h` tag.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        Ok(vec![
            Tag::parse(["h", self.id.as_str()]).expect("valid group tag"),
        ])
    }
}

/// A shareable NIP-29 address. The relay key is a hint in the reference, not
/// authoritative state; NIP-11 supplies that current fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleGroupReference {
    pub group: SimpleGroup,
    pub relay_key: PublicKey,
    pub invite_code: Option<String>,
}

/// Failure while decoding or encoding a [`SimpleGroupReference`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceError {
    InvalidAddress,
    WrongKind,
    MissingRelayHint,
    InvalidGroupId,
    InvalidInviteSuffix,
}

impl SimpleGroupReference {
    /// Encodes this reference as an `naddr` string with an optional invite suffix.
    pub fn encode(&self) -> Result<String, ReferenceError> {
        let coordinate = Coordinate {
            kind: METADATA,
            public_key: self.relay_key,
            identifier: self.group.id.to_string(),
        };
        let address = Nip19Coordinate::new(coordinate, self.group.relays.clone())
            .to_bech32()
            .map_err(|_| ReferenceError::InvalidAddress)?;
        Ok(match &self.invite_code {
            Some(code) => format!("{address}?invite={}", percent_encode(code)),
            None => address,
        })
    }

    /// Decodes an `naddr` reference, optionally prefixed with `nostr:`.
    ///
    /// # Arguments
    ///
    /// * `reference` - NIP-19 group address with an optional `?invite=` suffix
    pub fn decode(reference: &str) -> Result<Self, ReferenceError> {
        let reference = reference.strip_prefix("nostr:").unwrap_or(reference);
        let (address, invite_code) = match reference.split_once('?') {
            Some((address, suffix)) => (
                address,
                Some(
                    suffix
                        .strip_prefix("invite=")
                        .ok_or(ReferenceError::InvalidInviteSuffix)
                        .and_then(percent_decode)?,
                ),
            ),
            None => (reference, None),
        };
        let address =
            Nip19Coordinate::from_bech32(address).map_err(|_| ReferenceError::InvalidAddress)?;
        if address.coordinate.kind != METADATA {
            return Err(ReferenceError::WrongKind);
        }
        if address.relays.is_empty() {
            return Err(ReferenceError::MissingRelayHint);
        }
        if address.coordinate.identifier.is_empty() {
            return Err(ReferenceError::InvalidGroupId);
        }
        Ok(Self {
            group: SimpleGroup {
                id: address.coordinate.identifier,
                relays: selected_hosts(address.relays),
            },
            relay_key: address.coordinate.public_key,
            invite_code,
        })
    }
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .flat_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                vec![char::from(byte)]
            }
            _ => format!("%{byte:02X}").chars().collect(),
        })
        .collect()
}

fn percent_decode(value: &str) -> Result<String, ReferenceError> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut chars = value.as_bytes().iter().copied();
    while let Some(byte) = chars.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = chars.next().ok_or(ReferenceError::InvalidInviteSuffix)?;
        let low = chars.next().ok_or(ReferenceError::InvalidInviteSuffix)?;
        let hex = |byte| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        };
        bytes.push(
            (hex(high).ok_or(ReferenceError::InvalidInviteSuffix)? << 4)
                | hex(low).ok_or(ReferenceError::InvalidInviteSuffix)?,
        );
    }
    String::from_utf8(bytes).map_err(|_| ReferenceError::InvalidInviteSuffix)
}

/// The groups `authors` saved in their kind-10009 lists. Malformed `group`
/// rows are ignored.
pub fn saved_by(
    fava: &Fava,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Live<BTreeSet<SimpleGroup>>, EventStoreError> {
    let lists =
        fava.subscribe(LiveFilter::from(Filter::new().kind(Kind::Custom(10009))).authors(authors))?;
    Ok(lists.flat_map(|list| {
        list.event()
            .tags
            .iter()
            .filter_map(|tag| {
                let row = tag.as_slice();
                if row.first().is_none_or(|name| name != "group") {
                    return None;
                }
                let id = row.get(1)?;
                if id.is_empty() {
                    return None;
                }
                Some(SimpleGroup {
                    id: id.clone(),
                    relays: vec![RelayUrl::parse(row.get(2)?).ok()?],
                })
            })
            .collect::<Vec<_>>()
    }))
}

fn tag(letter: char) -> SingleLetterTag {
    SingleLetterTag::from_char(letter).expect("a valid single-letter tag")
}

fn ids(groups: &BTreeSet<SimpleGroup>) -> BTreeSet<String> {
    groups.iter().map(|group| group.id.to_string()).collect()
}

fn hosts(groups: &BTreeSet<SimpleGroup>) -> BTreeSet<RelayUrl> {
    groups
        .iter()
        .flat_map(|group| group.relays.iter().cloned())
        .collect()
}

/// Events in the captured `groups` matching `filter`: asked of each group's
/// host, and including matching events already cached wherever they were seen.
pub fn events_in(
    fava: &Fava,
    groups: BTreeSet<SimpleGroup>,
    filter: Filter,
) -> Result<Subscription, EventStoreError> {
    let group_ids = ids(&groups);
    let hosts = hosts(&groups);
    fava.scoped(Scope {
        sources: Sources {
            on_relays: Some(hosts),
            routing: Some(false),
            ..Sources::default()
        },
        ..Scope::default()
    })
    .expect("fixed group hosts with routing disabled form a valid scope")
    .subscribe(LiveFilter::from(filter).tag(tag('h'), Live::fixed(group_ids)))
}

/// The relay-authored state of each captured group: its kinds 39000–39005
/// from the host, authored by the key in the host's current NIP-11 document.
/// A group whose host has no usable key, or that has no state yet, is left out.
pub fn state_of(
    fava: &Fava,
    groups: BTreeSet<SimpleGroup>,
) -> Result<Live<Vec<SimpleGroupState>>, EventStoreError> {
    let group_ids = ids(&groups);
    let hosts = hosts(&groups);
    let relays = fava.relays().clone();
    let documents = hosts
        .iter()
        .map(move |host| {
            let host = host.clone();
            relays
                .relay(host.clone(), None)
                .nip11()
                .map(move |document| (host.clone(), key_of(document)))
        })
        .collect::<Vec<_>>();
    let keys: Live<BTreeMap<RelayUrl, PublicKey>> = Live::fixed(documents).all().map(|documents| {
        documents
            .iter()
            .filter_map(|document| Some((document.0.clone(), document.1?)))
            .collect()
    });
    // Every author is asked for and authorship is checked here: the host is
    // asked even before its key is known, so its connection exists and a new
    // connection fetches its document again.
    let events = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(hosts),
                routing: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .expect("fixed group hosts with routing disabled form a valid scope")
        .subscribe(
            LiveFilter::from(Filter::new().kinds([
                METADATA,
                ADMINS,
                MEMBERS,
                ROLES,
                PARTICIPANTS,
                PINS,
            ]))
            .tag(tag('d'), Live::fixed(group_ids)),
        )?;
    let results = events.live();
    let (read_keys, read_results) = (keys.clone(), results.clone());
    Ok(Live::derived(
        [Input::from(&keys), Input::from(&results)],
        move || {
            let _held = &events;
            let keys = read_keys.snapshot();
            let results = read_results.snapshot();
            groups
                .iter()
                .flat_map(|group| {
                    group.relays.iter().filter_map(|relay| {
                        let key = keys.get(relay)?;
                        let authored = results.events.values().filter_map(|record| {
                            let event = record.event();
                            (event.pubkey == *key
                                && event.tags.identifier().as_deref() == Some(group.id.as_str()))
                            .then(|| record.event_arc())
                        });
                        project_state(group.clone(), relay.clone(), authored)
                    })
                })
                .collect()
        },
    ))
}

fn key_of(document: &Option<Result<fava::RelayDocument, String>>) -> Option<PublicKey> {
    document.as_ref()?.as_ref().ok()?.self_key
}

/// A decoded NIP-29 state value and the relay-signed event it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateEvent<T> {
    pub value: T,
    pub event: Arc<Event>,
}

/// Decoded NIP-29 metadata fields for a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimpleGroupMetadata {
    pub name: Option<String>,
    pub picture: Option<String>,
    pub banner: Option<String>,
    pub about: Option<String>,
    pub private: bool,
    pub restricted: bool,
    pub hidden: bool,
    pub closed: bool,
    pub livekit: Option<String>,
    pub supported_kinds: Option<Vec<Kind>>,
    pub parent: Option<String>,
    pub children: Vec<String>,
}

/// One group public key and the roles assigned to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleGroupUser {
    pub public_key: PublicKey,
    pub roles: Vec<String>,
}

impl SimpleGroupUser {
    /// Creates a group user with its role names in iteration order.
    ///
    /// # Arguments
    ///
    /// * `public_key` - Nostr identity assigned to the group
    /// * `roles` - role names emitted in the NIP-29 `p` tag
    pub fn new(public_key: PublicKey, roles: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            public_key,
            roles: roles.into_iter().map(Into::into).collect(),
        }
    }
}

/// One NIP-29 role definition with an optional human description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleGroupRole {
    pub name: String,
    pub description: Option<String>,
}

/// A NIP-29 pinned event id or address coordinate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimpleGroupPin {
    Event(EventId),
    Address(String),
}

/// Decoded authoritative NIP-29 state currently observed for one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleGroupState {
    pub group: SimpleGroup,
    /// The host whose independently authored state this result contains.
    pub relay: RelayUrl,
    pub metadata: Option<StateEvent<SimpleGroupMetadata>>,
    pub admins: Option<StateEvent<Vec<SimpleGroupUser>>>,
    /// `None` means unavailable, not an empty or complete membership list.
    pub members: Option<StateEvent<Vec<PublicKey>>>,
    pub roles: Option<StateEvent<Vec<SimpleGroupRole>>>,
    pub participants: Option<StateEvent<Vec<PublicKey>>>,
    pub pins: Option<StateEvent<Vec<SimpleGroupPin>>>,
}

fn project_state(
    group: SimpleGroup,
    relay: RelayUrl,
    events: impl IntoIterator<Item = Arc<Event>>,
) -> Option<SimpleGroupState> {
    let mut state = SimpleGroupState {
        group,
        relay,
        metadata: None,
        admins: None,
        members: None,
        roles: None,
        participants: None,
        pins: None,
    };
    let mut any = false;
    for event in events {
        any = true;
        if event.kind == METADATA {
            state.metadata = Some(StateEvent {
                value: decode_metadata(&event),
                event,
            });
        } else if event.kind == ADMINS {
            state.admins = Some(StateEvent {
                value: decode_users(&event, true),
                event,
            });
        } else if event.kind == MEMBERS {
            state.members = Some(StateEvent {
                value: decode_users(&event, false)
                    .into_iter()
                    .map(|user| user.public_key)
                    .collect(),
                event,
            });
        } else if event.kind == ROLES {
            state.roles = Some(StateEvent {
                value: decode_roles(&event),
                event,
            });
        } else if event.kind == PARTICIPANTS {
            state.participants = Some(StateEvent {
                value: decode_keys(&event, "participant"),
                event,
            });
        } else if event.kind == PINS {
            state.pins = Some(StateEvent {
                value: decode_pins(&event),
                event,
            });
        }
    }
    any.then_some(state)
}

fn tag_values<'a>(event: &'a Event, name: &str) -> impl Iterator<Item = &'a [String]> {
    let name = name.to_owned();
    event
        .tags
        .iter()
        .map(|tag| tag.as_slice())
        .filter(move |tag| tag.first() == Some(&name))
}

fn first_tag(event: &Event, name: &str) -> Option<String> {
    tag_values(event, name).find_map(|tag| tag.get(1).cloned())
}

fn decode_metadata(event: &Event) -> SimpleGroupMetadata {
    let flag = |name| tag_values(event, name).next().is_some();
    SimpleGroupMetadata {
        name: first_tag(event, "name"),
        picture: first_tag(event, "picture"),
        banner: first_tag(event, "banner"),
        about: first_tag(event, "about"),
        private: flag("private"),
        restricted: flag("restricted"),
        hidden: flag("hidden"),
        closed: flag("closed"),
        livekit: first_tag(event, "livekit"),
        supported_kinds: tag_values(event, "supported_kinds").next().map(|tag| {
            tag.iter()
                .skip(1)
                .filter_map(|kind| kind.parse::<u16>().ok())
                .map(Kind::from)
                .collect()
        }),
        parent: first_tag(event, "parent").filter(|id| !id.is_empty()),
        children: tag_values(event, "child")
            .filter_map(|tag| tag.get(1))
            .filter(|id| !id.is_empty())
            .cloned()
            .collect(),
    }
}

fn decode_users(event: &Event, roles: bool) -> Vec<SimpleGroupUser> {
    tag_values(event, "p")
        .filter_map(|tag| {
            let public_key = tag.get(1)?.parse().ok()?;
            Some(SimpleGroupUser {
                public_key,
                roles: if roles {
                    tag.iter().skip(2).cloned().collect()
                } else {
                    Vec::new()
                },
            })
        })
        .collect()
}

fn decode_keys(event: &Event, name: &str) -> Vec<PublicKey> {
    tag_values(event, name)
        .filter_map(|tag| tag.get(1)?.parse().ok())
        .collect()
}

fn decode_roles(event: &Event) -> Vec<SimpleGroupRole> {
    tag_values(event, "role")
        .filter_map(|tag| {
            Some(SimpleGroupRole {
                name: tag.get(1)?.clone(),
                description: tag.get(2).cloned(),
            })
        })
        .collect()
}

fn decode_pins(event: &Event) -> Vec<SimpleGroupPin> {
    event
        .tags
        .iter()
        .filter_map(|tag| {
            let tag = tag.as_slice();
            match (tag.first()?.as_str(), tag.get(1)?) {
                ("e", id) => EventId::from_str(id).ok().map(SimpleGroupPin::Event),
                ("a", address) => Some(SimpleGroupPin::Address(address.clone())),
                _ => None,
            }
        })
        .collect()
}

fn management(group: &SimpleGroup, kind: u16, content: impl Into<String>) -> EventBuilder {
    EventBuilder::new(Kind::Custom(kind), content)
        .tag_value(group.clone())
        .expect("valid group tag")
}

/// Builds a kind-9000 event that adds or updates group users and their roles.
///
/// # Arguments
///
/// * `group` - group that receives the user assignments
/// * `users` - public keys and role names to place in `p` tags
pub fn put_users(
    group: &SimpleGroup,
    users: impl IntoIterator<Item = SimpleGroupUser>,
) -> EventBuilder {
    management(group, 9000, "").tags(users.into_iter().map(|user| {
        let mut tag = vec!["p".to_owned(), user.public_key.to_hex()];
        tag.extend(user.roles);
        Tag::parse(tag).expect("valid p tag")
    }))
}
/// Builds a kind-9001 event that removes group users.
///
/// # Arguments
///
/// * `group` - group that loses the users
/// * `users` - public keys to emit in removal `p` tags
pub fn remove_users(
    group: &SimpleGroup,
    users: impl IntoIterator<Item = PublicKey>,
) -> EventBuilder {
    management(group, 9001, "").tags(
        users
            .into_iter()
            .map(|key| Tag::parse(["p", &key.to_hex()]).expect("valid p tag")),
    )
}
/// Builds a kind-9005 event that deletes one group event.
///
/// # Arguments
///
/// * `group` - group that owns the event
/// * `event` - id of the group event to delete
pub fn delete_event(group: &SimpleGroup, event: EventId) -> EventBuilder {
    management(group, 9005, "").tag(Tag::event(event))
}
/// Builds a kind-9007 event that creates a group at its host relay.
///
/// # Arguments
///
/// * `group` - identifier and host of the group to create
pub fn create_group(group: &SimpleGroup) -> EventBuilder {
    management(group, 9007, "")
}
/// Builds a kind-9008 event that deletes a group at its host relay.
///
/// # Arguments
///
/// * `group` - identifier and host of the group to delete
pub fn delete_group(group: &SimpleGroup) -> EventBuilder {
    management(group, 9008, "")
}
/// Builds a kind-9009 event that creates a group invite code.
///
/// # Arguments
///
/// * `group` - group for which the invite is created
/// * `code` - host-defined invite-code text
pub fn create_invite(group: &SimpleGroup, code: impl AsRef<str>) -> EventBuilder {
    management(group, 9009, "").tag(Tag::parse(["code", code.as_ref()]).expect("valid code tag"))
}
/// Builds a kind-9021 event that asks to join a group.
///
/// # Arguments
///
/// * `group` - group the author wishes to join
/// * `reason` - author-supplied request text
/// * `invite_code` - optional invite code accepted by the host
pub fn join_request(
    group: &SimpleGroup,
    reason: impl Into<String>,
    invite_code: Option<&str>,
) -> EventBuilder {
    management(group, 9021, reason)
        .tag_maybe(invite_code.map(|code| Tag::parse(["code", code]).expect("valid code tag")))
}
/// Builds a kind-9022 event that asks to leave a group.
///
/// # Arguments
///
/// * `group` - group the author wishes to leave
/// * `reason` - author-supplied request text
pub fn leave_request(group: &SimpleGroup, reason: impl Into<String>) -> EventBuilder {
    management(group, 9022, reason)
}
/// Builds a kind-9010 event that replaces the group's pin list.
///
/// # Arguments
///
/// * `group` - group whose pins are replaced
/// * `pins` - event and address references to pin
pub fn update_pin_list(
    group: &SimpleGroup,
    pins: impl IntoIterator<Item = SimpleGroupPin>,
) -> EventBuilder {
    management(group, 9010, "").tags(pins.into_iter().map(|pin| match pin {
        SimpleGroupPin::Event(id) => Tag::event(id),
        SimpleGroupPin::Address(address) => Tag::parse(["a", &address]).expect("valid address tag"),
    }))
}

/// Desired NIP-29 metadata fields for a kind-9002 edit event.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataEdit {
    pub name: Option<String>,
    pub picture: Option<String>,
    pub banner: Option<String>,
    pub about: Option<String>,
    pub private: bool,
    pub restricted: bool,
    pub hidden: bool,
    pub closed: bool,
    pub livekit: Option<String>,
    pub supported_kinds: Option<Vec<Kind>>,
    pub parent: Option<String>,
    pub children: Vec<String>,
}

/// Builds a kind-9002 event that applies a complete metadata edit.
///
/// # Arguments
///
/// * `group` - group whose metadata is updated
/// * `edit` - metadata fields and flags to encode into the edit event
pub fn edit_metadata(group: &SimpleGroup, edit: MetadataEdit) -> EventBuilder {
    let mut builder = management(group, 9002, "");
    for (name, value) in [
        ("name", edit.name),
        ("picture", edit.picture),
        ("banner", edit.banner),
        ("about", edit.about),
        ("livekit", edit.livekit),
    ] {
        if let Some(value) = value {
            builder = builder.tag(Tag::parse([name, &value]).expect("valid metadata tag"));
        }
    }
    for flag in [
        ("private", edit.private),
        ("restricted", edit.restricted),
        ("hidden", edit.hidden),
        ("closed", edit.closed),
    ] {
        if flag.1 {
            builder = builder.tag(Tag::parse([flag.0]).expect("valid flag tag"));
        }
    }
    if let Some(kinds) = edit.supported_kinds {
        let mut tag = vec!["supported_kinds".to_owned()];
        tag.extend(kinds.into_iter().map(|kind| kind.as_u16().to_string()));
        builder = builder.tag(Tag::parse(tag).expect("valid kinds tag"));
    }
    if let Some(parent) = edit.parent {
        builder = builder.tag(Tag::parse(["parent", parent.as_str()]).expect("valid parent tag"));
    }
    builder.tags(
        edit.children
            .into_iter()
            .map(|child| Tag::parse(["child", child.as_str()]).expect("valid child tag")),
    )
}

/// Returns the fixed host-relay scope required by all supplied groups.
///
/// An empty group set yields empty `on_relays` with routing off. Publishing
/// under that scope returns `PublishError::NoDeliveryPath`.
pub fn scope<'a>(groups: impl IntoIterator<Item = &'a SimpleGroup>) -> Scope {
    Scope {
        sources: Sources {
            on_relays: Some(
                groups
                    .into_iter()
                    .flat_map(|group| group.relays.iter().cloned())
                    .collect(),
            ),
            ..Sources::default()
        },
        ..Scope::default()
    }
}
