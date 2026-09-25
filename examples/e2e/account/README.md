# account

Accounts in fava2, driven from a REPL. You add keys, switch the current account,
publish as it, and watch a query follow the switch. The commands are the shared
ones of [`e2e-repl`](../../crates/e2e-repl/README.md); each calls fava2 under the
method's name, so the Rust below is what your own app writes.

```sh
tools/cargow run -p fava2-account
```

## A session

```text
> $alice = /key generate
> $bob = /key generate
> /account add-signer $alice.secret_key
> /account add-signer $bob.secret_key
> /account select $alice.public_key
> $feed = /event follow --kind 1 --relay $env.FAVA_E2E_RELAY_URL
{"watch":1,"revision":2,"events":[]}
> /event publish "from alice" --kind 1 --relay $env.FAVA_E2E_RELAY_URL
> /event publish "from bob" --kind 1 --as $bob.public_key --relay $env.FAVA_E2E_RELAY_URL
> /event changed $feed.watch
{"watch":1,"revision":4,"events":[{"author":"npub1alice...","content":"from alice",...}]}
> /account select $bob.public_key
> /event changed $feed.watch
{"watch":1,"revision":5,"events":[{"author":"npub1bob...","content":"from bob",...}]}
```

The feed asks for the current account's notes. Selecting Bob changes what it
returns; nothing reopens or refilters it.

## The Rust behind it

Accounts and their signers, through `Fava::accounts()`:

```rust
let accounts = fava.accounts();
accounts.add_signer(Arc::new(LocalSigner::new(keys)))?; // known, not selected
accounts.select_account(public_key)?;                    // now the current account
```

Publishing as the current account, or as another for one call, is a scope. It
names nothing else:

```rust
let handle = fava.scoped(Scope {
    account: Update::set(Some(bob)),          // `--as`
    sources: Sources { on_relays: Some(relays), ..Sources::default() },
    ..Scope::default()
})?;
let publication = handle.publish(EventBuilder::new(Kind::from(1), "from bob"))?;
```

A query that follows the current account is a filter whose authors are a live
set. `Accounts::live()` maps to it in one line:

```rust
let current = fava
    .accounts()
    .live()
    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
let filter = LiveFilter::from(Filter::new().kind(Kind::from(1))).authors(current);
let subscription = handle.subscribe(Request::new([filter]))?;
let mut results = subscription.live();
results.changed().await?; // wakes when the account switches or an event arrives
```

## Commands

```text
/key generate
/account add-signer <secret_key>
/account add <public_key>
/account select <public_key>
/account clear-current
/account remove <public_key>
/account list
/account watch
/account changed <watch>
/account sign <content> --kind <n> [--as <public_key>]
/event publish <content> --kind <n> --relay <url>... [--as <public_key>]
/event read --kind <n> [--author <public_key>] [--relay <url>...] [--no-cache]
/event follow --kind <n> [--relay <url>...] [--no-cache]
/event changed <watch>
/shutdown
```

A publishing command returns once every destination answered. A reading command
asks exactly the relays named, and `--no-cache` neither reads nor writes the
event cache, so `/event read --kind 0 --author <key> --relay <url> --no-cache`
shows what the relay itself returns. The kind is always given.

## Scripts

A script runs the same lines, each in a fresh process, so revisions start at 0:

```sh
tools/cargow run -p fava2-account < examples/e2e/account/scripts/accounts.txt
```

- `scripts/accounts.txt`: keys, adding, selecting, removing and signing, errors.
- `scripts/watch.txt`: two watches across a burst of transitions, closure and the
  final state read after `/shutdown`.
- `scripts/events.txt`: publishing and reading against the ordinary fixture relay
  (`$env.FAVA_E2E_RELAY_URL`), and the followed query across an account switch.

Cargo (`tests/accounts.rs`, `tests/e2e.rs`) and Bazel (`tests/bazel_accounts.rs`,
`tests/bazel_e2e.rs`) pipe the scripts to the binary and check exit status and
echo. `e2e` runs `events.txt` through
`examples/crates/e2e-support/live/run-supervised.py` with
`FAVA_E2E_PROFILE=ordinary`, so it needs the fixture executables of
`docs/testing.md`.
