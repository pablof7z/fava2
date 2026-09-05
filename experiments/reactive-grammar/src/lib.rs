//! Reactive grammar experiment — `experiments/reactive-grammar`.
//!
//! Demonstrates that a single retained [`Subscription`] reacts coherently to
//! both Accounts and Events through `current()` + `changed()` grammar, without
//! app-managed child subscriptions, notification payload state, polling, or
//! copied owner state.
//!
//! Every type here is experiment-local. Names are provisional.

use std::sync::{Arc, Condvar, Mutex, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};

// ─── PublicKey ────────────────────────────────────────────────────────────

/// A simplified public key (experiment-local; not a Nostr Schnorr key).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PublicKey(pub u64);

impl std::fmt::Display for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pk:{}", self.0)
    }
}

// ─── Revision ─────────────────────────────────────────────────────────────

/// A monotonically increasing owner revision number.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Revision(pub u64);

impl std::fmt::Display for Revision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "r{}", self.0)
    }
}

// ─── Event ────────────────────────────────────────────────────────────────

/// A simplified Nostr event (experiment-local).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Simplified event identifier (not a Nostr hash).
    pub id: u64,
    /// Author public key.
    pub author: PublicKey,
    /// Nostr kind number.
    pub kind: u16,
    /// Text content.
    pub content: String,
}

// ─── Owner level snapshots ────────────────────────────────────────────────

/// Coherent point-in-time snapshot of Accounts state.
#[derive(Clone, Debug)]
pub struct AccountsLevel {
    /// Accounts revision at the time of this snapshot.
    pub revision: Revision,
    /// The current account, if any.
    pub current: Option<PublicKey>,
}

/// Coherent point-in-time snapshot of Events state.
#[derive(Clone, Debug)]
pub struct EventsLevel {
    /// Events revision at the time of this snapshot.
    pub revision: Revision,
    /// All currently accepted events.
    pub events: Vec<Event>,
}

// ─── Structural query values ─────────────────────────────────────────────

/// A closed query value resolved from Accounts' current level.
///
/// This is structural data, not app-supplied computation. Adding another
/// source requires another named variant understood by Subscriptions.
#[derive(Clone, Debug)]
pub enum AccountKeyValue {
    Current,
}

// ─── Query ────────────────────────────────────────────────────────────────

/// Author filter within a [`Query`].
///
/// `Value` is a closed structural binding, not a special subscription mode or
/// callback. Using `CurrentAccount::key()` does not open a private Accounts
/// read door (S-3 / F-4).
#[derive(Clone, Debug)]
pub enum AuthorFilter {
    /// Resolve a named Accounts value.
    ///
    /// An absent current account means "match nothing"; the filter axis is
    /// never removed.
    Value(AccountKeyValue),
    /// Match events authored by exactly these keys.
    Keys(Vec<PublicKey>),
    /// Match events from any author.
    Any,
}

/// A closed, declarative, reactive query description.
///
/// Inert until passed to [`Fava::subscribe`]. Opening the final query starts
/// work; intermediate values are nodes in the same dependency graph (S-3).
#[derive(Clone, Debug)]
pub struct Query {
    /// Kind numbers to match. Empty means match all kinds.
    pub kinds: Vec<u16>,
    /// Author constraint.
    pub authors: AuthorFilter,
}

impl Query {
    /// Start building an event query.
    pub fn events() -> QueryBuilder {
        QueryBuilder { kinds: Vec::new(), authors: AuthorFilter::Any }
    }
}

/// Builder for [`Query`].
pub struct QueryBuilder {
    kinds: Vec<u16>,
    authors: AuthorFilter,
}

impl QueryBuilder {
    /// Filter by kind numbers.
    pub fn kinds(mut self, kinds: impl IntoIterator<Item = u16>) -> Self {
        self.kinds = kinds.into_iter().collect();
        self
    }

    /// Filter by author.
    pub fn authors(mut self, filter: AuthorFilter) -> Self {
        self.authors = filter;
        self
    }

    /// Finalise the builder into a [`Query`].
    pub fn build(self) -> Query {
        Query { kinds: self.kinds, authors: self.authors }
    }
}

