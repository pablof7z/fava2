use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use fava_primitives::{Coordinate, Event, EventId, ParseError, PublicKey, Tag, Timestamp};
use url::Url;

use crate::media::{NappletMedia, parse_presentation_media};
use crate::source::{NappletSourceArchive, parse_source_metadata};
use crate::{NappletKind, NappletRef};

/// A parsed NAP-INTENT convention identity (`napplet:<archetype>/<action>`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletConvention {
    /// Archetype name (for example `feed` or `calendar`).
    pub archetype: String,
    /// Action name (for example `open` or `edit`).
    pub action: String,
}

impl NappletConvention {
    /// Constructs a convention identity from non-empty `archetype` and `action` segments.
    pub fn new(
        archetype: impl Into<String>,
        action: impl Into<String>,
    ) -> Result<Self, ParseError> {
        let archetype = archetype.into();
        let action = action.into();
        if !is_convention_segment(&archetype) || !is_convention_segment(&action) {
            return Err(ParseError::new(
                "napplet convention archetype and action must be non-empty without '/', '?', '#', or whitespace",
            ));
        }
        Ok(Self { archetype, action })
    }

    /// Parses a queryless, fragment-free `napplet:<archetype>/<action>` convention identity.
    pub fn parse(identity: &str) -> Result<Self, ParseError> {
        if identity.contains('?')
            || identity.contains('#')
            || identity
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        {
            return Err(ParseError::new(
                "napplet convention must not contain query, fragment, whitespace, or control characters",
            ));
        }
        let rest = identity
            .strip_prefix("napplet:")
            .ok_or_else(|| ParseError::new("napplet convention must start with `napplet:`"))?;
        let (archetype, action) = rest.split_once('/').ok_or_else(|| {
            ParseError::new("napplet convention must have the form `napplet:<archetype>/<action>`")
        })?;
        Self::new(archetype, action)
    }

    /// Formats this convention as `napplet:<archetype>/<action>`.
    pub fn as_identity(&self) -> String {
        format!("napplet:{}/{}", self.archetype, self.action)
    }
}

impl fmt::Display for NappletConvention {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "napplet:{}/{}", self.archetype, self.action)
    }
}

impl FromStr for NappletConvention {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

fn is_convention_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.contains('/')
        && !segment.contains('?')
        && !segment.contains('#')
        && !segment
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
}

/// An accepted intent advertised by a manifest `i` tag (`["i", "<intent>", "<param>", ...]`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletIntent {
    /// Queryless convention identity (for example `napplet:feed/open`).
    pub identity: String,
    /// Advertised query parameter names.
    pub params: Vec<String>,
}

impl NappletIntent {
    /// Parses `self.identity` as a standard `napplet:<archetype>/<action>` convention, or returns
    /// `None` for non-standard or custom intent identities.
    pub fn convention(&self) -> Option<NappletConvention> {
        NappletConvention::parse(&self.identity).ok()
    }
}

/// A content-addressed icon declared by an `icon` tag (`["icon", "<sha256>", "<mime-type>"]`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletIcon {
    /// Lowercase-hex SHA-256 of the icon blob.
    pub sha256: String,
    /// Supported image MIME type (`image/png`, `image/jpeg`, or `image/webp`).
    pub mime_type: String,
}

impl NappletIcon {
    /// Conventional file extension (`"png"`, `"jpg"`, or `"webp"`) for this icon's MIME type.
    pub fn extension(&self) -> &'static str {
        match self.mime_type.to_ascii_lowercase().as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => "bin",
        }
    }
}

