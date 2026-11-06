# fava_signer_local

REPL binding of [`fava-signer-local`](../../../../crates/fava-signer-local/README.md): `LocalSigner`,
the signer that keeps a private key in memory. The REPL adds text reads of the key (`$signer.nsec`,
`.npub`, `.private_key`, `.public_key`) and a password prompt for `ncryptsec1…` backups at a
terminal. Scripts that use it: [`account-accounts`](../../showcase/account-accounts/),
[`account-events`](../../showcase/account-events/) and
[`account-publish`](../../showcase/account-publish/).

## A user joins and keeps a backup

Nobody is logged in at first, so the session signs nothing. A new user gets a key and the app shows
its `nsec` to keep; the same text restores the account on another device.

```text
$post = EventBuilder::new().kind(1).set_content("Hello Nostr, I'm new here")
$e = $fava.sign($post)
assert_eq!($e.message, "NoSigner")

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$backup = $alice_signer.nsec
$restored = LocalSigner::try_from($backup)
assert_eq!($restored.public_key(), $alice)
```

In an app the key bytes are what gets stored; `nsec` is their NIP-19 text:

```rust,ignore
use fava_nip19::{decode, encode, Nip19};
use fava_signer_local::LocalSigner;

let signer = LocalSigner::generate();
let backup = encode(&Nip19::Nsec(signer.private_key_bytes()))?;   // "nsec1…"
let restored = LocalSigner::try_from(decode(&backup)?)?;          // Nip19::Nsec → LocalSigner
```

At a terminal `LocalSigner::try_from("ncryptsec1…")` asks `Password:`; in a script it fails with
`a password is needed but this input cannot ask for one`.

## Sign in and post

`log_in` makes a signer the session. From then on `fava.sign(draft)` and `fava.publish(draft)` use
it and `current_pubkey()` is its key. Signing and publishing are separate steps: publishing an
event that is already signed sends it as it is.

```text
$fava.log_in($alice_signer)
$first = $fava.sign($post)
assert_eq!($first.pubkey, $alice.pubkey)

$walk = $alice_signer.sign(EventBuilder::new().kind(1).set_content("Morning walk, 6 km"))
$id = $fava.publish($walk).only_on_relays([$relay]).start()
```

```rust,ignore
fava.log_in(Arc::new(signer));                 // or fava.log_in(public_key) for a read-only session
let me = fava.current_pubkey();                // Live<Option<PublicKey>>
let event = fava.sign(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")).await?;
let id = fava.publish(event).only_on_relays([relay]).start()?;
```

## A second account

fava keeps no list of sessions; the app holds its signers. A signer signs as its own key whatever
is logged in, and logging another one in switches sessions. One operation can run as another
session with `.with_session(..)`.

```text
$project_signer = LocalSigner::generate()
$announcement = $project_signer.sign(EventBuilder::new().kind(1).set_content("v1 is out"))
$fava.log_in($project_signer)
```

```rust,ignore
fava.publish(draft).with_session(Arc::new(project_signer)).start()?;
```

## Read-only sessions

A key without a signer is a session too. Reads follow it; signing and publishing fail with
`NoSigner`. `log_out()` clears the session.

```text
$fava.log_in($alice)
$e = $fava.sign($post)
assert_eq!($e.message, "NoSigner")
```

## A column that follows the logged-in key

`current_pubkey()` is a live value and a `Filter` field follows a live value, so one subscription
changes its author when the session changes ([`account-events`](../../showcase/account-events/)).

```text
$mine = $fava.subscribe({ kinds: 1, authors: $fava.current_pubkey() }).only_on_relays([$relay]).start()
$fava.log_in($project_signer)
wait!($mine.events == [$announcement])
```

```rust,ignore
let mine = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.current_pubkey()))
    .only_on_relays([relay])
    .start();
```
