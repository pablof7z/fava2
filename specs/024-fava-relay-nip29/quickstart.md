# Quickstart & Validation Guide: NIP-29 Relay Support (`fava-relay-nip29`)

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)

Runnable validation scenarios proving `fava-relay-server`'s `WriteEffects` / serialized `on_write` hook and `fava-relay-nip29`'s full NIP-29 enforcement and client interoperability. See [contracts/relay-server-hook.md](contracts/relay-server-hook.md), [contracts/fava-relay-nip29.md](contracts/fava-relay-nip29.md), and [data-model.md](data-model.md).

---

## Prerequisites

- Rust toolchain pinned by `rust-toolchain.toml` (`1.99.1`, edition `2024`)
- Bazel (`tools/bazelw`) for workspace builds and BDD/integration tests
- Implemented `024-fava-relay-nip29` changes on the feature worktree

---

## Validation Scenario 1 — `fava-relay-server` Write Hook & Existing Conformance (`FR-001`–`FR-004`, `SC-001`)

Verify serialized `on_write` under `admission.lock()`, `WriteEffects` (`emit`, `delete_ids`, `mark_deleted`), `RelayPolicy::supported_nips`, and zero regression on existing NIP-01/NIP-11/NIP-42/policy/resource-safety suites:

```bash
cargo test -p fava-relay-server
cargo test -p fava-relay-server --test bdd
```

**Expected outcomes**:
- Policies returning `Ok(effects)` from `on_stored` commit the trigger event, apply `delete_ids` / `mark_deleted`, and persist + broadcast `emit` events without going back through `on_write`; policies returning `Err(msg)` abort commit and broadcast and reply `OK false msg`; `supported_nips` merges into NIP-11 regardless of builder call order.
- Concurrent stored writes serialize through `on_write` + `prepare_stored_event` + `on_stored` + commit + `broadcast`, while ephemeral events never touch `admission` or `on_stored`.
- Zero NIP-29 symbols or client/signer dependencies exist in `crates/fava-relay-server/`.

---

## Validation Scenario 2 — `fava-relay-nip29` Lifecycle, Access Flags, Roles & Concurrency (`FR-005`–`FR-010`, `SC-002`, `SC-004`)

Verify all ten management kinds (`9000`–`9022`), emitted state events (`39000`–`39003`, `39005`), distinct flags (`private`, `restricted`, `hidden`, `closed`), `supported_kinds`, `PreviousTagPolicy`, monotonic same-second timestamps, delete + recreate, concurrent `9007`/`9000`/`9001` serialization, custom authorizers, and startup recovery:

```bash
cargo test -p fava-relay-nip29
cargo test -p fava-relay-nip29 --test bdd
```

**Expected outcomes**:
- Concurrent `9007` create-group calls for the same group ID admit exactly one winner and reject the loser; concurrent `9001` removal + `9002`/`9000` never race.
- Client-authored `39000`–`39005` and NIP-09 kind `5` submissions fail with `OK false "restricted: ..."`.
- Same-second mutations emit strictly increasing `created_at` on `39000`–`39005`.
- `private`, `restricted`, `hidden`, and `closed` operate independently with zero existence oracles (`private && !hidden` fast-fails unambiguous `#h` `REQ`s and hides `#h` reads; `hidden` never fast-fails `on_req`, omits `39000`–`39005` and management `#h` events silently in `can_read_event`, and returns uniform `"restricted: ..."` on unauthorized writes; `restricted` gates non-member writes; `closed` requires valid `9009` invite `code` on `9021`).
- Rebuilding `Nip29Relay` against the persisted `store` (including `fava-event-store-sqlite` in a `tempfile` directory) restores active groups, metadata, roles, members, pins, monotonic watermarks, and non-expired invites.

> **Note on `hidden` groups and NIP-42 `AUTH`**: Because `hidden` groups never emit `CLOSED "auth-required: ..."` on `REQ` (to avoid leaking group existence), clients that read `hidden` groups (such as `tts29` if a group is configured `hidden`) **must use proactive NIP-42 authentication** on connect rather than waiting for a reactive `auth-required:` challenge.

---

## Validation Scenario 3 — `fava-simple-groups` & `tts29` Loopback Interop (`SC-003`)

Exercise a running `Nip29Relay` over loopback TCP/WebSocket using `fava` + `fava-simple-groups` + `WebSocketTransport`:

```bash
cargo test -p fava-relay-nip29 --test bdd -- --name "client_interop|tts29|simple-groups"
```

**Expected outcomes**:
- Client sends `9007` (`group.create_group()`), receives `OK true`, then immediately (same second) sends `9000` (`group.put_user(owner, ["admin"])`) and `9000` (`group.put_user(member, std::iter::empty::<String>())`).
- Client observes `group.metadata(&fava)`, `group.admins(&fava)`, and `group.members(&fava)` via `LatestQuery` and receives relay-signed `39000`–`39002` with `relay_pubkey == nip29.relay_pubkey()`.
- Member publishes kind `9` via `group.publish(&fava, EventBuilder::new().kind(9).set_content("hello"))`; outsider fails in `restricted` groups; `group.content_subscribe` receives live kind `9` messages.

---

## Validation Scenario 4 — Dependency Hygiene & Full Workspace Verification (`SC-001`, `SC-004`)

Confirm zero client crates in `crates/fava-relay-nip29/Cargo.toml` `[dependencies]` and pass workspace Cargo + Bazel test suites:

```bash
tools/bazelw test //crates/fava-relay-server/... //crates/fava-relay-nip29/... //crates/fava-simple-groups/...
tools/bazelw test //crates/...
tools/bazelw build --//:uniffi //crates/...
```

**Expected outcomes**:
- `crates/fava-relay-nip29/Cargo.toml` `[dependencies]` contains only `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer`, `async-trait`, and `tokio` (no `thiserror`, zero `Cargo.lock` changes).
- All workspace unit tests, doc tests, Cucumber BDD suites, and UniFFI builds pass cleanly.
