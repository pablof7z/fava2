## Context

The previous plan removed `reasons` from a `WireDestination`. The superseding
publication codec has no destination object: it stores a set of URL strings and a
map of URL keys to relay answers. There is therefore no safe or useful legacy
field decoder to retain.

## Decisions

- Treat old reason-bearing data like every other former publication layout: refuse
  opening it without modifying its bytes.
- Add no targeted compatibility parser, discarded field, alias, or migration.
- Verify source and docs contain no router-reason persistence vocabulary.

## Migration Plan

Apply the destination/answer codec through `separate-relay-event-ownership`, prove
former-layout refusal and byte preservation there, then archive this delta after
its prerequisite capability exists.