impl From<QueryBuilder> for Query {
    fn from(b: QueryBuilder) -> Self {
        b.build()
    }
}

/// Marker whose `key()` produces a closed structural account-value node.
///
/// Using this in a query makes the current account an ordinary plan node in
/// the dependency graph rather than a special subscription mode (S-3).
pub struct CurrentAccount;

impl CurrentAccount {
    /// Returns the structural binding for the current account key.
    pub fn key() -> AuthorFilter {
        AuthorFilter::Value(AccountKeyValue::Current)
    }
}

// ─── Query evaluation ─────────────────────────────────────────────────────

/// Evaluates `query` against coherent owner-level snapshots.
///
/// Pure function of the captured snapshots: no network, no I/O, no mutation.
/// Structural account values resolve against the Accounts snapshot; an absent
/// current account means "match nothing" without removing the filter axis.
fn evaluate(query: &Query, accounts: &AccountsLevel, events: &EventsLevel) -> Vec<Event> {
    events.events.iter().filter(|e| {
        if !query.kinds.is_empty() && !query.kinds.contains(&e.kind) {
            return false;
        }
        match &query.authors {
            AuthorFilter::Value(AccountKeyValue::Current) => {
                accounts.current.is_some_and(|current| e.author == current)
            }
            AuthorFilter::Keys(keys) => keys.contains(&e.author),
            AuthorFilter::Any => true,
        }
    }).cloned().collect()
}

// ─── Trigger ──────────────────────────────────────────────────────────────

/// What caused a [`SubscriptionRevision`] to be committed.
///
/// Computed by the worker by comparing the new owner revisions against those
/// captured in the previous revision. Recorded in the revision trace for
/// dependency audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The initial synchronous evaluation on subscription opening.
    Initial,
    /// Accounts state advanced; Events state did not.
    Accounts,
    /// Events state advanced; Accounts state did not.
    Events,
    /// Both Accounts and Events advanced since the previous revision.
    Both,
}

// ─── SubscriptionRevision ────────────────────────────────────────────────

/// One committed, coherent Subscription revision.
///
/// Every visible revision derives its `matches` from exactly the captured
/// `accounts_rev` and `events_rev` owner snapshots. No revision exposes a
/// partially evaluated result such as Bob's account key with Alice's events
/// (S-4 / F-7).
#[derive(Clone, Debug, PartialEq)]
pub struct SubscriptionRevision {
    /// Monotonically increasing sequence number within this Subscription.
    pub seq: u64,
    /// Accounts revision captured for this evaluation.
    pub accounts_rev: Revision,
    /// Events revision captured for this evaluation.
    pub events_rev: Revision,
    /// What triggered this revision (dependency audit trail).
    pub triggered_by: Trigger,
    /// Matching events for this revision.
    pub matches: Vec<Event>,
}

// ─── Wake-only signal ─────────────────────────────────────────────────────

/// A version-counted, wake-only signal.
///
/// Carries no payload. Receivers learn only that something changed and must
/// re-read owner levels to discover what. This is the single consumer grammar
/// shared by Accounts and Events (S-2 / F-2).
struct WakeSignal {
    version: Mutex<u64>,
    condvar: Condvar,
}

impl WakeSignal {
    fn new() -> Arc<Self> {
        Arc::new(WakeSignal {
            version: Mutex::new(0),
            condvar: Condvar::new(),
        })
    }

    fn version(&self) -> u64 {
        *self.version.lock().unwrap()
    }

    fn fire(&self) {
        let mut v = self.version.lock().unwrap();
        *v += 1;
        self.condvar.notify_all();
    }

    /// Blocks until `version > seen`. Returns immediately if already exceeded.
    fn wait_until_exceeds(&self, seen: u64) {
        let v = self.version.lock().unwrap();
        drop(self.condvar.wait_while(v, |v| *v <= seen).unwrap());
    }
}

// ─── Accounts owner ───────────────────────────────────────────────────────

struct AccountsInner {
    revision: Revision,
    current: Option<PublicKey>,
    mutation_log: Vec<String>,
}

