## 1. Shared destination-aware membership

- [x] 1.1 Extend the internal publication-level projection with destination membership derived from current Publications snapshots, unioned by event ID; verify multiple retained publications contribute all intended relays without adding relay provenance.
- [x] 1.2 Replace the blanket local exception with the shared actual-source-or-intended-destination rule and keep admission before existing event reduction; verify matching, nonmatching, empty-exclusive and unrestricted reads, including a newer replacement intended only for another relay.
- [x] 1.3 Make destination-only publication changes reevaluate affected events while avoiding accepted-support refiltering when its filters are unchanged; verify an already-open observer receives a previously excluded publication after a matching destination is acquired, and compare with a fresh read at that revision.

## 2. Facade and observable behavior

- [x] 2.1 Remove the facade's unconditional Local admission and use the destination-aware event level for query, count, watch and subscribe; verify pre-signing/pre-acceptance visibility for intended relays and exclusion of bare local acceptance without matching intent, with cache and relay work disabled as well.
- [x] 2.2 Verify retained intent across signing, acceptance, relay answers, failure, stopping and publication-store reopening using the existing owner lifecycle; verify no intent-only operation invents Source::Relay and current write destination intersection stays unchanged.
- [x] 2.3 Reconcile comments and crate READMEs that claim blanket local admission, run the documented targeted package/facade checks, and verify all scenarios in the delta are covered. No compatibility code, new feature flag, storage migration or group-helper change is added.

## Verification

- Bazel package tests for `//crates/fava-subscriptions/... //crates/fava/...`: all 11 targets passed across the package run and isolated rerun of `:stream`. The initial stream run exceeded its existing 15 ms relay-release bound (22.891 ms); the rerun passed without changing that test.
- Final-tree tests for `//crates/fava-subscriptions:tests //crates/fava:tests //crates/fava:scoped_api` passed: 56 subscription unit tests and 29 facade unit tests, plus the scoped API target.
- Formatting and Clippy passed for those three changed Rust targets. Wider package formatting/Clippy checks remain blocked by pre-existing issues in untouched `crates/fava/tests/shutdown_release.rs`: formatting at line 284, a redundant clone at line 444 and a redundant unit-variant pattern at line 858. No shutdown test code was changed.
- All Bazel commands used `--repository_disable_download --disk_cache=` after dependency preparation; tests also used `--nocache_test_results`. The command-local empty disk cache avoids sandbox-denied writes to the configured home-directory cache.
- Independent implementation review approved admission before reduction, destination-derived membership, incremental impact handling and unchanged accepted-event support closure.
- Strict OpenSpec validation passed. This change is implemented; archive/sync remains a separate workflow.
