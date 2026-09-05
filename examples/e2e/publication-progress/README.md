# Publication progress: exact terminality

This illustrative app contrasts a fixed destination set with live routed work.

An explicit Publication can become terminal without being successful:

```rust
let publication = fava.to([r1, r2]).publish(note).await?;
loop {
    let state = publication.current();
    if let PublicationsCondition::Failed(failure) = &state.condition {
        return Err(report_and_restart(failure));
    }
    if state.is_terminal() {
        render_exact_outcomes(state);
        break;
    }
    publication.changed().await;
}
```

The fixed sequence is:

```text
r1 accepts e1; r2 refuses e1
→ both exact deliveries are terminal
→ PublicationState::is_terminal() is true
→ PublicationState::all_destinations_accepted() is false
```

A stopped local delivery has the same terminal-but-not-accepted shape. Relay silence remains `Waiting`, so neither predicate becomes true. `to([])` becomes terminal only after materialization is accepted or ends; it is never reported as all destinations accepted.

A routed Publication remains open even when every current delivery is terminal:

```rust
let publication = fava.publish(note).await?;
let route = publication.route().expect("implicit publication has a Route");

render(publication.current(), route.current());
loop {
    tokio::select! {
        _ = publication.changed() => {
            let state = publication.current();
            if let PublicationsCondition::Failed(failure) = &state.condition {
                return Err(report_and_restart(failure));
            }
            render_publication(state);
        }
        _ = route.changed() => render_route(route.current()),
    }
}
```

```text
r1 and r2 are acquired and receive event e1
→ r1 accepts e1; r2 refuses e1
→ both exact deliveries are terminal
→ the current Route is Settled
→ PublicationState::is_terminal() remains false
later, the live Route discovers r3
→ the same Publication durably acquires r3
→ r3 receives a new Waiting delivery for e1
→ the r1 and r2 outcomes remain inspectable
```

A PublicationStore failure wakes the same handle but makes no Publication terminal. The app reports the owner failure and reconstructs from a reopened store; it never waits, retries, or resumes that owner in place.

The design fails if terminality implies success, owner failure becomes terminality, an empty destination set implies acceptance, silence creates an ending, current Route settlement closes routed work, or a later routed destination misses the exact event.
