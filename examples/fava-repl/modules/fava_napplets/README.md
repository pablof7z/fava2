# fava_napplets

REPL binding of [`fava-napplets`](../../../../crates/fava-napplets/README.md): read-only NIP-5D
napplet manifest decoding (`5129` snapshots, `15129` roots, `35129` named apps), live resolution
and composable discovery (`Fava::napplet`, `Fava::napplets`, `Fava::napplets_by`,
`Fava::napplet_snapshots`, `Fava::napplet_lineage`, `NappletFilterExt`), NAP-INTENT eligibility and
capability policy helpers, and colored terminal widgets/cards. Showcases:
[`napplets-resolve`](../../showcase/napplets-resolve/) and
[`napplets-client`](../../showcase/napplets-client/).

## Resolve a manifest live and check capabilities

`$fava.napplet($ref)` returns a `LiveQuery<NappletManifest>`, so relay hints from NIP-19 links
chain via `.on_relays($hints)` (or `.only_on_relays([$relay])`) before `.start()`.

```text
$target = parse_napplet_target($naddr)
$sub = $fava.napplet($target.reference).on_relays($target.relays).start()
$widget = NappletWidget::new($sub) // output=true
wait!($sub.live.count == 1)
$m = $sub.live.0
$m.is_supported_by(["relay", "theme"])
$m.exposed_capabilities(["relay", "theme"])
napplet_card($m) // output=true
```

```rust,ignore
use fava_napplets::{FavaNapplets, NappletRef};

let reference = NappletRef::named(author, "notes")?;
let sub = fava.napplet(&reference).on_relays(hints).start();
let live = sub.live();
```

## Composable discovery, lineage, and Blossom handoff

Compose `napplets_filter()` (`15129` + `35129`) or `manifest_filter()` (`5129` + `15129` + `35129`)
with `Filter` setters (`authors`, `archetypes`, `intents`, `required_capabilities`,
`optional_capabilities`), then hand a resolved manifest's `artifact_hash`, `servers`, and `pubkey`
directly to `fava_blossom`:

```text
$calendars = $fava.napplets(napplets_filter().authors($fava.follows($me)).archetypes("calendar")).start()
$snaps = $fava.napplet_snapshots($m.coordinate()).start()
$html = $fava.blossom_download($m.artifact_hash).servers($m.servers).author($m.pubkey).bytes()
```

```rust,ignore
use fava_blossom::{BlobHash, FavaBlossom, ServerUrl};
use fava_napplets::{FavaNapplets, NappletFilterExt, napplets_filter};

let filter = napplets_filter().authors(fava.follows(me)).archetypes("calendar");
let calendars = fava.napplets(filter).start();

let servers: Vec<ServerUrl> = manifest.servers.iter().filter_map(|s| ServerUrl::parse(s).ok()).collect();
let html = fava
    .blossom_download(BlobHash::from_hex(&manifest.artifact_hash)?)
    .servers(servers)
    .author(manifest.pubkey)
    .bytes()
    .await?;
```

## REPL-only helpers

- `parse_napplet_target($text)` — decodes `naddr1…`, `nevent1…`, `note1…`, `npub1…`, `nprofile1…`,
  or `kind:pubkey:d` into `{ reference, relays, kind }` using `fava-nip19`.
- `parse_capabilities($csv)` / `format_capabilities($caps)` — splits or formats capability lists for
  REPL commands.
- `latest_napplet($sub)` — reads the newest live `NappletManifest` currently held by an existing
  subscription (or `null` if none has arrived yet) without blocking.
- `await_napplet($sub)` / `await_napplets($sub)` — awaits first arrival or relay EOSE on an
  existing `ValueSubscription<NappletManifest>` without opening a second query.
- `NappletWidget::new($sub)` — live status-bar chip and expandable card for a started manifest query.
- `napplet_card($manifest)`, `napplet_check_card($manifest, $caps)`,
  `napplet_list_card($title, $manifests, $caps)` — detached colored cards.
