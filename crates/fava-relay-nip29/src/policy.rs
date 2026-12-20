//! `RelayPolicy` implementation for [`Nip29Relay`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use fava_event_builder::EventBuilder;
use fava_event_model::DeletionTarget;
use fava_event_model::rules::supersedes;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, PublicKey, SingleLetterTag,
    Tag, Timestamp, coordinates, event_ids, is_addressable, is_replaceable,
};
use fava_relay_server::{
    ConnectionContext, ReadDecision, RelayPolicy, StoredEffects, WriteDecision, WriteEffects,
};
use fava_signer::Signer;

use crate::Nip29Relay;
use crate::codec::{
    build_39000_tags, build_39001_tags, build_39002_tags, build_39003_tags, build_39005_tags,
    extract_d_tag, extract_group_ids, has_h_tag, id_prefix, parse_action, parse_previous_prefixes,
};
use crate::kinds::{
    KIND_GROUP_ADMINS, KIND_GROUP_CREATE_GROUP, KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_GROUP,
    KIND_GROUP_JOIN_REQUEST, KIND_GROUP_LEAVE_REQUEST, KIND_GROUP_MEMBERS, KIND_GROUP_METADATA,
    KIND_GROUP_PINS, KIND_GROUP_ROLES, is_group_state_kind, is_reserved_management_kind,
};
use crate::state::GroupState;
use crate::types::{ActionContext, GroupId, Nip29Action, PreviousTagPolicy};

#[async_trait::async_trait]
impl RelayPolicy for Nip29Relay {
    async fn on_write(&self, ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        if is_group_state_kind(event.kind) {
            return WriteDecision::Reject(
                "restricted: group state events are relay-managed".into(),
            );
        }

        let group_ids = match extract_group_ids(event) {
            Ok(ids) => ids,
            Err(reason) => return WriteDecision::Reject(reason),
        };
        if is_reserved_management_kind(event.kind) {
            if group_ids.is_empty() {
                return WriteDecision::Reject("invalid: missing h tag".into());
            }
            if group_ids.len() > 1 {
                return WriteDecision::Reject(
                    "invalid: management event must target a single group".into(),
                );
            }
        }

        if event.kind == KIND_EVENT_DELETION {
            if !group_ids.is_empty() || self.inner.require_group_events {
                return WriteDecision::Reject(
                    "restricted: use kind 9005 to delete group events".into(),
                );
            }
            return self.check_mixed_deletion_write(event).await;
        }

        if group_ids.is_empty() && self.inner.require_group_events {
            return WriteDecision::Reject("invalid: missing h tag".into());
        }

        if is_state_transition_retry_kind(event.kind) {
            let store = Arc::clone(&self.inner.store);
            let event_id = event.id;
            let lookup = tokio::task::spawn_blocking(move || {
                store.query(&[FilterSnapshot::new().id(event_id)], None)
            })
            .await;
            match lookup {
                Ok(Ok(records)) if !records.is_empty() => return WriteDecision::Accept,
                Ok(Ok(_)) => {}
                Ok(Err(err)) => return WriteDecision::Reject(format!("error: {err}")),
                Err(err) => return WriteDecision::Reject(format!("error: {err}")),
            }
        }

        if is_reserved_management_kind(event.kind) {
            return self
                .check_management_write(ctx, event, group_ids[0].as_str())
                .await;
        }

        if !group_ids.is_empty()
            && let WriteDecision::Reject(reason) = self.check_ordinary_write(event, &group_ids)
        {
            return WriteDecision::Reject(reason);
        }

        if let Some(coord) = event.coordinate() {
            return self
                .check_coordinate_overwrite(event, &coord, &group_ids)
                .await;
        }

        WriteDecision::Accept
    }

    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        event: &Event,
    ) -> Result<StoredEffects, String> {
        let group_ids = extract_group_ids(event)?;
        if group_ids.is_empty() {
            return Ok(StoredEffects::default());
        }

        if !is_reserved_management_kind(event.kind) {
            if self.inner.previous_tag_policy != PreviousTagPolicy::Ignore {
                let inner = Arc::clone(&self.inner);
                let prefix = id_prefix(&event.id);
                return Ok(StoredEffects::default().on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    for gid in group_ids {
                        if let Some(group) = state.groups.get_mut(gid.as_str()) {
                            group.known_prefixes.insert(prefix);
                        }
                    }
                }));
            }
            return Ok(StoredEffects::default());
        }

        if group_ids.len() > 1 {
            return Err("invalid: management event must target a single group".into());
        }
        let action = parse_action(event, group_ids[0].as_str())?;
        self.apply_management_action(event, action).await
    }

    async fn on_req(
        &self,
        ctx: &ConnectionContext,
        _subscription_id: &str,
        filters: &[FilterSnapshot],
    ) -> ReadDecision {
        if filters.is_empty() {
            return ReadDecision::Allow;
        }
        let h_letter = SingleLetterTag::from_char('h').expect("h is valid ASCII letter");
        let state = self.inner.state.read().expect("nip29 state lock poisoned");

        for filter in filters {
            let Some(group_ids) = filter.generic_tags.get(&h_letter) else {
                return ReadDecision::Allow;
            };
            if group_ids.is_empty() {
                return ReadDecision::Allow;
            }
            for gid in group_ids {
                let Some(group) = state.groups.get(gid) else {
                    return ReadDecision::Allow;
                };
                if group.metadata.hidden || !group.metadata.private {
                    return ReadDecision::Allow;
                }
                if is_authenticated_member(ctx, group) {
                    return ReadDecision::Allow;
                }
            }
        }

        if ctx.challenge.is_some() && ctx.authenticated_pubkeys.is_empty() {
            ReadDecision::Close(
                "auth-required: authentication required to read private group".into(),
            )
        } else {
            ReadDecision::Close("restricted: private group membership required".into())
        }
    }

    fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool {
        if event.kind == KIND_GROUP_DELETE_GROUP {
            return false;
        }

        let state = self.inner.state.read().expect("nip29 state lock poisoned");

        if is_group_state_kind(event.kind) {
            if event.pubkey != self.inner.relay_pubkey {
                return false;
            }
            let Some(group_id) = extract_d_tag(event) else {
                return false;
            };
            let Some(group) = state.groups.get(group_id.as_str()) else {
                return false;
            };
            return !group.metadata.hidden || is_authenticated_member(ctx, group);
        }

        if event.kind == KIND_GROUP_CREATE_INVITE {
            let Ok(group_ids) = extract_group_ids(event) else {
                return false;
            };
            if group_ids.len() != 1 {
                return false;
            }
            let group_id = group_ids[0].as_str();
            let Some(group) = state.groups.get(group_id) else {
                return false;
            };
            let snapshot = group.snapshot(Timestamp::now());
            let action = Nip29Action::CreateInvite {
                group_id: group_id.to_owned(),
                code: String::new(),
                expires_at: None,
            };
            return ctx.authenticated_pubkeys.iter().any(|&actor| {
                let actor_roles = snapshot.member_roles(&actor).unwrap_or(&[]);
                let actx = ActionContext {
                    group: Some(&snapshot),
                    actor,
                    actor_roles,
                    actor_is_member: snapshot.is_member(&actor),
                    action: &action,
                    event,
                    connection: ctx,
                };
                matches!(
                    self.inner.authorizer.allow_action(&actx),
                    WriteDecision::Accept
                )
            });
        }

        let Ok(group_ids) = extract_group_ids(event) else {
            return false;
        };
        if group_ids.is_empty() {
            return !is_reserved_management_kind(event.kind);
        }

        for gid in group_ids {
            let Some(group) = state.groups.get(gid.as_str()) else {
                return false;
            };
            if group.metadata.private && !is_authenticated_member(ctx, group) {
                return false;
            }
            if group.metadata.hidden
                && is_reserved_management_kind(event.kind)
                && !is_authenticated_member(ctx, group)
            {
                return false;
            }
        }
        true
    }

    fn supported_nips(&self) -> &[u16] {
        &[29]
    }
}

