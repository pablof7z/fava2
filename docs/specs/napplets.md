# fava-napplets

Read-only NIP-5D napplet manifest decoding and live resolution over `fava` for kinds `5129`
(pinned snapshots), `15129` (replaceable roots), and `35129` (addressable named applets).

## Requested

> I want to have support for napplets (Nip-5d) -- the first consumer would be opensidian

2026-11-30, current conversation (exact session identifier and UTC message time unavailable).

An agent presented three scope options (Option A: read-only NIP-5D manifest resolution; Option B:
full host-side consumption with Blossom loading and NAP capability brokering; Option C: defer);
the user chose Option A for now and noted that Blossom support is underway separately:

> option A, or now.

> the blossom work is being done right now btw; it will land in master when its done

2026-11-30, same conversation (exact session identifier and UTC message times unavailable).

Adjacent demands that apply:
- `fava2` serves every application, never a single consumer ([Product](product.md)).
- NIP document numbering does not define crate boundaries; protocol crates are drawn around
  concepts and `fava` knows no protocol ([Protocols](protocols.md), [Boundaries](boundaries.md)).
- A protocol crate decodes only its protocol, never duplicates ingest signature/ID/replacement/
  deletion checks, and errs on the side of validating less rather than over-validating
  ([Boundaries](boundaries.md)).
- Bech32 encodings (`nevent`, `naddr`, `npub`, `nprofile`) belong to `fava-nip19` at the
  user-facing edge; internal APIs use typed `fava-primitives` values ([Product](product.md)).

## Assumptions

- A1. **Concept-based crate name (`fava-napplets`, 2026-11-30, agent decision).** Named
  `fava-napplets` (`crates/fava-napplets`) rather than `fava-nip5d`, matching `fava-follows`,
  `fava-profile`, and `fava-simple-groups`. Rust-only in this initial slice; Swift/UniFFI bindings
  remain deferred.
- A2. **Pinned NIP-5D draft revision (2026-11-30, agent decision).** Pinned to
  `nostr-protocol/nips#2303` (`5D.md`) at commit `15b70445009c0eda10e71afea9426d4d21c77577`
  (updated `2026-11-30T09:12:11Z`). No legacy NIP-5A manifest fallback is included.
- A3. **Kind ownership (2026-11-30, agent decision).** `fava-napplets` owns and exports
  `KIND_NAPPLET_SNAPSHOT` (`5129`), `KIND_NAPPLET_ROOT` (`15129`), and `KIND_NAPPLET_NAMED`
  (`35129`). Neither `fava` nor `fava-primitives` names those kinds.
- A4. **Hard rejections vs. permissive decoding (2026-11-30, agent decision).**
  `NappletManifest::from_event(&Event) -> Result<NappletManifest, ParseError>` enforces only
  NIP-5D's structural and identity rules: event kind must be `5129`, `15129`, or `35129`; `x`
  must occur exactly once with a 64-character lowercase-hex SHA-256 and must not carry NIP-5A's
  `"aggregate"` third-element marker; kind `35129` must carry exactly one non-empty `d` tag, and
  kinds `5129` and `15129` must carry no `d` tag. Empty `content` is accepted as `description == ""`
  under `fava2`'s under-validation rule. Unknown tags are ignored during structured decoding and
  retained in `manifest.tags`.
- A5. **No hardcoded capability or archetype allowlists; origin-validated `server` hints (2026-11-30,
  agent decision).** Non-empty `R`, `O`, and `z` values are preserved in first-seen deduplicated
  order without an allowlist. Keeping unknown `R` values guarantees local compatibility checks
  (`missing_capabilities` / `is_supported_by` / `exposed_capabilities`) never silently drop a
  required capability. `server` tags are validated as clean `http`/`https` origins (no path beyond
  optional `/`, no query, no fragment, no credentials, no whitespace/control chars/backslashes),
  normalized without a trailing slash, and deduplicated in first-seen order so every entry plugs
  directly into `fava-blossom`'s `ServerUrl`; malformed `server` tags are ignored without rejecting
  the manifest.
- A6. **NIP-5D ignore rules and NAP-INTENT helpers (2026-11-30, agent decision).** Malformed,
  unsupported, or cardinality-violating optional tags (`icon`, `screenshot`, `preview`, `source`,
  `source-commit`, `source-archive`, `i`, and `a`/`A` lineage) are ignored without rejecting an
  otherwise valid manifest:
  - `icon`: single 3-element tag, 64-char lowercase hex, MIME in `image/png`, `image/jpeg`,
    `image/webp` (SVG rejected); `NappletIcon::extension()` maps to `"png"`, `"jpg"`, or `"webp"`.
  - `i` / NAP-INTENT: `NappletConvention` parses queryless, fragment-free
    `napplet:<archetype>/<action>` identities; `NappletManifest::eligible_intents()` filters `i`
    tags to conventions whose archetype is also declared in `z`; `supports_intent` and
    `is_intent_handler_for` apply the NAP-INTENT eligibility and `"intent"` capability rules.
  - `screenshot` / `preview`: NIP-92 `key value` encoding split at the first ASCII space; requires
    one lowercase-hex `x`; syntactically valid `m` must be PNG/JPEG/WebP for screenshots or
    `video/*` for previews (malformed or repeated optional fields are dropped while the entry
    survives); screenshot order is preserved; multiple `preview` tags ignore the preview;
    `duration` is decoded on previews only into `std::time::Duration` so `NappletManifest` derives
    `Ord` cleanly.
  - `source` / `source-commit` / `source-archive`: single tags matching NIP-5D's URL, scp-like,
    40/64-char lowercase-hex commit (ignored without a valid `source`), and HTTPS-only credential-
    and fragment-free archive rules.
  - `a` / `A` lineage: decoded on `5129` snapshots only, single tag each, parsed as a valid
    `15129` or `35129` `Coordinate` (tolerating an optional NIP-01 relay hint in `tag[2]`).
