# Two routing providers decide when a read filter can be narrowed

**Confirmed from source.** For a read with authors, `fava-router-fallback` finds the authors
earlier destinations did not cover and `fava-router-outbox` finds the authors served by each
selected relay. Each then makes the same filter-shaping decision. With no limit, it replaces the
author set with the selected subset. With a limit, it leaves the filter whole. The routing spec
describes that rule separately for each provider. It records the outbox treatment of limited
filters as an agent choice. [Fallback](../../../../crates/routers/fallback/src/lib.rs#L106-L122) ·
[Outbox](../../../../crates/routers/outbox/src/lib.rs#L511-L537) ·
[Outbox filter shaping](../../../../crates/routers/outbox/src/lib.rs#L632-L646) ·
[Outbox design](../../../../docs/specs/routing.md#L857-L869) ·
[Fallback design](../../../../docs/specs/routing.md#L895-L897)

For a filter for Alice and Bob with `limit: 10`, either provider gives a chosen relay the whole
filter even if that relay was picked for Alice. With no limit, it sends just Alice. The selected
authors are different facts from the authors sent on the wire. A rule change made in only one
provider would change the filter according to which router selected its relay.

**Advice.** Keep destination selection in the individual providers. When changing filter-aware
coverage, make the preserve-or-narrow decision once for both providers and pass it the subset
each provider chose. Preserve the outbox's distinct choice of authors versus `#p` values. The
current repeated condition is small, so this finding gives little reason to add a separate layer
on its own. The relay wire planner's filter-coverage check has a separate job. [Existing
fallback coverage finding](../../../connections-and-delivery/fallback-loses-filters.md) ·
[Relay wire coverage](../../../../crates/fava-relay/src/cover.rs#L113-L135)