impl Nip29Relay {
    async fn check_mixed_deletion_write(&self, event: &Event) -> WriteDecision {
        let mut coords_to_resolve = BTreeSet::new();
        for mut coord in coordinates(event) {
            if is_group_state_kind(coord.kind) {
                return WriteDecision::Reject(
                    "restricted: use kind 9005 to delete group events".into(),
                );
            }
            if coord.public_key != event.pubkey {
                continue;
            }
            if is_replaceable(coord.kind) {
                coord.identifier.clear();
            } else if !is_addressable(coord.kind) {
                continue;
            }
            coords_to_resolve.insert(coord);
        }

        let ids_to_query: BTreeSet<EventId> = event_ids(event).into_iter().collect();
        if coords_to_resolve.is_empty() && ids_to_query.is_empty() {
            return WriteDecision::Accept;
        }

        let store = Arc::clone(&self.inner.store);
        let records = match tokio::task::spawn_blocking(move || {
            let mut all_ids = ids_to_query;
            for coord in coords_to_resolve {
                if let Some(rank) = store.latest(&coord)?.latest {
                    all_ids.insert(rank.id);
                }
            }
            if all_ids.is_empty() {
                return Ok(Vec::new());
            }
            store.query(&[FilterSnapshot::new().ids(all_ids)], None)
        })
        .await
        {
            Ok(Ok(records)) => records,
            Ok(Err(err)) => return WriteDecision::Reject(format!("error: {err}")),
            Err(err) => return WriteDecision::Reject(format!("error: {err}")),
        };

        for record in records {
            let target = &record.event;
            if target.pubkey == event.pubkey
                && (is_group_state_kind(target.kind) || target.tags.iter().any(|t| t.kind() == "h"))
            {
                return WriteDecision::Reject(
                    "restricted: use kind 9005 to delete group events".into(),
                );
            }
        }

        WriteDecision::Accept
    }

    async fn check_coordinate_overwrite(
        &self,
        event: &Event,
        coord: &Coordinate,
        group_ids: &[GroupId],
    ) -> WriteDecision {
        let store = Arc::clone(&self.inner.store);
        let coord = coord.clone();
        let incoming = event.clone();
        let lookup = tokio::task::spawn_blocking(move || {
            let Some(rank) = store.latest(&coord)?.latest else {
                return Ok(None);
            };
            if !supersedes(&incoming, rank) {
                return Ok(None);
            }
            store
                .query(&[FilterSnapshot::new().id(rank.id)], None)
                .map(Some)
        })
        .await;

        let records = match lookup {
            Ok(Ok(Some(records))) => records,
            Ok(Ok(None)) => return WriteDecision::Accept,
            Ok(Err(err)) => return WriteDecision::Reject(format!("error: {err}")),
            Err(err) => return WriteDecision::Reject(format!("error: {err}")),
        };

        for record in records {
            let drops_group_tag = record.event.tags.iter().any(|tag| {
                tag.kind() == "h"
                    && tag.content().is_some_and(|gid| {
                        !gid.is_empty()
                            && !group_ids.iter().any(|incoming| incoming.as_str() == gid)
                    })
            });
            if drops_group_tag {
                return WriteDecision::Reject(
                    "restricted: use kind 9005 to delete group events".into(),
                );
            }
        }

        WriteDecision::Accept
    }