/// Accounts owner. Sole authority over who Fava can act as and which account
/// is current. Only Accounts may write these facts (S-8 / F-3).
pub struct Accounts {
    inner: Mutex<AccountsInner>,
    /// Weak references so dropped Subscriptions are pruned automatically.
    subscribers: Mutex<Vec<Weak<WakeSignal>>>,
}

impl Accounts {
    fn new() -> Arc<Self> {
        Arc::new(Accounts {
            inner: Mutex::new(AccountsInner {
                revision: Revision(0),
                current: None,
                mutation_log: Vec::new(),
            }),
            subscribers: Mutex::new(Vec::new()),
        })
    }

    fn add_known(&self, key: PublicKey) {
        let mut inner = self.inner.lock().unwrap();
        inner.revision.0 += 1;
        let rev = inner.revision;
        inner.mutation_log.push(format!("accounts::add_known({key}) → {rev}"));
        drop(inner);
        self.notify();
    }

    fn switch_current(&self, key: Option<PublicKey>) {
        let mut inner = self.inner.lock().unwrap();
        inner.current = key;
        inner.revision.0 += 1;
        let rev = inner.revision;
        let label = key.map_or_else(|| "None".to_owned(), |k| k.to_string());
        inner.mutation_log.push(format!("accounts::switch_current({label}) → {rev}"));
        drop(inner);
        self.notify();
    }

    /// Returns a coherent point-in-time snapshot of Accounts state.
    pub fn level(&self) -> AccountsLevel {
        let inner = self.inner.lock().unwrap();
        AccountsLevel { revision: inner.revision, current: inner.current }
    }

    /// Mutation log — every Accounts-owned state change, in order (S-8).
    pub fn mutation_log(&self) -> Vec<String> {
        self.inner.lock().unwrap().mutation_log.clone()
    }

    fn add_subscriber(&self, signal: Arc<WakeSignal>) {
        self.subscribers.lock().unwrap().push(Arc::downgrade(&signal));
    }

    fn notify(&self) {
        self.subscribers.lock().unwrap().retain(|weak| {
            if let Some(sig) = weak.upgrade() {
                sig.fire();
                true
            } else {
                false // prune dead Subscriptions
            }
        });
    }
}

// ─── Events owner ─────────────────────────────────────────────────────────

struct EventsInner {
    revision: Revision,
    events: Vec<Event>,
    mutation_log: Vec<String>,
}

/// Events owner. Sole authority over accepted events (S-8 / F-3).
pub struct Events {
    inner: Mutex<EventsInner>,
    /// Weak references so dropped Subscriptions are pruned automatically.
    subscribers: Mutex<Vec<Weak<WakeSignal>>>,
}

impl Events {
    fn new() -> Arc<Self> {
        Arc::new(Events {
            inner: Mutex::new(EventsInner {
                revision: Revision(0),
                events: Vec::new(),
                mutation_log: Vec::new(),
            }),
            subscribers: Mutex::new(Vec::new()),
        })
    }

    fn accept(&self, event: Event) {
        let mut inner = self.inner.lock().unwrap();
        inner.revision.0 += 1;
        let rev = inner.revision;
        inner.mutation_log.push(format!(
            "events::accept(id={}, author={}, kind={}) → {}",
            event.id, event.author, event.kind, rev,
        ));
        inner.events.push(event);
        drop(inner);
        self.notify();
    }

    /// Returns a coherent point-in-time snapshot of Events state.
    pub fn level(&self) -> EventsLevel {
        let inner = self.inner.lock().unwrap();
        EventsLevel { revision: inner.revision, events: inner.events.clone() }
    }

    /// Mutation log — every Events-owned state change, in order (S-8).
    pub fn mutation_log(&self) -> Vec<String> {
        self.inner.lock().unwrap().mutation_log.clone()
    }

    fn add_subscriber(&self, signal: Arc<WakeSignal>) {
        self.subscribers.lock().unwrap().push(Arc::downgrade(&signal));
    }

    fn notify(&self) {
        self.subscribers.lock().unwrap().retain(|weak| {
            if let Some(sig) = weak.upgrade() {
                sig.fire();
                true
            } else {
                false // prune dead Subscriptions
            }
        });
    }
}

