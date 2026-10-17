# fava-events

Shared event facts and synchronous producer input. Relay and Publications use injected
`fava_event_model::RecordSink` callbacks; Fava only assembles the owners.

`Events::new(cache, output)` takes a required `Arc<dyn EventCache>` and a shared
`ChangeSink`. `update(record)` reads named cache facts, merges signature and relay
information, identifies supersession/deletion, makes the cache input readable, and emits one
`EventChange`. The callback runs after the Events mutation lock is released.

Supersession is distinct from deletion and expiry: latest-version views drop the prior version,
while an explicit-ID view can retain its named body. Events sends supplied coordinate winners to
storage, so writing an older body never promotes it to current. Physical retention belongs to
the backend; this is not an archive guarantee.

`seed(filters, pending)` delegates candidate matching to the cache and a borrowed
unfinished-publication reader. It returns `CacheRead` for Observations' final selection.
`support(names)` resolves named bodies, relay facts, deletions and coordinate winners.
Events holds no second filter matcher, body-query store or view registration.

Events schedules ingested and seeded expiry IDs using one worker and ID/deadline metadata.
Expiry sends hard removals to the cache and Observations without waiting for new input.
It performs no signature/id validation; the receiving input edge owns that.

`fava-observations` owns views, final matching, admission, ordering, limits and delivery.
`fava-subscriptions` uses routing and manages per-relay demand.