    async fn check_management_write(
        &self,
        ctx: &ConnectionContext,
        event: &Event,
        group_id: &str,
    ) -> WriteDecision {
        let action = match parse_action(event, group_id) {
            Ok(action) => action,
            Err(reason) => return WriteDecision::Reject(reason),
        };
        let now = Timestamp::now();

        if matches!(action, Nip29Action::CreateGroup { .. }) {
            let actx = ActionContext {
                group: None,
                actor: event.pubkey,
                actor_roles: &[],
                actor_is_member: false,
                action: &action,
                event,
                connection: ctx,
            };
            if let WriteDecision::Reject(reason) = self.inner.authorizer.allow_action(&actx) {
                return WriteDecision::Reject(reason);
            }

            {
                let state = self.inner.state.read().expect("nip29 state lock poisoned");
                if state.groups.contains_key(group_id) {
                    return WriteDecision::Reject("duplicate: group already exists".into());
                }
            }

            if self.inner.previous_tag_policy != PreviousTagPolicy::Ignore {
                let prefixes = match parse_previous_prefixes(event) {
                    Ok(p) => p,
                    Err(reason) => return WriteDecision::Reject(reason),
                };
                if !prefixes.is_empty() {
                    return WriteDecision::Reject("invalid: unknown previous event prefix".into());
                }
            }

            return WriteDecision::Accept;
        }

        let (snapshot, has_known_prefixes, known_prefixes) = {
            let state = self.inner.state.read().expect("nip29 state lock poisoned");
            match state.groups.get(group_id) {
                Some(group) => (
                    Some(group.snapshot(now)),
                    !group.known_prefixes.is_empty(),
                    (self.inner.previous_tag_policy != PreviousTagPolicy::Ignore)
                        .then(|| group.known_prefixes.clone()),
                ),
                None => (None, false, None),
            }
        };

        let actor_roles = snapshot
            .as_ref()
            .and_then(|g| g.member_roles(&event.pubkey))
            .unwrap_or(&[]);
        let actor_is_member = snapshot
            .as_ref()
            .is_some_and(|g| g.is_member(&event.pubkey));
        let actx = ActionContext {
            group: snapshot.as_ref(),
            actor: event.pubkey,
            actor_roles,
            actor_is_member,
            action: &action,
            event,
            connection: ctx,
        };
        if let WriteDecision::Reject(reason) = self.inner.authorizer.allow_action(&actx) {
            return WriteDecision::Reject(reason);
        }

        let Some(group) = snapshot else {
            return WriteDecision::Reject(uniform_missing_group_reason(&action));
        };

        if let Nip29Action::JoinRequest { code, .. } = &action {
            if group.is_member(&event.pubkey) {
                return WriteDecision::Reject("duplicate: already a member of group".into());
            }
            if group.metadata.closed {
                let valid = code
                    .as_deref()
                    .is_some_and(|c| group.active_invites.contains(c));
                if !valid {
                    return WriteDecision::Reject("restricted: group join not allowed".into());
                }
            }
        }

        if self.inner.previous_tag_policy != PreviousTagPolicy::Ignore {
            let prefixes = match parse_previous_prefixes(event) {
                Ok(p) => p,
                Err(reason) => return WriteDecision::Reject(reason),
            };
            let known = known_prefixes
                .as_ref()
                .expect("known_prefixes populated when policy != Ignore");
            for prefix in &prefixes {
                if !known.contains(prefix) {
                    return WriteDecision::Reject("invalid: unknown previous event prefix".into());
                }
            }
            if self.inner.previous_tag_policy == PreviousTagPolicy::Require
                && has_known_prefixes
                && prefixes.is_empty()
            {
                return WriteDecision::Reject("invalid: missing required previous tag".into());
            }
        }

        match &action {
            Nip29Action::PutUser { targets, .. } => {
                for target in targets {
                    for role in &target.roles {
                        if !group.roles.iter().any(|r| r.name == *role) {
                            return WriteDecision::Reject(format!(
                                "invalid: unknown role \"{role}\""
                            ));
                        }
                    }
                }
            }
            Nip29Action::DeleteEvent { event_ids, .. } => {
                let unique_ids: BTreeSet<EventId> = event_ids.iter().copied().collect();
                let store = Arc::clone(&self.inner.store);
                let query_res = tokio::task::spawn_blocking(move || {
                    store.query(&[FilterSnapshot::new().ids(unique_ids)], None)
                })
                .await;
                let records = match query_res {
                    Ok(Ok(records)) => records,
                    Ok(Err(err)) => return WriteDecision::Reject(format!("error: {err}")),
                    Err(err) => return WriteDecision::Reject(format!("error: {err}")),
                };
                let by_id: HashMap<EventId, Arc<Event>> =
                    records.into_iter().map(|r| (r.id(), r.event)).collect();
                let mut other_checks: Vec<(GroupId, EventId)> = Vec::new();
                for target_id in event_ids {
                    let Some(target) = by_id.get(target_id) else {
                        return WriteDecision::Reject("invalid: target event not found".into());
                    };
                    if is_group_state_kind(target.kind) {
                        return WriteDecision::Reject(
                            "restricted: cannot delete group state events".into(),
                        );
                    }
                    if !has_h_tag(target, group_id) {
                        return WriteDecision::Reject(
                            "restricted: target event does not belong to group".into(),
                        );
                    }
                    let target_groups = match extract_group_ids(target) {
                        Ok(ids) => ids,
                        Err(reason) => return WriteDecision::Reject(reason),
                    };
                    for other_gid in target_groups {
                        if other_gid.as_str() != group_id {
                            other_checks.push((other_gid, *target_id));
                        }
                    }
                }
                if !other_checks.is_empty() {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    for (other_gid, target_id) in other_checks {
                        let Some(other_group) = state.groups.get(other_gid.as_str()) else {
                            continue;
                        };
                        let other_snapshot = other_group.snapshot(now);
                        let other_roles = other_snapshot.member_roles(&event.pubkey).unwrap_or(&[]);
                        let other_is_member = other_snapshot.is_member(&event.pubkey);
                        let other_action = Nip29Action::DeleteEvent {
                            group_id: other_gid.into_string(),
                            event_ids: vec![target_id],
                        };
                        let other_actx = ActionContext {
                            group: Some(&other_snapshot),
                            actor: event.pubkey,
                            actor_roles: other_roles,
                            actor_is_member: other_is_member,
                            action: &other_action,
                            event,
                            connection: ctx,
                        };
                        if let WriteDecision::Reject(_) =
                            self.inner.authorizer.allow_action(&other_actx)
                        {
                            return WriteDecision::Reject(
                                "restricted: insufficient group permissions".into(),
                            );
                        }
                    }
                }
            }
            _ => {}
        }

        WriteDecision::Accept
    }

