# Decisions, rules, plans and records

This branch of the audit asks where a reader would get the wrong answer about what Pablo decided,
what the library promises, or what evidence exists. The [constitution](../../.specify/memory/constitution.md)
sets the high-level rules. Direct decisions, design proposals, working code and recorded runs
each answer a different question.

## Which instructions govern

- [The main entry points omit the constitution](constitution-is-hard-to-find.md)
- [The decision ledger missed the ratification](ratification-is-missing-from-ledger.md)
- [The entry rules give the roadmap too much authority](roadmap-is-not-an-order.md)
- [An old question proposes a replacement for a settled retry rule](retired-publication-retry-proposal.md)
- [The working questions still reopen the reply owner](reply-owner-still-listed-open.md)
- [A suggested way to divide work reads like a fixed rule](design-checklist-as-rule.md)
- [Showing an unused operation can become a reason to keep it](unused-public-operations.md)
- [Generic planning templates can create a second set of requirements](spec-kit-parallel-specs.md)
- [The branch hook can switch the shared checkout](spec-kit-switches-shared-branch.md)
- [The optional commit script stages everything when enabled](spec-kit-stages-everything.md)

## What the library does today

- [The group feature still appears as unbuilt](group-support-reported-absent.md)
- [The platform notes still describe a Rust-only library](swift-support-reported-absent.md)
- [The architecture guide teaches a removed account component](architecture-guide-removed-accounts.md)
- [The owner map gives conflicting accounts of the current library](owner-map-mixes-current-and-intended-behavior.md)
- [The old cache-off plan sends a read rule into storage](cache-bypass-plan-crosses-owners.md)
- [The event-flow pad gives publication records a second read path](event-flow-notes-second-read-path.md)
- [The offline guide teaches the replaced relay-visibility rule](offline-guide-intended-relays.md)
- [The capability notes rule out legitimate uses of timers](timer-wording.md)
- [The capability notes drop the user's validation qualification](validation-wording.md)
- [Two design decisions share the same reference](ambiguous-assumption-refs.md)
- [A promised publishing option appears in a constructor that lacks it](publication-success-option.md)

## What the checks tell us

- [The performance page points to a removed benchmark](removed-performance-check.md)
- [The build rules blur landing a step and proving it works](checks-and-landing.md)
- [One command does not necessarily test every package](package-check-coverage.md)
- [The documented shared store check has no runnable target](store-conformance-claim.md)
- [The public-name tools omit parts of the library](public-name-review-scope.md)

## What was checked

The tracked evidence comes from `8779e084`. Local Spec Kit settings and the working pads were
read from the shared checkout on November 24, 2026. Those local files were outside the tracked
worktree and can change independently. The architect prompt in `pads/architect-system-prompt`
explicitly gives way to later decisions and labels itself a role prompt. The
[native relay experiment](../../docs/specs/native-contract-experiment.md) labels its approval
and evidence narrowly. Both distinguish a trial from a product choice. The
event-flow working notes in `pads/event-flow` and relay-builder research in
`pads/2026-10-composable-nostr-primitives`
were checked as context, alongside the product ledger, delivery roadmap, capability inventory,
verification guide, and examples. The listed issues concern current text or tooling that can
still mislead. This is a source review. The product and tooling were left as found.
