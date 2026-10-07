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
    sources: Sources { exclusive_relays: Update::set(Some(relays)), ..Sources::default() },
    ..Scope::default()
});
let publication = handle.publish(EventBuilder::new(Kind::from(1), "from bob"))?;
```

Signing without publishing, and publishing an event already signed, whoever its
author is. An author absent from Accounts is signed with a key the app never
adds, and fava2 sends the event as signed:

```rust
let signed = handle.sign(EventBuilder::new(Kind::from(7), "bob signed first"))?; // kept nowhere
let publication = handle.publish(signed)?;  // the same event, the same author
let outside = EventBuilder::new(Kind::from(7), "outside").finalize(&foreign_keys)?;
let publication = handle.publish(outside)?; // its author need not be in Accounts
```

A relay's NIP-42 challenge for a refused write names that event's author, and
the session's policy answers as that account, so a send by Bob authenticates as
Bob with Alice current, or with no account current:

```rust
Fava::builder(stores).auth_policy(policy) // decides each AuthenticationChallenge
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
/signed create <secret_key> <content> --kind <n>
/event publish <content> --kind <n> --relay <url>... [--as <public_key>]
/event publish-signed <event_id> --relay <url>...
/event accept-signed <event_id>
/event count [--kind <n>] [--author <public_key>]
/event read --kind <n> [--author <public_key>] [--relay <url>...] [--no-cache]
/event follow --kind <n> [--relay <url>...] [--no-cache]
/event changed <watch>
/shutdown
```

A publishing command returns once every destination answered. A reading command
asks exactly the relays named, and `--no-cache` neither reads nor writes the
event cache, so `/event read --kind 0 --author <key> --relay <url> --no-cache`
shows what the relay itself returns. The kind is always given, except to count.
`/account sign` and `/signed create` keep the event by id for `/event publish-signed`;
`/signed create` signs with a key that is not added to Accounts.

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
- `scripts/publish.txt`: publishing as the current or a named account, signing
  without publishing (the event count stays 0 and the relay has nothing), publishing
  the signed event, publishing an event by an author absent from Accounts, and the
  refusals with no current account or no signer.
- `scripts/auth.txt`: a NIP-42 relay (`$env.FAVA_E2E_AUTH_RELAY_URL`) that accepts a
  valid AUTH; Bob's event is accepted with no account current, so the challenge named him.

Cargo (`tests/accounts.rs`, `tests/e2e.rs`) and Bazel (`tests/bazel_accounts.rs`,
`tests/bazel_e2e.rs`) pipe the scripts to the binary and check exit status and
echo. `e2e` runs `events.txt`, `publish.txt` and `auth.txt` through
`examples/crates/e2e-support/live/run-supervised.py` with
`FAVA_E2E_PROFILE=ordinary-auth-accept`, so it needs the fixture executables of
`docs/testing.md`.
