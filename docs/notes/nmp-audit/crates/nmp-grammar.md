[← Top](../README.md) | [← Storage & Reactivity](../domains/storage-and-reactivity.md)

# `nmp-grammar` vs `fava2`

**Verdict:** `fava2` splits `nmp-grammar`'s 3,191-LOC 6-domain catch-all (depended on by 18 of 24 NMP crates) into clean single-purpose crates (`fava-primitives`, `fava-event-builder`, `fava-event-model`, `fava-nip19`, `fava-nip51`, `fava-live`, `fava-scope`, `fava`). No immediate code PR from `nmp-grammar` alone; its valid learnings feed [Plan 007](../../../../specs/007-restore-router-hints/plan.md), [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md), and [Decisions §B](../decisions.md#b-spec--policy-decisions).

- [Premise Check](#premise-check)
- [Module Map](#module-map)
- [Verified Learnings & Owner Calls](#verified-learnings--owner-calls)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Premise Check

Tag-cell / JSON-span structural edit plans **never lived in `nmp-grammar`** ([Verification #24](../verification.md)):
1. Created as `nmp-document-edit` (`730c2027`, 1,737 LOC), renamed `nmp-event-edit`, and **deleted 3 days later** (`da0fd435`: zero external callers).
2. Whole-event CAS (`WritePayload::ReplaceableEdit`) was also deleted (`0f3bf5b9`).
3. `nmp-grammar` actually holds 6 bundled domains: filter-binding AST, opaque `[u8; 16]` replaceable materializer contracts, `Row`/deltas, NIP-10/22 tagging + `text!`, and decode-only NIP-19.

## Module Map

| `nmp-grammar` Module | Defines | `fava2` Counterpart(s) |
|---|---|---|
| `binding.rs`, `selector.rs`, `indexed_tag_name.rs` | Closed `Binding` / `Selector` AST | `fava-primitives` (`FilterSnapshot`, `SingleLetterTag`), `fava` (`Filter`, `Values<V>`, `LiveQuery<V>`), `fava-live` |
| `concrete.rs`, `demand.rs`, `descriptor.rs`, `live_query.rs` | `ConcreteFilter`, `DescriptorHash` (BLAKE3), `Demand`, `RelaySessionKey` | `fava-primitives`, `fava-scope`, `fava` (`SubscribeBuilder`, `SubscriptionSet`) |
| `replaceable_materializer.rs`, `write.rs` | `ReplaceableMaterializer`, `WriteIntent`, `WritePayload` | `fava-event-builder` (`EventBuilder`, `Draft`, `Publishable`, `Encrypted`), `fava-nip51` (rebasing deferred) |
| `row.rs` | `Row`, `sentinel_signature()`, `RowDelta` | `fava-primitives::Event` (`sig: Option<Signature>`), `fava-event-model::EventWithRelays`, `fava-observations::ObservationChange` |
| `tagging.rs`, `text.rs` | `RootScope`, `ThreadPosition`, `Modifiers`, `reply_to`, `text!` | `fava-event-builder` (`tag_event`, `tag_pubkey`, `reply`, `content!`) |
| `nip19.rs` | Decode-only `NostrEntity` over `nostr` crate | `fava-nip19` (owned bidirectional encode + decode for all 7 types) |

## Verified Learnings & Owner Calls

| Topic | Live `fava2` State & Nuance | Destination |
|---|---|---|
| **Relay hints in `fava-event-builder`** | `crates/fava-event-builder/src/lib.rs:170, 180, 190, 197, 460, 473, 629, 633, 719` hardcodes `""` / empty hints per agent assumption `docs/specs/event-builder.md:249-251` (A11), whereas user repeatedly asked for automatic relay hints (`wanted-capabilities.md:310`, `boundaries.md:364`, `1153/transcript^6911`). | [Decisions §B.5](../decisions.md#b-spec--policy-decisions) |
| **`content!` bare `PublicKey` (`nprofile` vs `npub`)** | `crates/fava-event-builder/src/lib.rs:167-173` emits empty `nprofile` (`event-builder.md:67-69` A15 + `content_mentions.feature`, 2026-10-27), while `fava-nip19::Nip19::encode_pubkey` (`nip19.md:78-83` A8, 2026-10-28) emits `npub` when relays are empty. **Trap ([Verification #23](../verification.md)):** do NOT blindly delegate `Target::Event` to `Nip19::encode_event`, which restricts `naddr` to `30000..=39999` and would break intentional `naddr` on replaceable kinds (`0`, `3`, `10000..=19999`). | [Decisions §B.5](../decisions.md#b-spec--policy-decisions) |
| **Monotonic `created_at` floor** | `EventBuilder::from(&event)` (`lib.rs:290-299`) drops `created_at`; same-second edits lose ~50% and positive clock skew loses 100%. User floated `best-known + 1` in `17539/transcript^12930`; `protocols.md:1009-1012` (A5) withdrew the `fava-follows`-only stamp. | [Decisions §B.4](../decisions.md#b-spec--policy-decisions) |
| **Relay hints / provenance across nested `LiveQuery`** | `fava-observations::mapped` (`mapped.rs:89`) passes `&Event` without relay provenance; restoring `fava-router-hints` covers cached targets, while uncached nested targets (`reposts.flat_map(event_ids)`) remain a post-Plan-`007` follow-up. | [Plan 007](../../../../specs/007-restore-router-hints/plan.md) / future |
| **Co-pinned addressable coordinate fan-out** | `Filter::coordinates` populates `#a` tags (referencing events); fetching addressable events for a live `LiveQuery<Coordinate>` currently uses `LiveQuery::subscriptions` (`SubscriptionSet<Coordinate>`). Optional future convenience helper if apps need single-`Subscription` fan-out. | Optional follow-up |

> **Rejected proposal ([Verification #1](../verification.md)):** Do **not** unilaterally rewrite `OK false "duplicate: ..."` into `Accepted` in `fava-relay` — held as an owner ruling in [Decisions §B.2](../decisions.md#b-spec--policy-decisions).  
> **If rebaseable edits are ever reopened:** Do not resurrect `nmp-event-edit` (1,700-LOC byte-span AST) or `ReplaceableMaterializer` startup registration (`1153/transcript^2965-3007`, `docs/specs/nip51.md:47-50`). Start with live in-process rebasing (`Fn(&Event) -> EventBuilder`) before considering across-restart durability.

## Rejected / Superseded

| Mechanism in `nmp-grammar` | Why Rejected in `fava2` |
|---|---|
| Closed `Binding`/`Selector`/`ConcreteFilter`/`DescriptorHash` AST | Replaced by `fava-live` + Rust closures (`flat_map`) + opaque UniFFI queries (`794/transcript^3407-3561`, `live-values.md:242-281, 447-451`). |
| Hard caps (`MAX_BRANCHES = 64`, `64 KiB` op cap), `SecretKeyRejected`, double `verify_id()` | Rejected (`boundaries.md:37-39, 449-459`, `EXPLICIT_REQUIREMENTS.md:368`). |
| `sentinel_signature()` & `UnsignedEvent`/`SignedEvent` split | Replaced by `Event.sig: Option<Signature>` (`publications.md:137-142`). |
| `Demand::authenticate_as` & `RelaySessionKey` | Auth stays out of observe/publish demand (`publications.md:284-287`, `boundaries.md:283-315`). |
| External `nostr` crate & `Kind` wrapper newtype | Owned `fava-primitives` + plain `u16` kinds (`EXPLICIT_REQUIREMENTS.md:9-15`, `event-builder.md:135-143`). |
| `WriteIntent`/`WritePayload`, `ReplaceableMaterializerSpec` registration, `CacheMode` toggle | Superseded by `EventBuilder`/`Draft`/`Publishable`, `fava-scope::Scope`, and `skip_cache` (`publications.md:289-294`, `boundaries.md:481`). |

## Where `fava2` Wins

- **All 12 `Filter` fields reactive:** `nmp-grammar` bound only `authors`, `ids`, and `tags`; `fava::Filter` binds all 12 fields to plain values, `Live<T>`, tuples, or `LiveQuery<V>`, with glitch-free `meet::gated()` diamonds.
- **Native `Event` + `Draft` + `fava-nip51`:** 4-line `EventWithRelays` replaces 343-line `Row`; `Draft` + `Encrypted` + 194-line `fava-nip51` unify public/private list editing across `fava-follows`, `fava-profile`, and `fava-simple-groups` with zero crypto coupling.
- **Complete bidirectional `fava-nip19`:** All 7 types (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay`), typed keys/IDs, no 1023-char Bech32 cap.
- **Cleaner NIP-10 malformed-tag handling:** `ThreadRoot::of` (`fava-event-builder/src/lib.rs:771-796`) filters invalid hex and excludes `"mention"` markers in positional fallback, fixing bugs in `nmp-grammar/src/tagging.rs:260-321`.
