use fava_primitives::{EventId, PublicKey};

use crate::{Nip19, decode};

/// One public Nostr reference in a text string, with its original spelling and half-open UTF-8 byte span.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct Nip27Reference {
    pub start: u64,
    pub end: u64,
    pub original: String,
    pub target: Nip27Target,
}

/// A NIP-19 pointer to a public key or event, including any authored hints.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum), ::uniffi::export(Eq))]
pub enum Nip27Target {
    Pubkey(PublicKey),
    Profile {
        public_key: PublicKey,
        relays: Vec<String>,
    },
    EventId(EventId),
    Event {
        id: EventId,
        relays: Vec<String>,
        author: Option<PublicKey>,
        kind: Option<u32>,
    },
    Coordinate {
        identifier: String,
        public_key: PublicKey,
        kind: u32,
        relays: Vec<String>,
    },
}

/// Finds NIP-27 `nostr:` references and standalone public NIP-19 pointers in source order.
/// Malformed text remains untouched. Interpretation of Markdown and URLs belongs to the caller.
pub fn nip27_references(content: &str) -> Vec<Nip27Reference> {
    let mut references = Vec::new();
    let mut start = 0;
    for (end, character) in content.char_indices().chain([(content.len(), ' ')]) {
        if reference_word(character) {
            continue;
        }
        if let Some(target) = reference_target(&content[start..end]) {
            let start = uri_start(content, start);
            references.push(Nip27Reference {
                start: start as u64,
                end: end as u64,
                original: content[start..end].to_owned(),
                target,
            });
        }
        start = end + character.len_utf8();
    }
    references
}

fn reference_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn uri_start(content: &str, body_start: usize) -> usize {
    const SCHEME: &str = "nostr:";
    if let Some(start) = body_start.checked_sub(SCHEME.len())
        && content
            .get(start..body_start)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(SCHEME))
        && !content[..start]
            .chars()
            .next_back()
            .is_some_and(reference_word)
    {
        return start;
    }
    body_start
}

fn reference_target(candidate: &str) -> Option<Nip27Target> {
    let (prefix, _) = candidate.split_once('1')?;
    if !["npub", "nprofile", "note", "nevent", "naddr"]
        .iter()
        .any(|supported| prefix.eq_ignore_ascii_case(supported))
    {
        return None;
    }
    let target = match decode(candidate).ok()? {
        Nip19::Npub(key) => Nip27Target::Pubkey(key),
        Nip19::Note(id) => Nip27Target::EventId(id),
        Nip19::Nprofile { public_key, relays } => Nip27Target::Profile { public_key, relays },
        Nip19::Nevent {
            id,
            relays,
            author,
            kind,
        } => Nip27Target::Event {
            id,
            relays,
            author,
            kind,
        },
        Nip19::Naddr {
            identifier,
            public_key,
            kind,
            relays,
        } => Nip27Target::Coordinate {
            identifier,
            public_key,
            kind,
            relays,
        },
        Nip19::Nsec(_) | Nip19::Nrelay(_) => return None,
    };
    Some(target)
}