    fn check_ordinary_write(&self, event: &Event, group_ids: &[GroupId]) -> WriteDecision {
        let state = self.inner.state.read().expect("nip29 state lock poisoned");

        let mut target_groups = Vec::with_capacity(group_ids.len());
        for gid in group_ids {
            let Some(group) = state.groups.get(gid.as_str()) else {
                return WriteDecision::Reject("restricted: not allowed in group".into());
            };
            if group.metadata.restricted && !group.members.contains_key(&event.pubkey) {
                return WriteDecision::Reject("restricted: not allowed in group".into());
            }
            target_groups.push(group);
        }

        if self.inner.previous_tag_policy != PreviousTagPolicy::Ignore {
            let prefixes = match parse_previous_prefixes(event) {
                Ok(p) => p,
                Err(reason) => return WriteDecision::Reject(reason),
            };
            for prefix in &prefixes {
                if !target_groups
                    .iter()
                    .any(|group| group.known_prefixes.contains(prefix))
                {
                    return WriteDecision::Reject("invalid: unknown previous event prefix".into());
                }
            }
            if self.inner.previous_tag_policy == PreviousTagPolicy::Require {
                for group in &target_groups {
                    if !group.known_prefixes.is_empty()
                        && !prefixes
                            .iter()
                            .any(|prefix| group.known_prefixes.contains(prefix))
                    {
                        return WriteDecision::Reject(
                            "invalid: missing required previous tag".into(),
                        );
                    }
                }
            }
        }

        for group in &target_groups {
            if let Some(allowed_kinds) = &group.metadata.supported_kinds
                && !allowed_kinds.contains(&event.kind)
            {
                return WriteDecision::Reject(format!(
                    "restricted: kind {} is not supported by group",
                    event.kind
                ));
            }
        }

        WriteDecision::Accept
    }

