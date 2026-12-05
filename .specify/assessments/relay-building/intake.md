# Idea Intake: Making fava capable of building relays

- **Slug**: relay-building
- **Created**: 2026-12-03
- **Source**: pasted text; prior session `digdig 18919/transcript` (2026-10-07 to 2026-10-14); related repo pointers `pads/2026-10-composable-nostr-primitives/`, `pads/loose-ends/`, and commit `5631181`
- **Type**: new-capability

## Idea (as captured)

Current request:

> I want to open back the thread of making fava capable of building relays

From the referenced prior thread (`digdig 18919/transcript`):

> I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out

> let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively

## Restated

Make `fava2` usable for building Nostr relays—similar in role to relay-building libraries such as Khatru and counterparts across Nostr ecosystems—by aligning `fava2` around composable primitives that are not coupled exclusively to building clients, rather than creating a separate standalone product.

## Origin & Context

- **Raised by**: User (Pablo)
- **Trigger**: Reopening the October 2026 relay-building / composable-primitives thread (`18919/transcript`, originally opened 2026-10-07 and paused 2026-10-14 after separate codebase simplifications were underway). [NEEDS CLARIFICATION: Whether a specific target relay, downstream app, or roadmap milestone prompted reopening this now.]

## First-Glance Unknowns

- [NEEDS CLARIFICATION: What has changed in `fava2` since 2026-10-14 — which client-only assumptions and assembly gaps from `18919/transcript` are already resolved, and which still exist?]
- [NEEDS CLARIFICATION: Is the target deliverable composable lower-level primitives only, a relay-serving layer/crate on top of them, or both?]
- [NEEDS CLARIFICATION: Which relay protocol capabilities and policy hooks are in scope initially (e.g., NIP-01 `EVENT`/`REQ`/`CLOSE`/`EOSE`/`OK`, NIP-42 `AUTH`, NIP-45 `COUNT`, NIP-11 relay information, custom accept/query/auth policies, WebSocket/HTTP transport) versus left to application code?]
- [NEEDS CLARIFICATION: How should `fava2`'s maintained current-state observation semantics coexist with NIP-01 relay subscription delivery (limited initial history followed by matching live arrivals)?]
- [NEEDS CLARIFICATION: What concrete relay use case(s) will serve as the benchmark for public developer UX?]
- [NEEDS CLARIFICATION: Is relay building targeted for Rust consumers only, or also for other language bindings or CLI surfaces in this repo?]
