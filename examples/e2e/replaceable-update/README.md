# replaceable-update

Build a follow-list edit from a selected current event, then publish that exact edit. The session
is fava's own API (`docs/specs/e2e-apps.md`, A82): a kind-3 `subscribe` shows the list, and
`fava_follows::{follow, unfollow}` build edits from `$list.events.0`. The app mounts `fava`,
`fava_signer_local`, `fava_event_builder`, `fava_follows`, `fava_live`, `fava_publications` and
`fava_primitives`, and defines no function of its own.

Start the app with `tools/cargow run -p fava2-replaceable-update`. To replay the checked script
against the fixture relay, set `FAVA_E2E_ORDINARY_RELAY_BIN` to the declared ordinary relay
executable; the shared launcher supplies `$env.FAVA_E2E_RELAY_URL`:

```sh
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-replaceable-update < examples/e2e/replaceable-update/scripts/update.txt
```

The script proves two cases. Adding a key preserves opaque content, malformed `p` tags, relay
hints, duplicates and unrelated rows. An edit built before a competing replacement retains its
original content and chosen timestamp; publishing it does not displace a newer known version.

```text
$base = $as_author.sign(EventBuilder::new().kind(3).content("..").tags([["p", $kept.pubkey, "wss://hint.invalid"], ..]).finalize($author))
$as_author.publish($base)
$list = $fava.default().subscribe({"kinds": [3], "authors": [$author]})
wait!($list.events == [$base])
$edit = follow($list.events.0, [$kept, $added])
$update = $as_author.sign($edit.finalize($author))
```

A built edit is a plain `EventBuilder` variable: a replacement arriving before it is published
does not rebase it. `$edit.created_at(T)` fixes its time; otherwise signing stamps it. The
publication's own state (`$scoped.publication($id).snapshot().record`) is the local admission fact,
not a fabricated relay answer.
