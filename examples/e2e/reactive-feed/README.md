# reactive-feed

A feed that follows the current account, driven from a REPL. The current account
feeds its follow list, the keys it follows feed their saved groups, and each
group's state comes from its host relay. You switch account or edit a list, and
the feed and the relays `Fava` holds follow. The commands are the shared ones of
[`e2e-repl`](../../crates/e2e-repl/README.md) plus `/feed`.

```sh
examples/e2e/reactive-feed/run.sh                                # a person types
examples/e2e/reactive-feed/run.sh < examples/e2e/reactive-feed/scripts/feed.txt
```

`run.sh` starts the fixture relays of the `reactive-feed` profile and gives their
addresses to the REPL as `$env.FAVA_E2E_RELAY_URL` (the relay with follow and saved
lists), `$env.FAVA_E2E_INDEXER_URL` and `$env.FAVA_E2E_FALLBACK_URL` (group hosts),
and the two hosts' signing keys as `$env.FAVA_E2E_INDEXER_SECRET_KEY` and
`$env.FAVA_E2E_FALLBACK_SECRET_KEY`.

## A session

```text
> /scope apply --relay $env.FAVA_E2E_RELAY_URL
> $alice = /key generate
> $me = /key generate
> /account add-signer $alice.secret_key
> /account add-signer $me.secret_key
> /account select $me.public_key
> /event publish "" --kind 3 --relay $env.FAVA_E2E_RELAY_URL --tags p $alice.public_key_hex
> /event publish "" --kind 10009 --as $alice.public_key --relay $env.FAVA_E2E_RELAY_URL --tags group photos $env.FAVA_E2E_INDEXER_URL
> /feed open
> /feed level --group photos $env.FAVA_E2E_INDEXER_URL --connected $env.FAVA_E2E_RELAY_URL --connected $env.FAVA_E2E_INDEXER_URL --disconnected $env.FAVA_E2E_FALLBACK_URL
{"revision":3,"groups":[{"id":"photos","relay":"ws://127.0.0.1:...","metadata_id":"<hex>","name":"photos one",...}],"connections":[...]}
> /feed provenance --discovery $env.FAVA_E2E_RELAY_URL
```

`/feed level` waits until the feed shows exactly the groups you name and `Fava`
holds a connection to exactly the relays you name, then returns them. A relay is
held only while something made from it is held, so a connection opens when a group
needs its host and closes when no account is selected. `/feed provenance` asks each
relay directly and fails unless the discovery relay sent the follow list and saved
lists behind the groups shown and each host sent the metadata shown for its group.

## The Rust behind it

The whole feed is three calls. The current account is a live set; each call takes
the previous one's live result:

```rust
let selected = fava
    .accounts()
    .live()
    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
let followed = follows(&fava, selected)?;          // keys the current account follows
let saved = saved_by(&fava, followed.clone())?;    // groups those keys saved
let states = state_of(&fava, saved.snapshot().as_ref().clone())?; // one operation per fixed group list
```

`state_of` takes a fixed list of groups, so each `/feed level` drops the previous
operation and starts a new one from the saved list's snapshot; its subscription
results and the hosts' NIP-11 documents stay live. The default relay comes from one
call, which `/scope apply` makes:

```rust
fava.apply(Scope {
    sources: Sources { exclusive_relays: Update::set(Some(relays)), ..Sources::default() },
    ..Scope::default()
});
```

Which relays `Fava` holds is read without keeping them connected:

```rust
let connected = fava.relays().relay(url, None).connected(); // Live<bool>
```

Waiting on any of these is `e2e_repl::wait_until(&mut live, |value| ...)`.

## Commands

```text
/feed open
/feed level [--group <id> <relay>]... [--connected <relay>]... [--disconnected <relay>]...
/feed provenance --discovery <relay>
```

Plus `/key`, `/account`, `/event` and `/scope apply` from `e2e-repl`. Seeding a feed is
`/event publish` with `--kind`, `--as`, `--created-at` and `--tags`.

## Automated run

`scripts/feed.txt` seeds three groups on one host and one on the other, two saved
lists and two follow lists, then walks the feed through: viewer A following
Alice, adding Bob, Alice replacing her saved groups, A dropping Alice while Bob's
contribution to the shared group stays, switching to viewer B, and clearing the
selection. Each level checks the groups shown and the relays held; each with an
account selected also checks provenance.

The script's seed events come from the session's own `Fava`, so the feed sees them
as its own publications as well as from the relays; `/feed provenance` asks the
relays alone.

Cargo: `cargo test -p fava2-reactive-feed --test e2e`. Bazel: `//examples/e2e/reactive-feed:e2e`.
Both pipe `scripts/feed.txt` to the binary under `run-supervised.py` with the `reactive-feed`
profile, so a person runs what the suite checks. The profile's contract is in the
[fixture instructions](../../crates/e2e-support/live/README.md): one ordinary relay for
follow and saved lists, and two group hosts whose NIP-11 documents name distinct
signing keys, all accepting kinds 3, 10009 and 39000 to 39005.
