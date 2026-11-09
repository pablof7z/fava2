# Simple-group content and metadata

Read a group's content and current metadata through its handle, replay original signed public
events, and publish a new event as a fresh local user. The subscription, publication progress
and traffic use the normal REPL displays.

Writes require an accepted relay answer. An independent reader starts with an empty cache and
checks the received events, so the read assertions require relay EVENT frames.

Run `tools/fava-repl examples/fava-repl/showcase/simple-groups-content/simple-groups-content.fava`
with a relay supplied as `--var relay=ws://...`, or run the script through the ordinary fixture.
The three capture paths default to this directory's `fixtures` from the repository root.

The captures are the original signed metadata and kind-9/kind-11 events for `goostublargh`, read
from `wss://basspistol.org` on 2026-11-09. The script verifies their signatures and replays them
unchanged to the selected relay. Their ids are `ab5237e9…`, `30d1eeee…` and `2829fd1c…`.
This local replay proves client reading and publishing. The ordinary fixture does not enforce
NIP-29 membership or moderation rules.
