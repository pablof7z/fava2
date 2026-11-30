//! NIP-5D read-only napplet manifest decoding and live resolution.
#![doc = include_str!("../README.md")]

mod manifest;
mod media;
mod source;

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;

use fava::{Fava, Filter, LiveQuery, Values};
use fava_primitives::{Coordinate, EventId, ParseError, PublicKey};

pub use manifest::{NappletIcon, NappletIntent, NappletManifest};
pub use media::{NappletDimensions, NappletMedia};
pub use source::NappletSourceArchive;

/// Regular pinned napplet snapshot manifest (NIP-5D, no `d` tag).
pub const KIND_NAPPLET_SNAPSHOT: u16 = 5129;
/// Replaceable author root napplet manifest (NIP-5D, no `d` tag).
pub const KIND_NAPPLET_ROOT: u16 = 15129;
/// Addressable publisher-scoped named napplet manifest (NIP-5D, requires `d` tag).
pub const KIND_NAPPLET_NAMED: u16 = 35129;

/// The kind of a NIP-5D napplet manifest event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NappletKind {
    /// Pinned snapshot (`5129`, regular event).
    Snapshot,
    /// Author's replaceable root napplet (`15129`).
    Root,
    /// Publisher-scoped named napplet (`35129`, addressable by `d` tag).
    Named,
}

impl NappletKind {
    /// The numeric Nostr event kind (`5129`, `15129`, or `35129`).
    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Snapshot => KIND_NAPPLET_SNAPSHOT,
            Self::Root => KIND_NAPPLET_ROOT,
            Self::Named => KIND_NAPPLET_NAMED,
        }
    }
}

impl TryFrom<u16> for NappletKind {
    type Error = ParseError;

    fn try_from(kind: u16) -> Result<Self, Self::Error> {
        match kind {
            KIND_NAPPLET_SNAPSHOT => Ok(Self::Snapshot),
            KIND_NAPPLET_ROOT => Ok(Self::Root),
            KIND_NAPPLET_NAMED => Ok(Self::Named),
            _ => Err(ParseError::new("event kind is not a NIP-5D manifest kind")),
        }
    }
}

/// A typed reference to one NIP-5D napplet manifest.
///
/// Uses `fava-primitives` types rather than Bech32 strings; decode NIP-19 `nevent`/`naddr` text
/// with `fava-nip19` at the user-input boundary and pass any relay hints via `LiveQuery::on_relays`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NappletRef {
    /// A pinned snapshot manifest (kind `5129`).
    Snapshot(EventId),
    /// An author's replaceable root manifest (kind `15129`).
    Root(PublicKey),
    /// A publisher-scoped named manifest (kind `35129` + non-empty `d` tag).
    Named {
        author: PublicKey,
        identifier: String,
    },
}

impl NappletRef {
    /// References a pinned snapshot manifest (kind `5129`).
    pub const fn snapshot(id: EventId) -> Self {
        Self::Snapshot(id)
    }

    /// References an author's replaceable root manifest (kind `15129`).
    pub const fn root(author: PublicKey) -> Self {
        Self::Root(author)
    }

    /// References a publisher-scoped named manifest (kind `35129`); rejects an empty `identifier`.
    pub fn named(author: PublicKey, identifier: impl Into<String>) -> Result<Self, ParseError> {
        let identifier = identifier.into();
        if identifier.is_empty() {
            return Err(ParseError::new("napplet identifier must not be empty"));
        }
        Ok(Self::Named { author, identifier })
    }

    /// The manifest kind this reference addresses.
    pub const fn kind(&self) -> NappletKind {
        match self {
            Self::Snapshot(_) => NappletKind::Snapshot,
            Self::Root(_) => NappletKind::Root,
            Self::Named { .. } => NappletKind::Named,
        }
    }

    /// A `fava` filter matching the manifest event for this reference.
    pub fn filter(&self) -> Filter {
        match self {
            Self::Snapshot(id) => Filter::new().kinds(KIND_NAPPLET_SNAPSHOT).ids(*id),
            Self::Root(author) => Filter::new().kinds(KIND_NAPPLET_ROOT).authors(*author),
            Self::Named { author, identifier } => Filter::new()
                .kinds(KIND_NAPPLET_NAMED)
                .authors(*author)
                .identifier(identifier.clone()),
        }
    }
}

impl TryFrom<Coordinate> for NappletRef {
    type Error = ParseError;

    fn try_from(coordinate: Coordinate) -> Result<Self, Self::Error> {
        match coordinate.kind {
            KIND_NAPPLET_ROOT => {
                if !coordinate.identifier.is_empty() {
                    return Err(ParseError::new(
                        "root napplet coordinate (15129) must have an empty identifier",
                    ));
                }
                Ok(Self::Root(coordinate.public_key))
            }
            KIND_NAPPLET_NAMED => Self::named(coordinate.public_key, coordinate.identifier),
            _ => Err(ParseError::new(
                "coordinate kind is not a replaceable or addressable NIP-5D manifest",
            )),
        }
    }
}

/// A `fava` filter matching all three NIP-5D manifest kinds (`5129`, `15129`, and `35129`).
pub fn manifest_filter() -> Filter {
    Filter::new().kinds([KIND_NAPPLET_SNAPSHOT, KIND_NAPPLET_ROOT, KIND_NAPPLET_NAMED])
}

/// NIP-5D manifest queries on [`Fava`]: `use fava_napplets::FavaNapplets;`.
pub trait FavaNapplets {
    /// Live query resolving a single napplet manifest reference.
    ///
    /// Chain `.on_relays(hints)` (for example relay hints from a NIP-19 `nevent` or `naddr`) or
    /// `.only_on_relays(...)` as needed, then call `.start()`. Updates automatically on newer
    /// replaceable/addressable versions and retracts on NIP-09 deletion.
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>;

    /// Live query resolving all valid NIP-5D manifests (`5129`, `15129`, `35129`) published by
    /// `authors`.
    ///
    /// `authors` accepts anything `Filter::authors` takes: a key, a collection, a `Live` set, or
    /// another `LiveQuery` such as `fava.follows(fava.current_pubkey())`.
    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>;
}

impl FavaNapplets for Fava {
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest> {
        self.subscribe(reference.filter())
            .flat_map(NappletManifest::from_event)
    }

    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest> {
        self.subscribe(manifest_filter().authors(authors))
            .flat_map(NappletManifest::from_event)
    }
}
