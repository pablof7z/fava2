# fava_blossom

REPL binding of [`fava-blossom`](../../../../crates/fava-blossom/README.md): BUD-03 kind `10063`
media server lists (`Fava::blossom_servers`, `ServerList`), BUD-01/BUD-02 HTTP blob operations
(`blossom_upload`, `blossom_download`, `blossom_list`, `blossom_delete`), kind `24242` auth event
drafts (`AuthAction`, `auth_event`), and streaming downloads with SHA-256 verification and automatic
fallback (`DownloadStream`, `DownloadChunk`, `CancellationToken`). Showcases:
[`blossom-media`](../../showcase/blossom-media/) and
[`blossom-client`](../../showcase/blossom-client/).

## Live kind 10063 server list

`$fava.blossom_servers($me)` returns a lazy `LatestQuery<ServerList>` under `$fava`'s routers;
call `.start().live()` for a `Live<Option<ServerList>>` with a live status-bar chip
(`◌ <short npub>` while waiting, `● <host> +N` or `● 0 servers` once loaded) and an expanded card
listing the numbered server URLs (`#1 primary`) with `d drop` and `x hide`. Dropping the variable
closes the underlying subscription.

```text
$servers = $fava.blossom_servers($alice).start().live()
$list = ServerList::new().add_server("https://blossom.primal.net")
$fava.publish($list).start()
wait!($servers.snapshot() != null)
```

```rust,ignore
use fava_blossom::{FavaBlossom, ServerList, ServerUrl};

let servers = fava.blossom_servers(alice).start().live();
let list = ServerList::new().add_server(&ServerUrl::parse("https://blossom.primal.net")?);
fava.publish(list).start()?;
```

## Upload, list, download with fallback, and delete

`blossom_upload` signs a kind `24242` `upload` auth event and sends `PUT /upload`. `blossom_download`
tries the URL's server first, then `.servers([..])`, then lazily resolves `.author($pubkey)`'s kind
`10063` server list, retrying on HTTP errors, transport errors, `401`/`403` auth challenges, or
SHA-256 mismatch.

```text
$blob = $fava.blossom_upload($blossom, UploadSource::bytes("hello")).content_type("text/plain").send()
$list = $fava.blossom_list($blossom, $alice).send()
$data = $fava.blossom_download($blob.url).author($alice).bytes()
$fava.blossom_delete($blossom, $blob.sha256).send()
```

```rust,ignore
use fava_blossom::{FavaBlossom, UploadSource};

let blob = fava.blossom_upload(server.clone(), UploadSource::bytes("hello"))
    .content_type("text/plain")
    .send()
    .await?;
let bytes = fava.blossom_download(blob.sha256).author(alice).bytes().await?;
fava.blossom_delete(server, blob.sha256).send().await?;
```

## REPL-only helpers

- `blob_card($descriptor)` — formats one `BlobDescriptor` as a detached colored card.
- `blob_list_card($server, $pubkey, $blobs)` — formats a blob listing as a detached colored card.
- `server_list_card($servers)` — formats a live or static `ServerList` as a detached colored card.
- `download_to_file($builder, $path)` — streams `DownloadStream::next()` to disk, truncating to 0 on
  `DownloadChunk::Reset`, and returns `{ path, server, sha256, size, content_type }`.
