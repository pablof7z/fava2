//! Pure NIP-29 vocabulary: values, codecs, queries, projections and builders.
//!
//! This crate deliberately has no runtime owner.  Applications open the final
//! query, Accounts signs its builders, Publications persists its input and
//! Relays supplies delivery and NIP-11 identity state.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use fava_events::{EventRecord, RelayUrl};
use fava_publications::{EventInput, PublicationInput, WriteRelays};
use fava_subscriptions::{
    BoundMatch, ClosedQuery, EventSelectionTemplate, ProjectedQuery, QueryError, QueryValue,
    ScalarKind, ValueField, ValueSet,
};
use nostr::nips::nip01::Coordinate;
use nostr::nips::nip19::{FromBech32, Nip19Coordinate, ToBech32};
use nostr::prelude::{EventBuilder, EventId, Filter, Kind, PublicKey, Tag};

pub const METADATA: Kind = Kind::Custom(39000);
pub const ADMINS: Kind = Kind::Custom(39001);
pub const MEMBERS: Kind = Kind::Custom(39002);
pub const ROLES: Kind = Kind::Custom(39003);
pub const PARTICIPANTS: Kind = Kind::Custom(39004);
pub const PINS: Kind = Kind::Custom(39005);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(String);

impl GroupId {
    pub fn new(id: impl Into<String>) -> Result<Self, GroupIdError> {
        let id = id.into();
        if id.is_empty() {
            return Err(GroupIdError::Empty);
        }
        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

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
    pub fn new(id: GroupId, relay: RelayUrl) -> Self {
        Self { id, relay }
    }
}

/// A shareable NIP-29 address. The relay key is a hint in the reference, not
/// authoritative state; NIP-11 supplies that current fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupReference {
    pub group: SimpleGroup,
    pub relay_key: PublicKey,
    pub invite_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceError {
    InvalidAddress,
    WrongKind,
    MissingRelayHint,
    InvalidGroupId,
    InvalidInviteSuffix,
}

impl GroupReference {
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

const ID: &str = "id";
const RELAY: &str = "relay";

fn group_fields() -> (ValueField, ValueField) {
    (
        ValueField::new(ID, ScalarKind::Text),
        ValueField::new(RELAY, ScalarKind::Relay),
    )
}

/// Tolerantly decode kind-10009 `group` rows into complete `(id, relay)`
/// values. Malformed rows are left in the raw query result.
pub fn saved_by(authors: ValueSet) -> Result<ValueSet, QueryError> {
    let author = ValueField::scalar(ScalarKind::PublicKey);
    let saved = authors.select(
        EventSelectionTemplate::new([Filter::new().kind(Kind::Custom(10009))])?.author(author),
    )?;
    let (id, relay) = group_fields();
    saved.tag_row("group", [(id, 1), (relay, 2)])
}

/// Group content is acquired from the host but includes matching accepted local
/// events regardless of where they were originally observed.
pub fn events_in(groups: ValueSet, filter: Filter) -> Result<ClosedQuery, QueryError> {
    let (id, relay) = group_fields();
    let family = groups.select(
        EventSelectionTemplate::new([filter])?
            .tag_value('h', id)
            .from(relay),
    )?;
    ClosedQuery::new([], [family])
}

/// Relay-authoritative NIP-29 state. The generic query plan binds `d` and the
/// paired host, requires `OnlyFrom(host)`, and has Subscriptions qualify the
/// event author against the injected Relay-owned current NIP-11 key.
pub fn state_of(groups: ValueSet) -> Result<ProjectedQuery<SimpleGroupState>, QueryError> {
    let (id, relay) = group_fields();
    let family = groups.select(
        EventSelectionTemplate::new([Filter::new().kinds([
            METADATA,
            ADMINS,
            MEMBERS,
            ROLES,
            PARTICIPANTS,
            PINS,
        ])])?
        .tag_value('d', id)
        .only_from(relay.clone())
        .authored_by_relay(relay),
    )?;
    Ok(ClosedQuery::new([], [family])?.project(project_states))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateEvent<T> {
    pub value: T,
    pub record: EventRecord,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupUser {
    pub public_key: PublicKey,
    pub roles: Vec<String>,
}

impl GroupUser {
    pub fn new(public_key: PublicKey, roles: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            public_key,
            roles: roles.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRole {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupPin {
    Event(EventId),
    Address(String),
}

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

fn project_states(matches: &[BoundMatch]) -> Vec<SimpleGroupState> {
    let mut states = BTreeMap::<SimpleGroup, SimpleGroupState>::new();
    for bound in matches {
        let Some(group) = group_from_value(bound.value()) else {
            continue;
        };
        let state = states
            .entry(group.clone())
            .or_insert_with(|| SimpleGroupState {
                group,
                metadata: None,
                admins: None,
                members: None,
                roles: None,
                participants: None,
                pins: None,
            });
        let record = bound.record().clone();
        if record.event().kind == METADATA {
            state.metadata = Some(StateEvent {
                value: decode_metadata(&record),
                record,
            });
        } else if record.event().kind == ADMINS {
            state.admins = Some(StateEvent {
                value: decode_users(&record, true),
                record,
            });
        } else if record.event().kind == MEMBERS {
            state.members = Some(StateEvent {
                value: decode_users(&record, false)
                    .into_iter()
                    .map(|user| user.public_key)
                    .collect(),
                record,
            });
        } else if record.event().kind == ROLES {
            state.roles = Some(StateEvent {
                value: decode_roles(&record),
                record,
            });
        } else if record.event().kind == PARTICIPANTS {
            state.participants = Some(StateEvent {
                value: decode_keys(&record, "participant"),
                record,
            });
        } else if record.event().kind == PINS {
            state.pins = Some(StateEvent {
                value: decode_pins(&record),
                record,
            });
        }
    }
    states.into_values().collect()
}

fn group_from_value(value: &QueryValue) -> Option<SimpleGroup> {
    let QueryValue::Row(fields) = value else {
        return None;
    };
    let QueryValue::Text(id) = fields.get(ID)? else {
        return None;
    };
    let QueryValue::Relay(relay) = fields.get(RELAY)? else {
        return None;
    };
    Some(SimpleGroup::new(
        GroupId::new(id.clone()).ok()?,
        relay.clone(),
    ))
}

fn tag_values<'a>(record: &'a EventRecord, name: &str) -> impl Iterator<Item = &'a [String]> {
    let name = name.to_owned();
    record
        .event()
        .tags
        .iter()
        .map(|tag| tag.as_slice())
        .filter(move |tag| tag.first() == Some(&name))
}

fn first_tag(record: &EventRecord, name: &str) -> Option<String> {
    tag_values(record, name).find_map(|tag| tag.get(1).cloned())
}

fn decode_metadata(record: &EventRecord) -> GroupMetadata {
    let flag = |name| tag_values(record, name).next().is_some();
    GroupMetadata {
        name: first_tag(record, "name"),
        picture: first_tag(record, "picture"),
        banner: first_tag(record, "banner"),
        about: first_tag(record, "about"),
        private: flag("private"),
        restricted: flag("restricted"),
        hidden: flag("hidden"),
        closed: flag("closed"),
        livekit: first_tag(record, "livekit"),
        supported_kinds: tag_values(record, "supported_kinds").next().map(|tag| {
            tag.iter()
                .skip(1)
                .filter_map(|kind| kind.parse::<u16>().ok())
                .map(Kind::from)
                .collect()
        }),
        parent: first_tag(record, "parent").and_then(|id| GroupId::new(id).ok()),
        children: tag_values(record, "child")
            .filter_map(|tag| tag.get(1))
            .filter_map(|id| GroupId::new(id.clone()).ok())
            .collect(),
    }
}

fn decode_users(record: &EventRecord, roles: bool) -> Vec<GroupUser> {
    tag_values(record, "p")
        .filter_map(|tag| {
            let public_key = tag.get(1)?.parse().ok()?;
            Some(GroupUser {
                public_key,
                roles: roles
                    .then(|| tag.iter().skip(2).cloned().collect())
                    .unwrap_or_default(),
            })
        })
        .collect()
}

fn decode_keys(record: &EventRecord, name: &str) -> Vec<PublicKey> {
    tag_values(record, name)
        .filter_map(|tag| tag.get(1)?.parse().ok())
        .collect()
}

fn decode_roles(record: &EventRecord) -> Vec<GroupRole> {
    tag_values(record, "role")
        .filter_map(|tag| {
            Some(GroupRole {
                name: tag.get(1)?.clone(),
                description: tag.get(2).cloned(),
            })
        })
        .collect()
}

fn decode_pins(record: &EventRecord) -> Vec<GroupPin> {
    record
        .event()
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
        .tag(Tag::parse(["h", group.id.as_str()]).expect("valid h tag"))
}

pub fn put_users(group: &SimpleGroup, users: impl IntoIterator<Item = GroupUser>) -> EventBuilder {
    management(group, 9000, "").tags(users.into_iter().map(|user| {
        let mut tag = vec!["p".to_owned(), user.public_key.to_hex()];
        tag.extend(user.roles);
        Tag::parse(tag).expect("valid p tag")
    }))
}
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
pub fn delete_event(group: &SimpleGroup, event: EventId) -> EventBuilder {
    management(group, 9005, "").tag(Tag::event(event))
}
pub fn create_group(group: &SimpleGroup) -> EventBuilder {
    management(group, 9007, "")
}
pub fn delete_group(group: &SimpleGroup) -> EventBuilder {
    management(group, 9008, "")
}
pub fn create_invite(group: &SimpleGroup, code: impl AsRef<str>) -> EventBuilder {
    management(group, 9009, "").tag(Tag::parse(["code", code.as_ref()]).expect("valid code tag"))
}
pub fn join_request(
    group: &SimpleGroup,
    reason: impl Into<String>,
    invite_code: Option<&str>,
) -> EventBuilder {
    management(group, 9021, reason)
        .tag_maybe(invite_code.map(|code| Tag::parse(["code", code]).expect("valid code tag")))
}
pub fn leave_request(group: &SimpleGroup, reason: impl Into<String>) -> EventBuilder {
    management(group, 9022, reason)
}
pub fn update_pin_list(
    group: &SimpleGroup,
    pins: impl IntoIterator<Item = GroupPin>,
) -> EventBuilder {
    management(group, 9010, "").tags(pins.into_iter().map(|pin| match pin {
        GroupPin::Event(id) => Tag::event(id),
        GroupPin::Address(address) => Tag::parse(["a", &address]).expect("valid address tag"),
    }))
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyGroupError {
    SignedEvent,
}

/// Add one `h` tag and the group's exact host destination to an ordinary,
/// authorless publication input. Applying several groups composes by union.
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
    let has_group_tag = builder.tags.iter().any(|tag| {
        tag.as_slice() == ["h", group.id.as_str()]
    });
    let builder = (!has_group_tag)
        .then(|| Tag::parse(["h", group.id.as_str()]).expect("valid h tag"))
        .map_or(builder.clone(), |tag| builder.tag(tag));
    let mut relays = match input.write_relays() {
        WriteRelays::To(relays) => relays.clone(),
        WriteRelays::Routed => BTreeSet::new(),
    };
    relays.insert(group.relay.clone());
    Ok(PublicationInput::builder(builder, WriteRelays::To(relays)))
}
