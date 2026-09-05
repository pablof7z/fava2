# Publishing with an account

An authorless `EventBuilder` uses the current account unless one call names another with `with_account`. The selected account fixes both the event author and the account required by its relay send demand. Switching the current account later changes neither an accepted Publication nor its Connection compatibility.

```rust
let alice = fava.log_in(alice_signer).await?;
let bob = fava.log_in(bob_signer).await?;
fava.switch_account(alice);

let alice_note = fava
    .to([relay.clone()])
    .publish(EventBuilder::new(Kind::TextNote).content("gm"))
    .await?;

let bob_note = fava
    .with_account(bob)
    .to([relay.clone()])
    .publish(EventBuilder::new(Kind::TextNote).content("gm from bob"))
    .await?;
```

Both calls use the same `publish` operation. The explicit destination bypasses Routing. Alice's Publication requires an Alice-compatible Connection; Bob's requires a Bob-compatible Connection. If neither current nor explicitly selected account can sign, the request is refused before Publications accepts anything.

Direct signing is distinct:

```rust
let signed = fava
    .with_account(bob)
    .sign(EventBuilder::new(Kind::TextNote).content("not published"))
    .await?;
```

It returns Bob's signed `Event` without creating a Publication, accepted Event, destination, or relay work. Passing that Event to `publish` later creates ordinary durable work, skips Accounts, and begins at Events acceptance:

```rust
let bob_signed_note = fava
    .to([relay.clone()])
    .publish(signed)
    .await?;
```

Its signature still fixes Bob as both author and required Connection account. The current Alice account cannot override it. This example does not claim that a Bob-authored event may use a Connection authenticated as Alice. That narrow capability is deferred because it would split event authorship from current send-demand and NIP-42 account binding.

A signed event may also come from an author absent from Accounts:

```rust
let externally_signed: Event = receive_signed_event().await?;
let foreign_publication = fava
    .to([relay.clone()])
    .publish(externally_signed)
    .await?;
```

Publication acceptance, Events verification and unauthenticated delivery require no Account or signer for that author. The send still binds its Connection to the event author. If the relay requires NIP-42, `required_account` names that author; Alice cannot substitute, and an always-decline policy stops only the exact delivery without emitting `AUTH`.

The proof fails if `with_account` changes the current account, an author field returns to `EventBuilder`, direct signing creates durable or relay work, publishing a signed Event invokes Accounts or changes its author or id, an author absent from Accounts prevents unauthenticated delivery, an explicit destination invokes Routing, or Alice's, Bob's and the foreign author's sends share one account-bound Connection.