// ─── SubscriptionCore ─────────────────────────────────────────────────────

struct SubscriptionCore {
    inner: Mutex<SubscriptionInner>,
    condvar: Condvar,
}

struct SubscriptionInner {
    current: SubscriptionRevision,
    trace: Vec<SubscriptionRevision>,
    /// Sequence number last returned by `current()`.
    ///
    /// `changed()` waits for `current.seq > last_app_seen_seq`. This prevents
    /// the lost-wake race: if the worker commits a new revision between the
    /// app's `current()` call and its `changed()` call, `changed()` returns
    /// immediately (the revision is visible but not yet acknowledged) rather
    /// than waiting for a revision that may never come.
    last_app_seen_seq: u64,
}

// ─── Subscription ─────────────────────────────────────────────────────────

/// A reactive Subscription handle.
///
/// The app retains exactly one handle (S-1). Reading `current()` returns the
/// latest committed result instantly. Calling `changed()` blocks until the
/// next committed revision is visible — no payload is needed to reconstruct
/// the result (F-2). Subscriptions persists no copy of Accounts or Events
/// truth (F-3 / S-7).
pub struct Subscription {
    core: Arc<SubscriptionCore>,
    shutdown: Arc<AtomicBool>,
    dep_signal: Arc<WakeSignal>,
    worker: Option<JoinHandle<()>>,
}

impl Subscription {
    /// Returns the latest committed revision. Never blocks.
    ///
    /// Advances `last_app_seen_seq` so that the next `changed()` call waits
    /// for a strictly newer revision.
    pub fn current(&self) -> SubscriptionRevision {
        let mut inner = self.core.inner.lock().unwrap();
        let rev = inner.current.clone();
        inner.last_app_seen_seq = rev.seq;
        rev
    }

    /// Blocks until the next revision with a higher `seq` than the one last
    /// returned by `current()` is committed.
    ///
    /// S-5: returns only after a complete new `SubscriptionRevision` is
    /// visible through `current()`. The signal carries no payload; the caller
    /// reads `current()` to discover what changed.
    ///
    /// Lost-wake safety: `last_app_seen_seq` is set by `current()`. If the
    /// worker commits a new revision before this call, `current.seq` already
    /// exceeds `last_app_seen_seq` and this returns immediately — no change
    /// is lost.
    pub fn changed(&self) {
        let guard = self.core.inner.lock().unwrap();
        let since = guard.last_app_seen_seq;
        drop(self.core.condvar
            .wait_while(guard, |s| s.current.seq <= since)
            .unwrap());
    }

    /// Like `changed()` but returns `false` if `timeout` elapses first.
    pub fn changed_timeout(&self, timeout: std::time::Duration) -> bool {
        let guard = self.core.inner.lock().unwrap();
        let since = guard.last_app_seen_seq;
        let (_guard, result) = self.core.condvar
            .wait_timeout_while(guard, timeout, |s| s.current.seq <= since)
            .unwrap();
        !result.timed_out()
    }

    /// Every revision committed since opening, in chronological order.
    ///
    /// Index 0 is the initial synchronous revision. Subsequent entries record
    /// the captured `accounts_rev`, `events_rev`, and `triggered_by` that
    /// produced each result.
    pub fn revision_trace(&self) -> Vec<SubscriptionRevision> {
        self.core.inner.lock().unwrap().trace.clone()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        self.dep_signal.fire(); // unblock the worker so it can exit
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        // dep_signal Arc drops here; owners' Weak refs are pruned on next notify.
    }
}

// ─── Worker ───────────────────────────────────────────────────────────────

