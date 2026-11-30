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
use fava_primitives::{Coordinate, EventId, ParseError, PublicKey, SingleLetterTag};

pub use manifest::{NappletConvention, NappletIcon, NappletIntent, NappletManifest};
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

/// A `fava` filter matching living NIP-5D napplet kinds (`15129` roots and `35129` named apps),
/// excluding `5129` pinned snapshots so browse catalogs stay focused on live apps.
pub fn napplets_filter() -> Filter {
    Filter::new().kinds([KIND_NAPPLET_ROOT, KIND_NAPPLET_NAMED])
}

/// A `fava` filter matching all three NIP-5D manifest kinds (`5129`, `15129`, and `35129`).
pub fn manifest_filter() -> Filter {
    Filter::new().kinds([KIND_NAPPLET_SNAPSHOT, KIND_NAPPLET_ROOT, KIND_NAPPLET_NAMED])
}

/// A `fava` filter matching `5129` snapshot manifests whose immediate parent (`a` tag) is in
/// `parents`.
pub fn snapshots_of_filter(parents: impl Values<Coordinate>) -> Filter {
    Filter::new()
        .kinds(KIND_NAPPLET_SNAPSHOT)
        .coordinates(parents)
}

/// A `fava` filter matching `5129` snapshot manifests whose root lineage (`A` tag) is in `roots`.
pub fn lineage_of_filter(roots: impl IntoIterator<Item = Coordinate>) -> Filter {
    let values: Vec<String> = roots
        .into_iter()
        .map(|coordinate| coordinate.to_string())
        .collect();
    Filter::new()
        .kinds(KIND_NAPPLET_SNAPSHOT)
        .custom_tags(SingleLetterTag::UPPERCASE_A, values)
}

/// NIP-5D tag filter extensions on [`Filter`]: `use fava_napplets::NappletFilterExt;`.
pub trait NappletFilterExt {
    /// Requires a `z` archetype tag with one of these values.
    fn archetypes(&self, archetypes: impl Values<String>) -> Filter;

    /// Requires an `i` intent convention tag with one of these values.
    fn intents(&self, conventions: impl Values<String>) -> Filter;

    /// Requires an `R` required-capability tag with one of these domains.
    fn required_capabilities(&self, domains: impl Values<String>) -> Filter;

    /// Requires an `O` optional-capability tag with one of these domains.
    fn optional_capabilities(&self, domains: impl Values<String>) -> Filter;
}

impl NappletFilterExt for Filter {
    fn archetypes(&self, archetypes: impl Values<String>) -> Filter {
        self.custom_tags(
            SingleLetterTag::from_char('z').expect("z is an ASCII letter"),
            archetypes,
        )
    }

    fn intents(&self, conventions: impl Values<String>) -> Filter {
        self.custom_tags(
            SingleLetterTag::from_char('i').expect("i is an ASCII letter"),
            conventions,
        )
    }

    fn required_capabilities(&self, domains: impl Values<String>) -> Filter {
        self.custom_tags(SingleLetterTag::UPPERCASE_R, domains)
    }

    fn optional_capabilities(&self, domains: impl Values<String>) -> Filter {
        self.custom_tags(
            SingleLetterTag::from_char('O').expect("O is an ASCII letter"),
            domains,
        )
    }
}

/// NIP-5D manifest queries on [`Fava`]: `use fava_napplets::FavaNapplets;`.
pub trait FavaNapplets {
    /// Live query resolving a single napplet manifest reference.
    ///
    /// Chain `.on_relays(hints)` (for example relay hints from a NIP-19 `nevent` or `naddr`) or
    /// `.only_on_relays(...)` as needed, then call `.start()`. Updates automatically on newer
    /// replaceable/addressable versions and retracts on NIP-09 deletion.
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>;

    /// Live query decoding all valid NIP-5D manifests matching an arbitrary `filter`.
    ///
    /// Compose with [`napplets_filter`], [`manifest_filter`], and [`NappletFilterExt`] setters
    /// (for example `fava.napplets(napplets_filter().authors(fava.follows(me)).archetypes("calendar"))`).
    fn napplets(&self, filter: Filter) -> LiveQuery<NappletManifest>;

    /// Live query resolving living NIP-5D manifests (`15129` and `35129`, excluding `5129`
    /// snapshots) published by `authors`.
    ///
    /// `authors` accepts anything `Filter::authors` takes: a key, a collection, a `Live` set, or
    /// another `LiveQuery` such as `fava.follows(fava.current_pubkey())`. Use
    /// `fava.napplets(manifest_filter().authors(authors))` to include `5129` snapshots as well.
    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>;

    /// Live query resolving `5129` pinned snapshots whose immediate parent (`a` tag) is `parent`.
    fn napplet_snapshots(&self, parent: Coordinate) -> LiveQuery<NappletManifest>;

    /// Live query resolving `5129` pinned snapshots whose root lineage (`A` tag) is `root`.
    fn napplet_lineage(&self, root: Coordinate) -> LiveQuery<NappletManifest>;
}

impl FavaNapplets for Fava {
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest> {
        self.napplets(reference.filter())
    }

    fn napplets(&self, filter: Filter) -> LiveQuery<NappletManifest> {
        self.subscribe(filter).flat_map(NappletManifest::from_event)
    }

    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest> {
        self.napplets(napplets_filter().authors(authors))
    }

    fn napplet_snapshots(&self, parent: Coordinate) -> LiveQuery<NappletManifest> {
        self.napplets(snapshots_of_filter(parent))
    }

    fn napplet_lineage(&self, root: Coordinate) -> LiveQuery<NappletManifest> {
        self.napplets(lineage_of_filter([root]))
    }
}
