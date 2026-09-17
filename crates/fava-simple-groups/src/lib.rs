//! NIP-29 groups: values, codecs, live group state, and builders.
//!
//! Group lists and relay-authored group state are live values built from
//! ordinary subscriptions. Accounts signs the builders and Publications
//! delivers them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use fava::{Fava, LiveFilter, Match, Request, SubscribeError, Subscription};
use fava_live::{Input, Live};
use fava_publications::{
    ConstructionError, EventBuilderExt, EventInput, PublicationInput, PublicationStore, TagValue,
    WriteRelays,
};
use fava_subscriptions::SubscribeOptions;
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

/// Non-empty NIP-29 group identifier scoped by a [`SimpleGroup`] relay.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(String);

impl GroupId {
    /// Validates and stores a non-empty NIP-29 group identifier.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_simple_groups::GroupId;
    ///
    /// let id = GroupId::new("book-club").expect("non-empty id");
    /// assert_eq!(id.as_str(), "book-club");
    /// ```
    ///
    /// # Arguments
    ///
    /// * `id` - non-empty group identifier assigned by the host relay
    pub fn new(id: impl Into<String>) -> Result<Self, GroupIdError> {
        let id = id.into();
        if id.is_empty() {
            return Err(GroupIdError::Empty);
        }
        Ok(Self(id))
    }

    /// Returns the identifier exactly as used in NIP-29 `h` and `d` tags.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Failure while validating a [`GroupId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupIdError {
    Empty,
}

/// NIP-29 identity. Equal ids at different relays are intentionally distinct.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SimpleGroup {
    pub id: GroupId,
    pub relay: RelayUrl,
}

impl SimpleGroup {
    /// Combines a group identifier with the relay that authoritatively hosts it.
    ///
    /// # Arguments
    ///
    /// * `id` - host-scoped NIP-29 group identifier
    /// * `relay` - relay that owns the group's current authoritative state
    pub fn new(id: GroupId, relay: RelayUrl) -> Self {
        Self { id, relay }
    }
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
/// Shareable NIP-19 address and optional invite code for a NIP-29 group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupReference {
    pub group: SimpleGroup,
    pub relay_key: PublicKey,
    pub invite_code: Option<String>,
}

/// Failure while decoding or encoding a [`GroupReference`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceError {
    InvalidAddress,
    WrongKind,
    MissingRelayHint,
    InvalidGroupId,
    InvalidInviteSuffix,
}

