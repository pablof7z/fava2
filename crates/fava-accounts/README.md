# fava-accounts

The one owner of which Nostr public keys fava2 knows about, which one is current, which signer is
attached to each, and signing. `Accounts::sign`/`wait_and_sign` are the only place an event gets a
real signature; nothing downstream re-derives or re-checks one.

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
- A background thread, started with `Accounts::new()` and stopped by `shutdown()` or the last
  `Accounts` handle dropping, runs every `wait_and_sign` request as it becomes signable. Signer
  implementations themselves are never part of the snapshot and are never handed back to a caller.

`Accounts` is a cheap `Clone` handle (an `Arc` internally); clones share one owner, one background
thread and one shutdown.

## Signers

A signer is application code implementing the `Signer` trait: `public_key()`, `availability()`
(`SignerAvailability::Available`/`Unavailable`), and a blocking `sign(UnsignedEvent) -> Result<String,
SignerError>` that returns only a signature. `Accounts` runs every `sign`/`wait_and_sign` call's
actual signer invocation on its own thread, so a slow signer blocks no other caller. `availability()`
is asked, never pushed: a signer that starts reporting a different value has no way to tell
`Accounts` on its own; the caller must call `refresh_signer_availability` to make `Accounts` reread
it (see [Toggle and refresh a signer's availability](#toggle-and-refresh-a-signers-availability)).

`fava-signer-local` provides `LocalSigner`, the one signer fava2 ships, wrapping an in-memory
`nostr::Keys`. Remote (NIP-46) and encrypting signers, and an asynchronous `Signer::sign`, do not
exist yet.

`Accounts` never verifies a returned signature. It takes the signer's `String`, parses it into the
typed Nostr signature field, and attaches it to the event whose id was already fixed by the
builder before the signer was ever called. A signer that returns a wrong or malformed signature is
not caught here: a string that doesn't parse as a signature surfaces as `SignerError` (wrapped in
`SignError::Signer`); a string that parses but is simply the wrong signature produces an event
`Accounts` hands back as signed, unchecked. No other `fava-accounts` operation compares, re-derives,
or verifies a signer's output.

## Signing

- `sign(builder, account)` signs now: with `account` or (`None`) the current account, failing at
  once with `SignError::SignerUnavailable` if no signer is attached and available.
- `wait_and_sign(builder, author)` fixes the event for `author` immediately (so later account
  changes can't retarget it) and returns a `SigningRequest` that waits, with no timeout, for a
  signer to attach and become available, however long that takes. `fava-relay`'s AUTH signing and
  `fava-publications` both sign this way.

A `SigningRequest`'s `snapshot()`/`live()` read `Arc<Option<Result<Event, SignError>>>`: `None`
while still waiting or signing, then the outcome once. `release()` consumes the request, stops
retaining unfinished work, and returns a plain non-retaining `Live` that still reads the final
value if one lands; dropping the request without calling `release()` does the same. Either way, a
request that hasn't produced a result yet when it stops being retained ends with `None` — there is
no late result to read afterward.

`Accounts::shutdown()` stops accepting new `sign`/`wait_and_sign`/account-change calls (every one
after that returns `*Error::Closed`), ends every still-waiting `SigningRequest` with `None`, and its
returned future resolves once every signer call already running has returned.

**Not implemented**: `Fava` has no app-facing scoped `sign` yet that forwards to this crate's
`sign`/`wait_and_sign` as one door; an application calls `Accounts` directly (as `fava-relay` and
`fava-publications` already do) until that forwarding lands. There is also no asynchronous `Signer`
trait: a remote or hardware-backed signer whose own `sign` call needs to await something has
nowhere to plug in today; `wait_and_sign` only waits for an ordinary blocking signer to become
available, it does not make the signer call itself asynchronous.

## Errors

- `AccountError::{UnknownAccount(key), Closed}` — from `add_account`, `remove_account`,
  `select_account`, `clear_current_account`, `refresh_signer_availability`.
- `SignError::{Closed, NoCurrentAccount, UnknownAccount(key), SignerUnavailable(key), Signer(SignerError)}`
  — from `sign`; a `wait_and_sign` request's eventual `Result` carries the same `SignError` (and a
  stopped/unfinished request carries `None` instead, never an error).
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
let account = accounts
    .add_signer(Arc::new(LocalSigner::new(Keys::generate())))
    .expect("local signer attaches");
accounts.select_account(account).expect("attached account is known");

let event = accounts
    .sign(EventBuilder::new(Kind::TextNote, "hello"), None)
    .expect("selected local signer signs");
assert_eq!(event.pubkey, account);
```

`sign` can instead receive `Some(account)` for one explicit signing operation without changing the
retained current selection.

### Wait for a signer to become available, asynchronously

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

// Requested before any signer for `author` exists; the request just waits.
let request = accounts.wait_and_sign(EventBuilder::new(Kind::TextNote, "waits for its signer"), author);
let mut live = request.live();

accounts.add_signer(Arc::new(LocalSigner::new(keys)))?;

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

### Observe the current account level

```rust
# use std::sync::Arc;
# use fava_accounts::Accounts;
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let accounts = Accounts::new();
# let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())))?;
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
accounts
    .add_account(public_key)
    .expect("new recovered account is accepted");
accounts
    .select_account(public_key)
    .expect("recovered account is known");

assert!(!accounts.snapshot().account(public_key).unwrap().can_sign());
accounts
    .add_signer(app_reconstructed_signer)
    .expect("accounts are open");
assert!(accounts.snapshot().account(public_key).unwrap().can_sign());
```

An application persists public keys, the current selection, and whatever its signers need to
rebuild themselves, in its own storage; `Accounts` itself remembers none of it.

### Toggle and refresh a signer's availability

```rust
use std::sync::{Arc, Mutex};

use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use nostr::prelude::{Keys, PublicKey, UnsignedEvent};

struct TogglingSigner {
    public_key: PublicKey,
    available: Mutex<bool>,
}

impl Signer for TogglingSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        if *self.available.lock().unwrap() {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }

    fn sign(&self, _event: UnsignedEvent) -> Result<String, SignerError> {
        Ok("00".repeat(64))
    }
}

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let public_key = Keys::generate().public_key();
let signer = Arc::new(TogglingSigner {
    public_key,
    available: Mutex::new(false),
});
let accounts = Accounts::new();
let account = accounts.add_signer(Arc::clone(&signer) as Arc<dyn Signer>)?;
assert!(!accounts.snapshot().account(account).unwrap().can_sign());

// The signer's own availability changed; Accounts doesn't know until asked to reread it.
*signer.available.lock().unwrap() = true;
accounts.refresh_signer_availability(account)?;
assert!(accounts.snapshot().account(account).unwrap().can_sign());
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
let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())))?;
accounts.select_account(account)?;

accounts.clear_current_account()?;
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

### Shut down

```rust
# use std::sync::Arc;
# use fava_accounts::{Accounts, AccountError, SignError};
# use fava_signer_local::LocalSigner;
# use nostr::prelude::{EventBuilder, Keys, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Accounts::new();
let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())))?;
accounts.select_account(account)?;

accounts.shutdown().await;

assert!(accounts.is_shutdown());
assert_eq!(
    accounts
        .sign(EventBuilder::new(Kind::TextNote, "too late"), None)
        .unwrap_err(),
    SignError::Closed
);
assert_eq!(accounts.add_account(account).unwrap_err(), AccountError::Closed);
# Ok(())
# }
```

## Boundary

This crate does not own event acceptance, publication intent, relay delivery, private-key storage,
or network authentication policy — it only selects and runs the signer for whichever of those
asked. See [Not implemented](#signing) above for the app-facing door and asynchronous signer work
this crate does not yet provide.
