//! NIP-29 event kind constants and classification helpers.

/// Kind 9000: add or update a group user and their roles (`put-user`).
pub const KIND_GROUP_PUT_USER: u16 = 9000;
/// Kind 9001: remove a user from a group (`remove-user`).
pub const KIND_GROUP_REMOVE_USER: u16 = 9001;
/// Kind 9002: replace a group's metadata (`edit-metadata`).
pub const KIND_GROUP_EDIT_METADATA: u16 = 9002;
/// Kind 9005: delete an event within a group (`delete-event`).
pub const KIND_GROUP_DELETE_EVENT: u16 = 9005;
/// Kind 9007: create a new group (`create-group`).
pub const KIND_GROUP_CREATE_GROUP: u16 = 9007;
/// Kind 9008: delete an existing group (`delete-group`).
pub const KIND_GROUP_DELETE_GROUP: u16 = 9008;
/// Kind 9009: create a group invite code (`create-invite`).
pub const KIND_GROUP_CREATE_INVITE: u16 = 9009;
/// Kind 9010: replace a group's ordered pin list (`update-pin-list`).
pub const KIND_GROUP_UPDATE_PIN_LIST: u16 = 9010;
/// Kind 9021: request to join a group (`join-request`).
pub const KIND_GROUP_JOIN_REQUEST: u16 = 9021;
/// Kind 9022: request to leave a group (`leave-request`).
pub const KIND_GROUP_LEAVE_REQUEST: u16 = 9022;

/// Kind 39000: relay-authored addressable group metadata event.
pub const KIND_GROUP_METADATA: u16 = 39000;
/// Kind 39001: relay-authored addressable group admins event.
pub const KIND_GROUP_ADMINS: u16 = 39001;
/// Kind 39002: relay-authored addressable group members event.
pub const KIND_GROUP_MEMBERS: u16 = 39002;
/// Kind 39003: relay-authored addressable group role definitions event.
pub const KIND_GROUP_ROLES: u16 = 39003;
/// Kind 39004: relay-authored addressable group live AV participants event.
pub const KIND_GROUP_PARTICIPANTS: u16 = 39004;
/// Kind 39005: relay-authored addressable group pins event.
pub const KIND_GROUP_PINS: u16 = 39005;

/// Returns `true` when `kind` is one of the ten NIP-29 group management/moderation kinds
/// (`9000`–`9022`).
pub const fn is_group_management_kind(kind: u16) -> bool {
    matches!(
        kind,
        KIND_GROUP_PUT_USER
            | KIND_GROUP_REMOVE_USER
            | KIND_GROUP_EDIT_METADATA
            | KIND_GROUP_DELETE_EVENT
            | KIND_GROUP_CREATE_GROUP
            | KIND_GROUP_DELETE_GROUP
            | KIND_GROUP_CREATE_INVITE
            | KIND_GROUP_UPDATE_PIN_LIST
            | KIND_GROUP_JOIN_REQUEST
            | KIND_GROUP_LEAVE_REQUEST
    )
}

/// Returns `true` when `kind` falls within the reserved NIP-29 group management kind range
/// (`9000`–`9022`), including unimplemented kinds in that range.
pub const fn is_reserved_management_kind(kind: u16) -> bool {
    matches!(kind, 9000..=9022)
}

/// Returns `true` when `kind` is one of the relay-generated NIP-29 addressable state kinds
/// (`39000`–`39005`).
pub const fn is_group_state_kind(kind: u16) -> bool {
    matches!(
        kind,
        KIND_GROUP_METADATA
            | KIND_GROUP_ADMINS
            | KIND_GROUP_MEMBERS
            | KIND_GROUP_ROLES
            | KIND_GROUP_PARTICIPANTS
            | KIND_GROUP_PINS
    )
}
