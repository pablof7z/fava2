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

Logging in makes Alice's signer the session. From then on the client signs as her, and the
prompt shows her key:

```text
$fava.log_in($alice_signer)
$fava.default().session()
# {"npub":"npub1…","pubkey":"c00f…"}
$first = $fava.default().sign($post)
assert_eq!($first.pubkey, $alice.pubkey)
```

Signing and publishing are separate steps: the signed event is what goes out, so a scope with no
signer publishes it as it is (`scripts/publish.txt`):

```text
$relay = $env.FAVA_E2E_RELAY_URL
$walk = $fava.scoped(Scope::new().with_session($alice_signer)).sign(EventBuilder::new().kind(1).set_content("Morning walk, 6 km"))
$on_relay = $fava.scoped(Scope::new().with_exclusive_relays([$relay]))
$id = $on_relay.publish($walk).start()
$back = $on_relay.subscribe({"ids": [$walk.id]}).start()
wait!($back.event_count == 1)
```

## A second account

Alice's project has its own key. A scope that names its signer posts as the project and leaves
Alice logged in; logging in the project's signer switches sessions:

```text
$project_signer = LocalSigner::generate()
$project = $project_signer.public_key()
$as_project = $fava.scoped(Scope::new().with_session($project_signer))
$announcement = $as_project.sign(EventBuilder::new().kind(1).set_content("v1 is out"))
assert_eq!($fava.default().session(), $alice)
$fava.log_in($project_signer)
assert_eq!($fava.default().session(), $project)
```

fava keeps no list of sessions: the client holds its signers.

## Read-only

A session can be a key without a signer. Reads follow that key; signing and publishing
fail with `NoSigner`. An npub, nprofile or hex key works:

```text
$as_project = $fava.scoped(Scope::new().with_session($project))
assert_eq!($as_project.session(), $project)
$e = $as_project.sign($post)
assert_eq!($e.message, "NoSigner")
$fava.log_in($alice)
assert_eq!($fava.default().session(), $alice)
```

`clear_session()` removes an inherited session, signer or key.

## A column that follows the logged-in key

Alice's "my posts" column is one read whose author is whoever is logged in. With `$hers`, a note
of Alice's, and the project's `$announcement` published to `$relay`, and Alice logged in, the
column shows hers; when she switches to the project session, the same read shows the project's:

```text
$mine = account::follow(1, $relay)
wait!($mine.events == [$hers])
$fava.log_in($project_signer)
wait!($mine.events == [$announcement])
```

`follow` is the REPL's, because its filter maps the logged-in key through a closure, which
no line can write. An app writes it as:

```rust
let authors = fava
    .current_pubkey()
    .map(|key| key.iter().copied().collect::<BTreeSet<_>>());
let filter = Filter::new().kinds(kind).authors(authors);
let mine = fava
    .scoped(Scope::new().with_exclusive_relays([relay]))
    .subscribe(&filter)
    .on_change(on_change)
    .start();
```

The `map` closure stays until fava has a reactive follows filter. `scripts/events.txt` is this column.
