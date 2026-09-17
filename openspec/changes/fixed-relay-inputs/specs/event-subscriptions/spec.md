## RENAMED Requirements

### Requirement: Filter set fields can be live and relay inputs are fixed
- FROM: `Filter set fields and extra relays can be live`
- TO: `Filter set fields can be live and relay inputs are fixed`

## MODIFIED Requirements

### Requirement: Filter set fields can be live and relay inputs are fixed
A subscription's filters SHALL accept live sets for `ids`, `authors`, `kinds` and single-letter tags. When a live set changes, the subscription SHALL yield the matches that the new values add and the removal of the matches that the removed values drop, and SHALL ask relays for the added values. A live set that is empty SHALL match nothing and open no REQ.

A subscription SHALL accept caller-specified relay URLs only as a plain fixed set captured when the work starts. The fixed set SHALL augment router-selected URLs when routing is enabled, or be the only relay input when routing is disabled. No Fava API SHALL accept a live relay set. Later changes to the caller's source collection SHALL NOT retarget existing work; the caller SHALL start a new operation to use different explicit relay URLs. Router-owned route changes SHALL retain add-only semantics while a route is held: newly selected URLs SHALL be added, earlier router selections SHALL remain, and the captured explicit set SHALL remain unchanged. Explicit relay selection SHALL decide which relays are asked, not which cached events match.

#### Scenario: Following Dave
- **WHEN** a subscription to kind-7 reactions takes its authors from the live set of people Alice follows, and Alice follows Dave
- **THEN** the subscription yields Dave's cached reactions and asks Dave's relays for his reactions

#### Scenario: Unfollowing Eve
- **WHEN** Alice unfollows Eve
- **THEN** the subscription yields the removal of each of Eve's reactions

#### Scenario: Reading only from group hosts
- **WHEN** a subscription starts reading only from a fixed set of its groups' hosts containing H
- **THEN** H is asked, no router is consulted, and no other relay is asked
- **AND** later changes to the caller's group collection do not retarget the subscription

#### Scenario: Nothing liked yet
- **WHEN** a subscription's `ids` come from a live set that is empty
- **THEN** it matches nothing and no relay is asked

### Requirement: Protocol crates return live values
Follow lists and NIP-29 saved-group lists SHALL be offered as live values built from subscriptions, and composing those lists SHALL follow every change of their inputs. A relay-dependent NIP-29 operation over a group set SHALL accept a plain fixed group set, derive its group filters and host relay URLs when the operation starts, and SHALL NOT follow later group or host changes. A caller with a live group list SHALL snapshot that list and start new work when it wants a changed set.

Results of the fixed-group operation SHALL remain live as matching events arrive or disappear, relay results change, or the fixed hosts' NIP-11 documents change. Relay-authored group state SHALL be built only from events authored by the host relay's current NIP-11 `self` key.

#### Scenario: Switching accounts in the group feed
- **WHEN** an app derives follows and saved groups from the current account, starts group-state work from a snapshot of Alice's groups, and the current account switches from Alice to Bob
- **THEN** the follow list and saved-group list become Bob's with no app code reacting to the switch
- **AND** the existing group-state work remains on Alice's captured groups until the app starts new work from a snapshot of Bob's groups

#### Scenario: The host's key changes
- **WHEN** the host relay's document changes from key A to key B
- **THEN** the group's state is built from events authored by key B and no longer from events by key A
