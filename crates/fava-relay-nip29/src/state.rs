//! In-memory NIP-29 group registry and startup reconstruction from `fava-event-store`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use fava_event_model::{EventRank, expired};
use fava_event_store::EventCache;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, PublicKey, SingleLetterTag, Timestamp,
};

use crate::codec::{
    decode_39001, decode_39002, decode_39003, decode_39005, extract_d_tag, extract_group_ids,
    extract_single_group_id, id_prefix, parse_create_invite, parse_metadata_tags,
};
use crate::kinds::{
    KIND_GROUP_ADMINS, KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_GROUP, KIND_GROUP_MEMBERS,
    KIND_GROUP_METADATA, KIND_GROUP_PARTICIPANTS, KIND_GROUP_PINS, KIND_GROUP_ROLES,
};

const RECONSTRUCTED_STATE_KINDS: [u16; 5] = [
    KIND_GROUP_METADATA,
    KIND_GROUP_ADMINS,
    KIND_GROUP_MEMBERS,
    KIND_GROUP_ROLES,
    KIND_GROUP_PINS,
];
use crate::types::{
    GroupMetadata, GroupSnapshot, Nip29Action, Nip29Error, PinTarget, PreviousTagPolicy,
    RoleDefinition,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InviteEntry {
    pub(crate) code: String,
    pub(crate) expires_at: Option<Timestamp>,
}

impl InviteEntry {
    pub(crate) fn is_active_at(&self, now: Timestamp) -> bool {
        self.expires_at.is_none_or(|exp| exp >= now)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct GroupState {
    pub(crate) id: String,
    pub(crate) metadata: GroupMetadata,
    pub(crate) roles: Vec<RoleDefinition>,
    pub(crate) members: BTreeMap<PublicKey, Vec<String>>,
    pub(crate) pins: Vec<PinTarget>,
    pub(crate) invites: HashMap<EventId, InviteEntry>,
    pub(crate) last_emitted_at: Timestamp,
    pub(crate) known_prefixes: HashSet<[u8; 4]>,
}

impl GroupState {
    pub(crate) fn snapshot(&self, now: Timestamp) -> GroupSnapshot {
        let active_invites = self
            .invites
            .values()
            .filter(|entry| entry.is_active_at(now))
            .map(|entry| entry.code.clone())
            .collect();
        GroupSnapshot {
            id: self.id.clone(),
            metadata: self.metadata.clone(),
            roles: self.roles.clone(),
            members: self.members.clone(),
            pins: self.pins.clone(),
            active_invites,
        }
    }

    pub(crate) fn next_timestamp(&self, now: Timestamp) -> Timestamp {
        Timestamp::from_secs(
            now.as_secs()
                .max(self.last_emitted_at.as_secs().saturating_add(1)),
        )
    }

    pub(crate) fn admin_roster(&self) -> BTreeMap<PublicKey, Vec<String>> {
        self.members
            .iter()
            .filter(|(_, roles)| !roles.is_empty())
            .map(|(pk, roles)| (*pk, roles.clone()))
            .collect()
    }

    pub(crate) fn member_set(&self) -> BTreeSet<PublicKey> {
        self.members.keys().copied().collect()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Nip29State {
    pub(crate) groups: BTreeMap<String, GroupState>,
    pub(crate) retired_watermarks: HashMap<String, Timestamp>,
}

impl Nip29State {
    pub(crate) fn group_snapshot(&self, group_id: &str, now: Timestamp) -> Option<GroupSnapshot> {
        self.groups.get(group_id).map(|g| g.snapshot(now))
    }

    pub(crate) fn load_from_store(
        store: &dyn EventCache,
        relay_pubkey: PublicKey,
        default_roles: &[RoleDefinition],
        previous_tag_policy: PreviousTagPolicy,
    ) -> Result<Self, Nip29Error> {
        let state_records = store.query(
            &[FilterSnapshot::new()
                .author(relay_pubkey)
                .kinds(RECONSTRUCTED_STATE_KINDS)
                .limit(usize::MAX)],
            None,
        )?;

        let mut per_group_events: BTreeMap<String, BTreeMap<u16, Event>> = BTreeMap::new();
        for record in state_records {
            if !RECONSTRUCTED_STATE_KINDS.contains(&record.event.kind) {
                continue;
            }
            let Some(group_id) = extract_d_tag(&record.event) else {
                continue;
            };
            let kind_map = per_group_events.entry(group_id.into_string()).or_default();
            match kind_map.get(&record.event.kind) {
                Some(existing)
                    if !EventRank::of(&record.event).newer_than(EventRank::of(existing)) => {}
                _ => {
                    kind_map.insert(record.event.kind, (*record.event).clone());
                }
            }
        }

        let mut groups = BTreeMap::new();
        for (group_id, kinds) in per_group_events {
            let Some(meta_ev) = kinds.get(&KIND_GROUP_METADATA) else {
                continue;
            };
            let metadata = parse_metadata_tags(&meta_ev.tags, false).unwrap_or_default();
            let roles = match kinds.get(&KIND_GROUP_ROLES) {
                Some(ev) => decode_39003(ev),
                None => default_roles.to_vec(),
            };
            let mut members: BTreeMap<PublicKey, Vec<String>> = BTreeMap::new();
            if let Some(ev) = kinds.get(&KIND_GROUP_MEMBERS) {
                for pk in decode_39002(ev) {
                    members.entry(pk).or_default();
                }
            }
            if let Some(ev) = kinds.get(&KIND_GROUP_ADMINS) {
                for (pk, admin_roles) in decode_39001(ev) {
                    members.insert(pk, admin_roles);
                }
            }
            let pins = match kinds.get(&KIND_GROUP_PINS) {
                Some(ev) => decode_39005(ev),
                None => Vec::new(),
            };
            let mut last_emitted_at = kinds
                .values()
                .map(|ev| ev.created_at)
                .max()
                .unwrap_or_else(Timestamp::zero);
            for kind in RECONSTRUCTED_STATE_KINDS {
                let coord = Coordinate::new(kind, relay_pubkey).identifier(&group_id);
                let coord_state = store.latest(&coord)?;
                if let Some(rank) = coord_state.latest {
                    last_emitted_at = last_emitted_at.max(rank.created_at);
                }
                if let Some(cutoff) = coord_state.deleted_before {
                    last_emitted_at = last_emitted_at.max(cutoff);
                }
            }
            let mut known_prefixes = HashSet::new();
            for ev in kinds.values() {
                known_prefixes.insert(id_prefix(&ev.id));
            }
            groups.insert(
                group_id.clone(),
                GroupState {
                    id: group_id,
                    metadata,
                    roles,
                    members,
                    pins,
                    invites: HashMap::new(),
                    last_emitted_at,
                    known_prefixes,
                },
            );
        }

        let now = Timestamp::now();
        let invite_records = store.query(
            &[FilterSnapshot::new()
                .kind(KIND_GROUP_CREATE_INVITE)
                .limit(usize::MAX)],
            None,
        )?;
        for record in invite_records {
            if expired(&record.event, now) {
                continue;
            }
            let Ok(group_id) = extract_single_group_id(&record.event) else {
                continue;
            };
            let Some(group) = groups.get_mut(group_id.as_str()) else {
                continue;
            };
            if let Ok(Nip29Action::CreateInvite {
                code, expires_at, ..
            }) = parse_create_invite(&record.event, group_id.as_str())
            {
                group
                    .invites
                    .insert(record.id(), InviteEntry { code, expires_at });
            }
        }

        if previous_tag_policy != PreviousTagPolicy::Ignore && !groups.is_empty() {
            let h_letter = SingleLetterTag::from_char('h').expect("h is valid ASCII letter");
            let group_ids: Vec<String> = groups.keys().cloned().collect();
            let h_records = store.query(
                &[FilterSnapshot::new()
                    .custom_tags(h_letter, group_ids)
                    .limit(usize::MAX)],
                None,
            )?;
            for record in h_records {
                if record.event.kind == KIND_GROUP_DELETE_GROUP
                    || record.event.kind == KIND_GROUP_PARTICIPANTS
                {
                    continue;
                }
                let Ok(tagged) = extract_group_ids(&record.event) else {
                    continue;
                };
                let prefix = id_prefix(&record.event.id);
                for gid in tagged {
                    if let Some(group) = groups.get_mut(gid.as_str()) {
                        group.known_prefixes.insert(prefix);
                    }
                }
            }
        }

        Ok(Self {
            groups,
            retired_watermarks: HashMap::new(),
        })
    }
}
