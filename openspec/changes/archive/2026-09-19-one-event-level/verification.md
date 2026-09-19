# One event level verification

## Result

All 68 scenarios in the four delta specs have direct source-backed test proof.
No scenario is missing or unproven.

The focused gate ran against source fingerprint
`58b5284727855271687b654ceb40b630997b67ddf491bcc1ec580727a1a7bacb`:

```text
NEXTEST_HIDE_PROGRESS_BAR=1 tools/cargow nextest run \
  -p fava-event-model -p fava-events -p fava-publications \
  -p fava-publications-redb -p fava-subscriptions -p fava -p fava-follows \
  -p fava-router-outbox -p fava-router-hints -p fava-relay \
  --all-targets --locked --offline --status-level fail

Summary [174.965s] 353 tests run: 353 passed, 11 skipped
```

The 11 skips are the declared benchmark tests. The command exited 0.

## Scenario proof

### `event-ingest` — 6/6

| Scenario | Exact test proof |
| --- | --- |
| A queued builder is visible but not accepted | `crates/fava/src/lib.rs::queued_builder_is_visible_but_no_event_frame_precedes_verification` |
| Repost requires a verified target | `crates/fava-publications/src/lib.rs::ordinary_targets_accept_local_placeholders_but_repost_targets_verify` |
| A queued Event can still be referenced | `crates/fava-publications/src/lib.rs::ordinary_targets_accept_local_placeholders_but_repost_targets_verify` |
| The same note from five relays | `crates/fava-events/tests/ingest.rs::same_note_from_five_relays_is_verified_and_streamed_once` |
| A forged signature | `crates/fava/src/lib.rs::forged_equal_id_copy_does_not_restream_or_hide_retained_publication`; `crates/fava-events/tests/ingest.rs::forged_signature_is_refused_without_storage_or_streaming` |
| A stale replaceable | `crates/fava-events/tests/ingest.rs::older_profile_arriving_late_is_not_verified_saved_or_streamed` |

### `event-subscriptions` — 41/41

#### One event level answers every observation — 12/12

| Scenario | Exact test proof |
| --- | --- |
| Four operations see one level | `crates/fava-subscriptions/src/lib.rs::query_count_watch_and_subscribe_observe_the_same_level` |
| Watching asks no relay | `crates/fava/src/lib.rs::watch_ignores_default_route_and_relay_demand` |
| A watch follows a live filter | `crates/fava-subscriptions/src/lib.rs::live_filter_levels_match_query_count_watch_and_subscribe` |
| Router metadata does not inherit app source defaults | `crates/fava-router-outbox/tests/outbox.rs::a_newer_list_from_anywhere_changes_the_next_picks_without_asking_the_indexer`; `crates/fava-router-outbox/tests/outbox.rs::a_queued_relay_list_updates_routing_through_the_fava_event_level`; `crates/fava/src/lib.rs::watch_ignores_default_route_and_relay_demand` |
| A newer relay list replaces the old one | `crates/fava-subscriptions/src/lib.rs::relay_list_replacement_and_older_late_events_agree_across_all_operations` |
| An older version arrives late | `crates/fava-subscriptions/src/lib.rs::relay_list_replacement_and_older_late_events_agree_across_all_operations` |
| Deletion | `crates/fava-follows/src/lib.rs::offline_replacement_and_deletion_share_one_event_level` |
| Accepted support prevents local resurrection | `crates/fava-subscriptions/src/lib.rs::cache_on_support_affects_a_publication_but_only_caller_matches_enter_output`; `crates/fava-subscriptions/src/lib.rs::cache_free_support_hides_deleted_and_replaced_publications` |
| Accepted truth controls filtering for an equal claimed id | `crates/fava-subscriptions/src/lib.rs::accepted_equal_id_body_controls_public_filtering_and_unites_sources` |
| Expiration keeps live and snapshot reads equal | `crates/fava-subscriptions/src/lib.rs::retained_expiration_uses_one_deadline_and_emits_one_removal` |
| Opening while notes arrive | `crates/fava-subscriptions/src/lib.rs::forty_gap_free_openings_cover_exact_coordinate_and_deletion_support_races` |
| Nothing polls | `crates/fava-subscriptions/src/lib.rs::shared_query_refreshes_one_publication_edge_and_never_polls_the_owner`; `crates/fava-subscriptions/src/lib.rs::opening_reads_publications_once_when_no_owner_edge_is_raised` |

