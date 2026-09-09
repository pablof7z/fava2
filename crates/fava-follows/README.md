# fava-follows

`fava-follows` supplies ordinary NIP-02 follow-list query constructors and
lossless explicit-base edits. It owns no account selection, subscription, or
publication lifecycle.

```rust,ignore
use fava_accounts::Accounts;
use fava_follows::{follow_list, followed_by, followed_keys};
use fava_queries::Query;

let selected = Query::live(accounts.live()).filter_map(|snapshot| snapshot.current());
let lists = follow_list(selected.clone());
let authors = followed_by(selected);

// For an already available event, decode only a kind-3 contact list.
let keys = followed_keys(&contact_list);
```

The selected-account branch is composed directly from `Accounts::live()`.
Malformed `p` rows are ignored while readable rows continue to contribute.
`followed_keys` returns no keys for events that are not kind-3 contact lists,
so ordinary `p` mentions never become follows.
`follow` and `unfollow` require an explicit accepted `EventRecord` base and
preserve its content, unreadable rows, and unrelated tags. They return a fresh
builder without a timestamp unless the caller explicitly selects one.
