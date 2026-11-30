# Data Model & State Transitions: Relay & WebSocket Transport Reliability

No new crate or wire-protocol message type is added. Every structural change stays internal to `fava-relay` and `fava-transport-websocket`, plus the `Notices` public stream handle specified by A18.

## 1. `fava-relay` State Changes (`crates/fava-relay/src/relay.rs`)

### `Pending` (Send Reply Timeout)

```rust
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

struct Pending {
    event: Event,
    answers: Vec<PendingAnswer>,
    sent_on: u64,
    sent_at: Option<tokio::time::Instant>,
    cancelled: bool,
}
```

#### Send Timeout & Rewrite State Transitions

```text
State                     Event / Trigger                         Next State / Effect
───────────────────────── ─────────────────────────────────────── ───────────────────────────────────────────
Queued (sent_on=0,        write_pending writes EVENT on conn C    InFlight (sent_on=C, sent_at=Some(now))
  sent_at=None, !cancel)
InFlight (sent_on=C,      RelayMessage::Ok arrives                Removed; all answers resolve Some(outcome);
  sent_at=Some(t))                                                if Accepted, emit(event)
InFlight (sent_on=C,      now >= t + 30s (active, !cancelled)     Queued (sent_on=0, sent_at=None);
  sent_at=Some(t))                                                active answers' SendProgress.attempts += 1;
                                                                  write_pending immediately rewrites EVENT
InFlight (sent_on=C,      now >= t + 30s (released, cancelled)    Unchanged (no rewrite; waits for OK or
  sent_at=Some(t))                                                connection end per A16)
InFlight (sent_on=C,      Connection C ends (disconnect_pending)  Active answers stay: sent_on=0, sent_at=None;
  sent_at=Some(t))                                                released answers for C drop (SendReply->None)
Queued / InFlight         Last SendHandle drops (not released)    Removed (if sent_on==0) or cancelled=true;
                                                                  wake notified
```

### In-Flight `Transport::connect` Cancellation & Backoff Transitions

```rust
const RECONNECT_AFTER_DROP: Duration = Duration::from_millis(100);
const HEALTHY_SESSION: Duration = Duration::from_secs(10);

enum ReconnectWait {
    Retry,
    Idle,
    Exit,
}
```

#### `Relay::run` Connection Lifecycle

```text
Phase               Strong Arc<Inner>?  Event / Trigger                         Next Phase / Connection State
─────────────────── ─────────────────── ─────────────────────────────────────── ─────────────────────────────────
Idle                No (dropped)        wake: inner.upgrade() == None           Task returns (clean exit)
Idle                No -> Yes           wake: has_demand == true                Dialing (Connection::Connecting)
Dialing             No (dropped before  wake: inner.upgrade() == None           Drop connect future; task returns
                    awaiting connect)
Dialing             No -> Yes           wake: has_demand == false               Drop connect future;
                                                                                Connection::Disconnected -> Idle
Dialing             No -> Yes           connect -> Ok(session), !has_demand     session.connection.close();
                                                                                Connection::Disconnected -> Idle
Dialing             No -> Yes           connect -> Ok(session), has_demand      Active (connected_at=now,
                                                                                Connection::Connected)
Dialing             No -> Yes           connect -> Err(err)                     connect_error.set(Some(err));
                                                                                failures += 1;
                                                                                Connection::Retrying -> Backoff
Active              Yes                 Session ends, !has_demand               If elapsed >= HEALTHY_SESSION:
                                                                                  failures = 0;
                                                                                Connection::Disconnected -> Idle
                                                                                (ZERO 100 ms sleep)
Active              Yes                 Session ends, has_demand,               failures = 0;
                                        elapsed >= HEALTHY_SESSION              Connection::Connecting ->
                                                                                Backoff(RECONNECT_AFTER_DROP)
Active              Yes                 Session ends, has_demand,               failures += 1;
                                        elapsed < HEALTHY_SESSION               Connection::Retrying ->
                                                                                Backoff(jittered_wait(failures))
Backoff             No (dropped)        Timer expires, inner still alive        Re-check demand -> Dialing / Idle
Backoff             No (dropped)        wake: inner.upgrade() == None           Task returns (clean exit)
Backoff             No -> Yes           wake: !has_demand                       Connection::Disconnected -> Idle
                                                                                (exits backoff early)
Backoff             No -> Yes           wake: has_demand                        Continue sleeping until deadline
```

