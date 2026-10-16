# fava-accounts

The one owner of which Nostr public keys fava2 knows about, which one is current, which signer is
attached to each, and signing. `Accounts::sign`/`wait_and_sign` are the only place an event gets a
real signature; this crate neither re-derives nor re-checks one once a signer has returned it.

## State

- Known accounts, keyed by public key, each with its attached signer's last reported availability
  (`Available`, `Unavailable`, or no signer attached at all).
- At most one current account.
- One monotonically increasing revision covering the whole level above, exposed as one immutable
  `AccountsSnapshot`.
- Accounts keeps nothing across restarts and chooses no storage. An application stores whichever
  public keys, current selection and signer-restoration data it wants, and on startup calls
  `add_account`/`add_signer`/`select_account` again to rebuild this live owner (see
  [Reconstruct accounts on startup](#reconstruct-accounts-on-startup)).
- A background scheduler thread, started with `Accounts::new()`, dispatches each `wait_and_sign`
  request onto its own worker thread once a signer becomes available for it. There is no explicit
  shutdown: the scheduler keeps running for as long as any `Accounts` handle exists, and stops on
  its own, asynchronously, once the last handle drops — without blocking the thread that drops it
  and without waiting for anything first. A `wait_and_sign` request that is still unstarted and
  still retained when the last handle drops eventually closes with `None` once the scheduler
  notices; a request already dispatched to its own worker thread finishes signing regardless, since
  that worker thread doesn't depend on any `Accounts` handle staying alive. Signer implementations
  themselves are never part of the snapshot and are never handed back to a caller.

`Accounts` is a cheap `Clone` handle (an `Arc` internally) and also implements `Default`,
equivalent to `Accounts::new()`; clones share one owner and one scheduler.

## Signers

A signer is application code implementing the `Signer` trait: `public_key(&self)`,
`availability(&self)` (`SignerAvailability::Available`/`Unavailable`), and a blocking
`sign(&self, UnsignedEvent) -> Result<String, SignerError>` that returns only a signature.
`Signer: Send + Sync + 'static`, so it can be shared as `Arc<dyn Signer>` across Accounts' worker
threads. `availability()` is asked, never pushed: a signer that starts reporting a different value
has no way to tell `Accounts` on its own; the caller must call `refresh_signer_availability` to make
`Accounts` reread it (see
[Toggle and refresh a signer's availability](#toggle-and-refresh-a-signers-availability)).

`fava-signer-local` provides `LocalSigner`, the one signer fava2 ships, wrapping an in-memory
`nostr::Keys`. Remote (NIP-46) and encrypting signers, and an asynchronous `Signer::sign`, do not
exist yet.

Accounts parses the signer's returned `String` into the typed Nostr signature field and attaches it
to the event whose id the builder already fixed before any signer was called — that parsing is the
only check it does; it never cryptographically verifies the signature. A string that doesn't parse
as a signature surfaces as `SignerError` (wrapped in `SignError::Signer`); a well-formed but wrong
signature is attached exactly as returned, unchecked. No `fava-accounts` operation compares,
re-derives, or re-verifies a signer's output.

## Signing

- `sign(builder, account)` signs now: with `account` or (`None`) the current account, failing at
  once with `SignError::SignerUnavailable` if no signer is attached and available. It runs the
  signer call on its own caller's thread, so a slow signer blocks only that one caller, never
  another `sign`/`wait_and_sign` caller.
- `wait_and_sign(builder, author)` fixes the event for `author` immediately (so later account
  changes can't retarget it) and returns a `SigningRequest` that waits, with no timeout, for a
  signer to attach and become available, however long that takes. Each waiting request's actual
  signer call runs on its own background worker thread once a signer is available, so one waiting
  request never blocks another, or `sign`.

An application normally reaches `sign` through `Fava`'s synchronous `Scoped::sign(builder)`, which
resolves the scope's account and calls `Accounts::sign` for it. There is no equivalent app-facing
door for `wait_and_sign` yet: relay authentication is specified to sign its AUTH event through
`wait_and_sign` the same way, but `fava-relay` doesn't implement AUTH today, so `fava-publications`
is the one real `wait_and_sign` caller (shown below). **Required, not yet implemented**: one
asynchronous, scope-respecting signing operation on `Fava`'s scoped handle, replacing today's
synchronous `Scoped::sign` rather than sitting alongside it as a second door. Until it lands, code
that needs to wait for a signer calls `accounts.wait_and_sign(..)` directly, without the scope's own
account resolution. A fully asynchronous `Signer` trait — for a remote or hardware-backed signer
whose own `sign` call must itself await something — is separate, parked work; it isn't required for
that one signing operation, and `Signer::sign` stays a blocking call either way.

A `SigningRequest` is `Clone`; every clone, and every `Live` returned by its `live()`, carries its
own clone of the same retained-work registration, so dropping one doesn't cancel work another is
still retaining — `fava-publications` relies on exactly this (see
[Wait for a signer](#wait-for-a-signer-keeping-only-its-live-view) below). `release()` consumes one
such handle, gives up that handle's own retention, and returns a plain non-retaining `Live` that
still reads a result if one lands. Once every retaining handle sharing one request is gone — by
drop or `release()` — an unfinished request closes with `None`; a result that already landed stays
readable from any handle (see
[Clone a signing request](#clone-a-signing-request-and-release-one-clone) below).

There is no `shutdown()`: dropping the last `Accounts` handle is the only way to stop the scheduler,
and it happens asynchronously (see [State](#state) above), not synchronously with the drop.

## Errors

- `AccountError::UnknownAccount(key)` is the only account error that exists; it comes only from
  `remove_account`, `select_account`, and `refresh_signer_availability`. `add_account`, `add_signer`,
  and `clear_current_account` are infallible: each returns its value directly (`()`, or the
  `PublicKey` for `add_signer`), never a `Result`.
- `SignError::{NoCurrentAccount, UnknownAccount(key), SignerUnavailable(key), Signer(SignerError)}`
  — all four are possible from `sign`. `wait_and_sign` returns a `SigningRequest` directly, never a
  `Result`; its eventual value is `Option<Result<Event, SignError>>`, and the only `Err` it can ever
  carry is `SignError::Signer` — either the signer's own `sign` call returning `Err`, or `Accounts`
  failing to parse the string it returned — a waiting request simply keeps waiting rather than
  failing with `NoCurrentAccount`, `UnknownAccount`, or `SignerUnavailable`. A request that closes
  unfinished (every retaining handle gone, or the last `Accounts` handle dropping while the request
  is still unstarted) reads `None`, not an error.
- `SignerError` wraps the message an application's `Signer` returned (constructed with
  `SignerError::new`), including the case where `Accounts` couldn't parse the returned string as a
  signature.

All three implement `Display` and `std::error::Error`.

## Using it

### Attach a signer and sign as the selected account

```rust
use std::sync::Arc;

use fava_accounts::Accounts;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind};

let accounts = Accounts::new();
let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())));
accounts.select_account(account).expect("attached account is known");

let event = accounts
    .sign(EventBuilder::new(Kind::TextNote, "hello"), None)
    .expect("selected local signer signs");
assert_eq!(event.pubkey, account);
```

`sign` can instead receive `Some(account)` for one explicit signing operation without changing the
retained current selection.

### Wait for a signer, keeping only its live view

```rust
use std::sync::Arc;

use fava_accounts::Accounts;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind};

# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();
let keys = Keys::generate();
let author = keys.public_key();

// `wait_and_sign` returns a `SigningRequest`; keeping only its `live()` view and letting the
// request itself drop right here is exactly how `fava-publications` uses it.
let mut live = accounts
    .wait_and_sign(
        EventBuilder::new(Kind::TextNote, "waits for its signer"),
        author,
    )
    .live();

// The signer is attached only now, after the request above was already made (and dropped).
accounts.add_signer(Arc::new(LocalSigner::new(keys)));

live.changed().await?;
let event = live
    .snapshot()
    .as_ref()
    .clone()
    .expect("signer is attached")
    .expect("local signer signs");
assert_eq!(event.pubkey, author);
# Ok(())
# }
```

### Clone a signing request and release one clone

```rust
use fava_accounts::Accounts;
use fava_live::Closed;
use nostr::prelude::{EventBuilder, Keys, Kind};

# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();
let author = Keys::generate().public_key(); // no signer is ever attached for it

let request = accounts.wait_and_sign(
    EventBuilder::new(Kind::TextNote, "never signed"),
    author,
);
let kept = request.clone();
let mut released = request.release(); // gives up only this clone's own retention

assert!(released.snapshot().is_none()); // `kept` still retains the pending request
drop(kept); // the last retaining handle is gone; nothing keeps the request open now

assert_eq!(released.changed().await, Err(Closed));
assert!(released.snapshot().is_none());
# Ok(())
# }
```

### Observe the current account level

```rust
# use std::sync::Arc;
# use fava_accounts::Accounts;
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let accounts = Accounts::new();
# let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())));
let direct = accounts.snapshot();
let mut live = accounts.live();

accounts.select_account(account)?;
live.changed().await?;
let observed = live.snapshot();

assert_eq!(observed.current(), Some(account));
assert_eq!(direct.revision().get() + 1, observed.revision().get());
# Ok(())
# }
```

Both reads return `Arc<AccountsSnapshot>`. Snapshot reads do not consume wake notifications, and
each live view has its own cursor. A closed (final) view still reads the last snapshot; only
signers and signing access are never part of it.

### Reconstruct accounts on startup

```rust
# use std::sync::Arc;
# use fava_accounts::Accounts;
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# let keys = Keys::generate();
# let public_key = keys.public_key();
# let app_reconstructed_signer = Arc::new(LocalSigner::new(keys));
let accounts = Accounts::new();
accounts.add_account(public_key);
accounts
    .select_account(public_key)
    .expect("recovered account is known");

assert!(!accounts.snapshot().account(public_key).unwrap().can_sign());
accounts.add_signer(app_reconstructed_signer);
assert!(accounts.snapshot().account(public_key).unwrap().can_sign());
```

An application persists public keys, the current selection, and whatever its signers need to
rebuild themselves, in its own storage; `Accounts` itself remembers none of it.

### List known accounts and switch between them

```rust
use std::sync::Arc;

use fava_accounts::{Accounts, SignerAvailability};
use fava_signer_local::LocalSigner;
use nostr::prelude::Keys;

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();

let read_only = Keys::generate().public_key();
accounts.add_account(read_only); // known, but no signer attached

let signed_in = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())));
accounts.select_account(signed_in)?;

for account in accounts.snapshot().accounts() {
    match account.signer_availability() {
        None => assert_eq!(account.public_key(), read_only),
        Some(SignerAvailability::Available) => {
            assert_eq!(account.public_key(), signed_in);
            assert!(account.can_sign());
        }
        Some(SignerAvailability::Unavailable) => unreachable!(),
    }
}
assert_eq!(accounts.snapshot().accounts().len(), 2);
# Ok(())
# }
```

`Account::signer_availability()` returning `None` means no signer is attached at all — a different
state from `Some(SignerAvailability::Unavailable)`, an attached signer that currently can't sign.

### Toggle and refresh a signer's availability

```rust
use std::sync::{Arc, Mutex};

use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use nostr::prelude::{Keys, PublicKey, UnsignedEvent};

struct TogglingSigner {
    keys: Keys,
    available: Mutex<bool>,
}

impl Signer for TogglingSigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        if *self.available.lock().unwrap() {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }

    fn sign(&self, event: UnsignedEvent) -> Result<String, SignerError> {
        Ok(self
            .keys
            .sign_schnorr(event.id.expect("Accounts finalizes before signing").as_bytes())
            .to_string())
    }
}

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let signer = Arc::new(TogglingSigner {
    keys: Keys::generate(),
    available: Mutex::new(false),
});
let accounts = Accounts::new();
let account = accounts.add_signer(Arc::clone(&signer) as Arc<dyn Signer>);
assert!(!accounts.snapshot().account(account).unwrap().can_sign());

// The signer's own availability changed; Accounts doesn't know until asked to reread it.
*signer.available.lock().unwrap() = true;
accounts.refresh_signer_availability(account)?;
assert!(accounts.snapshot().account(account).unwrap().can_sign());

accounts.select_account(account)?;
let event = accounts.sign(nostr::prelude::EventBuilder::new(nostr::prelude::Kind::TextNote, "real signature"), None)?;
assert_eq!(event.pubkey, account);
# Ok(())
# }
```

### Remove and clear selection

```rust
# use std::sync::Arc;
# use fava_accounts::{Accounts, AccountError};
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();
let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())));
accounts.select_account(account)?;

accounts.clear_current_account();
assert_eq!(accounts.current_account(), None);

accounts.select_account(account)?;
accounts.remove_account(account)?;
assert_eq!(accounts.current_account(), None);
assert!(accounts.snapshot().account(account).is_none());

assert_eq!(
    accounts.select_account(account).unwrap_err(),
    AccountError::UnknownAccount(account)
);
# Ok(())
# }
```

Removing an account drops its signer attachment too, and clears the current selection if it named
that account; clearing the current account on its own removes nothing. Selecting an unknown account
is refused; selecting the already-current account, or adding an already-known account, changes
nothing (and is not an error).

### Drop the last handle while a request is pending

```rust
use fava_accounts::Accounts;
use nostr::prelude::{EventBuilder, Keys, Kind};

# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();
// No account is ever known for this author, so the request stays unstarted.
let request = accounts.wait_and_sign(
    EventBuilder::new(Kind::TextNote, "pending"),
    Keys::generate().public_key(),
);
let mut live = request.live();
assert!(!live.is_closed());

drop(accounts); // the last `Accounts` handle; nothing keeps the scheduler running now

// The scheduler notices asynchronously, not synchronously with the drop above.
live.changed().await.ok();
assert!(live.is_closed());
assert!(live.snapshot().is_none());
# Ok(())
# }
```

There is no `shutdown()` to call instead; see [State](#state) above for what dropping the last
handle does, and does not, guarantee.

## Boundary

This crate does not own event acceptance, publication intent, relay delivery, private-key storage,
or network authentication policy — it only selects and runs the signer for whichever of those
asked. See [Signing](#signing) above for the asynchronous app-facing door this crate requires but
doesn't yet have, and the separately parked asynchronous-signer work it doesn't.
