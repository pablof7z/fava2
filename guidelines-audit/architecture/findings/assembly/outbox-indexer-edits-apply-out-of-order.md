# Outbox indexer edits can leave network work for a removed relay

**Source-confirmed ordering gap.** The router serializes changes to the indexer list and then
releases its lock before applying each change to open lookups. Adding relay A can publish the
new list, pause before opening work, and be overtaken by removing A. Removal forgets any work
it can already find and returns. The earlier addition can then start the work after removal.
The exposed list and the questions being asked now disagree. The review traced this order
through the public methods and did not run concurrent edits.
[List update and later application](../../../../crates/routers/outbox/src/lib.rs#L113-L154) ·
[Search and removal](../../../../crates/routers/outbox/src/lib.rs#L347-L377) ·
[Runtime edit contract](../../../../crates/routers/outbox/src/lib.rs#L68-L89)

`Lookup::conclude_if_answered` has a related decision window: it checks the then-current
indexers, releases its search lock, and marks each key as having no list later. Adding another
indexer during that window can leave a key concluded against the old list. The design says a
new indexer delays an in-flight conclusion.
[Decision and later write](../../../../crates/routers/outbox/src/lib.rs#L379-L396) ·
[Expected completion](../../../../docs/specs/routing.md#L943-L950)

**Keep or cut.** Have one owner decide what work still belongs to the current indexer list.
Carry out subscriptions and drops outside the lock. Check at commit time that a started search
or a conclusion still belongs to the same edit. Keep the ready-to-use relay answers incremental.
