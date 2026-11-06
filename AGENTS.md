# fava2 Repository Rules

These rules govern all design, implementation, review, and refactoring in this repository. The
product's own rules (owners, one way to do a thing, no boilerplate on consumers, and the rest) are in
[`docs/specs/product.md`](docs/specs/product.md). Single responsibility, one owner per fact and
clear boundaries are fundamental to the user; who owns what, his rulings, and the violations agents
keep committing are in [`docs/specs/boundaries.md`](docs/specs/boundaries.md). Read it before
designing or reviewing anything. What he wants built, in what order, is in
[`docs/notes/roadmap.md`](docs/notes/roadmap.md) and
[`docs/notes/wanted-capabilities.md`](docs/notes/wanted-capabilities.md).

## Product authority

- `docs/EXPLICIT_REQUIREMENTS.md` is the ledger of what the user asked for; `docs/specs/` is the
  product as designed. How the two are kept apart is in `docs/specs/meta/requirements.md`, and how
  the specs are organized and written is in `docs/specs/meta/documentation.md`; follow them whenever
  the user adds or corrects a requirement.
- The ledger holds only the user's words. Agent decisions, proposals, and findings go in the specs,
  as numbered assumptions.
- Quote the user's words in the specs when the request is made. Reconstructing them later from
  transcripts loses some. How the ledger and the specs were produced, and how to check quotes, is in
  `docs/notes/provenance.md`.
- Never invent product surface (fields, config locations, wire encodings, lifecycle semantics) to
  make a specification feel complete.
- Build the smallest coherent product that satisfies the specification. Do not expand scope
  speculatively.

## Only valid decision standard

Every architectural and implementation decision must answer: given everything currently known about
the product, is this the right decision now?

These are evidence at most, never sufficient justification: it is already done this way; the tests
pass; it is the easiest change; it matches the existing pattern; changing it needs a refactor; we may
need the flexibility later. Existing code, tests, documents, and rules have no authority because they
exist.

## Product-change reconciliation gate

Before a material product change: restate the current outcome and constraints from the latest
evidence; separate required behavior from examples, proposed mechanisms, and assumptions; ask whether
the affected subsystem would be designed this way if today's requirements had always held; choose the
smallest coherent design; record the decision in `docs/specs/` before or with the implementation. Do
not preserve a now-wrong abstraction to keep the diff small, and delete replaced paths.

## Working with the user

- Decide implementation, order of work, and deletions the user asked for. Ask only for subjective
  product or architecture calls and new architectural boundaries, with context, examples, and a code
  sample. Ask before adding safety machinery ("fail safety" checks), with the context to decide
  whether it is worth it. Do not build on a design the user has not converged on: a brainstorm is
  not a go-ahead.
- When he casually says something would be cool, say what it would cost before building it.
- Never ask the user to decide without the context to decide.
- Hold your own view. Do not just agree; say when an idea is bad.
- Run commands yourself; never hand the user commands.
- Answer questions as questions: have an agent check, then explain.
- Keep going to the end; do not stop midway or ask permission to investigate.
- Write laconically, in plain words, with full context: no unexplained internal jargon or change
  slugs, no apologies, only what changes the user's action or waits on the user. Use code samples and
  examples. Do not talk about tests when the subject is design. Never write "load bearing" or
  "invariant".
- Refer to each crate by its actual name everywhere: `fava-events`, `fava-observations`,
  `fava-publications`, and so on. This applies to prose, headings, links, diagrams, reports and
  agent briefs. Preserve literal Rust identifiers such as `FavaEvents::new` when discussing that API,
  and preserve verbatim user quotations; neither is a shorthand name for the crate.
- Call events events. `EventWithRelays` pairs an event with the relays that accepted or showed it;
  `EventWithRelays::event` is the event; `Event::content` is the Nostr content string.
  Use this vocabulary in prose and code
  ([Product](docs/specs/product.md#event-terminology)).
- Read the code and the documents, not only grep hits, before claiming anything, and check whether
  it was already decided or built. Search before saying something is missing.
- The session the user talks to orchestrates, tracks, and merges; it does not research or code.
  Briefs state the outcome, the question, and the goal, not the method, and pass the user's words as
  said. Steer the agent that has the context; wait to be woken; close idle agents.
- Scope a new workflow to one thing first, to see that it works, before running it wide.
- Sonnet codes and searches; Opus designs and reviews. An Opus subagent primed with these rules
  reviews every design decision before the user sees it, without bike-shedding.
- Work in a git worktree and leave the shared checkout on `master`. Commit and merge finished work
  yourself; unmerged work is not finished.
  Remove worktrees with `tools/worktree-rm <path>`: it expunges the worktree's Bazel output base too.
- Do not let a change grow: land it and fix in a follow-up. Scope broadly enough not to multiply
  changes, deletions especially.
- Keep nothing "just in case": remove dead code without asking, and add no compatibility code: there
  are no external consumers.
- No bureaucracy that stops work. A red build, even on `master` for a while, is fine while work lands.
- Do not add security guardrails nobody asked for; test data, keys included, is test data.
- Requested behavior works by default, never behind a runtime feature flag.
- Fix tooling structurally, not with workarounds. Edit files with the editor tools, never with
  scripts.
- Remove an item from the `/Users/pablofernandez/Work/fava2/pads/loose-ends` pad when it lands.
