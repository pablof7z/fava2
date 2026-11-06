# fava_follows

REPL binding of [`fava-follows`](../../../../crates/fava-follows/README.md): `$fava.follows(..)`, the
live set of keys an author follows, `FollowList`, the edits of a NIP-02 follow list, and
`followed_keys`, which the REPL takes by name where Rust passes a function (`flat_map(followed_keys)`;
the REPL has no closures). Scripts that use it:
[`replaceable-update`](../../showcase/replaceable-update/) and, for `follows` in a feed,
[`feed-following`](../../showcase/feed-following/).

A follow list is one replaceable event: following someone means publishing the whole list again
with one more row. An app's "Following" screen edits the list it shows.

## Show the list and follow someone

The screen shows the list with a subscription. Alice's list came from another client: relays in the
content, a petname for Bob, rows another app wrote. `FollowList::from(event)` starts from the list
on screen, so `follow` adds Dave, leaves Bob (already followed) alone, and every other row and the
content stay as they were. Publishing as Alice's session finalizes it as her event, signs it, and
stamps it now, so it replaces the list it edits.

```text
$following = $fava.subscribe({ kinds: 3, authors: $alice }).on_relays([$relay]).start()
wait!($following.events == [$base])

$edit = FollowList::from($following.events.0).follow($bob).follow($dave)
assert_eq!($edit.tags.0.3, "bob")
$update_id = $fava.publish($edit).with_session($alice_signer).only_on_relays([$relay]).start()
$update = $fava.publication($update_id).snapshot().record.event
wait!($following.events.0.id == $update.id)
```

```rust,ignore
let on_screen = fava.query(&Filter::new().kinds(KIND_CONTACT_LIST).authors(alice)).get();
let edit = FollowList::from(on_screen[0].as_ref()).follow(bob).follow(dave);
let id = fava.publish(edit).only_on_relays([relay]).start()?;
```

`unfollow(key)` removes every row for that key, hinted rows included.

## An edit that arrives late

Carol unfollows Mallory on her laptop, and the edit is stamped when she tapped. Before the laptop
publishes it, her phone replaces her list with a newer one. The late edit is published as it was
built: fava does not merge the phone's list into it, and the newer list stays. Which of the two
Carol meant is the app's call, made from the list on screen.

```text
$unfollow = FollowList::from($carols_following.events.0).unfollow($mallory).created_at(1700000001)
$from_phone_id = $fava.publish($from_phone).with_session($carol_signer).only_on_relays([$relay]).start()
wait!($carols_following.events == [$from_phone])
$late_id = $fava.publish($unfollow).with_session($carol_signer).only_on_relays([$relay]).start()
wait!($fava.publication($late_id).snapshot().record.is_terminal() == true)
assert_eq!($carols_following.events, [$from_phone])
```

```rust,ignore
let unfollow = FollowList::from(on_screen[0].as_ref())
    .unfollow(mallory)
    .created_at(Timestamp::from_secs(1_700_000_001));
```

## The followed keys as a query

`follows(authors)` is the kind-3 lists of `authors`, mapped to the keys they name. Put it in a
filter field and that filter's subscription runs it. `$fava.current_pubkey()` is live, so logging in
as someone else changes whose list it reads ([`feed-following`](../../showcase/feed-following/)).

```text
$following = $fava.follows($fava.current_pubkey()).start()
$notes = { kinds: 1, authors: $fava.follows($fava.current_pubkey()) }
$feed = Feed::new([$fava.subscribe($notes).only_on_relays([$relay])])
```

```rust,ignore
use fava_follows::FavaFollows;

let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.follows(fava.current_pubkey())))
    .start();
```

`followed_keys` is the same reading of one contact-list event, as a function:

```rust
use fava_event_builder::{Draft, EventBuilder};
use fava_follows::followed_keys;
use fava_primitives::{Event, KIND_CONTACT_LIST, Tag};
use fava_test_support::TestAccount;

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let author = TestAccount::new("author").public_key();
let list: Event = EventBuilder::new().kind(KIND_CONTACT_LIST)
    .tag(Tag::public_key(alice))
    .tag(Tag::public_key(bob))
    .finalize(author).unwrap();
assert_eq!(followed_keys(&list), vec![alice, bob]);
```