fn run_worker(
    dep_signal: Arc<WakeSignal>,
    mut seen_dep_v: u64,
    accounts: Arc<Accounts>,
    events: Arc<Events>,
    query: Arc<Query>,
    core: Arc<SubscriptionCore>,
    shutdown: Arc<AtomicBool>,
) {
    loop {
        // Wait for any owner transition. The dep_signal is fired by both
        // Accounts and Events. No payload: the worker re-reads both levels
        // on every wake (S-2 / F-5: no polling or reconciliation timers).
        dep_signal.wait_until_exceeds(seen_dep_v);

        if shutdown.load(Ordering::Acquire) {
            break;
        }

        // Advance seen version. Fires after this point trigger the next cycle.
        seen_dep_v = dep_signal.version();

        // Read both owner levels (each call is one atomic Mutex snapshot).
        let al = accounts.level();
        let el = events.level();

        // Evaluate: pure function of captured snapshots. No mutation of any
        // owner state (S-8 / F-3).
        let matches = evaluate(&query, &al, &el);

        // Commit whenever either owner revision has advanced past the last recorded
        // state, even if the result set is unchanged. Committing on every dep-signal
        // fire (which is exactly when an owner revision advances) keeps
        // `current().accounts_rev` and `current().events_rev` current, which:
        //   - makes the teardown/rebuild invariant (S-7) robust: rev_before captured
        //     by sub1 equals the revision sub2 reads at open, regardless of whether
        //     any intermediate dep produced a result change;
        //   - gives the revision trace a record for every upstream owner commit,
        //     satisfying "1 settled revision per upstream commit" universally.
        // The Mutex is held during commit and notify_all, matching the Mutex held in
        // `changed()` when it reads `last_app_seen_seq`, so no wake can be missed.
        let mut s = core.inner.lock().unwrap();
        if al.revision > s.current.accounts_rev || el.revision > s.current.events_rev {
            let prev_a = s.current.accounts_rev;
            let prev_e = s.current.events_rev;
            let triggered_by = match (al.revision > prev_a, el.revision > prev_e) {
                (true, true)   => Trigger::Both,
                (true, false)  => Trigger::Accounts,
                (false, true)  => Trigger::Events,
                (false, false) => unreachable!("commit requires at least one revision advance"),
            };

            // S-4: the new revision captures the exact revisions used in the
            // evaluation above — never a mix of stale and current levels.
            let new_rev = SubscriptionRevision {
                seq: s.current.seq + 1,
                accounts_rev: al.revision,
                events_rev: el.revision,
                triggered_by,
                matches,
            };
            s.current = new_rev.clone();
            s.trace.push(new_rev);
            core.condvar.notify_all(); // S-5: wake AFTER the commit
        }
    }
}

// ─── Fava assembly ────────────────────────────────────────────────────────

/// Fava assembly. Holds Accounts and Events; creates Subscriptions.
///
/// S-8: `switch_account` mutates only Accounts. `accept_event` mutates only
/// Events. Subscription results are derived and mutated only by the worker
/// that owns `SubscriptionCore`.
pub struct Fava {
    /// The Accounts owner.
    pub accounts: Arc<Accounts>,
    /// The Events owner.
    pub events: Arc<Events>,
    subscribe_count: AtomicU64,
}

impl Fava {
    /// Creates a new Fava instance with empty Accounts and Events.
    pub fn new() -> Self {
        Fava {
            accounts: Accounts::new(),
            events: Events::new(),
            subscribe_count: AtomicU64::new(0),
        }
    }

    // ── Accounts API ─────────────────────────────────────────────────────

    /// Introduces a known account without changing the current account.
    pub fn add_account(&self, key: PublicKey) {
        self.accounts.add_known(key);
    }

    /// Makes `key` the current account.
    pub fn switch_account(&self, key: PublicKey) {
        self.accounts.switch_current(Some(key));
    }

    /// Clears the current account.
    pub fn clear_account(&self) {
        self.accounts.switch_current(None);
    }

    // ── Events API ───────────────────────────────────────────────────────

    /// Accepts an event into Events.
    pub fn accept_event(&self, event: Event) {
        self.events.accept(event);
    }

    // ── Subscription API ─────────────────────────────────────────────────