    async fn apply_management_action(
        &self,
        event: &Event,
        action: Nip29Action,
    ) -> Result<StoredEffects, String> {
        let now = Timestamp::now();
        let record_prefix = self.inner.previous_tag_policy != PreviousTagPolicy::Ignore;
        let relay_pubkey = self.inner.relay_pubkey;

        match action {
            Nip29Action::CreateGroup { group_id } => {
                let store = Arc::clone(&self.inner.store);
                let gid = group_id.clone();
                let store_floor =
                    tokio::task::spawn_blocking(move || -> Result<Option<Timestamp>, String> {
                        let mut max_ts: Option<Timestamp> = None;
                        for kind in KIND_GROUP_METADATA..=KIND_GROUP_PINS {
                            let coord = Coordinate::new(kind, relay_pubkey).identifier(&gid);
                            let state = store.latest(&coord).map_err(|e| format!("error: {e}"))?;
                            if let Some(rank) = state.latest {
                                max_ts = Some(
                                    max_ts.map_or(rank.created_at, |m| m.max(rank.created_at)),
                                );
                            }
                            if let Some(cutoff) = state.deleted_before {
                                max_ts = Some(max_ts.map_or(cutoff, |m| m.max(cutoff)));
                            }
                        }
                        Ok(max_ts)
                    })
                    .await
                    .map_err(|e| format!("error: {e}"))??;

                let (new_group, unsigned) = {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    if state.groups.contains_key(&group_id) {
                        return Err("duplicate: group already exists".into());
                    }
                    let retired = state.retired_watermarks.get(&group_id).copied();
                    let prior_max = match (retired, store_floor) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        (Some(a), None) => Some(a),
                        (None, Some(b)) => Some(b),
                        (None, None) => None,
                    };
                    let ts = Timestamp::from_secs(prior_max.map_or(now.as_secs(), |m| {
                        now.as_secs().max(m.as_secs().saturating_add(1))
                    }));

                    let mut members = BTreeMap::new();
                    members.insert(event.pubkey, self.inner.creator_roles.clone());
                    let metadata = crate::types::GroupMetadata::default();
                    let roles = self.inner.default_roles.clone();
                    let unsigned = vec![
                        finalize_relay_event(
                            relay_pubkey,
                            KIND_GROUP_METADATA,
                            ts,
                            build_39000_tags(&group_id, &metadata),
                        )?,
                        finalize_relay_event(
                            relay_pubkey,
                            KIND_GROUP_ADMINS,
                            ts,
                            build_39001_tags(&group_id, &members),
                        )?,
                        finalize_relay_event(
                            relay_pubkey,
                            KIND_GROUP_MEMBERS,
                            ts,
                            build_39002_tags(&group_id, &members),
                        )?,
                        finalize_relay_event(
                            relay_pubkey,
                            KIND_GROUP_ROLES,
                            ts,
                            build_39003_tags(&group_id, &roles),
                        )?,
                    ];

                    let mut known_prefixes = std::collections::HashSet::new();
                    if record_prefix {
                        known_prefixes.insert(id_prefix(&event.id));
                        for ev in &unsigned {
                            known_prefixes.insert(id_prefix(&ev.id));
                        }
                    }
                    let group = GroupState {
                        id: group_id.clone(),
                        metadata,
                        roles,
                        members,
                        pins: Vec::new(),
                        invites: HashMap::new(),
                        last_emitted_at: ts,
                        known_prefixes,
                    };
                    (group, unsigned)
                };

                let signed = sign_all(self.inner.signer.as_ref(), unsigned).await?;
                let meta_id = signed[0].id;
                let admins_id = signed[1].id;
                let members_id = signed[2].id;
                let roles_id = signed[3].id;
                let trigger_prefix = id_prefix(&event.id);
                let default_roles = self.inner.default_roles.clone();
                let inner = Arc::clone(&self.inner);
                Ok(StoredEffects::new(WriteEffects {
                    emit: signed,
                    ..Default::default()
                })
                .on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let emitted_ids: HashSet<EventId> =
                        committed.emitted.iter().map(|e| e.id).collect();
                    if !emitted_ids.contains(&meta_id) {
                        return;
                    }
                    let mut group = new_group;
                    let admins_ok = emitted_ids.contains(&admins_id);
                    let members_ok = emitted_ids.contains(&members_id);
                    if !admins_ok && !members_ok {
                        group.members.clear();
                    } else if !admins_ok {
                        for roles in group.members.values_mut() {
                            roles.clear();
                        }
                    } else if !members_ok {
                        group.members.retain(|_, roles| !roles.is_empty());
                    }
                    if !emitted_ids.contains(&roles_id) {
                        group.roles = default_roles;
                    }
                    if record_prefix {
                        group.known_prefixes.clear();
                        group.known_prefixes.insert(trigger_prefix);
                        for state_id in [meta_id, admins_id, members_id, roles_id] {
                            if emitted_ids.contains(&state_id) {
                                group.known_prefixes.insert(id_prefix(&state_id));
                            }
                        }
                    }
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    state.groups.insert(group_id, group);
                }))
            }

            Nip29Action::DeleteGroup { group_id } => {
                let (delete_group_events, retired_ts, other_active_groups) = {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    let Some(group) = state.groups.get(&group_id) else {
                        return Err("restricted: action not allowed".into());
                    };
                    let delete_events = group.metadata.private
                        || group.metadata.hidden
                        || self.inner.delete_group_events_on_delete;
                    let others: HashSet<String> = state
                        .groups
                        .keys()
                        .filter(|gid| *gid != &group_id)
                        .cloned()
                        .collect();
                    (delete_events, group.last_emitted_at, others)
                };

                let store = Arc::clone(&self.inner.store);
                let gid = group_id.clone();
                let trigger_id = event.id;
                let (delete_ids, mark_deleted) = tokio::task::spawn_blocking(
                    move || -> Result<(Vec<EventId>, Vec<DeletionTarget>), String> {
                        let h_letter =
                            SingleLetterTag::from_char('h').expect("h is valid ASCII letter");
                        let mut delete_set = BTreeSet::new();
                        let mut mark_set = BTreeSet::new();

                        let state_records = store
                            .query(
                                &[FilterSnapshot::new()
                                    .author(relay_pubkey)
                                    .kinds(KIND_GROUP_METADATA..=KIND_GROUP_PINS)
                                    .identifier(&gid)
                                    .limit(usize::MAX)],
                                None,
                            )
                            .map_err(|e| format!("error: {e}"))?;
                        for record in state_records {
                            delete_set.insert(record.id());
                        }

                        let invite_records = store
                            .query(
                                &[FilterSnapshot::new()
                                    .kind(KIND_GROUP_CREATE_INVITE)
                                    .custom_tag(h_letter, &gid)
                                    .limit(usize::MAX)],
                                None,
                            )
                            .map_err(|e| format!("error: {e}"))?;
                        for record in invite_records {
                            if record.id() == trigger_id
                                || shares_other_active_group(
                                    &record.event,
                                    &gid,
                                    &other_active_groups,
                                )
                            {
                                continue;
                            }
                            delete_set.insert(record.id());
                            mark_set.insert(DeletionTarget::Id {
                                id: record.id(),
                                author: record.event.pubkey,
                            });
                        }

                        if delete_group_events {
                            let group_records = store
                                .query(
                                    &[FilterSnapshot::new()
                                        .custom_tag(h_letter, &gid)
                                        .limit(usize::MAX)],
                                    None,
                                )
                                .map_err(|e| format!("error: {e}"))?;
                            for record in group_records {
                                if record.id() == trigger_id
                                    || is_group_state_kind(record.event.kind)
                                    || shares_other_active_group(
                                        &record.event,
                                        &gid,
                                        &other_active_groups,
                                    )
                                {
                                    continue;
                                }
                                delete_set.insert(record.id());
                                mark_set.insert(DeletionTarget::Id {
                                    id: record.id(),
                                    author: record.event.pubkey,
                                });
                            }
                        }

                        Ok((
                            delete_set.into_iter().collect(),
                            mark_set.into_iter().collect(),
                        ))
                    },
                )
                .await
                .map_err(|e| format!("error: {e}"))??;

                let inner = Arc::clone(&self.inner);
                Ok(StoredEffects::new(WriteEffects {
                    emit: Vec::new(),
                    delete_ids,
                    mark_deleted,
                })
                .on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    state.groups.remove(&group_id);
                    state
                        .retired_watermarks
                        .entry(group_id)
                        .and_modify(|existing| *existing = (*existing).max(retired_ts))
                        .or_insert(retired_ts);
                }))
            }

            Nip29Action::PutUser { group_id, targets } => {
                self.apply_membership_mutation(&group_id, event, now, false, |members| {
                    for target in targets {
                        members.insert(target.pubkey, target.roles);
                    }
                })
                .await
            }

            Nip29Action::RemoveUser { group_id, pubkeys } => {
                self.apply_membership_mutation(&group_id, event, now, false, |members| {
                    for pk in &pubkeys {
                        members.remove(pk);
                    }
                })
                .await
            }

            Nip29Action::EditMetadata { group_id, metadata } => {
                let (ts, unsigned) = {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    let Some(group) = state.groups.get(&group_id) else {
                        return Err("restricted: action not allowed".into());
                    };
                    let ts = group.next_timestamp(now);
                    let ev = finalize_relay_event(
                        relay_pubkey,
                        KIND_GROUP_METADATA,
                        ts,
                        build_39000_tags(&group_id, &metadata),
                    )?;
                    (ts, vec![ev])
                };

                let signed = sign_all(self.inner.signer.as_ref(), unsigned).await?;
                let emitted_id = signed[0].id;
                let trigger_prefix = record_prefix.then(|| id_prefix(&event.id));
                let emitted_prefix = record_prefix.then(|| id_prefix(&emitted_id));
                let inner = Arc::clone(&self.inner);
                Ok(StoredEffects::new(WriteEffects {
                    emit: signed,
                    ..Default::default()
                })
                .on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let emitted_committed = committed.emitted.iter().any(|e| e.id == emitted_id);
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    if let Some(group) = state.groups.get_mut(&group_id) {
                        if let Some(prefix) = trigger_prefix {
                            group.known_prefixes.insert(prefix);
                        }
                        if emitted_committed {
                            group.metadata = metadata;
                            group.last_emitted_at = ts;
                            if let Some(prefix) = emitted_prefix {
                                group.known_prefixes.insert(prefix);
                            }
                        }
                    }
                }))
            }

            Nip29Action::DeleteEvent {
                group_id,
                event_ids,
            } => {
                let unique_ids: BTreeSet<EventId> = event_ids.iter().copied().collect();
                let store = Arc::clone(&self.inner.store);
                let gid = group_id.clone();
                let query_ids = unique_ids.clone();
                let records = tokio::task::spawn_blocking(move || {
                    store.query(&[FilterSnapshot::new().ids(query_ids)], None)
                })
                .await
                .map_err(|e| format!("error: {e}"))?
                .map_err(|e| format!("error: {e}"))?;

                let by_id: HashMap<EventId, Arc<Event>> =
                    records.into_iter().map(|r| (r.id(), r.event)).collect();
                let mut delete_ids = Vec::with_capacity(event_ids.len());
                let mut mark_deleted = Vec::with_capacity(event_ids.len());
                let mut affected_ids_by_group: BTreeMap<String, BTreeSet<EventId>> =
                    BTreeMap::new();
                affected_ids_by_group
                    .entry(group_id.clone())
                    .or_default()
                    .extend(unique_ids.iter().copied());
                for id in &event_ids {
                    let Some(target) = by_id.get(id) else {
                        return Err("invalid: target event not found".into());
                    };
                    if is_group_state_kind(target.kind) {
                        return Err("restricted: cannot delete group state events".into());
                    }
                    if !has_h_tag(target, &gid) {
                        return Err("restricted: target event does not belong to group".into());
                    }
                    for target_gid in extract_group_ids(target)? {
                        affected_ids_by_group
                            .entry(target_gid.into_string())
                            .or_default()
                            .insert(*id);
                    }
                    delete_ids.push(*id);
                    mark_deleted.push(DeletionTarget::Id {
                        id: *id,
                        author: target.pubkey,
                    });
                }

                struct PendingPinUpdate {
                    group_id: String,
                    new_pins: Vec<crate::types::PinTarget>,
                    ts: Timestamp,
                    event: Event,
                }

                let pending_updates = {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    if !state.groups.contains_key(&group_id) {
                        return Err("restricted: action not allowed".into());
                    }
                    let mut updates = Vec::new();
                    for (affected_gid, ids_for_group) in &affected_ids_by_group {
                        let Some(group) = state.groups.get(affected_gid) else {
                            continue;
                        };
                        let new_pins: Vec<_> = group
                            .pins
                            .iter()
                            .filter(|pin| {
                                !matches!(pin, crate::types::PinTarget::Event(id) if ids_for_group.contains(id))
                            })
                            .cloned()
                            .collect();
                        if new_pins.len() != group.pins.len() {
                            let ts = group.next_timestamp(now);
                            let unsigned = finalize_relay_event(
                                relay_pubkey,
                                KIND_GROUP_PINS,
                                ts,
                                build_39005_tags(affected_gid, &new_pins),
                            )?;
                            updates.push(PendingPinUpdate {
                                group_id: affected_gid.clone(),
                                new_pins,
                                ts,
                                event: unsigned,
                            });
                        }
                    }
                    updates
                };

                let unsigned: Vec<Event> =
                    pending_updates.iter().map(|u| u.event.clone()).collect();
                let signed = sign_all(self.inner.signer.as_ref(), unsigned).await?;
                struct CommittedPinUpdate {
                    group_id: String,
                    new_pins: Vec<crate::types::PinTarget>,
                    ts: Timestamp,
                    signed_id: EventId,
                    signed_prefix: Option<[u8; 4]>,
                }
                let pin_updates: Vec<CommittedPinUpdate> = pending_updates
                    .into_iter()
                    .zip(&signed)
                    .map(|(update, signed_ev)| CommittedPinUpdate {
                        group_id: update.group_id,
                        new_pins: update.new_pins,
                        ts: update.ts,
                        signed_id: signed_ev.id,
                        signed_prefix: record_prefix.then(|| id_prefix(&signed_ev.id)),
                    })
                    .collect();
                let trigger_prefix = record_prefix.then(|| id_prefix(&event.id));
                let inner = Arc::clone(&self.inner);

                Ok(StoredEffects::new(WriteEffects {
                    emit: signed,
                    delete_ids,
                    mark_deleted,
                })
                .on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let emitted_ids: HashSet<EventId> =
                        committed.emitted.iter().map(|e| e.id).collect();
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    for (affected_gid, ids_for_group) in &affected_ids_by_group {
                        if let Some(group) = state.groups.get_mut(affected_gid) {
                            for id in ids_for_group {
                                group.invites.remove(id);
                            }
                            if let Some(prefix) = trigger_prefix
                                && affected_gid == &group_id
                            {
                                group.known_prefixes.insert(prefix);
                            }
                        }
                    }
                    for update in pin_updates {
                        if !emitted_ids.contains(&update.signed_id) {
                            continue;
                        }
                        if let Some(group) = state.groups.get_mut(&update.group_id) {
                            group.pins = update.new_pins;
                            group.last_emitted_at = update.ts;
                            if let Some(prefix) = update.signed_prefix {
                                group.known_prefixes.insert(prefix);
                            }
                        }
                    }
                }))
            }

            Nip29Action::CreateInvite {
                group_id,
                code,
                expires_at,
            } => {
                {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    if !state.groups.contains_key(&group_id) {
                        return Err("restricted: action not allowed".into());
                    }
                }
                let inner = Arc::clone(&self.inner);
                let invite_id = event.id;
                let trigger_prefix = record_prefix.then(|| id_prefix(&event.id));
                Ok(StoredEffects::default().on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    if let Some(group) = state.groups.get_mut(&group_id) {
                        group.invites.retain(|_, entry| entry.is_active_at(now));
                        group
                            .invites
                            .insert(invite_id, crate::state::InviteEntry { code, expires_at });
                        if let Some(prefix) = trigger_prefix {
                            group.known_prefixes.insert(prefix);
                        }
                    }
                }))
            }

            Nip29Action::UpdatePinList { group_id, pins } => {
                let (ts, unsigned) = {
                    let state = self.inner.state.read().expect("nip29 state lock poisoned");
                    let Some(group) = state.groups.get(&group_id) else {
                        return Err("restricted: action not allowed".into());
                    };
                    let ts = group.next_timestamp(now);
                    let ev = finalize_relay_event(
                        relay_pubkey,
                        KIND_GROUP_PINS,
                        ts,
                        build_39005_tags(&group_id, &pins),
                    )?;
                    (ts, vec![ev])
                };

                let signed = sign_all(self.inner.signer.as_ref(), unsigned).await?;
                let emitted_id = signed[0].id;
                let trigger_prefix = record_prefix.then(|| id_prefix(&event.id));
                let emitted_prefix = record_prefix.then(|| id_prefix(&emitted_id));
                let inner = Arc::clone(&self.inner);
                Ok(StoredEffects::new(WriteEffects {
                    emit: signed,
                    ..Default::default()
                })
                .on_commit(move |committed| {
                    if !committed.trigger_committed {
                        return;
                    }
                    let emitted_committed = committed.emitted.iter().any(|e| e.id == emitted_id);
                    let mut state = inner.state.write().expect("nip29 state lock poisoned");
                    if let Some(group) = state.groups.get_mut(&group_id) {
                        if let Some(prefix) = trigger_prefix {
                            group.known_prefixes.insert(prefix);
                        }
                        if emitted_committed {
                            group.pins = pins;
                            group.last_emitted_at = ts;
                            if let Some(prefix) = emitted_prefix {
                                group.known_prefixes.insert(prefix);
                            }
                        }
                    }
                }))
            }

            Nip29Action::JoinRequest { group_id, .. } => {
                let actor = event.pubkey;
                self.apply_membership_mutation(&group_id, event, now, true, |members| {
                    members.entry(actor).or_default();
                })
                .await
            }

            Nip29Action::LeaveRequest { group_id } => {
                let actor = event.pubkey;
                self.apply_membership_mutation(&group_id, event, now, false, |members| {
                    members.remove(&actor);
                })
                .await
            }
        }
    }

    async fn apply_membership_mutation(
        &self,
        group_id: &str,
        event: &Event,
        now: Timestamp,
        prune_invites: bool,
        mutate: impl FnOnce(&mut BTreeMap<PublicKey, Vec<String>>),
    ) -> Result<StoredEffects, String> {
        let relay_pubkey = self.inner.relay_pubkey;
        let record_prefix = self.inner.previous_tag_policy != PreviousTagPolicy::Ignore;
        let (new_members, ts, unsigned) = {
            let state = self.inner.state.read().expect("nip29 state lock poisoned");
            let Some(group) = state.groups.get(group_id) else {
                return Err("restricted: action not allowed".into());
            };
            let mut new_members = group.members.clone();
            mutate(&mut new_members);

            let old_admins = group.admin_roster();
            let new_admins = admin_roster(&new_members);
            let old_member_set = group.member_set();
            let new_member_set = member_set(&new_members);

            let ts = group.next_timestamp(now);
            let mut unsigned = Vec::new();
            if new_admins != old_admins {
                unsigned.push(finalize_relay_event(
                    relay_pubkey,
                    KIND_GROUP_ADMINS,
                    ts,
                    build_39001_tags(group_id, &new_members),
                )?);
            }
            if new_member_set != old_member_set {
                unsigned.push(finalize_relay_event(
                    relay_pubkey,
                    KIND_GROUP_MEMBERS,
                    ts,
                    build_39002_tags(group_id, &new_members),
                )?);
            }
            (new_members, ts, unsigned)
        };

        let signed = sign_all(self.inner.signer.as_ref(), unsigned).await?;
        let admins_ev_id = signed
            .iter()
            .find(|ev| ev.kind == KIND_GROUP_ADMINS)
            .map(|ev| ev.id);
        let members_ev_id = signed
            .iter()
            .find(|ev| ev.kind == KIND_GROUP_MEMBERS)
            .map(|ev| ev.id);
        let trigger_prefix = record_prefix.then(|| id_prefix(&event.id));
        let inner = Arc::clone(&self.inner);
        let gid = group_id.to_owned();
        Ok(StoredEffects::new(WriteEffects {
            emit: signed,
            ..Default::default()
        })
        .on_commit(move |committed| {
            if !committed.trigger_committed {
                return;
            }
            let emitted_ids: HashSet<EventId> = committed.emitted.iter().map(|e| e.id).collect();
            let admins_committed = admins_ev_id.is_some_and(|id| emitted_ids.contains(&id));
            let members_committed = members_ev_id.is_some_and(|id| emitted_ids.contains(&id));
            let admins_ok = admins_ev_id.is_none() || admins_committed;
            let members_ok = members_ev_id.is_none() || members_committed;
            let mut state = inner.state.write().expect("nip29 state lock poisoned");
            if let Some(group) = state.groups.get_mut(&gid) {
                if prune_invites {
                    group.invites.retain(|_, entry| entry.is_active_at(now));
                }
                match (admins_ok, members_ok) {
                    (true, true) => {
                        group.members = new_members;
                    }
                    (true, false) => {
                        for roles in group.members.values_mut() {
                            roles.clear();
                        }
                        for (pk, roles) in admin_roster(&new_members) {
                            group.members.insert(pk, roles);
                        }
                    }
                    (false, true) => {
                        let old_admins = group.admin_roster();
                        group.members =
                            new_members.into_keys().map(|pk| (pk, Vec::new())).collect();
                        for (pk, roles) in old_admins {
                            group.members.insert(pk, roles);
                        }
                    }
                    (false, false) => {}
                }
                if admins_committed || members_committed {
                    group.last_emitted_at = ts;
                }
                if let Some(prefix) = trigger_prefix {
                    group.known_prefixes.insert(prefix);
                }
                if admins_committed && let Some(id) = admins_ev_id {
                    group.known_prefixes.insert(id_prefix(&id));
                }
                if members_committed && let Some(id) = members_ev_id {
                    group.known_prefixes.insert(id_prefix(&id));
                }
            }
        }))
    }
}