/// A decoded NIP-5D napplet manifest (kind `5129`, `15129`, or `35129`).
///
/// Decodes only NIP-5D protocol meaning; event IDs, signatures, replacement, and deletion are
/// owned by `fava-events`. Every original tag is retained in `tags` so unknown or future draft
/// tags are never lost.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletManifest {
    /// Manifest event ID.
    pub id: EventId,
    /// Manifest publisher public key.
    pub pubkey: PublicKey,
    /// Event creation timestamp.
    pub created_at: Timestamp,
    /// Manifest kind (`Snapshot`, `Root`, or `Named`).
    pub kind: NappletKind,
    /// The `d` identifier for a named manifest (`35129`); `None` for snapshots and roots.
    pub identifier: Option<String>,
    /// Lowercase-hex SHA-256 of the `/index.html` artifact (`x` tag).
    pub artifact_hash: String,
    /// Optional short display label (`title` tag).
    pub title: Option<String>,
    /// Plain-text description from `event.content` (clients treat as plain text, not HTML/Markdown).
    pub description: String,
    /// Required NAP capability domains (`R` tags), deduplicated in tag order.
    pub required_capabilities: Vec<String>,
    /// Optional NAP capability domains (`O` tags), deduplicated in tag order.
    pub optional_capabilities: Vec<String>,
    /// Advertised archetypes (`z` tags), deduplicated in tag order.
    pub archetypes: Vec<String>,
    /// Advertised intents (`i` tags), in tag order.
    pub intents: Vec<NappletIntent>,
    /// Blossom server origin hints (`server` tags), deduplicated in tag order.
    pub servers: Vec<String>,
    /// Optional content-addressed icon (`icon` tag).
    pub icon: Option<NappletIcon>,
    /// Usable screenshots (`screenshot` tags), in tag order.
    pub screenshots: Vec<NappletMedia>,
    /// Single usable preview video (`preview` tag), or `None` when absent, malformed, or repeated.
    pub preview: Option<NappletMedia>,
    /// Optional source repository or archive location (`source` tag).
    pub source: Option<String>,
    /// Optional pinned Git commit ID (`source-commit` tag), present only with a valid `source`.
    pub source_commit: Option<String>,
    /// Optional independently downloadable source archive (`source-archive` tag).
    pub source_archive: Option<NappletSourceArchive>,
    /// Optional immediate parent napplet address (`a` tag, `5129` snapshots only).
    pub parent: Option<Coordinate>,
    /// Optional root napplet address (`A` tag, `5129` snapshots only).
    pub root: Option<Coordinate>,
    /// Every original event tag in order, including unknown tags.
    pub tags: Vec<Tag>,
}

impl NappletManifest {
    /// Decodes a NIP-5D manifest from `event`.
    ///
    /// Rejects events whose kind is not `5129`, `15129`, or `35129`, that do not carry exactly one
    /// valid 64-character lowercase-hex `x` tag, or that break the kind's `d` tag rule. Optional
    /// fields follow NIP-5D's ignore rules so malformed optional metadata never prevents decoding.
    pub fn from_event(event: &Event) -> Result<Self, ParseError> {
        let kind = NappletKind::try_from(event.kind)?;
        let tags = event.tags.as_slice();

        let artifact_hash = parse_artifact_hash(tags)?;
        let identifier = parse_identifier(kind, tags)?;

        let title = tags
            .iter()
            .filter(|tag| tag.kind() == "title")
            .find_map(|tag| tag.content().filter(|value| !value.is_empty()))
            .map(str::to_owned);

        let required_capabilities = unique_tag_values(tags, "R");
        let optional_capabilities = unique_tag_values(tags, "O");
        let archetypes = unique_tag_values(tags, "z");
        let intents = parse_intents(tags);
        let servers = parse_servers(tags);
        let icon = parse_icon(tags);
        let (screenshots, preview) = parse_presentation_media(tags);
        let source_meta = parse_source_metadata(tags);
        let (parent, root) = if kind == NappletKind::Snapshot {
            (parse_lineage(tags, "a"), parse_lineage(tags, "A"))
        } else {
            (None, None)
        };

        Ok(Self {
            id: event.id,
            pubkey: event.pubkey,
            created_at: event.created_at,
            kind,
            identifier,
            artifact_hash,
            title,
            description: event.content.clone(),
            required_capabilities,
            optional_capabilities,
            archetypes,
            intents,
            servers,
            icon,
            screenshots,
            preview,
            source: source_meta.source,
            source_commit: source_meta.source_commit,
            source_archive: source_meta.source_archive,
            parent,
            root,
            tags: event.tags.iter().cloned().collect(),
        })
    }

    /// The `d` tag value for NIP-5D's `(dTag, artifactHash)` identity tuple: empty string for
    /// snapshots (`5129`) and roots (`15129`), and the non-empty identifier for named manifests.
    pub fn d_tag(&self) -> &str {
        self.identifier.as_deref().unwrap_or("")
    }

    /// The typed reference addressing this manifest.
    pub fn reference(&self) -> NappletRef {
        match self.kind {
            NappletKind::Snapshot => NappletRef::Snapshot(self.id),
            NappletKind::Root => NappletRef::Root(self.pubkey),
            NappletKind::Named => NappletRef::Named {
                author: self.pubkey,
                identifier: self.identifier.clone().unwrap_or_default(),
            },
        }
    }

    /// The replaceable or addressable coordinate for a root (`15129`) or named (`35129`) manifest,
    /// or `None` for a snapshot (`5129`).
    pub fn coordinate(&self) -> Option<Coordinate> {
        match self.kind {
            NappletKind::Snapshot => None,
            NappletKind::Root => Some(Coordinate::new(self.kind.as_u16(), self.pubkey)),
            NappletKind::Named => Some(
                Coordinate::new(self.kind.as_u16(), self.pubkey)
                    .identifier(self.d_tag().to_owned()),
            ),
        }
    }

