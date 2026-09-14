# fava-scope

Immutable operation context shared by Fava's public facade and orchestration
owners.

A `Scope` is partial: each set axis replaces the same axis in an outer scope,
while each unset axis is inherited. Resolving the root uses the cache, selects
relays through routing, admits matching events from any source, and leaves the
account unset.

- `account` selects an account.
- `via` selects exact acquisition relays without changing visibility.
- `only` selects exact acquisition relays and restricts visibility to those
  relays plus locally accepted events.
- `no_relays`, `no_cache`, and `local_only` set their named axis only.

The crate is a leaf: it depends only on `nostr` and owns no runtime, stores, or
application resources.
