# replaceable-update

Build a follow-list edit from a selected current event, then publish that exact edit. The app
uses `Scoped::subscribe`, `Subscription::records`, and `fava_follows::{follow, unfollow}`; it
does not verify observed events or merge an already-built edit into a later version.

```sh
examples/e2e/replaceable-update/run.sh < examples/e2e/replaceable-update/scripts/update.txt
```

Set `FAVA_E2E_ORDINARY_RELAY_BIN` to the declared ordinary relay executable. The shared fixture
supplies `$env.FAVA_E2E_RELAY_URL`.

The script proves two cases. Adding a key preserves opaque content, malformed `p` tags, relay
hints, duplicates and unrelated rows. An edit built before a competing replacement retains its
original content and chosen timestamp; publishing it does not displace a newer known version.

`/event publish` creates the starting/competing event. `/follow winner <author> <id>` waits until
the live kind-3 selection shows that event with observed relay attribution. `/follow add` and
`remove` retain a pure builder; `/follow publish <edit> --relay <url> [--created-at <seconds>]`
signs and submits it. Returned publication facts are local admission, not a fabricated relay answer.