    /// The display label for this manifest: `title`, else `identifier` (`d` tag), else `None`.
    pub fn display_title(&self) -> Option<&str> {
        self.title.as_deref().or(self.identifier.as_deref())
    }

    /// Advertised intents (`i` tags) whose parsed `napplet:<archetype>/<action>` convention
    /// references an archetype declared in `self.archetypes` (`z` tags), in tag order.
    pub fn eligible_intents(&self) -> Vec<&NappletIntent> {
        let archetypes: BTreeSet<&str> = self.archetypes.iter().map(String::as_str).collect();
        self.intents
            .iter()
            .filter(|intent| {
                intent
                    .convention()
                    .is_some_and(|convention| archetypes.contains(convention.archetype.as_str()))
            })
            .collect()
    }

    /// Whether this manifest advertises an eligible intent matching `identity`.
    pub fn supports_intent(&self, identity: &str) -> bool {
        self.eligible_intents()
            .iter()
            .any(|intent| intent.identity == identity)
    }

    /// Declared required capabilities (`R`) that are absent from `available`, in manifest order.
    /// Optional capabilities (`O`) are never reported as missing.
    pub fn missing_capabilities<S: AsRef<str>>(
        &self,
        available: impl IntoIterator<Item = S>,
    ) -> Vec<&str> {
        let available: BTreeSet<String> = available
            .into_iter()
            .map(|domain| domain.as_ref().to_owned())
            .collect();
        self.required_capabilities
            .iter()
            .filter(|required| !available.contains(required.as_str()))
            .map(String::as_str)
            .collect()
    }

    /// Whether every required capability (`R`) declared by this manifest is present in `available`.
    pub fn is_supported_by<S: AsRef<str>>(&self, available: impl IntoIterator<Item = S>) -> bool {
        self.missing_capabilities(available).is_empty()
    }

    /// Capabilities from `(R ∪ O) ∩ available`, deduplicated in declaration order (`R` then `O`).
    pub fn exposed_capabilities<S: AsRef<str>>(
        &self,
        available: impl IntoIterator<Item = S>,
    ) -> Vec<&str> {
        let available: BTreeSet<String> = available
            .into_iter()
            .map(|domain| domain.as_ref().to_owned())
            .collect();
        let mut seen = BTreeSet::new();
        self.required_capabilities
            .iter()
            .chain(&self.optional_capabilities)
            .map(String::as_str)
            .filter(|domain| available.contains(*domain) && seen.insert(*domain))
            .collect()
    }

    /// Whether this manifest can act as a NAP-INTENT handler on a shell providing `available`:
    /// every required capability (`R`) is available, `"intent"` is declared in `R` or `O` and
    /// provided by the shell, and at least one intent is eligible under `self.archetypes`.
    pub fn is_intent_handler_for<S: AsRef<str>>(
        &self,
        available: impl IntoIterator<Item = S>,
    ) -> bool {
        let available: BTreeSet<String> = available
            .into_iter()
            .map(|domain| domain.as_ref().to_owned())
            .collect();
        let supported = self
            .required_capabilities
            .iter()
            .all(|required| available.contains(required.as_str()));
        let declares_intent = self
            .required_capabilities
            .iter()
            .chain(&self.optional_capabilities)
            .any(|domain| domain == "intent");
        supported
            && declares_intent
            && available.contains("intent")
            && !self.eligible_intents().is_empty()
    }
}

fn parse_artifact_hash(tags: &[Tag]) -> Result<String, ParseError> {
    let mut x_tags = tags.iter().filter(|tag| tag.kind() == "x");
    let first = x_tags
        .next()
        .ok_or_else(|| ParseError::new("napplet manifest must carry exactly one x tag"))?;
    if x_tags.next().is_some() {
        return Err(ParseError::new(
            "napplet manifest must carry exactly one x tag",
        ));
    }
    if first
        .as_slice()
        .get(2)
        .is_some_and(|marker| marker.eq_ignore_ascii_case("aggregate"))
    {
        return Err(ParseError::new(
            "napplet manifest x tag must not carry NIP-5A aggregate marker",
        ));
    }
    let hash = first
        .content()
        .filter(|value| is_lowercase_sha256(value))
        .ok_or_else(|| ParseError::new("napplet manifest x tag must be 64 lowercase hex digits"))?;
    Ok(hash.to_owned())
}