#### Backoff Formula

- `failed_attempt_wait_base(failures)`: `200 ms << failures.saturating_sub(1).min(20)`, capped at `CAP_MS = 5 * 60 * 1000` (5 min).
- `apply_jitter(base, sample)`: maps `base` into `[base * 3 / 4, base]` (never exceeds `CAP_MS`, never drops below 75% of base, zero external RNG crate using `std::collections::hash_map::RandomState`).

### NIP-11 Fetch Task Lifecycle (`DocumentFetch`)

```rust
struct DocumentFetch {
    order: u64,
    task: Option<tokio::task::AbortHandle>,
}
```

Stored on `Inner` as `document_fetch: Mutex<DocumentFetch>` (replaces `document_fetch_order: Mutex<u64>`).

```text
Event                                   Action on DocumentFetch & Inner
─────────────────────────────────────── ──────────────────────────────────────────────────────────
First relay.nip11() call                document_requested.swap(true) == false -> fetch_document(&inner)
note_connection_opened(&inner)          If document_requested == true -> fetch_document(&inner)
fetch_document(&inner)                  1. Lock document_fetch: order += 1; abort prior task if Some.
                                        2. Spawn task capturing Weak<Inner>, Arc<dyn Transport>, RelayUrl, order.
                                        3. Store handle.abort_handle() in document_fetch.task.
Spawned task resolves                   1. Upgrade Weak<Inner>; if None -> return immediately.
                                        2. Lock document_fetch: if current.order != order -> return;
                                           clear current.task = None.
                                        3. Validate Ok(Some(v)) requires v.is_object(); else Err(...).
                                        4. If Err(_) and snapshot is Some(Ok(_)) -> keep cached doc, return.
                                        5. If *snapshot != Some(state) -> document.set(Some(state)).
Drop for Inner                          1. Lock document_fetch: abort task if Some.
                                        2. wake.notify.notify_one().
```

### `Notices` Stream (`crates/fava-relay/src/relay.rs`)

```rust
pub struct Notices {
    receiver: tokio::sync::mpsc::UnboundedReceiver<String>,
}

impl Notices {
    /// Next `NOTICE` message received from the relay, or `None` once the
    /// `Relay` has been dropped.
    pub async fn next(&mut self) -> Option<String> {
        self.receiver.recv().await
    }
}
```

- Stored on `Inner` as `notices: Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>`.
- `Relay::notices(&self) -> Notices` prunes closed senders, pushes a new sender, and returns `Notices`.
- `broadcast_notice(inner: &Inner, message: String)` locks `inner.notices`, retains live senders, and delivers `message` without cloning when only 1 subscriber is attached.
- Dropping `Notices` closes its `UnboundedReceiver`; it never holds `Arc<Inner>` and never creates connection demand.

## 2. `fava-transport-websocket` Read/Write Shutdown (`crates/fava-transport-websocket/src/connection.rs`)

```text
read_loop event                   Action
───────────────────────────────── ──────────────────────────────────────────────────────────
Message::Text(text)               observer.received(&text); decode(&text); if Ok(Some(msg)):
                                  select! {
                                      _ = control.changed() => return,
                                      res = incoming.send(Ok(msg)) => if res.is_err() { session.stop(); return; }
                                  }
Message::Close / Err / None       session.stop();                   // ALWAYS first: wakes write_loop & Connection::write
  (terminal == true)              let _ = incoming.try_send(item);  // Non-blocking best-effort error delivery
                                  return;
Message::Ping / Pong / Binary     Ignored for Nostr decoding; session stays open
                                  (if split sink requires flush for auto-Pong, wake writer cleanly)
```
