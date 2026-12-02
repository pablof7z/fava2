# Blossom media showcase

Self-contained end-to-end walkthrough of [`fava_blossom`](../../modules/fava_blossom/README.md)
against a disposable local Nostr relay and disposable loopback Blossom servers (no external network
required).

Run it from the repository root:

```sh
tools/fava-repl examples/fava-repl/showcase/blossom-media/blossom-media.fava
```

Or piped headless:

```sh
tools/fava-repl -c /dev/null < examples/fava-repl/showcase/blossom-media/blossom-media.fava
```

## What it proves

1. **BUD-03 kind `10063` server list**: publishes a seeded server list with an unrelated custom tag,
   observes it reactively through `$fava.blossom_servers($alice).start().live()` (live status-bar chip at a
   terminal), and edits it via `ServerList::from(&Event)` while preserving the unrelated tag.
2. **Uploads & Nostr linkage**: uploads both in-memory `Bytes` and a streaming `UploadSource::file`,
   displays a colored `blob_card`, and publishes a kind `1` Nostr note referencing `$file_blob.url`.
3. **Listing**: lists uploaded blobs with `since`/`until` bounds and verifies automatic `401` retry
   against an auth-gated Blossom server.
4. **Verified downloads & fallback**: proves direct download, HTTP `503` fallback via lazy author
   kind `10063` resolution, SHA-256 corruption detection yielding `DownloadChunk::Reset` (both on
   `DownloadStream` and `download_to_file`), and `401` `get` auth retry.
5. **Cancellation, deletion, and explicit auth drafts**: proves `CancellationToken`, `DELETE`, and
   `auth_event(AuthAction::..., expiration)`.