fn parse_identifier(kind: NappletKind, tags: &[Tag]) -> Result<Option<String>, ParseError> {
    let mut d_tags = tags.iter().filter(|tag| tag.kind() == "d");
    match kind {
        NappletKind::Named => {
            let first = d_tags.next().ok_or_else(|| {
                ParseError::new("named napplet manifest (35129) must carry exactly one d tag")
            })?;
            if d_tags.next().is_some() {
                return Err(ParseError::new(
                    "named napplet manifest (35129) must carry exactly one d tag",
                ));
            }
            let identifier = first
                .content()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    ParseError::new("named napplet manifest (35129) d tag must not be empty")
                })?;
            Ok(Some(identifier.to_owned()))
        }
        NappletKind::Snapshot | NappletKind::Root => {
            if d_tags.next().is_some() {
                return Err(ParseError::new(
                    "d tag is only allowed on named napplet manifests (35129)",
                ));
            }
            Ok(None)
        }
    }
}

fn unique_tag_values(tags: &[Tag], name: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut values = Vec::new();
    for tag in tags.iter().filter(|tag| tag.kind() == name) {
        if let Some(value) = tag.content().filter(|value| !value.is_empty())
            && seen.insert(value)
        {
            values.push(value.to_owned());
        }
    }
    values
}

/// Parses `server` tags as clean `http`/`https` origins (no path beyond optional `/`, no query,
/// no fragment, no credentials, no whitespace/control chars/backslashes), normalized without a
/// trailing slash and deduplicated in first-seen order. Malformed tags are ignored.
fn parse_servers(tags: &[Tag]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut servers = Vec::new();
    for tag in tags.iter().filter(|tag| tag.kind() == "server") {
        if let Some(origin) = tag.content().and_then(normalize_server_origin)
            && seen.insert(origin.clone())
        {
            servers.push(origin);
        }
    }
    servers
}

fn normalize_server_origin(value: &str) -> Option<String> {
    if value.is_empty()
        || value.contains('\\')
        || value.contains(":///")
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return None;
    }
    let mut separators = value.matches("://");
    separators.next()?;
    if separators.next().is_some() {
        return None;
    }
    let (_, after_scheme) = value.split_once("://")?;
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || !matches!(&after_scheme[authority.len()..], "" | "/")
    {
        return None;
    }
    let parsed = Url::parse(value).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
    {
        return None;
    }
    Some(parsed.as_str().trim_end_matches('/').to_owned())
}

fn parse_intents(tags: &[Tag]) -> Vec<NappletIntent> {
    let mut intents = Vec::new();
    for tag in tags.iter().filter(|tag| tag.kind() == "i") {
        let Some(identity) = tag.content() else {
            continue;
        };
        if identity.is_empty()
            || identity.contains('?')
            || identity.bytes().any(|byte| byte.is_ascii_whitespace())
        {
            continue;
        }
        let params_slice = &tag.as_slice()[2..];
        if params_slice
            .iter()
            .any(|param| param.is_empty() || param.bytes().any(|byte| byte.is_ascii_whitespace()))
        {
            continue;
        }
        intents.push(NappletIntent {
            identity: identity.to_owned(),
            params: params_slice.to_vec(),
        });
    }
    intents
}

fn parse_icon(tags: &[Tag]) -> Option<NappletIcon> {
    let mut icons = tags.iter().filter(|tag| tag.kind() == "icon");
    let icon = icons.next()?;
    if icons.next().is_some() || icon.len() != 3 {
        return None;
    }
    let sha256 = &icon[1];
    let mime_type = &icon[2];
    if !is_lowercase_sha256(sha256)
        || !matches!(
            mime_type.to_ascii_lowercase().as_str(),
            "image/png" | "image/jpeg" | "image/webp"
        )
    {
        return None;
    }
    Some(NappletIcon {
        sha256: sha256.clone(),
        mime_type: mime_type.clone(),
    })
}

fn parse_lineage(tags: &[Tag], name: &str) -> Option<Coordinate> {
    let mut matches = tags.iter().filter(|tag| tag.kind() == name);
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let coordinate: Coordinate = first.content()?.parse().ok()?;
    NappletRef::try_from(coordinate.clone()).ok()?;
    Some(coordinate)
}

pub(crate) fn is_lowercase_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn is_lowercase_sha256(value: &str) -> bool {
    is_lowercase_hex(value, 64)
}

pub(crate) fn is_mime_type(value: &str) -> bool {
    let Some((kind, subtype)) = value.split_once('/') else {
        return false;
    };
    is_mime_part(kind) && is_mime_part(subtype)
}

fn is_mime_part(part: &str) -> bool {
    let bytes = part.as_bytes();
    let Some((&first, rest)) = bytes.split_first() else {
        return false;
    };
    first.is_ascii_alphanumeric() && rest.iter().all(|&byte| is_mime_char(byte))
}

fn is_mime_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-'
        )
}
