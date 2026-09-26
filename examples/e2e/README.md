# fava2 consumer API, by example

the apps below are runnable examples of the current public Fava APIs. each app's README describes its scenarios and run instructions. automated Cargo and Bazel tests execute the same apps.

the shared [fixture instructions](../crates/e2e-support/live/README.md) describe the isolated relay profiles and required executable inputs. fixtures are prepared before tests, not downloaded or built by test bodies.

## implemented proofs

| Directory | What the app does |
| --- | --- |
| [`account/`](account/) | the account vertical's REPL on the shared `e2e-repl` engine: generates keys, adds, selects, removes, watches and signs as accounts through `Accounts`, and sets and reads a profile on an owned fixture relay, driven by checked-in scripts. |
| [`relay-query-routing-explorer/`](relay-query-routing-explorer/) | the reading REPL: a relay's NIP-11 document and what it sends, a live query whose authors change with a follow list and a settable key, and a read the routers send to relays (Outbox, then Fallback), driven by two checked-in scripts. |
| [`publish-as-account/`](publish-as-account/) | Publishing and accounts. Publishes with the current or one-call account, signs directly without creating work, and publishes signed Events without changing their authors—including an author absent from Accounts. |
| [`reactive-feed/`](reactive-feed/) | the subscription vertical's REPL: the current account feeds its follow list, whose keys feed their saved groups, and each group's state and relay connections follow, driven by a checked-in script. |
| [`relay-auth/`](relay-auth/) | the NIP-42 REPL: the script is the app's policy and answers each challenge as a prompt, so a pending read, an author-bound publication, a send waiting for a signer, declines, relay rejections and stale results are held and read line by line, driven by a checked-in script. |
| [`simple-groups/`](simple-groups/) | the simple-groups REPL: manage a group, post one event into several, read group state and saved lists, and see which relay sent what, driven by a checked-in script. |
| [`publication-progress/`](publication-progress/) | the publications REPL: publish to fixed relays or through a router, read each relay's answer, when a publication ends, a relay that drops or stays silent, and a route that expands, driven by a checked-in script. |
| [`replaceable-update/`](replaceable-update/) | the follow-list REPL: build an edit from the list shown (`follow`, `unfollow`), publish the complete event later, and accept optimistic races without hidden rebasing, driven by a checked-in script. |
