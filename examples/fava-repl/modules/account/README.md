# account

A client keeps its user's keys and signs as whoever is signed in. Here Alice joins: she gets a
key, keeps its backup, signs in and posts. She adds a second account for her project, posts as
it without switching, then switches, and her "my posts" column follows her to the project
account. `modules/account` binds `fava_signer_local` (`LocalSigner`) and holds the REPL's own
`account::follow`.

The lines are [`fava-repl`](../../README.md)'s language; key formats are in
[`fava-signer-local`'s README](../../../../crates/fava-signer-local/README.md). `scripts/accounts.txt`
needs no relay:

```sh
tools/cargow run -p fava-repl < examples/fava-repl/modules/account/scripts/accounts.txt
```

`events.txt` and `publish.txt` publish to the ordinary fixture's relay,
`$env.FAVA_E2E_RELAY_URL`:

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/account/scripts/events.txt
```

## Join and keep a backup

Before anyone signs in, the client signs nothing. A new user gets a fresh key; the client shows
its `nsec` to keep, and that backup restores the same account on another device:

```text
$post = EventBuilder::new().kind(1).set_content("Hello Nostr, I'm new here")
$e = $fava.default().sign($post)
assert_eq!($e.message, "NoSigner")

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$backup = $alice_signer.nsec
# "nsec1…"
$restored = LocalSigner::try_from($backup)
assert_eq!($restored.public_key(), $alice)
```

At a terminal, a password-protected `ncryptsec1…` backup asks for its password:

```text
LocalSigner::try_from("ncryptsec1qgg9947rlpvqu7…")
Password: *****
```

## Sign in and post

Signing in puts Alice's signer in the default scope. From then on the client signs as her, and the
prompt shows her key:

```text
$fava.apply(Scope::new().with_signer($alice_signer))
$fava.default().account()
# {"npub":"npub1…","pubkey":"c00f…"}
$first = $fava.default().sign($post)
assert_eq!($first.pubkey, $alice.pubkey)
```

Signing and publishing are separate steps: the signed event is what goes out, so a scope with no
signer publishes it as it is (`scripts/publish.txt`):

```text
$relay = $env.FAVA_E2E_RELAY_URL
$walk = $fava.scoped(Scope::new().with_signer($alice_signer)).sign(EventBuilder::new().kind(1).set_content("Morning walk, 6 km"))
$on_relay = $fava.scoped(Scope::new().with_exclusive_relays([$relay]))
$id = $on_relay.publish($walk)
$back = $on_relay.subscribe({"ids": [$walk.id]}).start()
wait!($back.event_count == 1)
```

## A second account

Alice's project has its own key. A scope that names its signer posts as the project and leaves
Alice signed in; applying it switches accounts:

```text
$project_signer = LocalSigner::generate()
$project = $project_signer.public_key()
$as_project = $fava.scoped(Scope::new().with_signer($project_signer))
$announcement = $as_project.sign(EventBuilder::new().kind(1).set_content("v1 is out"))
assert_eq!($fava.default().account(), $alice)
$fava.apply(Scope::new().with_signer($project_signer))
assert_eq!($fava.default().account(), $project)
```

fava keeps no list of accounts: the client holds its signers.

## Read-only

A scope can name an account without a signer. Reads follow that account; signing and publishing
fail with `NoSigner`. An npub, nprofile or hex key works:

```text
$as_project = $fava.scoped(Scope::new().with_account($project))
assert_eq!($as_project.account(), $project)
$e = $as_project.sign($post)
assert_eq!($e.message, "NoSigner")
$fava.apply(Scope::new().with_account($alice))
assert_eq!($fava.default().account(), $alice)
```

`clear_account()` removes an inherited account, signer or key.

## A column that follows the signed-in account

Alice's "my posts" column is one read whose author is whoever is signed in. With `$hers`, a note
of Alice's, and the project's `$announcement` published to `$relay`, and Alice signed in, the
column shows hers; when she switches to the project account, the same read shows the project's:

```text
$mine = account::follow(1, $relay)
wait!($mine.events == [$hers])
$fava.apply(Scope::new().with_signer($project_signer))
wait!($mine.events == [$announcement])
```

`follow` is the REPL's, because its filter maps the signed-in account through a closure, which
no line can write. An app writes it as:

```rust
let authors = fava
    .defaults()
    .map(|defaults| defaults.account().into_iter().collect::<BTreeSet<_>>());
let filters = FilterInput::live(
    authors.map(move |authors| vec![FilterSnapshot::new().kind(kind).authors(authors.iter().copied())]),
);
let mine = fava
    .scoped(Scope::new().with_exclusive_relays([relay]))
    .subscribe(filters)
    .on_change(on_change)
    .start();
```

It goes when fava has a reactive follows filter. `scripts/events.txt` is this column.
