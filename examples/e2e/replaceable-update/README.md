# replaceable-update

Editing a follow list, driven from a REPL. You follow an author's list, build an
edit from the list you see (`follow` or `unfollow` keeps its content, unreadable
rows, unknown tags and their order), and publish it. A follow list is replaceable: if
someone else's newer list lands between the build and the publish, that list wins and
your edit is not merged into it. The commands are the shared ones of
[`e2e-repl`](../../crates/e2e-repl/README.md) plus `/follow`.

```sh
examples/e2e/replaceable-update/run.sh                                # a person types
examples/e2e/replaceable-update/run.sh < examples/e2e/replaceable-update/scripts/update.txt
```

`run.sh` starts the fixture relay and gives its address to the REPL as
`$env.FAVA_E2E_RELAY_URL`.

## A session

```text
> /scope apply --relay $env.FAVA_E2E_RELAY_URL
> $me = /key generate
> $dave = /key generate
> /account add-signer $me.secret_key
> /account select $me.public_key
> $base = /event publish "" --kind 3 --relay $env.FAVA_E2E_RELAY_URL
> /follow winner $me.public_key $base.event_id
> $edit = /follow add $me.public_key $dave.public_key
{"edit":1,"content":"","tags":[["p","<dave hex>"]]}
> $sent = /follow publish $edit.edit --relay $env.FAVA_E2E_RELAY_URL
> /follow winner $me.public_key $sent.event_id
```

`/follow winner` waits until the event you name is the one list shown and its signature
checks; that is the list the next `/follow add` or `/follow remove` builds from. An edit
carries no timestamp, so publishing stamps it now; `--created-at` fixes it.

## The Rust behind it

The list is a subscription; the edit is a pure function of the record it shows:

```rust
let lists = follow_lists(&fava, Live::fixed(BTreeSet::from([author])))?;
let selected: EventRecord = /* the one record lists.live().snapshot().events shows */;
let edit = follow(Some(&selected), [kept, added]);   // or unfollow(&selected, [removed])
let publication = fava.scoped(scope).publish(edit)?; // the complete event, later
```

The relay every list is read from is one call, which `/scope apply` makes:

```rust
fava.apply(Scope {
    sources: Sources { exclusive_relays: Update::set(Some(relays)), ..Sources::default() },
    ..Scope::default()
});
```

Waiting for a winner is `e2e_repl::wait_until(&mut live, |results| ...)` over the
subscription's results.

## Commands

```text
/follow winner <author> <event>
/follow add <author> <key>...
/follow remove <author> <key>...
/follow publish <edit> --relay <url>... [--as <public_key>] [--created-at <seconds>] [--tags ...]
```

Plus `/key`, `/account`, `/event` and `/scope apply` from `e2e-repl`.

## Automated run

`scripts/update.txt` runs two scenarios, each with a fresh author. In the first, a list
with opaque content, an unreadable `p` row, a hint on a readable one and duplicate unknown
tags is edited with `add`; the edit keeps every row in order, appends the new key, and wins
when published with the time of publishing. In the second, an edit built with `remove` is
published at a fixed time after a competing list from the same author landed at a later
one: the relay accepts the edit, the competitor stays the one list shown, and the edit is
the complete event it was built as, with the base's content and tags and none of the
competitor's.

Cargo: `cargo test -p fava2-replaceable-update --test e2e`. Bazel:
`//examples/e2e/replaceable-update:e2e`. Both pipe `scripts/update.txt` to the binary under
`run-supervised.py` with the `ordinary` profile, so a person runs what the suite checks. The
profile gives one relay that accepts kind 3, replaces it, and answers subscriptions with
EOSE.
