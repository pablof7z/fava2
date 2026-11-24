# An unchanged subscription demand still wakes feed readers

**Confirmed extra work.** The subscription owner compares the new and old per-relay filter
sets. That comparison decides whether to record a recent check or replace a close-on-EOSE
request. The ordinary path still clones the unchanged filters and schedules `Req::set_filters`.
The subscription also publishes a fresh request list. The feed rebuilds per-request watchers on
that wake because the live list signal does not say which request changed. This happens even if
the underlying relay implements a cheap equality return.
[Subscription comparison and move](../../../../crates/fava-subscriptions/src/lib.rs#L726-L752) ·
[Subscription projection](../../../../crates/fava-subscriptions/src/lib.rs#L303-L316) ·
[Refresh publishes unconditionally](../../../../crates/fava-subscriptions/src/lib.rs#L790-L814) ·
[Feed watcher rebuild](../../../../crates/fava-feed/src/lib.rs#L619-L633)

The relay-level equality path has its own excess work. `Req::set_filters` also has a direct
caller in the terminal so that operation should be cheap independently of this caller. A
close-on-EOSE request may still need to update the pre-narrowing filter set even when its
sent filters stay equal. That is a separate subscription fact.
[Relay-level finding](../relay/unchanged-relay-requests-still-rebuild-status.md) ·
[Direct terminal caller](../../../../examples/fava-repl/modules/fava_relay/requests.rs#L89-L103)

**Advice.** Let `fava-subscriptions` apply request moves only when the sent filters differ and
publish the active list when that view changes. Keep idempotence at the `fava-relay` entry
point for other callers and keep the independent progress and connection signals. Check the
feed's page reconciliation after narrowing, router additions and a relay's EOSE before removing
any wake that consumers rely on today.
