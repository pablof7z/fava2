# fava-blossom

Owns Blossom kind 10063 server lists, kind 24242 authorization events, and streaming HTTP blob
upload, fallback download, list, and delete.

## Manage a kind 10063 media server list

`ServerList` wraps [`fava-nip51`](../fava-nip51/README.md) on kind `10063`, preserving unrelated
tags, malformed `server` tags, and content. Edit from a fresh list or an existing event and publish
through `fava.publish(list).start()`.

```rust
use fava_blossom::{KIND_SERVER_LIST, ServerList, ServerUrl};
use fava_event_builder::EventBuilder;
use fava_test_support::TestAccount;

let me = TestAccount::new("me").public_key();
let primary = ServerUrl::parse("https://blossom.example.com").unwrap();
let backup = ServerUrl::parse("https://cdn.example.net").unwrap();

let list = ServerList::new().add_server(&primary).add_server(&backup);
let event = EventBuilder::from(list).finalize(me).unwrap();
assert_eq!(event.kind, KIND_SERVER_LIST);

let edited = ServerList::from(&event).remove_server(&primary);
assert_eq!(edited.servers(), vec![backup]);
```

## Build kind 24242 authorization events

`auth_event` constructs an unsigned BUD-01/BUD-02 authorization draft for `upload`, `get`, `list`,
or `delete`. HTTP operations call it internally and sign through `fava.sign(...)` (or an explicit
`.with_session(...)`). `fava.blossom_servers(author)` returns a lazy `LatestQuery<ServerList>`;
call `.start().live()` to observe it reactively.

```rust
use fava_blossom::{AuthAction, BlobHash, KIND_AUTH, auth_event};
use fava_primitives::Timestamp;
use fava_test_support::TestAccount;

let me = TestAccount::new("me").public_key();
let hash = BlobHash::sha256(b"hello blossom");
let draft = auth_event(AuthAction::Upload(hash), Timestamp::from_secs(1_800_000_000));
let event = draft.finalize(me).unwrap();
assert_eq!(event.kind, KIND_AUTH);
```

## Upload, download with fallback, list, and delete

`FavaBlossom` hangs every Blossom operation off `Fava`:

```rust,no_run
use fava::Fava;
use fava_blossom::{
    BlossomUrl, CancellationToken, DownloadChunk, FavaBlossom, ServerUrl, UploadSource,
};
use fava_primitives::PublicKey;

async fn example(
    fava: Fava,
    me: PublicKey,
    author: PublicKey,
) -> Result<(), Box<dyn std::error::Error>> {
    let primary = ServerUrl::parse("https://blossom.example.com")?;
    let backup = ServerUrl::parse("https://cdn.example.net")?;
    let cancel = CancellationToken::new();

    // Stream a file upload from disk without buffering it in memory.
    let descriptor = fava
        .blossom_upload(primary.clone(), UploadSource::file("./photo.png"))
        .content_type("image/png")
        .on_progress(|p| eprintln!("{}/{:?}", p.transferred, p.total))
        .cancel_token(cancel.clone())
        .send()
        .await?;

    // Stream a verified download: URL server -> explicit fallback -> author's kind 10063 list.
    let url = BlossomUrl::parse(&descriptor.url)?;
    let mut stream = fava
        .blossom_download(url)
        .servers([backup])
        .author(author)
        .cancel_token(cancel)
        .stream()
        .await?;

    let mut data = Vec::new();
    while let Some(chunk) = stream.next().await {
        match chunk? {
            DownloadChunk::Data(bytes) => data.extend_from_slice(&bytes),
            DownloadChunk::Reset { .. } => data.clear(),
        }
    }

    let _blobs = fava.blossom_list(primary.clone(), me).send().await?;
    fava.blossom_delete(primary, descriptor.sha256).send().await?;
    Ok(())
}
```
