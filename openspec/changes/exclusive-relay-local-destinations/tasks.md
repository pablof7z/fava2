## 1. Shared destination-aware membership

- [ ] 1.1 Extend the internal publication-level projection with destination membership derived from current Publications snapshots, unioned by event ID; verify multiple retained publications contribute all intended relays without adding relay provenance.
- [ ] 1.2 Replace the blanket local exception with the shared actual-source-or-intended-destination rule and keep admission before existing event reduction; verify matching, nonmatching, empty-exclusive and unrestricted reads, including a newer replacement intended only for another relay.
- [ ] 1.3 Make destination-only publication changes reevaluate affected events while avoiding accepted-support refiltering when its filters are unchanged; verify an already-open observer receives a previously excluded publication after a matching destination is acquired, and compare with a fresh read at that revision.

## 2. Facade and observable behavior

- [ ] 2.1 Remove the facade's unconditional Local admission and use the destination-aware event level for query, count, watch and subscribe; verify pre-signing/pre-acceptance visibility for intended relays and exclusion of bare local acceptance without matching intent, with cache and relay work disabled as well.
- [ ] 2.2 Verify retained intent across signing, acceptance, relay answers, failure, stopping and publication-store reopening using the existing owner lifecycle; verify no intent-only operation invents Source::Relay and current write destination intersection stays unchanged.
- [ ] 2.3 Reconcile comments and crate READMEs that claim blanket local admission, run the documented targeted package/facade checks, and verify all scenarios in the delta are covered. No compatibility code, new feature flag, storage migration or group-helper change is added.
