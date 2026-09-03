# Publishing and accounts

An app publishes as whoever is logged in. Nothing in a normal publish names an account: the
builder carries no author, `fava.publish(builder)` signs with the current account and sends it
over that account's connection. When the app needs to act as someone else it says so for one
call — `fava.with_account(bob)` — and when it needs to sign as one key but send over another's
connection it splits the two: sign with bob, publish with whoever is current. Logged out, a
publish is refused rather than silently unsigned.

## The API

```rust
fava.session().select_account(alice)?;

// current account signs and routes
fava.publish(EventBuilder::new(Kind::TextNote).content("gm"))?;

// bob signs, bob's connection carries it
fava.with_account(bob).publish(builder)?;

// bob signs, alice's connection carries it
let evt = fava.with_account(bob).sign(builder)?;
fava.publish(evt)?;

// acting account plus an explicit destination
fava.with_account(alice).to([relay1])?.publish(builder)?;

// builders carry their own routing intent; no .to() needed then
let builder = EventBuilder::new(Kind::TextNote).content("gm").publish_to(relay1);

// tagging, four overloads
builder
    .tag(pubkey)
    .tag(&event)
    .tag(&event, "reply")
    .tag(["something made up", "value"]);

// protocol crates return builders; fava is the only publication door
fava.publish(fava_nip02::follow(alice)?)?;
fava.publish(fava_bookmarks::add(&record.event)?)?;

// logged out
fava.session().clear_current_account()?;
assert!(matches!(
    fava.publish(EventBuilder::new(Kind::TextNote).content("gm")),
    Err(PublishError::MissingAuthor)
));
```

## Why it looks like this

The whole surface collapses to one verb (55353): "Eliminate ALL other ways of specifying an
account other than fava.with_account(bob). Not specifying it means it uses the current logged in
account." He then gave the three cases himself (55355-55361): `fava.publish(builder)` signs and
publishes on "relay1:authenticated(Alice) if one of exists, or relay1:unauth";
`fava.with_account(bob).publish(builder)` "signs/publishes with bob's account on relay1:auth(bob)
or relay1:unauth"; and `let evt = fava.with_account(bob).sign(builder)` then `fava.publish(evt)`
publishes bob's event "on relay1:auth(Alice) or relay1:unauth". That third line is the whole
reason `sign` exists separately, and he asked for it a session earlier (46431): "publish this as
bob, send it through Alice's authed relay connection."

The builder has no author. 46427: "the removing author being required from event builder is
wanted." Same for protocol-crate constructors — 37093, on `invite` taking one: "I'm pretty sure it
doesn't belong there."

`.tag()` takes four things, not just a `Tag` (32189-32196): a pubkey; a full event "as it comes
from the observer, NOT just an event ID […] so the builder can derive all necessary tags
automatically"; an event plus a marker; and a raw array. The Taggable implementation for this
landed on the old repo and was reverted (cfa0e773, 32463) — this is the want, not prior state.

Semantic edits are values, not types. 9277-9279: "`bookmark_event` should just receive an event
object, from like an observer or something -- only a single fucntion, regardless of replaceable or
not. […] no to `BookmarkListEdit`." And `fava.by(me)` in front of them was killed on redundancy at
9275: "the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right????"

Logged out, publish returns `Err(PublishError::MissingAuthor)`; that sample is 41123-41126, and he
answered "that looks good" at 41179.

## Open

- **The login verb is unnamed.** `fava.session().select_account(alice)` (40347, 41109 — inside the
  sample he approved wholesale at 41179) and `fava.add_account(alice)` (47923) both stand in the
  corpus, both written by an assistant. He never named it himself. Pick one; do not claim it is his.
- **`EventBuilder::by(bob)` is probably gone but was never ruled.** It appears as late as 46453
  (`fava.with_account(alice).publish(builder.by(bob))`) and is superseded by the sign/publish split
  at 55361. It is "a way of specifying an account," so the 55353 sweep reaches it — inference, not
  a quote.
- **`sign` returns something publishable, but its type is unnamed.** He wrote `let evt = ...` and
  stopped there (55360).
- **No write routing story.** Grepping outbox/NIP-65/10002 in the dump returns only agent-side and
  read-path hits — he never said where a publish goes absent `.to()` or `.publish_to()`, beyond
  "relay1:auth or relay1:unauth."
- **`PublishError` has exactly one named variant.** `MissingAuthor` (41126). Nothing else in the
  corpus names another.