#### A subscription streams its results — 6/6

| Scenario | Exact test proof |
| --- | --- |
| Cached first, then the network | `crates/fava-subscriptions/tests/stream.rs::scenario_cached_first_then_the_network` |
| A publication is not a second result kind | `crates/fava-subscriptions/src/lib.rs::one_stream_uses_event_record_for_accepted_and_queued_notes` |
| A relay joins the request | `crates/fava-subscriptions/tests/stream.rs::scenario_a_relay_joins_the_request` |
| The route drops a relay | `crates/fava-subscriptions/tests/stream.rs::scenario_the_route_drops_a_relay` |
| Two relays send the same event | `crates/fava-subscriptions/tests/stream.rs::scenario_two_relays_send_the_same_event`; `crates/fava-subscriptions/src/lib.rs::active_watch_delivers_equal_id_source_enrichment` |
| A result is replaced | `crates/fava-subscriptions/tests/stream.rs::scenario_a_result_is_replaced` |

#### A subscription's current results can be read at any time — 10/10

| Scenario | Exact test proof |
| --- | --- |
| Current results equal query | `crates/fava-subscriptions/src/lib.rs::live_filter_levels_match_query_count_watch_and_subscribe`; `crates/fava-subscriptions/src/lib.rs::relay_list_replacement_and_older_late_events_agree_across_all_operations` |
| What was asked where | `crates/fava-subscriptions/tests/stream.rs::scenario_what_was_asked_where` |
| Waiting for relay R | `crates/fava-subscriptions/tests/stream.rs::scenario_waiting_for_relay_r` |
| Waiting for an offline relay | `crates/fava-subscriptions/tests/stream.rs::scenario_waiting_for_an_offline_relay` |
| Different relays in different states | `crates/fava-subscriptions/tests/stream.rs::scenario_different_relays_in_different_states` |
| All stored events received | `crates/fava-subscriptions/tests/stream.rs::scenario_all_stored_events_received` |
| Connection drops after EOSE | `crates/fava-subscriptions/tests/stream.rs::scenario_connection_drops_after_eose` |
| No relay work is complete | `crates/fava-subscriptions/src/lib.rs::query_count_watch_and_subscribe_observe_the_same_level` |
| A relay refuses the request | `crates/fava-subscriptions/tests/stream.rs::scenario_a_relay_refuses_the_request` |
| A reader attaches after refusal | `crates/fava-subscriptions/src/lib.rs::a_reader_attached_after_closed_gets_current_records_then_retained_closed` |

#### Every publication enters the event level at once and keeps its identity — 13/13

| Scenario | Exact test proof |
| --- | --- |
| Offline publish | `crates/fava-follows/src/lib.rs::offline_replacement_and_deletion_share_one_event_level` |
| Signing updates the same record | `crates/fava-follows/src/lib.rs::offline_replacement_and_deletion_share_one_event_level`; `crates/fava/tests/shutdown_release.rs::zero_signature_publication_restarts_and_completes_on_one_event_level` |
| Following someone offline | `crates/fava-follows/src/lib.rs::offline_replacement_and_deletion_share_one_event_level` |
| Signing fails | `crates/fava/src/lib.rs::signing_failure_remains_visible_through_watch_and_subscribe` |
| Event input uses the same path | `crates/fava-publications/src/lib.rs::signed_event_never_needs_an_account_and_keeps_exact_identity`; `crates/fava-publications/src/lib.rs::every_admitted_input_exposes_one_mandatory_event`; `crates/fava-subscriptions/src/lib.rs::one_stream_uses_event_record_for_accepted_and_queued_notes` |
| No signer refuses all-zero admission | `crates/fava/src/lib.rs::no_signer_zero_event_refusal_never_enters_or_wakes_the_level` |
| Failure does not hide caller intent | `crates/fava/src/lib.rs::publication_acceptance_failure_keeps_the_retained_event_visible`; `crates/fava/src/lib.rs::signing_failure_remains_visible_through_watch_and_subscribe` |
| Stop ends work, not visibility | `crates/fava/src/lib.rs::stopping_a_publication_keeps_its_event_visible_and_ignores_a_late_answer` |
| Acceptance enriches one record | `crates/fava-subscriptions/src/lib.rs::active_watch_delivers_equal_id_source_enrichment` |
| Verified truth wins an equal claimed id | `crates/fava-subscriptions/src/lib.rs::accepted_equal_id_body_controls_public_filtering_and_unites_sources` |
| Queued deletion applies immediately | `crates/fava-follows/src/lib.rs::offline_replacement_and_deletion_share_one_event_level` |
| Ephemeral publication remains current | `crates/fava-subscriptions/src/lib.rs::retained_ephemeral_publication_is_current` |
| Restart preserves the level | `crates/fava/tests/shutdown_release.rs::restart_preserves_failed_accepted_and_stopped_publications_on_one_level` |

