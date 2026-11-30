# Assessment Decision: Blossom Support in Fava (`fava-blossom`)

- **Slug**: blossom-support
- **Date**: 2026-11-30
- **Decision**: **GO** (autonomous end-to-end build and thorough verification authorized)

## Owner Greenlight

On 2026-11-30 15:28 UTC (Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`), the owner
settled all scoping questions (`problem.md`) and authorized autonomous delivery:

> 1. kind 10063 + upload/get/list/delete
> 2. upload to one serer for now. Fall-back automatically when download fails.
> 3. Apps own handling how to cache. For now.
> 4. swift too
> 5. keep internal for now; or if theres a sensible http external crate we should use we can use that in both blossom and nip11, etc
> 6. progress callbacks / cancellation, streaming of data as it comes are desired
> 7. hosting is out of scope.
>
> from here go ahead and go in autonomous mode all the way to building + testing it throughouly

## Handoff

- **Ledger updated**: `docs/EXPLICIT_REQUIREMENTS.md` (`## fava-blossom`) in worktree
  `blossom-support`.
- **Specification written**: `docs/specs/blossom.md` (indexed in `docs/specs/README.md` and
  `docs/specs/protocols.md`) in worktree `blossom-support`.
- **Next step**: Implement `crates/fava-blossom` (Rust + UniFFI/Swift projection, Cargo & Bazel
  wiring) and verify thoroughly with unit, integration (real loopback HTTP + Nostr relay), and
  Swift tests.
