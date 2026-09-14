# fava-event-store-sqlite

SQLite-backed implementation of the Fava event-cache contract.

`SqliteEventStore::create` creates a WAL database and installs the cache
schema. `SqliteEventStore::open` only accepts an existing WAL database with
the complete schema and does not initialize or migrate files.

The store is given a `Clock`, allowing production use with `SystemClock` and
deterministic expiry tests with `ManualClock`. It uses one serialized writer
and pooled read-only connections. Every connection has a five-second busy
timeout and `synchronous = NORMAL`.

This is a rebuildable cache, not a durable event archive. WAL with NORMAL
synchronous mode keeps the database structurally safe after a crash, but the
most recent successful saves can be lost.
