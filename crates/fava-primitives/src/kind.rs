/// Kind 0: user metadata.
pub const KIND_METADATA: u16 = 0;
/// Kind 1: short text note.
pub const KIND_TEXT_NOTE: u16 = 1;
/// Kind 3: contact list.
pub const KIND_CONTACT_LIST: u16 = 3;
/// Kind 5: event deletion request.
pub const KIND_EVENT_DELETION: u16 = 5;
/// Kind 6: repost of a kind 1 text note (NIP-18).
pub const KIND_REPOST: u16 = 6;
/// Kind 16: generic repost of any non-kind-1 event (NIP-18).
pub const KIND_GENERIC_REPOST: u16 = 16;
/// Kind 1111: comment (NIP-22).
pub const KIND_COMMENT: u16 = 1111;
/// Kind 10002: relay list metadata.
pub const KIND_RELAY_LIST: u16 = 10002;
/// Kind 22242: client authentication (NIP-42).
pub const KIND_AUTH: u16 = 22242;

/// Whether a later event of this kind from the same author replaces an earlier one: kinds 0, 3 and
/// 10000 to 19999. Kind 41 is an ordinary kind.
pub const fn is_replaceable(kind: u16) -> bool {
    matches!(kind, 0 | 3 | 10_000..=19_999)
}

/// Whether relays keep events of this kind only for live subscribers: 20000 to 29999.
pub const fn is_ephemeral(kind: u16) -> bool {
    matches!(kind, 20_000..=29_999)
}

/// Whether events of this kind are replaced per author and `d` tag: 30000 to 39999.
pub const fn is_addressable(kind: u16) -> bool {
    matches!(kind, 30_000..=39_999)
}
