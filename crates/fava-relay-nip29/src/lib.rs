//! Khatru/relay29-style NIP-29 relay-based group policy over `fava-relay-server`.
#![doc = include_str!("../README.md")]

use std::sync::{Arc, RwLock};

use fava_event_store::EventCache;
use fava_primitives::{PublicKey, Timestamp};
use fava_relay_server::WriteDecision;
use fava_signer::Signer;

pub mod codec;
pub mod kinds;
pub mod policy;
pub mod state;
pub mod types;

#[cfg(test)]
mod tests;

pub use kinds::{
    KIND_GROUP_ADMINS, KIND_GROUP_CREATE_GROUP, KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_EVENT,
    KIND_GROUP_DELETE_GROUP, KIND_GROUP_EDIT_METADATA, KIND_GROUP_JOIN_REQUEST,
    KIND_GROUP_LEAVE_REQUEST, KIND_GROUP_MEMBERS, KIND_GROUP_METADATA, KIND_GROUP_PARTICIPANTS,
    KIND_GROUP_PINS, KIND_GROUP_PUT_USER, KIND_GROUP_REMOVE_USER, KIND_GROUP_ROLES,
    KIND_GROUP_UPDATE_PIN_LIST, is_group_management_kind, is_group_state_kind,
    is_reserved_management_kind,
};
pub use types::{
    ActionAuthorizer, ActionContext, DefaultAuthorizer, GroupId, GroupMetadata, GroupSnapshot,
    InviteCode, Nip29Action, Nip29Error, PinTarget, PreviousTagPolicy, PutUserTarget,
    RoleDefinition,
};

use state::Nip29State;

pub(crate) struct Nip29RelayInner {
    pub(crate) store: Arc<dyn EventCache>,
    pub(crate) signer: Arc<dyn Signer>,
    pub(crate) relay_pubkey: PublicKey,
    pub(crate) default_roles: Vec<RoleDefinition>,
    pub(crate) creator_roles: Vec<String>,
    pub(crate) authorizer: Arc<dyn ActionAuthorizer>,
    pub(crate) previous_tag_policy: PreviousTagPolicy,
    pub(crate) delete_group_events_on_delete: bool,
    pub(crate) require_group_events: bool,
    pub(crate) state: RwLock<Nip29State>,
}

/// Stateful NIP-29 group relay policy implementing [`fava_relay_server::RelayPolicy`].
///
/// Cheaply `Clone` (`Arc`-backed): clones share the same live in-memory group registry.
/// Wire into `fava-relay-server` via [`fava_relay_server::RelayServerBuilder::policy`].
#[derive(Clone)]
pub struct Nip29Relay {
    pub(crate) inner: Arc<Nip29RelayInner>,
}

impl std::fmt::Debug for Nip29Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Nip29Relay")
            .field("relay_pubkey", &self.inner.relay_pubkey)
            .field("previous_tag_policy", &self.inner.previous_tag_policy)
            .field("require_group_events", &self.inner.require_group_events)
            .finish_non_exhaustive()
    }
}

/// Builder for configuring and reconstructing a [`Nip29Relay`].
pub struct Nip29RelayBuilder {
    store: Arc<dyn EventCache>,
    signer: Arc<dyn Signer>,
    default_roles: Vec<RoleDefinition>,
    creator_roles: Vec<String>,
    authorizer: Arc<dyn ActionAuthorizer>,
    previous_tag_policy: PreviousTagPolicy,
    delete_group_events_on_delete: bool,
    require_group_events: bool,
}

impl Nip29Relay {
    /// Starts building a [`Nip29Relay`] backed by `store` and signing state events with `signer`.
    pub fn builder(store: Arc<dyn EventCache>, signer: Arc<dyn Signer>) -> Nip29RelayBuilder {
        Nip29RelayBuilder {
            store,
            signer,
            default_roles: vec![
                RoleDefinition::new("admin", Some("Group administrator")),
                RoleDefinition::new("moderator", Some("Group moderator")),
            ],
            creator_roles: vec!["admin".to_owned()],
            authorizer: Arc::new(DefaultAuthorizer),
            previous_tag_policy: PreviousTagPolicy::Ignore,
            delete_group_events_on_delete: false,
            require_group_events: false,
        }
    }

    /// Public key of the relay's [`Signer`] used on emitted `39000`–`39005` events.
    pub fn relay_pubkey(&self) -> PublicKey {
        self.inner.relay_pubkey
    }

    /// Returns a read-only snapshot of `group_id` if the group currently exists.
    pub fn group(&self, group_id: &str) -> Option<GroupSnapshot> {
        let now = Timestamp::now();
        self.inner
            .state
            .read()
            .expect("nip29 state lock poisoned")
            .group_snapshot(group_id, now)
    }

    /// Returns read-only snapshots of all currently active groups.
    pub fn groups(&self) -> Vec<GroupSnapshot> {
        let now = Timestamp::now();
        self.inner
            .state
            .read()
            .expect("nip29 state lock poisoned")
            .groups
            .values()
            .map(|group| group.snapshot(now))
            .collect()
    }