    /// Opens a [`Subscription`] for `query`.
    ///
    /// Synchronous and performs no I/O. Subscriptions attaches to each
    /// owner's change signal before reading that owner's current level,
    /// evaluates one coherent initial result, commits the initial revision,
    /// starts the background worker, and returns the handle.
    ///
    /// S-6: if either owner advances during opening, `dep_signal.version()`
    /// exceeds `dep_v0`, so the worker re-evaluates immediately on first wake
    /// and commits a corrected revision. No change is missed.
    pub fn subscribe(&self, query: impl Into<Query>) -> Subscription {
        self.subscribe_count.fetch_add(1, Ordering::Relaxed);
        let query = Arc::new(query.into());
        let accounts = Arc::clone(&self.accounts);
        let events = Arc::clone(&self.events);
        build_subscription(query, accounts, events, None::<fn()>)
    }

    /// Opens a Subscription, calling `after_register` between owner
    /// registration and initial level snapshot.
    ///
    /// Used in deterministic opening-race tests to inject an owner change at
    /// a controlled point without polling or sleeping. Not for production use.
    pub fn subscribe_with_after_register<F: FnOnce()>(
        &self,
        query: impl Into<Query>,
        after_register: F,
    ) -> Subscription {
        self.subscribe_count.fetch_add(1, Ordering::Relaxed);
        let query = Arc::new(query.into());
        let accounts = Arc::clone(&self.accounts);
        let events = Arc::clone(&self.events);
        build_subscription(query, accounts, events, Some(after_register))
    }

    // ── Metrics ──────────────────────────────────────────────────────────

    /// Total number of `subscribe()` calls on this Fava instance.
    pub fn subscribe_count(&self) -> u64 {
        self.subscribe_count.load(Ordering::Relaxed)
    }

    /// Accounts mutation log — every Accounts-owned state change (S-8).
    pub fn accounts_mutation_log(&self) -> Vec<String> {
        self.accounts.mutation_log()
    }

    /// Events mutation log — every Events-owned state change (S-8).
    pub fn events_mutation_log(&self) -> Vec<String> {
        self.events.mutation_log()
    }
}

impl Default for Fava {
    fn default() -> Self {
        Self::new()
    }
}

// ─── Subscription opening ─────────────────────────────────────────────────

fn build_subscription<F: FnOnce()>(
    query: Arc<Query>,
    accounts: Arc<Accounts>,
    events: Arc<Events>,
    after_register: Option<F>,
) -> Subscription {
    // 1. Create the shared dependency signal.
    //    Accounts and Events will each fire this on every transition.
    let dep_signal = WakeSignal::new();

    // 2. Register with both owners BEFORE reading their levels (S-6).
    //    Any transition after this point fires dep_signal.
    accounts.add_subscriber(Arc::clone(&dep_signal));
    events.add_subscriber(Arc::clone(&dep_signal));

    // 3. Optional test hook: called between registration and snapshot.
    if let Some(hook) = after_register {
        hook();
    }

    // 4. Capture dep_signal version after registration.
    //    Any fire since step 2 sets version > dep_v0; the worker wakes
    //    immediately on first iteration and produces a corrected revision
    //    (S-6: no missed opening race).
    let dep_v0 = dep_signal.version();

    // 5. Read coherent owner-level snapshots.
    //    Each `level()` holds its owner's Mutex for the duration of the read.
    let al = accounts.level();
    let el = events.level();

    // 6. Evaluate the initial result (pure; no owner mutation).
    let matches = evaluate(&query, &al, &el);
    let initial = SubscriptionRevision {
        seq: 0,
        accounts_rev: al.revision,
        events_rev: el.revision,
        triggered_by: Trigger::Initial,
        matches,
    };

    // 7. Construct the shared core and start the worker.
    let core = Arc::new(SubscriptionCore {
        inner: Mutex::new(SubscriptionInner {
            current: initial.clone(),
            trace: vec![initial],
            last_app_seen_seq: 0,
        }),
        condvar: Condvar::new(),
    });
    let shutdown = Arc::new(AtomicBool::new(false));

    let worker = {
        let dep_signal = Arc::clone(&dep_signal);
        let core = Arc::clone(&core);
        let shutdown = Arc::clone(&shutdown);
        thread::spawn(move || {
            run_worker(dep_signal, dep_v0, accounts, events, query, core, shutdown);
        })
    };

    Subscription { core, shutdown, dep_signal, worker: Some(worker) }
}
