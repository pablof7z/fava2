# fava-publications-store-json

JSON persistence for unfinished publication intents. `JsonPublicationStore` implements
`fava_publications::PublicationStore`, keeping each publication at
`<directory>/<publication-id>.json`. Saving a terminal record removes its file.

## Open a store

```rust
# use fava_publications_store_json::JsonPublicationStore;
let store = JsonPublicationStore::new("/path/to/publications");
```

`new(directory)` accepts a path and creates the directory on the first nonterminal save.

## Save progress and release finished intents

`save(&publication)` writes the complete `PublicationRecord`, including its event, resolved
scope, destinations, factual relay answers and gave-up relays. Each nonterminal save writes to a
sibling temporary file (`<id>.json.<pid>.<seq>.tmp`) and atomically replaces `<id>.json` via
rename, removing the temporary file if writing or renaming fails.
When `publication.is_terminal()` is true, `save` removes the file; saving that terminal record
again also succeeds if the file is already absent. fava-publications supplies terminality;
this adapter owns the file-retention policy.

```rust,ignore
store.save(&publication)?;

// A later transition supplies a terminal record for the same ID.
assert!(finished.is_terminal());
store.save(&finished)?;
```

Filesystem and JSON errors return `StoreFailure` through the `PublicationStore` interface.

## Load retained intents

`load()` decodes the directory's `*.json` files into `Vec<PublicationRecord>`. A missing directory
returns an empty vector, while directory-level read errors return `StoreFailure`. Non-JSON files
(including leftover `*.tmp` staging files) are ignored, and individual corrupt or unreadable
`*.json` files are skipped so one damaged file cannot block startup.

```rust,ignore
for publication in store.load()? {
    println!("{}: {}", publication.id, publication.event.content);
}
```

To resume from that directory, supply the store to `FavaPublications::open`:

```rust
# use fava_publications::FavaPublications;
# use fava_publications_store_json::JsonPublicationStore;
# let store = JsonPublicationStore::new(std::env::temp_dir().join(format!(
#     "fava-json-readme-{}", std::process::id()
# )));
let publications = FavaPublications::open(store)?;
# Ok::<(), fava_publications::StoreFailure>(())
```

## Swift

With the `uniffi` feature `jsonPublicationStore(directory:)` returns the store as an
`AnyPublicationStore`. See [Swift bindings](../../../docs/specs/swift-bindings.md).
