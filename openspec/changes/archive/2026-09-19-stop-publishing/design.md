## Context

Publication progression has three runtime work classes—signing, routing, and relay
sends—and retained facts including its event, destination URLs, relay answers, and
error. A destination without an answer is pending; there is no retained waiting
state. The owner already serializes retained mutations.

## Goals / Non-Goals

**Goals:** stop one publication, release only its work and relay demand, preserve
factual progress, remain stopped across restart, and provide a publication-local
change wait that closes with its owner.

**Non-goals:** retracting accepted events, fabricating relay answers, changing
other publications, adding readable owner state, or restoring delivery records.

## Decisions

1. Persist one `stopped: bool` on the publication. Stop commits that progress
   fact before runtime work is released. It does not remove or hide the retained
   Event.
2. Keep destinations and answers unchanged. Pending work remains
   `destinations - answers.keys()`; stopped gates all creation/retry of that work.
3. Retained `routing` says whether destinations can still grow. A publication
   is terminal only when that set is closed by `!routing || stopped` and it is
   stopped, its event failed, or every destination has answered. Stopping closes
   routed growth immediately, so a stopped publication is terminal regardless of
   unanswered destinations. `all_destinations_accepted()` remains true only for
   a non-routed publication when every destination has an accepted answer.
4. Remove its signing task, route, and send tasks after the retained stop commit.
   Late relay answers have no listener and create no retained fact.
5. `changed()` tracks a revision per handle clone and reports `false` after the
   owner closes once the clone has observed its final revision. No raw channel or
   owner-condition accessor is exposed.
6. Runtime examples derive unanswered URLs from destinations and answers.

## Risks / Trade-offs

- A relay may already have received the event before stop; no protocol retraction
  exists, so the absence of an answer remains truthful.
- A retained format change is deliberate and has no legacy decoder.

## Migration Plan

Add the stopped fact and API, release per-publication runtime work, implement the
revisioned change wait, migrate examples/docs, and run the full verification gates.
