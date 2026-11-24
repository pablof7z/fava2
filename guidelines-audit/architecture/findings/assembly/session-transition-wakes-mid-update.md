# A session change wakes readers before both views agree

**Confirmed from source.** A login or logout holds `session_lock`. It writes the session and
immediately notifies its views, including `can_sign`, before writing the separate current key.
A reader woken by the first write can see that signing is now enabled and still read the old
key. Notification while holding the lock also permits a synchronous waker to re-enter logout
and wait for the lock the notifying call still holds. Calling `Session::public_key` under that
lock can run a caller-implemented signer. This review did not run a deadlock or a signing flow.
[Login and transition](../../../../crates/fava/src/lib.rs#L250-L305) ·
[Signer dispatch](../../../../crates/fava-scope/src/lib.rs#L23-L37) ·
[Immediate notification](../../../../crates/fava-live/src/lib.rs#L368-L419)

**Keep or cut.** Keep the requested distinction between a signer change and a key-only wake.
Compute the account key before the owner lock. Install both projections before notifying
their readers, and notify after releasing the lock. `fava-live` already offers deferred
notification for this situation. Determine separately whether readers require an atomic view
of both facts or just consistent notification boundaries.
[Deferred notification](../../../../crates/fava-live/src/lib.rs#L413-L451) ·
[Key wake example](../../../../crates/fava/src/lib.rs#L1368-L1393)
