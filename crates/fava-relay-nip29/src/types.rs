//! Domain types, configuration enums, action AST, and authorization traits for `fava-relay-nip29`.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::ops::Deref;
use std::str::FromStr;

use fava_event_store::CacheError;
use fava_primitives::{Coordinate, Event, EventId, ParseError, PublicKey, Tag, Timestamp};
use fava_relay_server::{ConnectionContext, WriteDecision};

use crate::kinds::{
    KIND_GROUP_CREATE_GROUP, KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_EVENT,
    KIND_GROUP_DELETE_GROUP, KIND_GROUP_EDIT_METADATA, KIND_GROUP_JOIN_REQUEST,
    KIND_GROUP_LEAVE_REQUEST, KIND_GROUP_PUT_USER, KIND_GROUP_REMOVE_USER,
    KIND_GROUP_UPDATE_PIN_LIST,
};

/// Errors produced when building or loading a [`crate::Nip29Relay`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nip29Error {
    /// Underlying `fava-event-store` query failure during startup reconstruction.
    Storage(CacheError),
    /// Invalid builder configuration (for example an empty role name or undeclared creator role).
    InvalidConfig(String),
}

impl fmt::Display for Nip29Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(err) => write!(f, "storage error: {err}"),
            Self::InvalidConfig(msg) => write!(f, "invalid configuration: {msg}"),
        }
    }
}

impl Error for Nip29Error {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(err) => Some(err),
            Self::InvalidConfig(_) => None,
        }
    }
}

impl From<CacheError> for Nip29Error {
    fn from(err: CacheError) -> Self {
        Self::Storage(err)
    }
}

/// Validated non-empty NIP-29 group identifier (`d` / `h` tag value).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(String);

impl GroupId {
    /// Wraps a non-empty group identifier.
    pub fn new(id: impl Into<String>) -> Result<Self, ParseError> {
        let id = id.into();
        if id.is_empty() {
            return Err(ParseError::new("NIP-29 group id must not be empty"));
        }
        Ok(Self(id))
    }

    /// Borrows the group identifier string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Unwraps the underlying string.
    pub fn into_string(self) -> String {
        self.0
    }
}

impl Deref for GroupId {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<str> for GroupId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for GroupId {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

/// Validated non-empty NIP-29 invite code (`code` tag value).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InviteCode(String);

impl InviteCode {
    /// Wraps a non-empty invite code.
    pub fn new(code: impl Into<String>) -> Result<Self, ParseError> {
        let code = code.into();
        if code.is_empty() {
            return Err(ParseError::new("NIP-29 invite code must not be empty"));
        }
        Ok(Self(code))
    }

    /// Borrows the invite code string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Unwraps the underlying string.
    pub fn into_string(self) -> String {
        self.0
    }
}

impl Deref for InviteCode {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<str> for InviteCode {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InviteCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for InviteCode {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

/// Role label and optional description advertised in kind `39003` events.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RoleDefinition {
    /// Non-empty role name (for example `"admin"` or `"moderator"`).
    pub name: String,
    /// Optional human-readable description of the role.
    pub description: Option<String>,
}

impl RoleDefinition {
    /// Constructs a [`RoleDefinition`].
    pub fn new(name: impl Into<String>, description: Option<impl Into<String>>) -> Self {
        Self {
            name: name.into(),
            description: description.map(Into::into),
        }
    }
}

/// Group metadata represented in kind `39000` and edited via kind `9002`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupMetadata {
    /// Display name of the group.
    pub name: Option<String>,
    /// Picture URL of the group.
    pub picture: Option<String>,
    /// Banner URL of the group.
    pub banner: Option<String>,
    /// Group description.
    pub about: Option<String>,
    /// Whether reads of `#h` events require NIP-42 authenticated group membership.
    pub private: bool,
    /// Whether writes of ordinary `#h` events require group membership.
    pub restricted: bool,
    /// Whether `39000`–`39005` state events and management `#h` events are hidden from non-members.
    pub hidden: bool,
    /// Whether `9021` join requests require an active `9009` invite code.
    pub closed: bool,
    /// Whether the group advertises LiveKit room support.
    pub livekit: bool,
    /// Optional allow-list of ordinary event kinds (`None` = all allowed, `Some([])` = none).
    pub supported_kinds: Option<Vec<u16>>,
    /// Optional parent group identifier.
    pub parent: Option<String>,
    /// Ordered child group identifiers.
    pub children: Vec<String>,
    /// Additional unrecognized tags preserved across `9002` edits and `39000` emissions.
    pub extra_tags: Vec<Tag>,
}

/// A pinned event or addressable coordinate in kind `9010` / `39005`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PinTarget {
    /// Regular/event pin (`["e", "<hex-id>"]`).
    Event(EventId),
    /// Addressable/replaceable pin (`["a", "<kind>:<pubkey>:<d>"]`).
    Coordinate(Coordinate),
}

/// Read-only point-in-time snapshot of a group's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSnapshot {
    /// Group identifier.
    pub id: String,
    /// Current group metadata (`39000`).
    pub metadata: GroupMetadata,
    /// Declared role definitions (`39003`).
    pub roles: Vec<RoleDefinition>,
    /// Member roster mapped to ordered role labels (`39001` + `39002`).
    pub members: BTreeMap<PublicKey, Vec<String>>,
    /// Ordered pin list (`39005`).
    pub pins: Vec<PinTarget>,
    /// Non-expired active invite codes (`9009`).
    pub active_invites: BTreeSet<String>,
}

impl GroupSnapshot {
    /// Returns `true` if `pubkey` is currently a member of the group.
    pub fn is_member(&self, pubkey: &PublicKey) -> bool {
        self.members.contains_key(pubkey)
    }

