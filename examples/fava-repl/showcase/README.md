# Showcase scripts

Runnable `fava-repl` scripts, each in its own directory with a README. A script shows one thing in
detail, such as a subscription whose filter changes with the session, how REQs fold together, or
how an event is built and checked, and its README says what the script shows and, at a high level,
how that part of fava works inside. How an app uses a fava feature, with Rust samples, is in the
README of the module that gives the REPL that crate, in [`../modules/`](../modules/). A
script that needs a `Fava` opens with `run!("<setup>")`, a bundled
[command](../commands/README.md) that binds `$fava` and names what it gets: `plain` (in-memory
cache, no router), `plain-sqlite` (the cache in the SQLite file `$cache`), `debounced`
(plain, 2 s REQ debounce), `routed` (empty app, outbox and fallback routers) and
`real-relays` (public relays). A setup replaces `$fava` and nothing else a script reads, so
your init file cannot skew a run. The people in the scripts, `$alice`, `$bob` and `$carol`, come
from the bundled commands `alice`, `bob` and `carol`. Run one from anywhere:

```sh
tools/fava-repl examples/fava-repl/showcase/<slug>/<slug>.fava
```

At a terminal the statements run as if typed and leave you at the prompt; piped, they run as a script.

Scripts that read a relay open with `run!("relay")`, the bundled command that keeps `$relay` when
it is bound and otherwise asks for it. The test harness starts the relays and passes them
(`run-supervised.py ... --var relay={relay}`), so it is never asked; each README names the command
that runs its script. The other addresses (`$fallback`, `$indexer`, `$cache`) come from `--var`
only.

To run such a script by hand, `with-relay` starts the fixture relays of a profile and fills in their
addresses (`{relay}`, `{fallback}`, `{indexer}`, ...):

```sh
tools/bazelw run //examples/fava-repl:with-relay -- ordinary --var 'relay={relay}' \
  < examples/fava-repl/showcase/account-events/account-events.fava
```

