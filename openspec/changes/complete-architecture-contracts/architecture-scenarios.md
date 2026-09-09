# Runnable architecture scenarios

The consumer `examples/e2e/*/main.rs` files remain illustrative API sketches.
They are not completion proof. The scenarios below run against production
owners through Cargo's registered `fava` and `fava-relays` test crates and the
matching Bazel `rust_test` targets.

| Scenario | Registered Cargo test | Registered Bazel target | Assertions exercised |
| --- | --- | --- | --- |
| Reactive groups | `fava::tests::one_handle_follows_saved_groups_to_host_state_through_fixture_transport` | `//crates/fava:tests` | Retained subscription identity, host-scoped group bindings, demand retraction, accepted nested-query event and current-state rereads. |
| Routed read | `fava::tests::explicit_read_scopes_never_invoke_a_router_but_routed_demand_does`; `fava::tests::outbox_route_keeps_identity_through_live_absence_empty_and_late_lists` | `//crates/fava:tests`, `//crates/fava-router-hints:routed_reads` | Explicit bypass, one retained Route, source progress distinctions and later same-route discovery. |
| Staged publication | `fava::tests::routed_publication_stages_app_and_outbox_destinations_then_delivers_late_recipient` | `//crates/fava:tests` | r1/r2/r3 acquisition, later r4 discovery, one immutable event id and demand after durable acquisition. |
| Authentication | `fava::tests::authentication_policy_signs_a_nip42_response_through_accounts`; `fava::tests::authentication_waits_for_the_selected_account_to_become_available`; `fava_relays::tests::accepted_authentication_recreates_the_exact_waiting_read_and_send` | `//crates/fava:tests`, `//crates/fava-relays:tests` | Exact AUTH frame, shared read/send resumption, account availability reattachment and Relays-owned wire retry. |

The fixture runtime observes `Effect` values produced by the production Fava
assembly and returns only the corresponding qualified public completions. It
does not inspect or mutate private owner state. Cargo invokes individual names
with `tools/cargow test -p <crate> <name> --locked`; Bazel executes the named
`rust_test` targets above. The full registered suite is `tools/bazelw test
//:all`.
