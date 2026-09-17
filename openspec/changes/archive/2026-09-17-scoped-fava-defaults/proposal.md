## Why

Fava currently spreads operation context across facade wrappers, request relay
selectors, and policy-shaped scope values. That duplicates operation paths and
makes it impossible to change the defaults used by future ordinary calls
without teaching every operation whether it was invoked through a special
wrapper.

## What Changes

- Add a cloneable `FavaHandle` carrying one resolved operation context and
  shared access to the existing Fava owners.
- Add `Fava::scoped(scope)` to snapshot the current defaults, merge a partial
  `Scope`, and return an independent handle.
- Add `Fava::apply(scope)` to atomically merge a partial `Scope` into the
  defaults used by future ordinary calls.
- Make ordinary `Fava` operations snapshot those defaults and call the same
  `FavaHandle` implementations as explicitly scoped calls.
- Define one context with `account` and nested
  `sources { relays, on_relays, exclusive_relays, cache, routing }`.
- Represent relay selections as plain `RelayUrl` sets captured in the handle.
- Let `exclusive_relays` supply `on_relays` when the latter is omitted.
  Supplying either relay field defaults routing to false unless the same Scope
  explicitly enables it.
- Let `cache = false` skip historical reads while watches and subscriptions
  continue observing eligible future admissions.
- Carry a scoped account into signing, unsigned publication, and required
  relay-read authentication without changing the current account.
- Keep protocol-specific reactive relay ownership below the Fava facade rather
  than making Scope live or restoring relay selectors on Request.
- **BREAKING:** remove `with_account`, `ActingAs`, `to`, `WriteAt`, public
  `Request::from`/`only_from`, the old scope policy enums, and every
  field-specific contextual shorthand without compatibility aliases.

## Capabilities

### New Capabilities

- `scoped-fava-defaults`: shared mutable defaults, independent scoped handles,
  source selection, and one operation path for ordinary and scoped calls.

### Modified Capabilities

None.

## Impact

- Affects `fava`, `fava-scope`, Events watch/source filtering,
  Subscriptions relay demand, Publications destination resolution, RelayPool
  account-bound connections, and repository callers of the removed APIs.
- Keeps Accounts, Events, Subscriptions, Publications, Routing, RelayPool, and
  authentication policy as the existing lifecycle owners.
- Keeps `fava-scope` a value-only crate over `nostr`; Scope does not own
  relay connections or reactive relay state.
- Is the authoritative replacement for the scoped/default-facade portion of
  the broader `scoped-operations` change.
