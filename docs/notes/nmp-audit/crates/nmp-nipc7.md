[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nipc7`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nipc7` (54 LOC = 4 executable lines; 0 workspace consumers; 0 tests) |
| **`fava2` counterpart** | `fava-event-builder` (`EventBuilder::new().kind(9)` + `content!`) + kind-blind `fava-simple-groups` |
| **Verdict** | **Reject / do not port.** Never requested by user (0 hits in 5,609 sessions); sole non-trivial function is spec-broken. |

---

## Side-by-Side

| Dimension | `nmp-nipc7` | `fava2` Today |
|---|---|---|
| **Code & consumers** | 3 items (`CHAT_KIND = 9`, `chat()`, `chat_reply()`), 4 executable lines (`src/lib.rs:26-53`); **0 consumers** in `nmp` (even `nmp-canary` uses raw `kind: u16`) | No crate; used directly in `examples/fava-groups/ios/Sources/GroupScreen.swift:18, 206-210` and `examples/fava-repl/showcase/simple-groups-chat/chat*.fava` |
| **Top-level message** | `nmp_nipc7::chat().content(...)` | `EventBuilder::new().kind(9).set_content(...)` / Swift `EventBuilder().kind(9).setContent(...)` |
| **NIP-C7 `q`-tag reply** | **Spec bug:** `chat_reply` emits `e` + `p` via `.tag(target)` (`lib.rs:40-53`), violating NIP-C7's rule that kind-9 replies use `q` | `EventBuilder::new().kind(9).set_content(content!("{}\n{}", &parent, text)?)` emits `nostr:nevent1...` + `["q", id, "", pubkey]` + `["p", pubkey]` (`fava-event-builder/src/lib.rs:187-205`) |
| **NIP-29 boundary** | Agent created `nmp-nipc7` (`17212/transcript^226`, `fd08c87a`) as a landing pad after user evicted kind 9 from `nmp-nip29` | `fava-simple-groups` is already 100% kind-blind (`lib.rs:178-223`, `reads.rs:21-28`) |

---

## Nuances to Know (None Justifies a Crate)

- **`EventBuilder::reply(&kind_9_event)` emits kind `1111` (NIP-22), not kind `9`:** Matches the user's two-way split (`1153/transcript^6944`, `48743/transcript^2329`). Because NIP-C7 chat views fetch kind 9 only, a kind-1111 comment will not show in a kind-9-only chat stream; use `content!` for flat NIP-C7 quotes, or if flat kind-9 replies are ever wanted via `EventBuilder::reply`, decide it inside `fava-event-builder` (not a new crate).
- **General `fava-event-builder` UniFFI note:** `crates/fava-event-builder/src/uniffi.rs:31-56` does not yet project `content!` or raw `tag(...)` to Swift (applies to all kinds, not kind 9 specifically).
- **Why rejected:** Violates `docs/specs/product.md:199-201` (no middle-manager micro-crates) and `docs/specs/boundaries.md:233-235` (NIP numbers do not define crate boundaries).
