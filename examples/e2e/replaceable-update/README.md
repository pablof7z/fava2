# replaceable-update

Build a follow-list edit from a selected current event, then publish that exact edit. The app
collects `Scoped::subscribe` change items into its selected follow lists and uses
`fava_follows::{follow, unfollow}` to build edits.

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

`/event publish` creates the starting/competing event. `/follow winner <author> <id>` waits until
the live kind-3 selection shows that signed event. `/follow add` and
`remove` retain a pure builder; `/follow publish <edit> --relay <url> [--created-at <seconds>]`
signs and submits it. Returned publication facts are local admission, not a fabricated relay answer.
