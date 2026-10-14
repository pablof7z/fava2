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
