# Accounts

Accounts own who Fava can act as and which account is current.

## Owned state

- every known public key;
- which account is current, if any;
- the signer currently attached to each account;
- signer availability as reported by that signer;
- the serializable session payload handed to the app.

The app owns storage of the session payload and the signer implementations themselves. Accounts owns the meaning and transitions of account state.

## Transitions

- a signer introduces or reattaches an account;
- an account becomes current;
- the current account is cleared or replaced;
- an account is removed;
- signer availability changes.

Changing the current account does not rewrite subscriptions or publications. Projections that depend on the current account change, and their dependent work follows.

A recovered account may have no attached signer. Existing unsigned publications wait for reattachment. A new request to act as an account with no signer is refused before acceptance.

## App-facing shape

```rust
// Illustrative only.
fava.log_in(alice_signer).await?;
fava.switch_account(bob);
fava.log_out(alice);

fava.current_account();
fava.can_sign_as(bob);

fava.with_account(alice).publish(article).await?;
```

Not naming an account uses the current account. A one-call override never changes which account is current.

## Projections

- known accounts;
- current account;
- whether a signer is attached and currently available;
- the current session payload.

Each projection exposes its current value and a change signal. The app never has to reconstruct account state from login notifications.

## Does not own

- private keys or their storage;
- signing request progress;
- relay authentication state;
- publication state;
- event authorship before an app asks Fava to act.
