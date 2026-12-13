//! Pure tag parsing and encoding functions for NIP-29 management (`9000`–`9022`) and state
//! (`39000`–`39005`) events.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use fava_primitives::{Coordinate, Event, EventId, PublicKey, Tag, Timestamp};

use crate::kinds::{
    KIND_GROUP_CREATE_GROUP, KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_EVENT,
    KIND_GROUP_DELETE_GROUP, KIND_GROUP_EDIT_METADATA, KIND_GROUP_JOIN_REQUEST,
    KIND_GROUP_LEAVE_REQUEST, KIND_GROUP_PUT_USER, KIND_GROUP_REMOVE_USER,
    KIND_GROUP_UPDATE_PIN_LIST,
};
use crate::types::{
    GroupId, GroupMetadata, InviteCode, Nip29Action, PinTarget, PutUserTarget, RoleDefinition,
};

const RECOGNIZED_METADATA_TAGS: &[&str] = &[
    "name",
    "picture",
    "banner",
    "about",
    "private",
    "public",
    "restricted",
    "hidden",
    "closed",
    "open",
    "livekit",
    "supported_kinds",
    "parent",
    "child",
];

const STRIPPED_EXTRA_TAGS: &[&str] = &["d", "h", "previous", "public", "open", "expiration"];

/// Extracts distinct non-empty `h` tag group IDs in appearance order, rejecting empty `h` tags.
pub(crate) fn extract_group_ids(event: &Event) -> Result<Vec<GroupId>, String> {
    let mut ids = Vec::new();
    for tag in event.tags.iter().filter(|t| t.kind() == "h") {
        let Some(raw) = tag.content() else {
            return Err("invalid: empty h tag".into());
        };
        let group_id = GroupId::new(raw).map_err(|_| "invalid: empty h tag".to_owned())?;
        if !ids.contains(&group_id) {
            ids.push(group_id);
        }
    }
    Ok(ids)
}

/// Extracts the single distinct non-empty `h` tag required by management kinds (`9000`–`9022`).
pub(crate) fn extract_single_group_id(event: &Event) -> Result<GroupId, String> {
    let mut ids = extract_group_ids(event)?;
    match ids.len() {
        0 => Err("invalid: missing h tag".into()),
        1 => Ok(ids.remove(0)),
        _ => Err("invalid: management event must target a single group".into()),
    }
}

/// Returns `true` if `event` contains an `h` tag equal to `group_id`.
pub(crate) fn has_h_tag(event: &Event, group_id: &str) -> bool {
    event
        .tags
        .iter()
        .any(|tag| tag.kind() == "h" && tag.content() == Some(group_id))
}

/// Returns the first non-empty `d` tag value as a [`GroupId`].
pub(crate) fn extract_d_tag(event: &Event) -> Option<GroupId> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "d")
        .find_map(Tag::content)
        .and_then(|value| GroupId::new(value).ok())
}

