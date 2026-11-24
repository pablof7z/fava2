# A relay can finish and fall out of the feed

**Source-confirmed path.** The feed derives both its relay rows and its next
older request from the list of active requests. fava-subscriptions removes a request from that
list when a relay reports that it has sent its stored results and the caller chose
`close_on_eose()`. fava-feed disables request sharing and recent-check skipping but retains that
option on the builder. A relay whose request has finished can therefore disappear from the feed's
rows and cease to be a candidate for older pages. The relay's report and the reason its request
left are separate facts from whether the feed still wants to page it.
[Feed's builder overrides](../../crates/fava-feed/src/lib.rs#L352)
[Active requests drive paging](../../crates/fava-feed/src/lib.rs#L732)
[Active requests drive relay rows](../../crates/fava-feed/src/lib.rs#L779)
[Request removal after completion](../../crates/fava-subscriptions/src/lib.rs#L303)
[User request for independent relay completion](../../docs/specs/subscriptions.md#L1055)

```mermaid
flowchart LR
    A["Relay finishes its first answer"] --> B["Subscription releases the active request"]
    B --> C["Feed no longer sees the relay in its request list"]
    C --> D["Feed has no entry from which to ask for an older page"]
```

**Advice.** First settle whether a feed should be able to page through a builder that closes each
initial request after its answer. If it should, have the owner distinguish a completed request from
a source or route that left, so the feed can retain a completed answer for paging. Keep the feed's
choice of when to ask for older events in fava-feed. This serves principles II and IV.