| Script | What it shows |
| --- | --- |
| [`relay-pool-states`](relay-pool-states/) | The relay pool going through connecting, connected, retrying and disconnected, counted live by the status bar chip `● 3 ◌ 1 ✕ 1 ○ 2`. |
| [`account-accounts`](account-accounts/) | A new user gets a key, backs it up, signs in and adds a second account; no relay. |
| [`account-events`](account-events/) | A "my posts" column that follows the selected account across a switch. Needs the test harness's relay. |
| [`account-publish`](account-publish/) | Signing is separate from publishing; a publish with no signer sends the event as it is. Needs the test harness's relay. |
| [`blossom-client`](blossom-client/) | Interactive terminal Blossom client with slash commands, live kind-10063 status-bar chip, and disposable local relay + Blossom server. |
| [`blossom-media`](blossom-media/) | Self-contained BUD-01/02/03 walkthrough: kind 10063 reactive list & tag-preserving edits, Bytes/File upload, listing, 503/corruption/401 download fallback, streaming, cancellation, deletion, and auth drafts. |
| [`event-builder-comment`](event-builder-comment/) | `EventBuilder::reply` under an article gives a NIP-22 comment; no relay. |
| [`event-builder-drafts`](event-builder-drafts/) | A saved JSON draft restored, then the language on a draft; no relay. |
| [`event-builder-objects`](event-builder-objects/) | Two accounts sign two notes in one client; no relay. |
| [`event-builder-reply`](event-builder-reply/) | A thread whose NIP-10 tags `EventBuilder::reply` writes; no relay. |
| [`event-builder-tagging`](event-builder-tagging/) | `tag_event` and `tag_pubkey` choose the rows and skip duplicates; no relay. |
| [`event-builder-tampering`](event-builder-tampering/) | Altered events fail `verify()`, each with its reason; no relay. |
| [`feed-composition`](feed-composition/) | Queries composed by hand with a named mapping function. Needs the test harness's relay. |
| [`feed-following`](feed-following/) | A "Following" feed: follow adds a person's notes, unfollow removes them. Needs the test harness's relay. |
| [`feed-hashtags`](feed-hashtags/) | The hashtags a person's follows list in their kind 10015 interests, ranked by how many follows list each (a `TagMapWidget` card), and a feed of notes under them, drawn as they arrive with no waits. Reads real relays; needs the public internet and a terminal. |
| [`feed-hashtags-reactive`](feed-hashtags-reactive/) | The same chain on the fixture relay: a follow-list change and a follow's interests-list change each update the ranking and the feed. Needs the test harness's relay. |
| [`feed-lists`](feed-lists/) | A filter field takes a list of live, fixed and query parts. Needs the test harness's relay. |
| [`feed-load-older`](feed-load-older/) | One feed over two relays, newest first, extended by `load_older`. Needs the test harness's relays. |
| [`feed-relay-cases`](feed-relay-cases/) | A feed with an offline relay, `CLOSED`, reversed order, a capped `limit` and an ended history. Needs the harness's `feed` profile. |
| [`nip19-decode`](nip19-decode/) | Decoding pasted NIP-19 text and rejecting what is not; no relay. |
| [`nip19-events`](nip19-events/) | Encoding a profile, note and article as NIP-19 links that decode back; no relay. |
| [`nip42-auth`](nip42-auth/) | Interactive NIP-42 authentication walkthrough: `require-read`, `partial-proactive`, `require-write` decline/reconnect-retry, multi-account socket split, `AcceptUserRelays` (NIP-65 kind 10002), `reject-auth`, logged-out `approve_as`, and live `PoolCard` + `AuthPromptCard` widgets against self-contained local scripted relays. |
| [`napplets-client`](napplets-client/) | Interactive terminal NIP-5D napplet explorer with slash commands, live status-bar widgets, capability checking, and verified Blossom HTML fetch. |
| [`napplets-resolve`](napplets-resolve/) | Self-contained NIP-5D walkthrough: decoding, hardening, NAP-INTENT helpers, live `nevent` relay-hint resolution, replacement, NIP-09 deletion, lineage, composable discovery, follow-graph discovery, and Blossom 503->10063 fallback. |
| [`offline-first`](offline-first/) | Existing and new relay-specific reads show a pending note offline; delivery follows when the network returns. Needs the test harness's relay. |
| [`publication-progress`](publication-progress/) | A post's progress: each relay's answer, a retry, routed targets, a cancel. Needs the harness's `publication-progress` profile. |
| [`relays-liveness`](relays-liveness/) | Self-contained WebSocket liveness walkthrough: responsive `Ping`→`Pong` with `TrafficLog` control-frame exclusion, silent-socket `10 s` recovery and missed-event catch-up, immediate `check_connections()` wake cancelling `Retrying` backoff while `Disconnected` stays idle, and bounded `20 s` dial timeout. |
| [`relays-pool`](relays-pool/) | The relay pool and the REQs a relay has on the wire. Needs the test harness's relay. |
| [`relays-traffic-folding`](relays-traffic-folding/) | Compatible subscriptions merge, a reactive filter grows, and dropping a peer permits consolidation, all in the live traffic widget. Needs a relay address in `--var relay`. |
| [`replaceable-update`](replaceable-update/) | A late edit does not overwrite a newer replaceable list. Needs the test harness's relay. |
| [`routing`](routing/) | A read with no relay named, sent where the outbox and fallback routers choose. Needs the test harness's relays. |
| [`simple-groups-chat`](simple-groups-chat/) | A NIP-29 terminal client with its own slash commands and a live group conversation. Needs a NIP-29 relay and a terminal. |
| [`simple-groups-split`](simple-groups-split/) | Fullscreen split-screen NIP-29 walkthrough: top narrator coordinator driving Alice and Bob side by side with `pane!()`, animated `$pane.run()` commands, kind-0 profile resolution in `/chat`, and a disposable relay. Run with `tools/fava-repl` at a terminal. |
| [`profile`](profile/) | Edits the signed-in account's kind-0 profile through a terminal form or inline fields. |
| [`subscriptions-close-on-eose`](subscriptions-close-on-eose/) | Guided `.close_on_eose()`: inline introduction, one live presentation guide, each relay's `REQ`, `EVENT`, `EOSE`, `CLOSE`, then Alice's later live note. Starts its own two disposable relays; run with `tools/fava-repl` at a terminal. |
| [`subscriptions-multiplexing`](subscriptions-multiplexing/) | Four overlapping subscriptions on one `$fava`: each holds what its filter matches, the relay holds three REQs. Needs the test harness's relay. |
| [`subscriptions-req-debounce`](subscriptions-req-debounce/) | The REQ debounce wait. Needs the test harness's relay. |
| [`subscriptions-staleness`](subscriptions-staleness/) | Recent relay checks and `.accepted_staleness(..)`. Needs the test harness's relay. |
| [`subscriptions-subscribe`](subscriptions-subscribe/) | Backfill, live arrival, EOSE, admission, deletion, `close`, `stop`, `limit`. Needs the test harness's relays. |