    /// Returns `true` if `pubkey` is currently a member of `group_id`.
    pub fn is_member(&self, group_id: &str, pubkey: &PublicKey) -> bool {
        self.inner
            .state
            .read()
            .expect("nip29 state lock poisoned")
            .groups
            .get(group_id)
            .is_some_and(|group| group.members.contains_key(pubkey))
    }

    /// Returns the roles assigned to `pubkey` in `group_id`, or `None` if absent.
    pub fn member_roles(&self, group_id: &str, pubkey: &PublicKey) -> Option<Vec<String>> {
        self.inner
            .state
            .read()
            .expect("nip29 state lock poisoned")
            .groups
            .get(group_id)
            .and_then(|group| group.members.get(pubkey).cloned())
    }
}

impl Nip29RelayBuilder {
    /// Overrides the default role definitions advertised in `39003` on group creation.
    ///
    /// Defaults to `[RoleDefinition::new("admin", Some("Group administrator")), RoleDefinition::new("moderator", Some("Group moderator"))]`.
    #[must_use]
    pub fn default_roles(mut self, roles: impl IntoIterator<Item = RoleDefinition>) -> Self {
        self.default_roles = roles.into_iter().collect();
        self
    }

    /// Overrides the roles granted to the group creator on `9007` (`create-group`).
    ///
    /// Defaults to `["admin"]`.
    #[must_use]
    pub fn creator_roles(mut self, roles: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.creator_roles = roles.into_iter().map(Into::into).collect();
        self
    }

    /// Installs a custom [`ActionAuthorizer`]. Defaults to [`DefaultAuthorizer`].
    #[must_use]
    pub fn authorizer(mut self, authorizer: impl ActionAuthorizer) -> Self {
        self.authorizer = Arc::new(authorizer);
        self
    }

    /// Installs a closure predicate as the [`ActionAuthorizer`] (`false` rejects with
    /// `"restricted: action not allowed"`).
    #[must_use]
    pub fn allow_action<F>(mut self, predicate: F) -> Self
    where
        F: Fn(&ActionContext<'_>) -> bool + Send + Sync + 'static,
    {
        self.authorizer = Arc::new(move |ctx: &ActionContext<'_>| {
            if predicate(ctx) {
                WriteDecision::Accept
            } else {
                WriteDecision::Reject("restricted: action not allowed".into())
            }
        });
        self
    }

    /// Sets the `previous` tag verification policy (default: [`PreviousTagPolicy::Ignore`]).
    #[must_use]
    pub fn previous_tag_policy(mut self, policy: PreviousTagPolicy) -> Self {
        self.previous_tag_policy = policy;
        self
    }

    /// Controls whether `9008` (`delete-group`) also hard-deletes and tombstones all `#h` events
    /// for public/non-hidden groups (default: `false`; `private` and `hidden` groups always delete
    /// their `#h` events except the `9008` trigger itself).
    #[must_use]
    pub fn delete_group_events_on_delete(mut self, delete: bool) -> Self {
        self.delete_group_events_on_delete = delete;
        self
    }

    /// Controls whether events without an `h` tag and all NIP-09 kind `5` deletions are rejected
    /// unconditionally (default: `false`, permitting mixed-relay operation alongside non-`#h`
    /// events and non-group kind `5` deletions).
    #[must_use]
    pub fn require_group_events(mut self, require: bool) -> Self {
        self.require_group_events = require;
        self
    }

    /// Validates configuration and reconstructs active groups and non-expired `9009` invites from
    /// `store`.
    pub fn build(self) -> Result<Nip29Relay, Nip29Error> {
        let mut deduped_roles: Vec<RoleDefinition> = Vec::with_capacity(self.default_roles.len());
        for role in self.default_roles {
            if role.name.is_empty() {
                return Err(Nip29Error::InvalidConfig(
                    "default role name must not be empty".into(),
                ));
            }
            if !deduped_roles
                .iter()
                .any(|existing| existing.name == role.name)
            {
                deduped_roles.push(role);
            }
        }

        let mut deduped_creator_roles: Vec<String> = Vec::with_capacity(self.creator_roles.len());
        for role in self.creator_roles {
            if role.is_empty() {
                return Err(Nip29Error::InvalidConfig(
                    "creator role name must not be empty".into(),
                ));
            }
            if !deduped_roles.iter().any(|defined| defined.name == role) {
                return Err(Nip29Error::InvalidConfig(format!(
                    "creator role \"{role}\" is absent from default_roles"
                )));
            }
            if !deduped_creator_roles
                .iter()
                .any(|existing| existing == &role)
            {
                deduped_creator_roles.push(role);
            }
        }

        let relay_pubkey = self.signer.public_key();
        let state = Nip29State::load_from_store(
            self.store.as_ref(),
            relay_pubkey,
            &deduped_roles,
            self.previous_tag_policy,
        )?;

        Ok(Nip29Relay {
            inner: Arc::new(Nip29RelayInner {
                store: self.store,
                signer: self.signer,
                relay_pubkey,
                default_roles: deduped_roles,
                creator_roles: deduped_creator_roles,
                authorizer: self.authorizer,
                previous_tag_policy: self.previous_tag_policy,
                delete_group_events_on_delete: self.delete_group_events_on_delete,
                require_group_events: self.require_group_events,
                state: RwLock::new(state),
            }),
        })
    }
}