/// Extracts the 4-byte prefix of an [`EventId`].
pub(crate) fn id_prefix(id: &EventId) -> [u8; 4] {
    let bytes = id.as_bytes();
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

/// Parses 8 hex characters into a 4-byte event-ID prefix.
pub(crate) fn parse_prefix_4(hex: &str) -> Option<[u8; 4]> {
    let bytes = hex.as_bytes();
    if bytes.len() != 8 {
        return None;
    }
    let mut out = [0u8; 4];
    let (chunks, _) = bytes.as_chunks::<2>();
    for (dst, &[hi_b, lo_b]) in out.iter_mut().zip(chunks) {
        let hi = hex_nibble(hi_b)?;
        let lo = hex_nibble(lo_b)?;
        *dst = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Extracts and validates all NIP-29 `previous` event-ID prefixes on `event`.
pub(crate) fn parse_previous_prefixes(event: &Event) -> Result<Vec<[u8; 4]>, String> {
    let mut prefixes = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "previous") {
        let cells = &tag.as_slice()[1..];
        if cells.is_empty() {
            return Err("invalid: empty previous tag".into());
        }
        for cell in cells {
            let prefix = parse_prefix_4(cell)
                .ok_or_else(|| "invalid: malformed previous event prefix".to_owned())?;
            prefixes.push(prefix);
        }
    }
    Ok(prefixes)
}

/// Parses a management event (`9000`–`9022`) into a [`Nip29Action`].
pub(crate) fn parse_action(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    match event.kind {
        KIND_GROUP_PUT_USER => parse_put_user(event, group_id),
        KIND_GROUP_REMOVE_USER => parse_remove_user(event, group_id),
        KIND_GROUP_EDIT_METADATA => Ok(Nip29Action::EditMetadata {
            group_id: group_id.to_owned(),
            metadata: parse_metadata_tags(&event.tags, true)?,
        }),
        KIND_GROUP_DELETE_EVENT => parse_delete_event(event, group_id),
        KIND_GROUP_CREATE_GROUP => Ok(Nip29Action::CreateGroup {
            group_id: group_id.to_owned(),
        }),
        KIND_GROUP_DELETE_GROUP => Ok(Nip29Action::DeleteGroup {
            group_id: group_id.to_owned(),
        }),
        KIND_GROUP_CREATE_INVITE => parse_create_invite(event, group_id),
        KIND_GROUP_UPDATE_PIN_LIST => parse_update_pin_list(event, group_id),
        KIND_GROUP_JOIN_REQUEST => parse_join_request(event, group_id),
        KIND_GROUP_LEAVE_REQUEST => Ok(Nip29Action::LeaveRequest {
            group_id: group_id.to_owned(),
        }),
        kind => Err(format!(
            "invalid: unsupported NIP-29 management kind {kind}"
        )),
    }
}

fn parse_put_user(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let mut targets = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "p") {
        let Some(pk_hex) = tag.content() else {
            return Err("invalid: malformed p tag".into());
        };
        let pubkey = PublicKey::from_hex(pk_hex)
            .map_err(|_| "invalid: malformed pubkey in p tag".to_owned())?;
        let mut roles = Vec::new();
        for role in &tag.as_slice()[2..] {
            if !role.is_empty() && !roles.iter().any(|existing| existing == role) {
                roles.push(role.clone());
            }
        }
        targets.push(PutUserTarget { pubkey, roles });
    }
    if targets.is_empty() {
        return Err("invalid: put-user requires at least one p tag".into());
    }
    Ok(Nip29Action::PutUser {
        group_id: group_id.to_owned(),
        targets,
    })
}

fn parse_remove_user(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let mut pubkeys = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "p") {
        let Some(pk_hex) = tag.content() else {
            return Err("invalid: malformed p tag".into());
        };
        let pubkey = PublicKey::from_hex(pk_hex)
            .map_err(|_| "invalid: malformed pubkey in p tag".to_owned())?;
        pubkeys.push(pubkey);
    }
    if pubkeys.is_empty() {
        return Err("invalid: remove-user requires at least one p tag".into());
    }
    Ok(Nip29Action::RemoveUser {
        group_id: group_id.to_owned(),
        pubkeys,
    })
}

fn parse_delete_event(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let mut event_ids = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "e") {
        let Some(id_hex) = tag.content() else {
            return Err("invalid: malformed e tag".into());
        };
        let id = EventId::from_hex(id_hex)
            .map_err(|_| "invalid: malformed event id in e tag".to_owned())?;
        event_ids.push(id);
    }
    if event_ids.is_empty() {
        return Err("invalid: delete-event requires at least one e tag".into());
    }
    Ok(Nip29Action::DeleteEvent {
        group_id: group_id.to_owned(),
        event_ids,
    })
}

fn parse_invite_codes(tags: &[Tag]) -> Result<BTreeSet<String>, String> {
    let mut codes = BTreeSet::new();
    for tag in tags.iter().filter(|tag| tag.kind() == "code") {
        let Some(raw) = tag.content() else {
            return Err("invalid: invite code must not be empty".into());
        };
        let code = InviteCode::new(raw)
            .map_err(|_| "invalid: invite code must not be empty".to_owned())?;
        codes.insert(code.into_string());
    }
    if codes.len() > 1 {
        return Err("invalid: multiple distinct code tags are not allowed".into());
    }
    Ok(codes)
}

pub(crate) fn parse_create_invite(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let codes = parse_invite_codes(&event.tags)?;
    let Some(code) = codes.into_iter().next() else {
        return Err("invalid: create-invite requires a code tag".into());
    };

    let mut expires_at: Option<Timestamp> = None;
    for tag in event.tags.iter().filter(|tag| tag.kind() == "expiration") {
        let Some(raw) = tag.content() else {
            return Err("invalid: malformed expiration tag".into());
        };
        let secs: u64 = raw
            .parse()
            .map_err(|_| "invalid: malformed expiration tag".to_owned())?;
        let ts = Timestamp::from_secs(secs);
        if let Some(prev) = expires_at
            && prev != ts
        {
            return Err("invalid: multiple distinct expiration tags are not allowed".into());
        }
        expires_at = Some(ts);
    }

    Ok(Nip29Action::CreateInvite {
        group_id: group_id.to_owned(),
        code,
        expires_at,
    })
}

