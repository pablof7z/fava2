# fava-follows

`fava-follows` interprets NIP-02 contact-list events as a live set of followed public keys. Fava
owns event selection, replacement and subscription lifetime; this crate only maps selected kind-3
tags to keys.

```rust
use std::collections::BTreeSet;

use fava::{Request, Scoped, Subscription};
use fava_follows::follows;
use fava_live::Live;
use nostr::prelude::{Filter, Kind, PublicKey};

fn notes_from_followed(scope: &Scoped, viewer: PublicKey) -> Subscription {
    let following = follows(scope, Live::fixed(BTreeSet::from([viewer])));
    let filters = following.map(|authors| {
        vec![Filter::new()
            .kind(Kind::TextNote)
            .authors(authors.iter().copied())]
    });
    scope.subscribe(Request::live(filters))
}
```

Changing the viewer's selected contact list changes `following`, so Fava refilters the same notes
subscription and its relay demand.

`followed_keys`, `follow` and `unfollow` are pure decoding and editing helpers on the ordinary
fava event-model `Event`. An app passes its current contact list (or `None` for a fresh one) and
gets back a plain `nostr::EventBuilder` it signs and publishes itself:

```rust
use fava_event_model::Event;
use fava_follows::{follow, unfollow};
use nostr::prelude::{FinalizeEvent, Keys, PublicKey};

fn toggle_follow(base: Option<&Event>, target: PublicKey, signer: &Keys, now_following: bool) -> Event {
    let builder = if now_following {
        follow(base, [target])
    } else {
        unfollow(base.expect("unfollowing requires an existing list"), [target])
    };
    builder.finalize(signer).unwrap().into()
}
```

Neither helper signs, selects, or rebases onto a newer list found later; the app publishes the
returned builder through `fava.publish` the way it does for any other event.
