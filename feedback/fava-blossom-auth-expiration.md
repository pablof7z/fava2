# Allow callers to configure Blossom kind 24242 authorization expiration in fava-blossom

## Consumer workflow

TTS29 (`~/Work/tts29`) is migrating its producer daemon (`tts29-daemon`) from `nmp-blossom` to `fava-blossom`. The daemon uploads synthesized MP3 audio and file attachments to a configured Blossom server ([`daemon/src/blossom.rs`](../../tts29/daemon/src/blossom.rs#L31-L61), [`docs/daemon-production.md`](../../tts29/docs/daemon-production.md#L16)).

TTS29 exposes `blossom.authorization_lifetime_seconds` (bounded to `1..=300` seconds, default `300`) in daemon configuration ([`daemon/src/daemon_config.rs`](../../tts29/daemon/src/daemon_config.rs#L60-L81)) so operators and tests control how long each signed kind `24242` upload authorization token remains valid.

## Current behavior

At Fava2 commit `1735fbfec7fd43cf167f74e9195f2963bdf9c835`:

- The low-level builder [`fava_blossom::auth_event`](../crates/fava-blossom/src/auth.rs#L29-L51) already accepts an explicit `expiration: Timestamp`.
- However, [`sign_auth_header`](../crates/fava-blossom/src/auth.rs#L53-L78) hardcodes `DEFAULT_AUTH_EXPIRATION_SECS = 300` ([`line 12`](../crates/fava-blossom/src/auth.rs#L12)) and computes `Timestamp::now() + 300`.
- None of the HTTP operation builders — [`UploadBuilder`](../crates/fava-blossom/src/upload.rs#L105-L154), [`DownloadBuilder`](../crates/fava-blossom/src/download.rs), [`ListBuilder`](../crates/fava-blossom/src/list.rs), or [`DeleteBuilder`](../crates/fava-blossom/src/delete.rs) — accept a custom expiration duration or timestamp.

```rust
let descriptor = fava
    .blossom_upload(server, UploadSource::bytes(audio_bytes))
    .content_type("audio/mpeg")
    // No `.auth_expiration(Duration)` / `.expiration(Timestamp)` setter exists:
    // `sign_auth_header` always sets `["expiration", now + 300]`.
    .send()
    .await?;
```

To reproduce:
1. Start a loopback Blossom HTTP server that inspects the `Authorization: Nostr <base64>` header on `PUT /upload`, decodes the kind `24242` event, and reads `expiration - created_at`.
2. Call `fava.blossom_upload(server, UploadSource::bytes(b"hello".to_vec())).send().await`.
3. There is no way on `UploadBuilder` to request an authorization window other than 300 seconds (for example, 60 seconds for a tightly scoped upload).

## Comparable consumer API

- **NDK Blossom** (`@nostr-dev-kit/blossom`, [`blossom/src/utils/auth.ts#L20-L54`](https://github.com/nostr-dev-kit/ndk/blob/master/blossom/src/utils/auth.ts#L20-L54) and `#L104-L125`): `createBlossomAuthEvent` and `createAuthenticatedFetchOptions` accept an explicit `expirationSeconds?: number` option so the client chooses the BUD-01 `expiration` window rather than hardcoding one duration.
- **BUD-01 / BUD-02**: `expiration` is a client-supplied Unix timestamp tag on kind `24242` events, allowing clients to tighten or widen token lifetime per request or upload size.

## Resolution and verification

Expose an optional expiration setting on `fava-blossom`'s HTTP operation builders (at minimum `UploadBuilder`, and consistently across `DownloadBuilder`, `ListBuilder`, and `DeleteBuilder`), e.g.:

- `.auth_expiration(duration: Duration)` (defaulting to `Duration::from_secs(300)` when unset, rejecting zero duration or saturating safely), or an equivalent explicit expiration setter passed through to `sign_auth_header` and `auth_event`.

Verify in `fava-blossom` HTTP tests that:
1. Omitting the setter preserves the existing 300-second default (`expiration == created_at + 300`).
2. Setting a custom duration (e.g., `Duration::from_secs(60)`) produces a signed kind `24242` `Authorization` header with `expiration == created_at + 60`.

TTS29's migration of `daemon/src/blossom.rs` to `fava-blossom` is blocked on this gap so the client retains control over `blossom.authorization_lifetime_seconds`.