### `observable-states` — 9/9

| Scenario | Exact test proof |
| --- | --- |
| Event exists before signing | `crates/fava-publications/src/lib.rs::every_admitted_input_exposes_one_mandatory_event` |
| No signer means no publication | `crates/fava-publications/src/lib.rs::unsigned_selected_account_without_a_signer_is_not_admitted` |
| Signing changes only the signature | `crates/fava-publications/src/lib.rs::a_placeholder_event_keeps_its_id_and_body_through_signing` |
| Failure retains the event | `crates/fava-publications/src/lib.rs::invalid_nonzero_signature_fails_acceptance_without_changing_the_retained_event`; `crates/fava-publications/src/lib.rs::a_signing_failure_retains_the_placeholder_event` |
| Stop retains the event | `crates/fava-publications/src/lib.rs::stop_retains_event_destinations_and_answers_and_survives_restart` |
| Dropped connection during delivery | `crates/fava-relay/src/tests.rs::a_send_is_written_again_after_a_drop_and_after_no_answer`; `crates/fava-publications/src/lib.rs::explicit_relay_silence_stays_waiting_and_nonterminal` |
| Refusal survives a restart | `crates/fava-publications-redb/src/lib.rs::a_relay_refusal_and_its_message_survive_a_reopen` |
| Every destination answers | `crates/fava-publications/src/lib.rs::explicit_terminality_uses_only_the_fixed_exact_delivery_set` |
| Storage failure | `crates/fava-publications/src/lib.rs::aborted_acceptance_has_an_attempted_id_but_no_visible_fact` |

### `scoped-fava-defaults` — 12/12

| Scenario | Exact test proof |
| --- | --- |
| Active demand differs from admitted sources | `crates/fava/src/lib.rs::subscription_demand_relays_and_admitted_relays_are_independent` |
| A queued local record follows the same source rule | `crates/fava-subscriptions/src/lib.rs::cache_free_source_admission_is_uniform_across_operations` |
| Exclusive relays do not filter publication destinations | `crates/fava/src/lib.rs::scoped_publication_resolves_explicit_routed_exclusive_and_refuses_disabled_relay_work` |
| Unrouted work with no relay is refused | `crates/fava-publications/src/lib.rs::publish_refuses_every_missing_delivery_path_before_any_other_effect` |
| Routed-empty work is admitted | `crates/fava/src/lib.rs::routed_empty_enters_before_return_and_refusals_do_not_wake_the_level`; `crates/fava-publications/src/lib.rs::routed_empty_publication_is_admitted` |
| The missing path is reported before other publish errors | `crates/fava-publications/src/lib.rs::no_delivery_path_precedes_account_signer_closed_and_failed_errors` |
| The ordinary facade refuses after the defaults are applied | `crates/fava/src/lib.rs::routed_empty_enters_before_return_and_refusals_do_not_wake_the_level` |
| A persisted path-less publication does not load | `crates/fava-publications-redb/src/lib.rs::unrouted_empty_persisted_publication_is_refused_without_modification` |
| Cache-free query still sees the publishing queue | `crates/fava-subscriptions/src/lib.rs::cache_free_query_still_reads_a_retained_publication` |
| Cache-free support still prevents resurrection | `crates/fava-subscriptions/src/lib.rs::cache_free_support_hides_deleted_and_replaced_publications` |
| History-free relayless subscription observes another operation | `crates/fava/src/lib.rs::history_free_relayless_subscription_observes_future_allowed_relay_events` |
| Expanded filters do not backfill history | `crates/fava-subscriptions/src/lib.rs::cache_free_filter_expansion_skips_caller_history_while_publication_support_grows` |