    /// Returns the ordered role labels assigned to `pubkey`, or `None` if not a member.
    pub fn member_roles(&self, pubkey: &PublicKey) -> Option<&[String]> {
        self.members.get(pubkey).map(Vec::as_slice)
    }
}

/// Policy controlling verification of NIP-29 `previous` event-prefix tags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviousTagPolicy {
    /// Ignore `previous` tags completely.
    #[default]
    Ignore,
    /// Permit absent `previous` tags; when present, require every prefix to match a known group event.
    VerifyKnown,
    /// Require at least one valid known `previous` prefix once a group has prior known events
    /// (exempting `CreateGroup` `9007`).
    Require,
}

/// Target member and role list inside a `9000` (`put-user`) action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutUserTarget {
    /// Member public key.
    pub pubkey: PublicKey,
    /// Deduplicated ordered role labels (empty for non-admin members).
    pub roles: Vec<String>,
}

/// Parsed NIP-29 group management action (`9000`–`9022`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nip29Action {
    /// Kind `9000`: add/update user(s) and their roles.
    PutUser {
        group_id: String,
        targets: Vec<PutUserTarget>,
    },
    /// Kind `9001`: remove user(s) from a group.
    RemoveUser {
        group_id: String,
        pubkeys: Vec<PublicKey>,
    },
    /// Kind `9002`: replace group metadata.
    EditMetadata {
        group_id: String,
        metadata: GroupMetadata,
    },
    /// Kind `9005`: delete event(s) from a group.
    DeleteEvent {
        group_id: String,
        event_ids: Vec<EventId>,
    },
    /// Kind `9007`: create a group.
    CreateGroup { group_id: String },
    /// Kind `9008`: delete a group.
    DeleteGroup { group_id: String },
    /// Kind `9009`: create an invite code.
    CreateInvite {
        group_id: String,
        code: String,
        expires_at: Option<Timestamp>,
    },
    /// Kind `9010`: replace the ordered pin list.
    UpdatePinList {
        group_id: String,
        pins: Vec<PinTarget>,
    },
    /// Kind `9021`: request to join a group.
    JoinRequest {
        group_id: String,
        code: Option<String>,
    },
    /// Kind `9022`: request to leave a group.
    LeaveRequest { group_id: String },
}

impl Nip29Action {
    /// Returns the targeted group identifier.
    pub fn group_id(&self) -> &str {
        match self {
            Self::PutUser { group_id, .. }
            | Self::RemoveUser { group_id, .. }
            | Self::EditMetadata { group_id, .. }
            | Self::DeleteEvent { group_id, .. }
            | Self::CreateGroup { group_id }
            | Self::DeleteGroup { group_id }
            | Self::CreateInvite { group_id, .. }
            | Self::UpdatePinList { group_id, .. }
            | Self::JoinRequest { group_id, .. }
            | Self::LeaveRequest { group_id } => group_id,
        }
    }