fn parse_update_pin_list(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let mut pins = Vec::new();
    for tag in event.tags.iter() {
        match tag.kind() {
            "e" => {
                let Some(raw) = tag.content() else {
                    return Err("invalid: malformed e tag in pin list".into());
                };
                let id = EventId::from_hex(raw)
                    .map_err(|_| "invalid: malformed event id in pin list".to_owned())?;
                pins.push(PinTarget::Event(id));
            }
            "a" => {
                let Some(raw) = tag.content() else {
                    return Err("invalid: malformed a tag in pin list".into());
                };
                let coord = Coordinate::from_str(raw)
                    .map_err(|_| "invalid: malformed coordinate in pin list".to_owned())?;
                pins.push(PinTarget::Coordinate(coord));
            }
            _ => {}
        }
    }
    Ok(Nip29Action::UpdatePinList {
        group_id: group_id.to_owned(),
        pins,
    })
}

fn parse_join_request(event: &Event, group_id: &str) -> Result<Nip29Action, String> {
    let codes = parse_invite_codes(&event.tags)?;
    Ok(Nip29Action::JoinRequest {
        group_id: group_id.to_owned(),
        code: codes.into_iter().next(),
    })
}

/// Parses `9002` / `39000` metadata tags into [`GroupMetadata`].
///
/// When `strict` is `true` (incoming `9002`), contradictory `private`/`public` or `closed`/`open`
/// pairs and non-`u16` `supported_kinds` entries return `Err("invalid: ...")`. When `strict` is
/// `false` (decoding persisted `39000` state events), unreadable items are ignored gracefully.
pub(crate) fn parse_metadata_tags(tags: &[Tag], strict: bool) -> Result<GroupMetadata, String> {
    let has_tag = |name: &str| tags.iter().any(|tag| tag.kind() == name);
    let has_private = has_tag("private");
    let has_public = has_tag("public");
    let has_closed = has_tag("closed");
    let has_open = has_tag("open");

    if strict && has_private && has_public {
        return Err("invalid: contradictory private and public tags".into());
    }
    if strict && has_closed && has_open {
        return Err("invalid: contradictory closed and open tags".into());
    }

    let scalar = |name: &str| {
        tags.iter()
            .filter(|tag| tag.kind() == name)
            .find_map(Tag::content)
            .map(str::to_owned)
    };

    let mut supported_kinds = None;
    for tag in tags.iter().filter(|tag| tag.kind() == "supported_kinds") {
        let mut parsed = Vec::new();
        for cell in &tag.as_slice()[1..] {
            match cell.parse::<u16>() {
                Ok(kind) => parsed.push(kind),
                Err(_) if strict => {
                    return Err("invalid: supported_kinds values must be valid u16 kinds".into());
                }
                Err(_) => {}
            }
        }
        if supported_kinds.is_none() {
            supported_kinds = Some(parsed);
        }
    }

    let children = tags
        .iter()
        .filter(|tag| tag.kind() == "child")
        .filter_map(Tag::content)
        .map(str::to_owned)
        .collect();

    let extra_tags = tags
        .iter()
        .filter(|tag| {
            let kind = tag.kind();
            !RECOGNIZED_METADATA_TAGS.contains(&kind) && !STRIPPED_EXTRA_TAGS.contains(&kind)
        })
        .cloned()
        .collect();

    Ok(GroupMetadata {
        name: scalar("name"),
        picture: scalar("picture"),
        banner: scalar("banner"),
        about: scalar("about"),
        private: has_private,
        restricted: has_tag("restricted"),
        hidden: has_tag("hidden"),
        closed: has_closed,
        livekit: has_tag("livekit"),
        supported_kinds,
        parent: scalar("parent"),
        children,
        extra_tags,
    })
}

/// Builds canonical tags for a `39000` (`metadata`) event.
pub(crate) fn build_39000_tags(group_id: &str, metadata: &GroupMetadata) -> Vec<Tag> {
    let mut tags = vec![Tag::identifier(group_id)];
    if let Some(name) = &metadata.name {
        tags.push(Tag::custom("name", [name]));
    }
    if let Some(picture) = &metadata.picture {
        tags.push(Tag::custom("picture", [picture]));
    }
    if let Some(banner) = &metadata.banner {
        tags.push(Tag::custom("banner", [banner]));
    }
    if let Some(about) = &metadata.about {
        tags.push(Tag::custom("about", [about]));
    }
    tags.push(Tag::custom(
        if metadata.private {
            "private"
        } else {
            "public"
        },
        [] as [&str; 0],
    ));
    if metadata.restricted {
        tags.push(Tag::custom("restricted", [] as [&str; 0]));
    }
    if metadata.hidden {
        tags.push(Tag::custom("hidden", [] as [&str; 0]));
    }
    tags.push(Tag::custom(
        if metadata.closed { "closed" } else { "open" },
        [] as [&str; 0],
    ));
    if metadata.livekit {
        tags.push(Tag::custom("livekit", [] as [&str; 0]));
    }
    if let Some(kinds) = &metadata.supported_kinds {
        tags.push(Tag::custom(
            "supported_kinds",
            kinds.iter().map(u16::to_string),
        ));
    }
    if let Some(parent) = &metadata.parent {
        tags.push(Tag::custom("parent", [parent]));
    }
    for child in &metadata.children {
        tags.push(Tag::custom("child", [child]));
    }
    for tag in &metadata.extra_tags {
        let kind = tag.kind();
        if !RECOGNIZED_METADATA_TAGS.contains(&kind) && !STRIPPED_EXTRA_TAGS.contains(&kind) {
            tags.push(tag.clone());
        }
    }
    tags
}