## Final-rereview corrections and cross-cutting proof

The final subscription rereview's formerly weak scenarios are now covered by the
current source, not by inferred behavior:

- Scenario 2: `watch_ignores_default_route_and_relay_demand` proves that a
  watch-only observer creates neither relay demand nor route demand.
- Scenario 9: `accepted_equal_id_body_controls_public_filtering_and_unites_sources`
  proves that the verified accepted body controls filtering and that the one
  record unites local and relay sources.
- Scenario 12: `shared_query_refreshes_one_publication_edge_and_never_polls_the_owner`
  and `opening_reads_publications_once_when_no_owner_edge_is_raised` prove one
  edge-driven refresh and no owner polling.
- `opening_edges_reread_exact_coordinate_and_deletion_support` proves that an
  opening rereads exact-id, replaceable-coordinate, and deletion support races.
- `publication_progress_only_edge_skips_refilter_and_full_level_scan` proves
  progress-only publication edges avoid both refiltering and a full-level scan.
- `ongoing_production_index_matches_oracle_for_add_remove_limit_source_replace_and_expiry`
  checks the production incremental index against an independent oracle through
  additions, removals, limits, source rejection, replacement, and expiry.
- `production_level_uses_nostr_tie_order_for_replacements_and_limits` proves
  the replacement and limited-result ordering oracle uses Nostr ordering.

## Active-change compatibility audit

Every change returned by `openspec list --json` was inspected. No other active
change modifies any of the four requirements replaced by `one-event-level`.

| Change | Compatibility result |
| --- | --- |
| `outbox-lookup-memory` | Compatible. Its reconciled router consumes the public one-event level: retained knowledge uses a no-demand `watch`; missing-key lookup uses `subscribe` with fixed indexers. It creates no alternate event owner or event stream. |
| `event-ingest-matching` | Compatible. It adds accepted-ingest verification, matching, batching, and incremental-cost requirements while explicitly sharing Event and Publication identity. It does not replace the event-level requirements. |
| `e2e-account-repl` | Compatible. It adds a public-API consumer and an account-level watch; its read and publish commands consume existing Fava behavior and define no alternate event level. |
| `subscription-demand-composition` | Compatible. It changes relay demand, held REQs, relay status, and route release. Its no-relay watch case agrees with the no-demand one-event-level scenario. |
| `relay-req-current-state` | Compatible. It requires a REQ to hand relay events to the app's one event owner and forbids a REQ-owned event stream. |
| `direct-event-decode` | Compatible. The completed change has `skip_specs: true` and changes wire decoding only; it has no delta requirement competing with these replacements. |
| `remove-legacy-destination-reasons` | Compatible. It narrows publication destination persistence and does not alter event identity, visibility, or observation. |
| `remove-nip50-search` | Compatible. It removes NIP-50 search semantics and adjusts filter/REQ behavior without modifying any replaced one-event-level requirement. |

## Strict OpenSpec validation

```text
$ openspec validate one-event-level --strict
Change 'one-event-level' is valid
exit 0

$ openspec validate --all --strict
- Validating...
✓ spec/derived-values
✓ change/direct-event-decode
✓ change/e2e-account-repl
✓ spec/event-cache
✓ spec/event-ingest
✓ change/event-ingest-matching
✓ spec/event-subscriptions
✓ spec/observable-states
✓ change/one-event-level
✓ change/outbox-lookup-memory
✓ spec/relay-access
✓ change/relay-req-current-state
✓ change/remove-legacy-destination-reasons
✓ change/remove-nip50-search
✓ spec/scoped-fava-defaults
✓ change/subscription-demand-composition
Totals: 16 passed, 0 failed (16 items)
exit 0
```