- A7. **Reuse `fava_primitives::ParseError` (2026-11-30, agent decision).** Avoids introducing a
  manifest-specific error type; `Result<NappletManifest, ParseError>` also implements
  `IntoIterator<Item = NappletManifest>`, plugging directly into `SubscribeBuilder::flat_map`.
- A8. **Live resolution and composable discovery via `fava::LiveQuery` (2026-11-30, agent
  decision).** `FavaNapplets` exposes `napplet(&reference)`, `napplets(filter)`,
  `napplets_by(authors)` (living apps `15129` + `35129`, excluding `5129` snapshots so browse
  catalogs stay uncluttered), `napplet_snapshots(parent)` (`5129` by `#a`), and
  `napplet_lineage(root)` (`5129` by `#A`) returning `LiveQuery<NappletManifest>` rather than
  immediately started `Live` values. Returning `LiveQuery` gives callers one door to chain
  `.on_relays(hints)` (needed for `5129` snapshots where `nevent` supplies relay hints),
  `.only_on_relays(...)`, `.use_relays(false)`, `.sorted(By::Newest)`, `.start()`, and inspect
  `ValueSubscription::requests()`. `NappletFilterExt` adds `.archetypes` (`#z`), `.intents` (`#i`),
  `.required_capabilities` (`#R`), and `.optional_capabilities` (`#O`) to `fava::Filter`, alongside
  `napplets_filter()`, `manifest_filter()`, `snapshots_of_filter(parents)`, and
  `lineage_of_filter(roots)` (`impl IntoIterator<Item = Coordinate>`, since `Filter::custom_tags`
  for uppercase `#A` takes `Values<String>`). Replacement (`15129`, `35129`), NIP-09 deletion
  retraction, signature verification, and teardown remain with `fava-events`, `fava-observations`,
  and `fava`.
- A9. **Scope boundaries (2026-11-30, Option A).** Blossom blob fetching and artifact SHA-256
  verification (owned by the separate Blossom work), host iframe/webview sandboxing and CSP, NAP
  capability brokering, manifest authoring/publishing, NIP-89 shell handler advertisements
  (`31990`/`31989`), NIP-5A (`nsites`), and `eskema/nostrapps` (`napps`) are outside `fava-napplets`.

## Design

`fava-napplets` depends only on `fava`, `fava-primitives`, and `url`. It owns NIP-5D manifest
kinds (`5129`, `15129`, `35129`), typed manifest references (`NappletRef`), pure event decoding
(`NappletManifest::from_event`), local required-capability checking, and `LiveQuery` helpers on
`Fava` via `FavaNapplets`.

```rust
pub const KIND_NAPPLET_SNAPSHOT: u16 = 5129;
pub const KIND_NAPPLET_ROOT: u16 = 15129;
pub const KIND_NAPPLET_NAMED: u16 = 35129;

pub enum NappletKind { Snapshot, Root, Named }
pub enum NappletRef {
    Snapshot(EventId),
    Root(PublicKey),
    Named { author: PublicKey, identifier: String },
}

pub struct NappletConvention { pub archetype: String, pub action: String }

pub trait NappletFilterExt {
    fn archetypes(&self, archetypes: impl Values<String>) -> Filter;
    fn intents(&self, conventions: impl Values<String>) -> Filter;
    fn required_capabilities(&self, domains: impl Values<String>) -> Filter;
    fn optional_capabilities(&self, domains: impl Values<String>) -> Filter;
}

pub trait FavaNapplets {
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>;
    fn napplets(&self, filter: Filter) -> LiveQuery<NappletManifest>;
    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>;
    fn napplet_snapshots(&self, parent: Coordinate) -> LiveQuery<NappletManifest>;
    fn napplet_lineage(&self, root: Coordinate) -> LiveQuery<NappletManifest>;
}
```

A shell decodes any Bech32 `nevent`/`naddr` at its user-input boundary with `fava-nip19`, builds a
typed `NappletRef`, resolves it through `fava.napplet(&reference).on_relays(hints).start()` (or
queries the local cache via `fava.query(reference.filter()).get()`), checks
`manifest.is_supported_by(shell_domains)`, and hands `manifest.artifact_hash` and
`manifest.servers` to its Blossom fetcher.
