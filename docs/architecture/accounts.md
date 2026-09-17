# Accounts
Accounts own who Fava can act as and which account is current.


## Owned state
- every known public key;
- which account is current, if any;
- the signer currently attached to each account;
- signer availability as reported by that signer;
Accounts is live process state only. The app owns durable account membership,
current selection, signer restoration data, and signer implementations. At
startup it adds each stored public key, selects its stored current key when
present, and reattaches its signers. Accounts owns those reconstructed live
transitions only.


## Transitions
- a signer introduces or reattaches an account;
- an account becomes current;
- the current account is cleared or replaced;
- an account is removed;
- signer availability changes.
Changing the current account does not rewrite subscriptions or publications. Projections that depend on the current account change, and their dependent work follows.
A recovered account may have no attached signer. `Accounts::wait_and_sign` owns waiting, signing and validation. Its request gives `None` while it waits for the signer or signs, then the signed event or the `SignError`; a request released or shut down first closes with `None`. Publications and relay AUTH retain that same resource. Publishing an already signed `Event` does not ask Accounts to act: its signature fixes its author, and Relays applies that author as the retained send's required Connection account.

## Signed authors outside Accounts
Publishing an already signed `Event` has no Account precondition. Publications first accepts it according to its own durability rule, then Events alone decides whether its id and signature are valid. An author absent from Accounts can therefore be delivered unchanged to a relay that does not require authentication. The current account, known-account set and signer attachment neither authorize nor refuse that path.

The event author still binds every Connection carrying its send. If that exact send is blocked by NIP-42, `required_account` names the author even when Accounts does not yet contain it. Another Account cannot answer. The policy may decline or await the app making that exact account signable; neither outcome rolls back Publication or Events acceptance.

## App-facing shape
```rust
// Illustrative only.
fava.log_in(alice_signer).await?;
fava.switch_account(bob);
fava.log_out(alice);
fava.current_account();
fava.can_sign_as(bob);
let as_alice = fava.scoped(Scope {
    account: Update::set(Some(alice)),
    ..Default::default()
})?;
as_alice.publish(article)?;
let authorization = as_alice.sign(builder)?;
```
Not naming an account uses the current account. A scoped override never changes which account is current.
Scope creation is fallible: a resolved exclusive-relay plus routing conflict is rejected before an account-scoped handle exists.
Direct `sign` uses the same account selection and Signer boundary when the app needs a signed event without a Publication. It returns the signed event to the caller and creates no accepted Event, relay work or durable intention. Publications and NIP-42 use the same signing primitive internally rather than adding another signer door.


## Projections
- known accounts;
- current account;
- whether a signer is attached and currently available.
`Accounts::snapshot()` returns the current immutable `Arc<AccountsSnapshot>`.
`Accounts::live()` attaches an independent cursor to that same level;
`Live::changed()` is a wake to reread `Live::snapshot()`, not an incremental
account log. A snapshot read does not consume a wake, so the next wake may
legitimately correspond to the revision already read. Dropping the last
Accounts owner closes every view with the shared `fava_live::Closed` result,
while the final snapshot remains readable. Neither the snapshot nor its live
view retains signer implementations or the Accounts producer.

This is the first bounded owner integration of `fava-live`. Events keeps its
fallible store-backed `current()` contract, and whole-owner/store-backed live
adaptation remains deferred rather than fabricating an infallible cached level.
The app never has to reconstruct account state from login notifications.


## Does not own
- private keys or their storage;
- durable account membership, selection, or signer restoration data;
- what a publication does with a signing result;
- relay authentication state;
- publication state;
- event authorship before an app asks Fava to act.
