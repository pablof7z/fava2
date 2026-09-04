# Publication progress: exact facts, no invented finish

This illustrative app watches one durable Publication while routing and delivery change independently. It proves why current terminal deliveries are not a Publication-level terminal.

```rust
let publication = fava.publish(note).await?;
let route = publication.route().expect("implicit publication has a Route");

render(publication.current(), route.current());
loop {
    tokio::select! {
        _ = publication.changed() => render_publication(publication.current()),
        _ = route.changed() => render_route(route.current()),
    }
}
```

The fixture sequence is:

```text
r1 and r2 are acquired and receive event e1
→ r1 accepts e1; r2 refuses e1
→ both exact deliveries are terminal
→ the current Route is Settled
→ no aggregate Finished value appears
later, the live Route discovers r3
→ the same Publication durably acquires r3
→ r3 receives a new Waiting delivery for e1
→ the r1 and r2 outcomes remain inspectable
```

The design fails if terminal current deliveries or current Route settlement silently close the Publication, if `EOSE` is treated as permanent routing completion, or if a later destination misses the current event.

Fava still requires a durable terminal after work is “good enough,” but that transition is not yet designed. It needs one explicit boundary after which neither routing nor rebasing can add work and a rule for abandoning unreachable destinations. The app must not be given a `Finished` value until Fava can establish both.
