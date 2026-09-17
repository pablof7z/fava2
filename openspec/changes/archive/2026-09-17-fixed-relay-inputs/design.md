## Context

See `proposal.md` for motivation and `specs/event-subscriptions/spec.md` for the behavior contract.

`SubscribeOptions::on_relays` is already a plain `BTreeSet<RelayUrl>`, and the ordinary `Subscriptions::subscribe_with` path wraps that set in `Live::fixed`. A second public entry point, `subscribe_with_live_relays`, clears the option set and supplies a caller-controlled `Live<BTreeSet<RelayUrl>>`. That second path adds a `live_on_relays` request-key discriminator, pointer-based sharing checks, a relay-set input wake, and relay reconciliation after the set changes.

`fava-simple-groups::{events_in,state_of}` are the consumers of that second path. They currently accept `Live<BTreeSet<SimpleGroup>>`, derive live group ids and host URLs, and allow an existing operation to follow group-set changes. `state_of` also observes each host's NIP-11 document; that observation is a separate live fact and must remain reactive.

The generic derived-values specification also uses relay sets in an example of wrapping fixed data as a live value. That example implies a live relay-input boundary even though the generic `Live` behavior does not depend on relay URLs.

## Goals / Non-Goals

**Goals:**

- Make every caller-specified relay set immutable for one admitted operation.
- Collapse subscription admission, identity, sharing, and network reconciliation onto the ordinary fixed-relay path.
- Make relay-dependent simple-group operations take one fixed group snapshot while keeping their event, relay-result, and NIP-11-derived outputs live.
- Preserve live filter fields and the independent live route cursor owned by routing.
- Preserve automatic follow-list and saved-group-list composition.

**Non-Goals:**

- Changing the generic `Live`/derived-value machinery or forbidding collections of relay URLs inside it.
- Freezing router-owned route results, subscription results, connection state, or NIP-11 documents.
- Changing scoped/default relay resolution, cached-event admission, NIP-29 decoding, builders, or publication routing.
- Providing deprecated names, conversion overloads, or compatibility adapters for live relay or live group inputs.

## Decisions

### 1. Keep explicit relay URLs as plain subscription state

`Subscriptions::subscribe_with` remains the only configurable subscription admission path. It captures `SubscribeOptions`, including `on_relays`, by value. The subscription core and network loop read the explicit set as plain data; they do not store it as a `Live`, register it as an `Input`, or wait on a relay-set change cursor.

Delete `Subscriptions::subscribe_with_live_relays`, `subscribe_with_relay_input`, the `live_on_relays` request-key field, the relay-set pointer comparison used for sharing, and the relay-set wake used by network reconciliation. `SubscribeOptions` already participates in `RequestKey`, so its fixed `on_relays`, routing flag, relay-work flag, account, history, and source constraint continue to distinguish shareable work. Live-filter identity checks remain because those inputs are still reactive.

The network loop continues to wake from live filter inputs and from the current route's own change cursor. Each pass unions the captured explicit URLs with the current router destinations when routing is enabled. A held route remains add-only: later router passes may add URLs, earlier router selections remain, and the captured explicit set remains unchanged. Thus this deletion removes only caller-driven relay retargeting; it does not turn a router's live route into a snapshot or change the established routing contract.

Alternative considered: keep one private method that accepts `Live<BTreeSet<RelayUrl>>` and call it only with `Live::fixed`. Rejected because it preserves the separate identity, sharing, input, and reconciliation machinery that this change removes and leaves an easy lower-owner door for restoring the prohibited behavior.

### 2. Snapshot groups at the simple-groups API boundary

Change `events_in` and `state_of` to take `BTreeSet<SimpleGroup>` by value. At entry, derive plain group-id and host-relay sets once. Construct the group filter from those fixed ids and subscribe through the ordinary fixed `SubscribeOptions::on_relays` path with routing disabled, preserving the current host-only demand behavior.

`state_of` builds a fixed list of per-host NIP-11 live values from the captured host set and collects that fixed list into a live host-key map. Its returned state remains derived from three sources: the captured groups, the live host-key map, and the subscription's live results. A reconnect or NIP-11 key change can therefore change which already observed events are authoritative, but it cannot add or remove hosts or groups.

Callers that begin with `Live<BTreeSet<SimpleGroup>>`, such as the value returned by `saved_by`, explicitly call `snapshot()` and clone the set when starting `events_in` or `state_of`. A later list change is visible through `saved_by` but has no effect until the caller starts replacement work.

Alternative considered: snapshot only the hosts while keeping live group ids. Rejected because a group is the `(host, id)` identity; splitting its fields across fixed and live lifetimes could ask fixed hosts for later groups and would violate the single fixed input rule.

### 3. Preserve generic live composition

The `Live` implementation and its fixed, mapped, combined, and collected operations do not change. The derived-values spec keeps the existing generic fixed-set guarantee and substitutes public keys for relay URLs in its example, so it no longer implies that a Fava API accepts live relay input.

Follow lists and saved-group lists also remain live compositions that follow every change of their inputs. Only operations that derive relay demand from a chosen group set—`events_in` and `state_of`—take a fixed snapshot. Their event results and NIP-11-dependent state remain live.

### 4. Make the public break explicit throughout the repository

Update `fava-simple-groups` tests, its README and crate documentation, the architecture API and NIP-29 documents, and the simple-groups/reactive-feed examples to pass fixed sets. Examples that intentionally follow a saved group list must show the operation boundary by snapshotting before starting the operation. The simple-groups qualification flow must drop the old `state_of` operation and start a new one from a fixed snapshot instead of mutating a group set behind one `state_of` value.

Do not add `Into`-based overloads, alternate function names, or deprecated forwarding methods. A downstream compile error at a live relay/group argument is the intended migration signal.

## Risks / Trade-offs

- **A network loop can accidentally stop observing router changes when the explicit-relay input is removed.** → Keep the route's existing live change cursor independent of request-input wakes and prove that a later router-selected URL is added beside the retained earlier router selection and unchanged explicit relay.
- **Subscription sharing can merge work with different explicit relay sets after removing the live-relay discriminator.** → Keep the complete fixed `SubscribeOptions` in `RequestKey` and test that equal fixed options share while different `on_relays` sets do not.
- **Freezing group membership could accidentally freeze authoritative host-key changes.** → Build the host list once but keep every selected host's `nip11()` value in the derived inputs; retain the host-key-change test.
- **Existing consumers no longer update a group view automatically when a saved list changes.** → This is the intended ownership boundary: callers observe the list and explicitly replace the operation when they want a new snapshot.
- **The relay-input subtraction can accidentally narrow unrelated live composition.** → Preserve the existing live-filter, follow-list, saved-list, live-result, route, and NIP-11 guarantees verbatim where they do not depend on a live relay set.

## Migration Plan

Land the subscription deletion, simple-groups signature changes, repository caller migrations, and documentation updates together so no compatibility interval is required. Downstream callers replace a live group argument with an owned snapshot, for example `groups.snapshot().as_ref().clone()`, and start new work after later group changes when desired. Rollback is a source revert of this atomic change; there is no persisted-data migration.
