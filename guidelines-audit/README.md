# fava2 guidelines review

This first pass records issues found through targeted source and document inspection. Use the
[architecture audit](architecture/README.md) for the separate record of which components were
examined, how deeply they were examined, and where the result is still open.

This review compares the rules people are asked to follow, the work the project plans to do, and
the behavior its code currently provides. The code and tracked documents were inspected at
`8779e084` on November 24, 2026. The review uses the principles the project ratified that day.
[fava2 constitution v1.0.0](../.specify/memory/constitution.md)

## How to read a finding

Each finding explains what happens, why it matters, which principle it touches, and what to do
about it. A conflict needs a clear rule and evidence of contradictory behavior or instructions.
A tension means two directions pull against each other. An open decision needs the user's ruling.
The source links let you inspect the evidence without learning the repository's internal terms.

If a rule comes from a discussion, the latest applicable human decision takes precedence. An
example can demonstrate behavior at the scope it actually exercises. The audit treats the larger
design as open wherever the evidence supports only that example.

The review covers the Rust library, its Swift-facing code, the separate native relay experiment,
sample apps, tests, build tools, and the project's written direction. The tracked `crates/` tree
has 40 package manifests. The five sections below show which parts of that tree each review
followed. Findings about local Spec Kit or Pad files identify that separate source of evidence.

## Where to start

- [Decisions and instructions](decisions/README.md) covers project authority and what guides the work.
- [Events and reading](events-and-reading/README.md) covers what a reader sees and who decides it.
- [Connections and delivery](connections-and-delivery/README.md) covers relay connections, routing,
  publishing, and how the library is put together.
- [Primitives and protocols](primitives-and-protocols/README.md) covers the building blocks for
  events, signing, lists, profiles, follows, and groups.
- [Examples and proof](examples-and-proof/README.md) covers what the examples, platform bindings,
  and checks demonstrate about the library.

## Recommended order

1. Put the constitution where contributors already look, and mark proposed work as proposed.
   [Entry points](decisions/constitution-is-hard-to-find.md) · [Roadmap](decisions/roadmap-is-not-an-order.md)
2. Fix the ownership loop when an app closes fava. Check that construction options reach the same
   owners seen by the app and the installed router.
   [Library lifetime](connections-and-delivery/outbox-keeps-fava-alive.md) ·
   [Construction options](connections-and-delivery/setup-splits-shared-owners.md)
3. Prove what a reader should see after broadening a live view. Separately, make the feed paging
   failure repeat under a controlled sequence before deciding what to change in paging.
   [Older version stays visible](events-and-reading/observations-can-keep-an-old-version-after-widening.md) ·
   [Unstable paging check](events-and-reading/feed-paging-proof-depends-on-timing.md)
4. Resolve caller-visible questions before changing their contracts. Start with what counts as
   a successful publication and whether a finished relay request can still supply older feed pages.
   [Publication success](decisions/publication-success-option.md) ·
   [Paging after a completed request](events-and-reading/feed-looks-for-history-in-active-requests.md)

## What the checks showed

| Check | Result at `8779e084` |
| --- | --- |
| Bazel tests for `crates/` and `examples/`, with fresh test runs | 92 targets passed, one was skipped, and one failed. The failure was in `fava-feed`. |
| Fresh run of `fava-feed` on its own | Passed. The difference between the two runs leaves the cause open. |
| Rust formatting | Failed on four targets, covering four source or test files. |
| Rust code checks | Failed on two targets that reported the same size warning in `fava-event-builder`. |

These runs cover the targets in the documented commands. The skipped target checks which profile
and follow operations are public in Swift. Phone behavior and live relay acceptance require their
own checks. [Bazel checks](../docs/testing.md#checks) ·
[Swift check details](examples-and-proof/swift-checks-have-two-owners.md)
