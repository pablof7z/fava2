## Context

see proposal.md. `AccountsSnapshot` already contains public memory-backed state (`revision`, selected key and account summaries), whereas `Events::current()` calls `EventStore::read()` and returns its backend error. a shared in-memory primitive can be implemented now without changing that storage contract.

## Goals / Non-Goals

**Goals:** one reusable current-value/observation mechanism; one real owner migrated; independently owned notification cursors; producer closure that actually occurs with readers still attached.

**Non-Goals:** blanket owner renaming, an Events snapshot cache, store recovery, new session behavior, retained query/relay execution, or whole-Fava shutdown/reopen. those integrations cannot be smuggled into a mechanical rename.

## Decisions

### one shared value primitive

create `fava-live` with `Value<T>`, `Live<T>` and one `Closed` type. `Value<T>` is the producer; `set(T)` replaces its current immutable value, or returns the shared `Closed` error without changing it after closure. `close()` is idempotent. `Value<T>::snapshot()` and `Live<T>::snapshot()` return an owned `Arc<T>`. this supports non-Clone payloads, including explicit fallible outcomes, without exposing a borrowed watch guard. `Value<T>::live()` and cloning a live view create independent cursors. `Live<T>::changed()` returns a normal wake or `Closed`; `is_closed()` reads closure as a current fact, including on a newly attached reader.

use the existing Tokio watch primitive internally. this requires no running executor to create, read or publish a value. awaiting changes is ordinary async work. no new generic observer trait or per-owner closure-error family is needed.

### producer and readable value have different lifetimes

readers own the immutable current-value reference, notification receiver and any permitted retention token; they do not own `Value<T>` or a clone of the producing owner. producer closure drops/disables the sending side. the retained current value remains readable. a final unseen update may be delivered as one normal wake before subsequent waits report `Closed`.

closing is explicit and idempotent; dropping the last producer also closes observation. no update is accepted after closure. tasks must not retain the producer indefinitely through self-owned wait loops. closure tests hold live readers while releasing the real producer; they must not simulate success by manually extracting a sender that production cannot release.

a work handle can attach retention of its existing registration to a live view. that registration cannot retain the producer, store or task graph after explicit shutdown. the work-owning query and relay packets implement that lifetime; the shared primitive provides the attachment facility, not new operations. callers do not wire retention themselves.

### read and wake are intentionally distinct

`snapshot()` reads current state but does not advance the notification cursor. `changed()` consumes a pending notification. therefore an initial read may already contain the revision associated with the next wake. reads never regress, but they need not strictly increase after each wake. multiple updates may coalesce, and there is no historical replay promise.

establish notification registration before the first read can be made. a cancelled pending `changed()` must not consume a future change. cloning or attaching starts observation at the current level, independently of another observer's unread backlog.

### first consumer: existing Accounts state

migrate only this owner's public snapshot observation in this packet. publish an `AccountsSnapshot` after each committed public state change and return the same shared snapshot through direct and live reads. keep signing access, backend objects and tasks outside the observed payload. do not alter selected-key or signer rules. remove this owner's old snapshot/change methods and update callers; similarly named selected-key accessors are not blanket text replacements.

the published snapshot is derived from the account owner, not another mutable registry. idempotent operations that do not change the public state do not install another owner revision. ensure producer shutdown is separable from readable state and does not introduce a new login/signing policy.

### leave fallible reads honest

Events observation and store APIs are not changed here. `Live<T>` does not convert an unavailable store into a successful empty or cached answer. a later store-backed adaptation must explicitly choose its payload and ownership; it cannot claim infallible final data merely because a watch receiver survives. existing publication/route/relay snapshot contents also remain untouched until their assigned integration.

## Risks / Trade-offs

- [update cost] → each Accounts transition constructs one public snapshot and installs one shared reference; each observer read clones an Arc, not the account list. account-summary construction scales with the number of registered entries. do not extrapolate this choice to cloning a full event database after every write.
- [retention cycles] → separate producer ownership from read state and test real drop/close behavior with live views retained.
- [partial migration] → this is a bounded foundation, not a claim that every Fava observation API is already uniform. query handles are migrated by the query packet; new relay handles by relay I/O; full store-backed observation remains deferred.

## Migration Plan

add the shared crate and its tests; migrate Accounts publication and its observation callers together; verify unchanged session/signing behavior and the new lifetime contract. no compatibility aliases or store changes. coordinate edits to Fava/accounts consumers with later packets. no commit or implementation is performed by this plan.

## Shared interfaces

`Live<T>` is the reactive input type used by `fava-queries` and the live-view type returned by new retained handles. immutable snapshot sharing, cursor behavior, closure and work-retention rules are fixed here. no later packet may replace them with bare watch receivers, a second operation on `live()`, or a strong producer reference.