    /// Returns the NIP-29 management event kind number.
    pub fn kind(&self) -> u16 {
        match self {
            Self::PutUser { .. } => KIND_GROUP_PUT_USER,
            Self::RemoveUser { .. } => KIND_GROUP_REMOVE_USER,
            Self::EditMetadata { .. } => KIND_GROUP_EDIT_METADATA,
            Self::DeleteEvent { .. } => KIND_GROUP_DELETE_EVENT,
            Self::CreateGroup { .. } => KIND_GROUP_CREATE_GROUP,
            Self::DeleteGroup { .. } => KIND_GROUP_DELETE_GROUP,
            Self::CreateInvite { .. } => KIND_GROUP_CREATE_INVITE,
            Self::UpdatePinList { .. } => KIND_GROUP_UPDATE_PIN_LIST,
            Self::JoinRequest { .. } => KIND_GROUP_JOIN_REQUEST,
            Self::LeaveRequest { .. } => KIND_GROUP_LEAVE_REQUEST,
        }
    }
}

/// Zero-copy context passed to [`ActionAuthorizer::allow_action`].
pub struct ActionContext<'a> {
    /// Existing group snapshot, or `None` for `CreateGroup` or non-existent groups.
    pub group: Option<&'a GroupSnapshot>,
    /// Author public key of the triggering event.
    pub actor: PublicKey,
    /// Roles held by `actor` in `group` (`&[]` if non-member or group absent).
    pub actor_roles: &'a [String],
    /// Whether `actor` is currently a member of `group`.
    pub actor_is_member: bool,
    /// Parsed NIP-29 management action.
    pub action: &'a Nip29Action,
    /// Raw triggering Nostr event.
    pub event: &'a Event,
    /// Connection snapshot from `fava-relay-server`.
    pub connection: &'a ConnectionContext,
}

impl ActionContext<'_> {
    /// Returns `true` if `actor` holds `role` in the target group.
    pub fn has_role(&self, role: &str) -> bool {
        self.actor_roles.iter().any(|r| r == role)
    }

    /// Returns `true` if `actor` is a member of the target group.
    pub fn is_member(&self) -> bool {
        self.actor_is_member
    }
}

/// Authorizes NIP-29 management actions before state transitions occur.
pub trait ActionAuthorizer: Send + Sync + 'static {
    /// Decides whether `ctx.action` is permitted.
    fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision;
}

impl<F> ActionAuthorizer for F
where
    F: Fn(&ActionContext<'_>) -> WriteDecision + Send + Sync + 'static,
{
    fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision {
        (self)(ctx)
    }
}

/// Default NIP-29 permission policy (`admin` and `moderator` role hierarchy).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultAuthorizer;

impl ActionAuthorizer for DefaultAuthorizer {
    fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision {
        match ctx.action {
            Nip29Action::CreateGroup { .. } | Nip29Action::JoinRequest { .. } => {
                WriteDecision::Accept
            }
            Nip29Action::LeaveRequest { .. } => {
                if ctx.actor_is_member {
                    WriteDecision::Accept
                } else {
                    WriteDecision::Reject("restricted: not a member of group".into())
                }
            }
            Nip29Action::PutUser { .. }
            | Nip29Action::EditMetadata { .. }
            | Nip29Action::DeleteGroup { .. }
            | Nip29Action::CreateInvite { .. }
            | Nip29Action::UpdatePinList { .. } => {
                if ctx.has_role("admin") {
                    WriteDecision::Accept
                } else {
                    WriteDecision::Reject("restricted: insufficient group permissions".into())
                }
            }
            Nip29Action::DeleteEvent { .. } => {
                if ctx.has_role("admin") || ctx.has_role("moderator") {
                    WriteDecision::Accept
                } else {
                    WriteDecision::Reject("restricted: insufficient group permissions".into())
                }
            }
            Nip29Action::RemoveUser { pubkeys, .. } => {
                if ctx.has_role("admin") {
                    return WriteDecision::Accept;
                }
                if ctx.has_role("moderator") {
                    let targets_admin = ctx.group.is_some_and(|group| {
                        pubkeys.iter().any(|pk| {
                            group
                                .member_roles(pk)
                                .is_some_and(|roles| roles.iter().any(|r| r == "admin"))
                        })
                    });
                    if !targets_admin {
                        return WriteDecision::Accept;
                    }
                }
                WriteDecision::Reject("restricted: insufficient group permissions".into())
            }
        }
    }
}
