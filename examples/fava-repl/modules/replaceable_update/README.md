# replaceable_update

A follow list is one replaceable event: following someone means publishing the whole list again
with one more row. A client's "Following" screen edits the list it shows. Here Alice follows Dave
and keeps everything another client left in her list, and Carol's unfollow, built on her laptop
before her phone replaced her list, does not overwrite the newer list. `modules/replaceable_update`
binds `fava_follows` (`FollowList`, `follows`, and `followed_keys`, named to `flat_map` as in [feed](../feed/README.md)).

The lines are [`fava-repl`](../../README.md)'s language; the rules for the edits are in
[`fava-follows`' README](../../../../crates/fava-follows/README.md). The script runs against the
ordinary fixture's relay, which the launcher gives it as `$relay`:

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var relay={relay} \
  < examples/fava-repl/showcase/replaceable-update/replaceable-update.fava
```

## Follow someone

Alice's list came from another client: relays in the content, a petname for Bob, a row no client
can read, and rows another app wrote. The screen shows it with a subscription:

```text
$following = $fava.subscribe({ kinds: 3, authors: $alice }).on_relays([$relay]).start()
wait!($following.events == [$base])
```

She taps Follow on Dave. `FollowList` starts from the list on screen and `finalize` returns the
next one as an unsigned event: Dave's row is added, Bob is followed already, and every other row
and the content stay as they were. No time was chosen, so it is stamped now and replaces the list
it edits; publishing as Alice's session has her signer sign it:

```text
$edit = FollowList::from($following.events.0).follow($bob).follow($dave)
$update = $edit.finalize($alice_signer)
assert_eq!($update.tags.0.3, "bob")
assert_eq!($update.tags.4.1, $dave.pubkey)
$update_id = $fava.publish($update).with_session($alice_signer).only_on_relays([$relay]).start()
wait!($following.events.0.id == $update.id)
```

## An edit that arrives late

Carol unfollows Mallory on her laptop, and the edit is stamped when she tapped. Before the laptop
publishes it, her phone replaces the list with a newer one:

```text
$unfollow = FollowList::from($carols_following.events.0).unfollow($mallory).created_at(1700000001).finalize($carol_signer)
$from_phone = $carol_signer.sign(EventBuilder::new().kind(3).set_content("").created_at(1700000002).add_tags([["p", $erin.pubkey], ["client", "phone-state"]]))
$from_phone_id = $fava.publish($from_phone).with_session($carol_signer).only_on_relays([$relay]).start()
wait!($carols_following.events == [$from_phone])
$late_id = $fava.publish($unfollow).with_session($carol_signer).only_on_relays([$relay]).start()
wait!($fava.publication($late_id).snapshot().record.is_terminal() == true)
assert_eq!($carols_following.events, [$from_phone])
```

The edit is published as it was built: fava does not merge the phone's list into it, and the
newer list stays. Which of the two Carol meant is the app's call, made from the list on screen.
