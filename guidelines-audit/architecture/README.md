# fava2 architecture audit

This review starts from the tree at `c64ee034`. It asks what each part of fava2 does, which facts
and decisions it controls, and what can be removed or moved without losing required behavior.
[Constitution](../../.specify/memory/constitution.md) · [Requirements ledger](../../docs/EXPLICIT_REQUIREMENTS.md)

## Coverage

- [Inventory and build coverage](inventory.md) lists what exists and what the build includes.
- [fava-routing pilot](routing-pilot.md) follows one crate through its state, public operations,
  callers, and neighbors. It records findings and paths examined without a finding.
- [Review tracker](coverage/README.md) accounts for the package list and shows what still needs a
  review.
- [Findings index](findings/README.md) points to individual issues and their supporting evidence.
- [Cross-crate review](coverage/cross-boundary.md) covers rules that cross package boundaries,
  including repeated policy whose source does not look alike.

An inventory entry shows something exists. A review entry names the behavior examined and its
evidence. Every finding records whether code establishes the result, a run reproduced it, or a
question remains. The package inventory and review records are separate so that an unreviewed
package cannot be mistaken for one where the review found no issue.

## How the review works

1. Match source files, build features, and authored operations to reviewed rows or explicit gaps.
   Read the implementation and callers. Include private decisions and feature-specific behavior.
2. Name each fact the code keeps and each decision it makes. Follow what changes the fact, who
   reads it, and whether another component must make the same decision to use it.
3. Look for a simpler arrangement under the same human decisions. For each suspected duplicate,
   compare inputs, results, and change rules. For suspect machinery, show an unreachable path,
   repeated work, needless state, or a concrete example of the extra cost or coupling.
4. Review the source record independently. Use narrow runs for consequences that source alone
   leaves uncertain. Keep the result of inspecting a path separate from whether its tests pass.

The first routing review found work the existing unit and documentation tests did not exercise.
An independent reviewer rechecked its source counts and reran the missed-update example.
[Pilot evidence](routing-pilot.md) ·
[Missed update](findings/routing/router-close-can-hide-its-last-answer.md)

The authored Rust source index has 4,040 functions and methods. The review tables account for
2,269 library, app, tool, and fixture operations by source range. They record the other 1,771 as
test cases or test helpers, with relevant tests cited next to the behavior they check. This
counts authored declarations and includes optional Rust features. Generated methods, compiler
reachability, and separate closure counts are outside that number. Each closure's code is part
of its enclosing operation. [Inventory and counting method](inventory.md#how-the-inventory-was-checked)

## Where to start

1. Correct the behavior already reproduced through public operations. Formatting a relay address
   can turn it into a different address. SQLite can return more events than requested when it
   splits a filter. One feed lane can keep another relay's older history from being requested.
   A custom router can lose its last update during startup.
   [Relay address](findings/foundations/relay-url-text-changes-its-address.md) ·
   [SQLite](findings/storage/sqlite-filter-splitting-multiplies-the-limit.md) ·
   [Feed](findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md) ·
   [Routing](findings/routing/router-close-can-hide-its-last-answer.md)
2. Remove work with a demonstrable cause and a clear owner. Routing scans a list needed only
   during setup. Publication writes can persist an unchanged record. The two configured relay
   lists have separate selection policies and repeat the same editing procedure.
   [Route list](findings/routing/installed-routing-keeps-an-unneeded-route-index.md) ·
   [Publication writes](findings/publication/unchanged-publications-are-saved-again.md) ·
   [Relay list editing](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)

## What ran

At `c64ee034`, a fresh Bazel run of `//crates/... //examples/...` passed 91 test targets,
skipped the Swift visibility target, failed two cases in the `fava-feed` test target, and timed
out in the `fava-relay` integration target at 300 seconds. Fresh reruns of the two affected
targets passed when run one target at a time. That result leaves both full-run failure causes
open. The narrower reproductions linked above establish separate behaviors.
[Bazel commands](../../docs/testing.md#checks) ·
[Reading results](coverage/reading.md#verification-and-remaining-questions) ·
[Relay results](coverage/relay.md#checked-behavior-and-remaining-limits)