const fn is_state_transition_retry_kind(kind: u16) -> bool {
    matches!(
        kind,
        KIND_GROUP_CREATE_GROUP
            | KIND_GROUP_DELETE_GROUP
            | KIND_GROUP_JOIN_REQUEST
            | KIND_GROUP_LEAVE_REQUEST
    )
}

fn shares_other_active_group(
    event: &Event,
    deleting_group_id: &str,
    other_active_groups: &HashSet<String>,
) -> bool {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "h")
        .filter_map(Tag::content)
        .any(|gid| gid != deleting_group_id && other_active_groups.contains(gid))
}

fn uniform_missing_group_reason(action: &Nip29Action) -> String {
    match action {
        Nip29Action::JoinRequest { .. } => "restricted: group join not allowed".into(),
        _ => "restricted: action not allowed".into(),
    }
}

fn is_authenticated_member(ctx: &ConnectionContext, group: &GroupState) -> bool {
    ctx.authenticated_pubkeys
        .iter()
        .any(|pk| group.members.contains_key(pk))
}

fn admin_roster(members: &BTreeMap<PublicKey, Vec<String>>) -> BTreeMap<PublicKey, Vec<String>> {
    members
        .iter()
        .filter(|(_, roles)| !roles.is_empty())
        .map(|(pk, roles)| (*pk, roles.clone()))
        .collect()
}

fn member_set(members: &BTreeMap<PublicKey, Vec<String>>) -> BTreeSet<PublicKey> {
    members.keys().copied().collect()
}

fn finalize_relay_event(
    relay_pubkey: PublicKey,
    kind: u16,
    created_at: Timestamp,
    tags: Vec<Tag>,
) -> Result<Event, String> {
    EventBuilder::new()
        .kind(kind)
        .created_at(created_at)
        .add_tags(tags)
        .finalize(relay_pubkey)
        .map_err(|err| format!("error: failed to build state event: {err}"))
}

async fn sign_all(signer: &dyn Signer, events: Vec<Event>) -> Result<Vec<Event>, String> {
    let mut signed = Vec::with_capacity(events.len());
    for mut ev in events {
        let sig = signer
            .signature(&ev)
            .await
            .map_err(|err| format!("error: failed to sign state event: {err}"))?;
        ev.sig = Some(sig);
        signed.push(ev);
    }
    Ok(signed)
}
