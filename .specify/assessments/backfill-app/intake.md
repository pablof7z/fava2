# Idea Intake: Followed Notes Backfill App (`apps/backfill`)

- **Slug**: backfill-app
- **Created**: 2026-12-03
- **Source**: pasted text
- **Type**: new-capability

## Idea (as captured)

> I want a new app in apps/backfill that shows me history of notes of the people the user follows; on the TUI it should simply render stats about the information that has been retrieved, relays connected, event counts we received, date we've paginated to... stuff like that
>
> the idea is to be able to run the app with a pubkey to look at notes from (i.e. the user's pubkey), and a from/to date to get kind:1s from.
>
> For notes that have been replied to by two or more followed users that we haven't seen, fetch the original note (i.e. the OP) and all replied notes.
>
> the threads should be saved in json files, a json file per OP with all replies in the same file. Keep a list of the kind:0 names of all pubkeys we fetch

## Restated

Add a new terminal application at `apps/backfill` that accepts a user's pubkey and a from/to date range, retrieves `kind:1` notes from the accounts that user follows, and renders live retrieval statistics (connected relays, received event counts, current pagination date, and similar metrics) in a TUI. When two or more followed users reply to an unseen note, the app also fetches the original note (OP) and all of its replies, saves each thread as one JSON file per OP containing all replies, and keeps a list of `kind:0` names for all fetched pubkeys.

## Origin & Context

- **Raised by**: User (interactive `/speckit-assess-intake` prompt)
- **Trigger**: [NEEDS CLARIFICATION: What prompted this app and what downstream workflow or consumer will use the saved thread JSON files and `kind:0` names list?]

## First-Glance Unknowns

- [NEEDS CLARIFICATION: How does `apps/backfill` fit into the `fava2` repository layout and build setup (no `apps/` directory currently exists), and which existing workspace crates should it build on?]
- [NEEDS CLARIFICATION: How are relays and the user's follow list (`kind:3`) discovered or configured (e.g., outbox/NIP-65 routing, user relay list, CLI flags, defaults)?]
- [NEEDS CLARIFICATION: Which notes get written as JSON files — only unseen OPs replied to by 2+ followed users, or also followed users' own standalone notes and threads?]
- [NEEDS CLARIFICATION: For triggered threads, how are OP and reply relationships defined (e.g., NIP-10 root vs. direct reply markers), and does "all replied notes" include replies from non-followed users and/or outside the from/to date window?]
- [NEEDS CLARIFICATION: What JSON file naming, directory structure, and schema are expected for per-OP thread files and for the `kind:0` names list (e.g., which profile fields, handling missing names, and which pubkeys are included)?]
- [NEEDS CLARIFICATION: What CLI inputs and formats are expected (pubkey format such as hex/npub, date/timestamp format, output directory), and should runs be resumable or idempotent across overlapping date ranges?]
- [NEEDS CLARIFICATION: What exact stats and lifecycle behavior should the TUI have (e.g., interactive controls vs. live progress display that exits or stays open on completion)?]
