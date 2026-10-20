# Publication routing copies removed

2026-10-06. Settles remove-or-consolidate item 7 of the naming audit.

At the audit's `0ab7cce` baseline, `RoutedPublicationDescription` copied four fields
from the retained event, then `install_route` copied them into `PublicationRouteRequest`.
The publication also stored its event's author separately.

fava-routing now takes the retained event as a shared, fixed route-opening snapshot,
including before signing. Both description types and their conversions are gone;
the publication's author reads `event.pubkey`. Signing does not update or reopen
the route. Explicit routing and the acting-account distinction are preserved.
The existing recipient parser remains in fava-routing.

The full-event capture regression covers unsigned opening, later signing without
changing the snapshot, explicit routing bypass, and a supplied event whose author
differs from the acting account. The recipient regression covers distinct bech32
and hex recipients. All ten affected Bazel targets passed, including fava-publications'
state, file-store, owner-transition and documentation suites, fava-routing, and its
affected router consumers.

The design is in [fava-publications A23](../specs/publications.md#assumptions) and
[fava-routing A6](../specs/routing.md#assumptions).