/// Builds canonical tags for a `39001` (`admins`) event.
pub(crate) fn build_39001_tags(
    group_id: &str,
    members: &BTreeMap<PublicKey, Vec<String>>,
) -> Vec<Tag> {
    let mut tags = vec![Tag::identifier(group_id)];
    for (pubkey, roles) in members {
        if !roles.is_empty() {
            tags.push(Tag::custom(
                "p",
                std::iter::once(pubkey.to_hex()).chain(roles.iter().cloned()),
            ));
        }
    }
    tags
}

/// Builds canonical tags for a `39002` (`members`) event.
pub(crate) fn build_39002_tags(
    group_id: &str,
    members: &BTreeMap<PublicKey, Vec<String>>,
) -> Vec<Tag> {
    let mut tags = vec![Tag::identifier(group_id)];
    for pubkey in members.keys() {
        tags.push(Tag::public_key(*pubkey));
    }
    tags
}

/// Builds canonical tags for a `39003` (`roles`) event.
pub(crate) fn build_39003_tags(group_id: &str, roles: &[RoleDefinition]) -> Vec<Tag> {
    let mut tags = vec![Tag::identifier(group_id)];
    for role in roles {
        match &role.description {
            Some(desc) => tags.push(Tag::custom("role", [role.name.as_str(), desc.as_str()])),
            None => tags.push(Tag::custom("role", [role.name.as_str()])),
        }
    }
    tags
}

/// Builds canonical tags for a `39005` (`pins`) event.
pub(crate) fn build_39005_tags(group_id: &str, pins: &[PinTarget]) -> Vec<Tag> {
    let mut tags = vec![Tag::identifier(group_id)];
    for pin in pins {
        match pin {
            PinTarget::Event(id) => tags.push(Tag::event(*id)),
            PinTarget::Coordinate(coord) => tags.push(Tag::coordinate(coord, None)),
        }
    }
    tags
}

/// Decodes a persisted `39001` (`admins`) event into `(PublicKey, Vec<String>)` entries.
pub(crate) fn decode_39001(event: &Event) -> Vec<(PublicKey, Vec<String>)> {
    let mut out = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "p") {
        let Some(pubkey) = tag.content().and_then(|s| PublicKey::from_hex(s).ok()) else {
            continue;
        };
        let mut roles = Vec::new();
        for role in &tag.as_slice()[2..] {
            if !role.is_empty() && !roles.iter().any(|existing| existing == role) {
                roles.push(role.clone());
            }
        }
        out.push((pubkey, roles));
    }
    out
}

/// Decodes a persisted `39002` (`members`) event into `PublicKey`s.
pub(crate) fn decode_39002(event: &Event) -> Vec<PublicKey> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .filter_map(|tag| PublicKey::from_hex(tag.content()?).ok())
        .collect()
}

/// Decodes a persisted `39003` (`roles`) event into [`RoleDefinition`]s.
pub(crate) fn decode_39003(event: &Event) -> Vec<RoleDefinition> {
    let mut roles = Vec::new();
    for tag in event.tags.iter().filter(|tag| tag.kind() == "role") {
        let Some(name) = tag.content().filter(|s| !s.is_empty()) else {
            continue;
        };
        let description = tag.as_slice().get(2).cloned();
        roles.push(RoleDefinition {
            name: name.to_owned(),
            description,
        });
    }
    roles
}

/// Decodes a persisted `39005` (`pins`) event into [`PinTarget`]s.
pub(crate) fn decode_39005(event: &Event) -> Vec<PinTarget> {
    let mut pins = Vec::new();
    for tag in event.tags.iter() {
        match tag.kind() {
            "e" => {
                if let Some(id) = tag.content().and_then(|s| EventId::from_hex(s).ok()) {
                    pins.push(PinTarget::Event(id));
                }
            }
            "a" => {
                if let Some(coord) = tag.content().and_then(|s| Coordinate::from_str(s).ok()) {
                    pins.push(PinTarget::Coordinate(coord));
                }
            }
            _ => {}
        }
    }
    pins
}