impl GroupReference {
    /// Encodes this reference as an `naddr` string with an optional invite suffix.
    pub fn encode(&self) -> Result<String, ReferenceError> {
        let coordinate = Coordinate {
            kind: METADATA,
            public_key: self.relay_key,
            identifier: self.group.id.to_string(),
        };
        let address = Nip19Coordinate::new(coordinate, [self.group.relay.clone()])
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
        let relay = address
            .relays
            .into_iter()
            .next()
            .ok_or(ReferenceError::MissingRelayHint)?;
        Ok(Self {
            group: SimpleGroup::new(
                GroupId::new(address.coordinate.identifier)
                    .map_err(|_| ReferenceError::InvalidGroupId)?,
                relay,
            ),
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
pub fn saved_by<P: PublicationStore>(
    fava: &Fava<P>,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Live<BTreeSet<SimpleGroup>>, SubscribeError> {
    let lists =
        fava.subscribe(LiveFilter::from(Filter::new().kind(Kind::Custom(10009))).authors(authors))?;
    Ok(lists.flat_map(|list| {
        list.tags()
            .iter()
            .filter_map(|tag| {
                let row = tag.as_slice();
                if row.first().is_none_or(|name| name != "group") {
                    return None;
                }
                Some(SimpleGroup::new(
                    GroupId::new(row.get(1)?.clone()).ok()?,
                    RelayUrl::parse(row.get(2)?).ok()?,
                ))
            })
            .collect::<Vec<_>>()
    }))
}

fn tag(letter: char) -> SingleLetterTag {
    SingleLetterTag::from_char(letter).expect("a valid single-letter tag")
}

fn ids(groups: &Live<BTreeSet<SimpleGroup>>) -> Live<BTreeSet<String>> {
    groups.map(|groups| groups.iter().map(|group| group.id.to_string()).collect())
}

fn hosts(groups: &Live<BTreeSet<SimpleGroup>>) -> Live<BTreeSet<RelayUrl>> {
    groups.map(|groups| groups.iter().map(|group| group.relay.clone()).collect())
}

/// Events in `groups` matching `filter`: asked of each group's host, and
/// including matching events already cached wherever they were seen.
pub fn events_in<P: PublicationStore>(
    fava: &Fava<P>,
    groups: Live<BTreeSet<SimpleGroup>>,
    filter: Filter,
) -> Result<Subscription, SubscribeError> {
    fava.subscriptions().subscribe_with_live_relays(
        Request::new([LiveFilter::from(filter).tag(tag('h'), ids(&groups))]),
        SubscribeOptions {
            routing: false,
            ..SubscribeOptions::default()
        },
        hosts(&groups),
    )
}

/// The relay-authored state of each of `groups`: its kinds 39000–39005 from
/// the host, authored by the key in the host's current NIP-11 document. A
/// group whose host has no usable key, or that has no state yet, is left out.
pub fn state_of<P: PublicationStore>(
    fava: &Fava<P>,
    groups: Live<BTreeSet<SimpleGroup>>,
) -> Result<Live<Vec<SimpleGroupState>>, SubscribeError> {
    let relays = fava.relays().clone();
    let documents = hosts(&groups).map(move |hosts| {
        hosts
            .iter()
            .map(|host| {
                let host = host.clone();
                relays
                    .relay(host.clone())
                    .nip11()
                    .map(move |document| (host.clone(), key_of(document)))
            })
            .collect::<Vec<_>>()
    });
    let keys: Live<BTreeMap<RelayUrl, PublicKey>> = documents.all().map(|documents| {
        documents
            .iter()
            .filter_map(|document| Some((document.0.clone(), document.1?)))
            .collect()
    });
    // Every author is asked for and authorship is checked here: the host is
    // asked even before its key is known, so its connection exists and a new
    // connection fetches its document again.
    let events = fava.subscriptions().subscribe_with_live_relays(
        Request::new([LiveFilter::from(Filter::new().kinds([
            METADATA,
            ADMINS,
            MEMBERS,
            ROLES,
            PARTICIPANTS,
            PINS,
        ]))
        .tag(tag('d'), ids(&groups))]),
        SubscribeOptions {
            routing: false,
            ..SubscribeOptions::default()
        },
        hosts(&groups),
    )?;
    let results = events.live();
    let (read_groups, read_keys, read_results) = (groups.clone(), keys.clone(), results.clone());
    Ok(Live::derived(
        [
            Input::from(&groups),
            Input::from(&keys),
            Input::from(&results),
        ],
        move || {
            let _held = &events;
            let keys = read_keys.snapshot();
            let results = read_results.snapshot();
            read_groups
                .snapshot()
                .iter()
                .filter_map(|group| {
                    let key = keys.get(&group.relay)?;
                    let authored = results.events.values().filter_map(|event| match event {
                        Match::Signed(record)
                            if record.event().pubkey == *key
                                && record.event().tags.identifier().as_deref()
                                    == Some(group.id.as_str()) =>
                        {
                            Some(record.event_arc())
                        }
                        _ => None,
                    });
                    project_state(group.clone(), authored)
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
pub struct GroupMetadata {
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
    pub parent: Option<GroupId>,
    pub children: Vec<GroupId>,
}

/// One group public key and the roles assigned to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupUser {
    pub public_key: PublicKey,
    pub roles: Vec<String>,
}

impl GroupUser {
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
pub struct GroupRole {
    pub name: String,
    pub description: Option<String>,
}

/// A NIP-29 pinned event id or address coordinate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupPin {
    Event(EventId),
    Address(String),
}

/// Decoded authoritative NIP-29 state currently observed for one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleGroupState {
    pub group: SimpleGroup,
    pub metadata: Option<StateEvent<GroupMetadata>>,
    pub admins: Option<StateEvent<Vec<GroupUser>>>,
    /// `None` means unavailable, not an empty or complete membership list.
    pub members: Option<StateEvent<Vec<PublicKey>>>,
    pub roles: Option<StateEvent<Vec<GroupRole>>>,
    pub participants: Option<StateEvent<Vec<PublicKey>>>,
    pub pins: Option<StateEvent<Vec<GroupPin>>>,
}

fn project_state(
    group: SimpleGroup,
    events: impl IntoIterator<Item = Arc<Event>>,
) -> Option<SimpleGroupState> {
    let mut state = SimpleGroupState {
        group,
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

fn decode_metadata(event: &Event) -> GroupMetadata {
    let flag = |name| tag_values(event, name).next().is_some();
    GroupMetadata {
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
        parent: first_tag(event, "parent").and_then(|id| GroupId::new(id).ok()),
        children: tag_values(event, "child")
            .filter_map(|tag| tag.get(1))
            .filter_map(|id| GroupId::new(id.clone()).ok())
            .collect(),
    }
}

fn decode_users(event: &Event, roles: bool) -> Vec<GroupUser> {
    tag_values(event, "p")
        .filter_map(|tag| {
            let public_key = tag.get(1)?.parse().ok()?;
            Some(GroupUser {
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

fn decode_roles(event: &Event) -> Vec<GroupRole> {
    tag_values(event, "role")
        .filter_map(|tag| {
            Some(GroupRole {
                name: tag.get(1)?.clone(),
                description: tag.get(2).cloned(),
            })
        })
        .collect()
}

fn decode_pins(event: &Event) -> Vec<GroupPin> {
    event
        .tags
        .iter()
        .filter_map(|tag| {
            let tag = tag.as_slice();
            match (tag.first()?.as_str(), tag.get(1)?) {
                ("e", id) => EventId::from_str(id).ok().map(GroupPin::Event),
                ("a", address) => Some(GroupPin::Address(address.clone())),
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
pub fn put_users(group: &SimpleGroup, users: impl IntoIterator<Item = GroupUser>) -> EventBuilder {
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
    pins: impl IntoIterator<Item = GroupPin>,
) -> EventBuilder {
    management(group, 9010, "").tags(pins.into_iter().map(|pin| match pin {
        GroupPin::Event(id) => Tag::event(id),
        GroupPin::Address(address) => Tag::parse(["a", &address]).expect("valid address tag"),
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
    pub parent: Option<GroupId>,
    pub children: Vec<GroupId>,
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

/// Failure while applying group context to a publication input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyGroupError {
    SignedEvent,
}

/// Add one `h` tag and the group's exact host destination to an ordinary,
/// authorless publication input. Applying several groups composes by union.
///
/// # Arguments
///
/// * `group` - group whose `h` tag and host destination are added
/// * `input` - unsigned publication input to constrain to that group
pub fn apply(
    group: &SimpleGroup,
    input: PublicationInput,
) -> Result<PublicationInput, ApplyGroupError> {
    let EventInput::Builder(builder) = input.event().clone() else {
        return Err(ApplyGroupError::SignedEvent);
    };
    // `apply` is composable: an app may apply the same group through two
    // product paths, but that must preserve one event body rather than append
    // duplicate group context tags.
    let has_group_tag = builder
        .tags
        .iter()
        .any(|tag| tag.as_slice() == ["h", group.id.as_str()]);
    let builder = if has_group_tag {
        builder
    } else {
        builder.tag_value(group.clone()).expect("valid group tag")
    };
    let mut relays = match input.write_relays() {
        WriteRelays::To(relays) => relays.clone(),
        WriteRelays::Routed => BTreeSet::new(),
        WriteRelays::RoutedWith { on_relays, .. } => on_relays.clone(),
    };
    relays.insert(group.relay.clone());
    Ok(PublicationInput::builder(builder, WriteRelays::To(relays)))
}
