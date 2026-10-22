use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nostr::prelude::*;
use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore, broadcast};

#[allow(dead_code)]
mod matcher {
    include!("../../../../crates/fava-events/src/matcher.rs");
    impl Matcher {
        pub fn metrics(&self) -> (usize, u64) {
            (self.by_filter.len(), self.checks)
        }
    }
}

const CAPACITY: usize = 4096;
const LOCAL: u8 = 1;
const RELAY_A: u8 = 2;
const RELAY_B: u8 = 4;

#[derive(Clone, Copy, Debug)]
enum Action {
    Add(u8),
    Targets(u8),
    Withdraw(u8),
    Transient,
}

#[derive(Clone, Debug)]
struct Fact {
    key: usize,
    event: Arc<Event>,
    action: Action,
}
#[derive(Clone, Debug)]
struct Input {
    fact: Fact,
    sent: Instant,
}
#[derive(Clone)]
struct Selected {
    event: Arc<Event>,
    sources: u8,
    targets: u8,
    sent: Instant,
    key: usize,
}
#[derive(Clone)]
enum Change {
    Present(Arc<Selected>),
    Removed(Instant),
}
#[derive(Default)]
struct ReadState {
    current: HashMap<EventId, Arc<Selected>>,
    pending: HashMap<EventId, Change>,
    transient: Vec<Arc<Selected>>,
    peak_pending: usize,
    collapsed: u64,
    offered: u64,
    pending_content_bytes: usize,
    peak_pending_content_bytes: usize,
}
struct Read {
    filter: Filter,
    scope: u8,
    state: Mutex<ReadState>,
    wake: Notify,
}

fn admits(scope: u8, sources: u8, targets: u8) -> bool {
    match scope {
        0 => sources != 0 || targets != 0,
        1 => sources & RELAY_A != 0 || targets & RELAY_A != 0,
        2 => sources & LOCAL != 0,
        _ => unreachable!(),
    }
}

fn selected(fact: &Fact, old: Option<&Selected>, sent: Instant) -> Arc<Selected> {
    let (mut sources, mut targets) = old.map_or((0, 0), |s| (s.sources, s.targets));
    match fact.action {
        Action::Add(source) => sources |= source,
        Action::Targets(value) => targets = value,
        Action::Withdraw(source) => {
            sources &= !source;
            if source == LOCAL {
                targets = 0;
            }
        }
        Action::Transient => sources = RELAY_A,
    }
    Arc::new(Selected {
        event: fact.event.clone(),
        sources,
        targets,
        sent,
        key: fact.key,
    })
}

fn unchanged(a: &Selected, b: &Selected) -> bool {
    Arc::ptr_eq(&a.event, &b.event) && a.sources == b.sources && a.targets == b.targets
}

fn offer(read: &Read, result: Arc<Selected>, transient: bool) -> bool {
    let mut state = read.state.lock().unwrap();
    let id = result.event.id;
    if transient {
        if !admits(read.scope, result.sources, result.targets) {
            return false;
        }
        state.transient.push(result);
        state.pending_content_bytes += state.transient.last().unwrap().event.content.len();
    } else if admits(read.scope, result.sources, result.targets) {
        if state
            .current
            .get(&id)
            .is_some_and(|old| unchanged(old, &result))
        {
            return false;
        }
        state.current.insert(id, result.clone());
        state.pending_content_bytes += result.event.content.len();
        if let Some(old) = state.pending.insert(id, Change::Present(result)) {
            state.collapsed += 1;
            if let Change::Present(old) = old {
                state.pending_content_bytes -= old.event.content.len();
            }
        }
    } else {
        if state.current.remove(&id).is_none() {
            return false;
        }
        if let Some(old) = state.pending.insert(id, Change::Removed(result.sent)) {
            state.collapsed += 1;
            if let Change::Present(old) = old {
                state.pending_content_bytes -= old.event.content.len();
            }
        }
    }
    state.offered += 1;
    state.peak_pending = state
        .peak_pending
        .max(state.pending.len() + state.transient.len());
    state.peak_pending_content_bytes = state
        .peak_pending_content_bytes
        .max(state.pending_content_bytes);
    drop(state);
    read.wake.notify_one();
    true
}

fn command(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}
fn usage() -> (f64, f64, u64) {
    let mut r = std::mem::MaybeUninit::<libc::rusage>::uninit();
    unsafe {
        libc::getrusage(libc::RUSAGE_SELF, r.as_mut_ptr());
        let r = r.assume_init();
        (
            r.ru_utime.tv_sec as f64 + r.ru_utime.tv_usec as f64 / 1e6,
            r.ru_stime.tv_sec as f64 + r.ru_stime.tv_usec as f64 / 1e6,
            r.ru_maxrss as u64,
        )
    }
}
fn load() -> Vec<f64> {
    let mut values = [0.0; 3];
    unsafe {
        libc::getloadavg(values.as_mut_ptr(), 3);
    }
    values.to_vec()
}
fn rss_kib() -> u64 {
    command("ps", &["-o", "rss=", "-p", &std::process::id().to_string()])
        .parse()
        .unwrap_or(0)
}
fn distribution(values: &[u64]) -> Value {
    if values.is_empty() {
        return json!({"samples":0});
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let at = |q: usize| sorted[((sorted.len() - 1) * q) / 100] as f64 / 1000.0;
    json!({"samples":sorted.len(),"p50_ms":at(50),"p95_ms":at(95),"p99_ms":at(99),"max_ms":*sorted.last().unwrap() as f64/1000.0})
}
fn elapsed_us(start: Instant) -> u64 {
    start.elapsed().as_micros() as u64
}

fn fixture(count: usize, read_count: usize) -> (Vec<Fact>, Vec<Arc<Read>>, Value) {
    let started = Instant::now();
    let keys: Vec<_> = (1..=8)
        .map(|i| Keys::parse(&format!("{i:064x}")).unwrap())
        .collect();
    let roots: Vec<_> = (1..=8)
        .map(|i| EventId::from_hex(&format!("{i:064x}")).unwrap())
        .collect();
    let mut facts = Vec::with_capacity(count);
    let mut distinct = 0;
    let mut bytes = 0;
    let mut event_sizes = BTreeMap::<usize, usize>::new();
    for cycle in 0..count.div_ceil(10) {
        let size = match cycle % 100 {
            0 => 131072,
            1..=9 => 16384,
            _ => 2048,
        };
        let event = |kind: Kind, n: usize| {
            let event = EventBuilder::new(kind, "x".repeat(size))
                .tags([
                    Tag::public_key(keys[cycle % 8].public_key()),
                    Tag::event(roots[cycle % 8]),
                    Tag::parse(["h".to_string(), format!("group-{}", cycle % 8)]).unwrap(),
                ])
                .custom_created_at(Timestamp::from_secs(1_800_000_000 + n as u64))
                .finalize(&keys[cycle % 8])
                .unwrap();
            assert!(event.verify_id() && event.verify_signature());
            Arc::new(event)
        };
        let kind = [
            Kind::TextNote,
            Kind::Reaction,
            Kind::Custom(9),
            Kind::Custom(10002),
        ][cycle % 4];
        let persistent = event(kind, cycle * 2);
        let transient = event(Kind::Custom(20001), cycle * 2 + 1);
        // A separately admitted duplicate allocation is intentionally retained in the corpus.
        let duplicate = Arc::new((*persistent).clone());
        assert!(duplicate.verify_id() && duplicate.verify_signature());
        distinct += 3;
        bytes += size * 3;
        *event_sizes.entry(size).or_default() += 3;
        let actions = [
            Action::Add(LOCAL),
            Action::Targets(RELAY_A),
            Action::Targets(RELAY_B),
            Action::Add(RELAY_B),
            Action::Add(RELAY_A),
            Action::Withdraw(LOCAL),
            Action::Add(RELAY_A),
            Action::Add(RELAY_B),
            Action::Transient,
            Action::Transient,
        ];
        for (position, action) in actions.into_iter().enumerate() {
            if facts.len() == count {
                break;
            }
            let event = if position >= 8 {
                transient.clone()
            } else if position == 7 {
                duplicate.clone()
            } else {
                persistent.clone()
            };
            facts.push(Fact {
                key: facts.len(),
                event,
                action,
            });
        }
    }
    let reads = (0..read_count)
        .map(|i| {
            let n = (i / 7) % 8;
            let filter = match i % 7 {
                0 => Filter::new()
                    .author(keys[n].public_key())
                    .kinds([Kind::TextNote, Kind::Reaction]),
                1 => Filter::new().pubkey(keys[n].public_key()).kinds([
                    Kind::TextNote,
                    Kind::Reaction,
                    Kind::Custom(20001),
                ]),
                2 => Filter::new().event(roots[n]).kind(Kind::TextNote),
                3 => Filter::new()
                    .author(keys[n].public_key())
                    .kind(Kind::Custom(10002)),
                4 => Filter::new().event(roots[n]).kind(Kind::Reaction),
                5 => Filter::new()
                    .custom_tag(
                        SingleLetterTag::from_char('h').unwrap(),
                        format!("group-{n}"),
                    )
                    .kind(Kind::Custom(9)),
                _ => Filter::new().kinds([
                    Kind::TextNote,
                    Kind::Reaction,
                    Kind::Custom(9),
                    Kind::Custom(10002),
                    Kind::Custom(20001),
                ]),
            };
            Arc::new(Read {
                filter,
                scope: match i % 10 {
                    0..=4 => 0,
                    5..=8 => 1,
                    _ => 2,
                },
                state: Mutex::new(ReadState::default()),
                wake: Notify::new(),
            })
        })
        .collect();
    (
        facts,
        reads,
        json!({"fixture_and_admission_ms":started.elapsed().as_secs_f64()*1000.0,
        "distinct_event_allocations":distinct,"content_bytes":bytes,"event_sizes":event_sizes,
        "admission_checks":distinct,"signature_checks_inside_timed_path":0}),
    )
}

struct Expected {
    current: Vec<HashMap<EventId, (u8, u8)>>,
    transient: Vec<BTreeSet<usize>>,
    qualifying: u64,
    held: HashMap<EventId, (u8, u8)>,
}
fn oracle(facts: &[Fact], reads: &[Arc<Read>]) -> Expected {
    let mut held = HashMap::<EventId, (u8, u8)>::new();
    let mut current = vec![HashMap::new(); reads.len()];
    let mut transient = vec![BTreeSet::new(); reads.len()];
    let mut qualifying = 0;
    for fact in facts {
        let pair = if matches!(fact.action, Action::Transient) {
            (RELAY_A, 0)
        } else {
            let pair = held.entry(fact.event.id).or_default();
            match fact.action {
                Action::Add(s) => pair.0 |= s,
                Action::Targets(t) => pair.1 = t,
                Action::Withdraw(s) => {
                    pair.0 &= !s;
                    if s == LOCAL {
                        pair.1 = 0;
                    }
                }
                Action::Transient => unreachable!(),
            }
            *pair
        };
        for (i, read) in reads.iter().enumerate() {
            if !read
                .filter
                .match_event(&fact.event, MatchEventOptions::default())
            {
                continue;
            }
            let admitted = match read.scope {
                0 => pair.0 != 0 || pair.1 != 0,
                1 => (pair.0 | pair.1) & RELAY_A != 0,
                2 => pair.0 & LOCAL != 0,
                _ => unreachable!(),
            };
            if admitted {
                qualifying += 1;
            }
            if matches!(fact.action, Action::Transient) {
                if admitted {
                    transient[i].insert(fact.key);
                }
            } else if admitted {
                current[i].insert(fact.event.id, pair);
            } else {
                current[i].remove(&fact.event.id);
            }
        }
    }
    Expected {
        current,
        transient,
        qualifying,
        held,
    }
}

fn differences(want: &HashMap<EventId, (u8, u8)>, got: &HashMap<EventId, (u8, u8)>) -> Value {
    let mut missing = 0;
    let mut extra = 0;
    let mut wrong = 0;
    let mut examples = Vec::new();
    for (id, pair) in want {
        let observed = got.get(id);
        if observed.is_none() {
            missing += 1;
        } else if observed != Some(pair) {
            wrong += 1;
        } else {
            continue;
        }
        if examples.len() < 20 {
            examples.push(
                json!({"id":id.to_hex(),"expected_sources":pair.0,"expected_targets":pair.1,
            "observed_sources":observed.map(|p|p.0),"observed_targets":observed.map(|p|p.1)}),
            );
        }
    }
    for id in got.keys() {
        if !want.contains_key(id) {
            extra += 1;
        }
    }
    json!({"missing_rows":missing,"extra_rows":extra,"wrong_sources_or_targets":wrong,"examples":examples,
        "comparison":"independent all-input expected-answer log"})
}

#[derive(Default)]
struct ReceiverResult {
    received: u64,
    processed: u64,
    skipped: u64,
    incidents: u64,
    max_distance: usize,
    final_distance: usize,
    in_flight: usize,
    deadline: bool,
    seen: BTreeSet<usize>,
    receive: Vec<u64>,
    processed_latency: Vec<u64>,
    service: Vec<u64>,
    offers: Vec<u64>,
    applied: HashMap<EventId, Arc<Selected>>,
    canonical: usize,
    checks: u64,
    matched: u64,
    rejected: u64,
    updates: u64,
}
impl ReceiverResult {
    fn summary(&self, sent: usize) -> Value {
        json!({"sent":sent,"received":self.received,"processed_or_applied":self.processed,
            "lagged_incidents":self.incidents,"lagged_skipped":self.skipped,
            "missing_input_keys":(0..sent).filter(|key|!self.seen.contains(key)).collect::<Vec<_>>(),
            "max_cursor_distance":self.max_distance,"final_cursor_distance":self.final_distance,
            "received_unprocessed":self.in_flight,"deadline_reached":self.deadline,
            "accounted":self.received+self.skipped+self.final_distance as u64 == sent as u64,
            "distance_samples":"inside receiver before receive and after processing; may miss suspended peaks",
            "send_to_receive":distribution(&self.receive),"send_to_processed_or_apply":distribution(&self.processed_latency),
            "receive_to_processed_or_apply":distribution(&self.service)})
    }
}

struct DrainResult {
    wakes: u64,
    entries: u64,
    latency: Vec<u64>,
    transient: BTreeSet<usize>,
}
async fn reader(
    read: Arc<Read>,
    done: Arc<AtomicBool>,
    start: Instant,
    pause: bool,
) -> DrainResult {
    let mut result = DrainResult {
        wakes: 0,
        entries: 0,
        latency: vec![],
        transient: BTreeSet::new(),
    };
    let mut paused = false;
    loop {
        read.wake.notified().await;
        if pause && !paused && start.elapsed() >= Duration::from_secs(10) {
            paused = true;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        result.wakes += 1;
        let (pending, transient) = {
            let mut s = read.state.lock().unwrap();
            s.pending_content_bytes = 0;
            (
                std::mem::take(&mut s.pending),
                std::mem::take(&mut s.transient),
            )
        };
        result.entries += (pending.len() + transient.len()) as u64;
        for change in pending.into_values() {
            result.latency.push(match change {
                Change::Present(s) => elapsed_us(s.sent),
                Change::Removed(sent) => elapsed_us(sent),
            });
        }
        for s in transient {
            result.latency.push(elapsed_us(s.sent));
            result.transient.insert(s.key);
        }
        if done.load(Ordering::Acquire) {
            break;
        }
    }
    result
}

async fn events_worker(
    mut rx: broadcast::Receiver<Input>,
    mut matcher: matcher::Matcher,
    reads: Vec<Arc<Read>>,
    processed: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    stall_ms: u64,
    start: Instant,
) -> ReceiverResult {
    let mut r = ReceiverResult::default();
    let mut held = HashMap::<EventId, Arc<Selected>>::new();
    let mut stalled = false;
    loop {
        if stop.load(Ordering::Acquire) {
            r.deadline = true;
            break;
        }
        r.max_distance = r.max_distance.max(rx.len());
        match tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
            Ok(Ok(input)) => {
                r.received += 1;
                r.seen.insert(input.fact.key);
                r.receive.push(elapsed_us(input.sent));
                let received = Instant::now();
                if stall_ms > 0 && !stalled && start.elapsed() >= Duration::from_secs(10) {
                    stalled = true;
                    tokio::time::sleep(Duration::from_millis(stall_ms)).await;
                }
                let transient = matches!(input.fact.action, Action::Transient);
                let s = selected(
                    &input.fact,
                    held.get(&input.fact.event.id).map(Arc::as_ref),
                    input.sent,
                );
                if !transient {
                    held.insert(input.fact.event.id, s.clone());
                }
                let ids = matcher.matching(&input.fact.event);
                r.matched += ids.len() as u64;
                for id in ids {
                    let read = &reads[id as usize];
                    if !admits(read.scope, s.sources, s.targets) {
                        r.rejected += 1;
                    }
                    if offer(read, s.clone(), transient) {
                        r.updates += 1;
                        r.offers.push(elapsed_us(input.sent));
                    }
                }
                r.processed += 1;
                r.processed_latency.push(elapsed_us(input.sent));
                r.service.push(elapsed_us(received));
                processed.store(r.processed, Ordering::Release);
                r.max_distance = r.max_distance.max(rx.len());
            }
            Ok(Err(broadcast::error::RecvError::Lagged(n))) => {
                r.skipped += n;
                r.incidents += 1;
            }
            Ok(Err(broadcast::error::RecvError::Closed)) => break,
            Err(_) => continue,
        }
    }
    r.final_distance = rx.len();
    let (n, checks) = matcher.metrics();
    r.canonical = n;
    r.checks = checks;
    r.applied = held;
    r
}

async fn cache_worker(
    mut rx: broadcast::Receiver<Input>,
    delay: u64,
    applied: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
) -> ReceiverResult {
    let mut r = ReceiverResult::default();
    loop {
        if stop.load(Ordering::Acquire) {
            r.deadline = true;
            break;
        }
        r.max_distance = r.max_distance.max(rx.len());
        match tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
            Ok(Ok(input)) => {
                r.received += 1;
                r.seen.insert(input.fact.key);
                r.receive.push(elapsed_us(input.sent));
                let received = Instant::now();
                if delay != 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                if stop.load(Ordering::Acquire) {
                    r.in_flight = 1;
                    r.deadline = true;
                    break;
                }
                if !matches!(input.fact.action, Action::Transient) {
                    let s = selected(
                        &input.fact,
                        r.applied.get(&input.fact.event.id).map(Arc::as_ref),
                        input.sent,
                    );
                    r.applied.insert(input.fact.event.id, s);
                }
                r.processed += 1;
                applied.store(r.processed, Ordering::Release);
                r.processed_latency.push(elapsed_us(input.sent));
                r.service.push(elapsed_us(received));
                r.max_distance = r.max_distance.max(rx.len());
            }
            Ok(Err(broadcast::error::RecvError::Lagged(n))) => {
                r.skipped += n;
                r.incidents += 1;
            }
            Ok(Err(broadcast::error::RecvError::Closed)) => break,
            Err(_) => continue,
        }
    }
    r.final_distance = rx.len();
    r
}

async fn completion_probe(gated: bool, mode: &str, event: Arc<Event>) -> Value {
    let read = Arc::new(Read {
        filter: Filter::new().kind(event.kind),
        scope: if mode.contains("ok") || mode.contains("refusal") {
            1
        } else {
            0
        },
        state: Mutex::new(ReadState::default()),
        wake: Notify::new(),
    });
    let gate = Arc::new(Semaphore::new(if gated { 0 } else { 1 }));
    let (tx, mut rx) = broadcast::channel::<Input>(CAPACITY);
    let r = read.clone();
    let g = gate.clone();
    if mode == "refusal-established" {
        offer(
            &read,
            Arc::new(Selected {
                event: event.clone(),
                sources: RELAY_A,
                targets: 0,
                sent: Instant::now(),
                key: 0,
            }),
            false,
        );
    }
    let worker = tokio::spawn(async move {
        let mut matcher = matcher::Matcher::default();
        matcher.register(0, std::slice::from_ref(&r.filter));
        let mut received = 0;
        let mut skipped = 0;
        loop {
            match rx.recv().await {
                Ok(input) => {
                    received += 1;
                    let _permit = g.acquire().await.unwrap();
                    for _ in matcher.matching(&input.fact.event) {
                        offer(&r, selected(&input.fact, None, input.sent), false);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => skipped += n,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
        (received, skipped)
    });
    let sent = Instant::now();
    let enqueued = mode == "relay-list" || mode == "successful-ok";
    if enqueued {
        tx.send(Input {
            fact: Fact {
                key: 0,
                event: event.clone(),
                action: Action::Add(RELAY_A),
            },
            sent,
        })
        .unwrap();
    }
    // The completion belongs to a separate operation output; it proves no selected delivery.
    let (answer, observation) = tokio::sync::oneshot::channel();
    answer
        .send(mode != "refusal" && mode != "refusal-established")
        .unwrap();
    let success = observation.await.unwrap();
    let immediate = read.state.lock().unwrap().current.get(&event.id).cloned();
    let immediate_delay = elapsed_us(sent);
    if gated {
        gate.add_permits(1);
    }
    drop(tx);
    let (received, skipped) = worker.await.unwrap();
    let later = read.state.lock().unwrap().current.get(&event.id).cloned();
    let relays = |selected: Option<&Arc<Selected>>| -> Vec<String> {
        selected
            .map(|s| {
                s.event
                    .tags
                    .iter()
                    .filter_map(|tag| {
                        let parts = tag.as_slice();
                        if parts.first().is_some_and(|p| p == "r") {
                            parts.get(1).cloned()
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    json!({"mode":mode,"gated":gated,"completion_success":success,"enqueued":enqueued,
        "event_kind":event.kind.as_u16(),"at_completion_relay_list_destinations":relays(immediate.as_ref()),
        "later_relay_list_destinations":relays(later.as_ref()),
        "received":received,"skipped":skipped,"at_completion_visible":immediate.is_some(),
        "at_completion_actual_relay_a":immediate.as_ref().is_some_and(|s|s.sources&RELAY_A!=0),
        "consumer_declares_no_list":mode=="relay-list"&&immediate.is_none(),
        "consumer_declares_not_visible_after_ok":mode=="successful-ok"&&immediate.is_none(),
        "later_visible":later.is_some(),"later_actual_relay_a":later.as_ref().is_some_and(|s|s.sources&RELAY_A!=0),
        "completion_observed_us_after_enqueue":immediate_delay,"later_observed_us_after_enqueue":elapsed_us(sent),
        "later_selected_delivery_corrects_choice":enqueued&&immediate.is_none()&&later.is_some()})
}

async fn sharing_probe(event: Arc<Event>) -> Value {
    let reads: Vec<_> = (0..1000)
        .map(|_| {
            Arc::new(Read {
                filter: Filter::new().kind(event.kind),
                scope: 0,
                state: Mutex::new(ReadState::default()),
                wake: Notify::new(),
            })
        })
        .collect();
    let mut matcher = matcher::Matcher::default();
    for (i, read) in reads.iter().enumerate() {
        matcher.register(i as u64, std::slice::from_ref(&read.filter));
    }
    let (tx, rx) = broadcast::channel(CAPACITY);
    tx.send(Input {
        fact: Fact {
            key: 0,
            event: event.clone(),
            action: Action::Add(RELAY_A),
        },
        sent: Instant::now(),
    })
    .unwrap();
    drop(tx);
    let received = events_worker(
        rx,
        matcher,
        reads.clone(),
        Arc::new(AtomicU64::new(0)),
        Arc::new(AtomicBool::new(false)),
        0,
        Instant::now(),
    )
    .await;
    let identical = reads.iter().all(|read| {
        let s = read.state.lock().unwrap();
        s.current.get(&event.id).is_some_and(|record| Arc::ptr_eq(&record.event, &event))
            && matches!(s.pending.get(&event.id), Some(Change::Present(record)) if Arc::ptr_eq(&record.event,&event))
    });
    json!({"same_allocation_in_1000_read_current_and_pending_entries":identical,
        "receiver_received":received.received,"receiver_skipped":received.skipped,
        "canonical_filters":received.canonical,"full_checks":received.checks,"selected_updates":received.updates,
        "proof":"separate one-input broadcast -> actual matcher -> 1000 read current/pending identity probe; not a high-overlap volume measurement"})
}

async fn run(args: Vec<String>) -> Value {
    let profile = args.get(1).map(String::as_str).unwrap_or("smoke");
    let cache = args.get(2).map(String::as_str).unwrap_or("off");
    let count: usize = if profile == "representative" || profile == "stall" {
        11000
    } else if profile == "sweep" {
        args.get(3).unwrap().parse::<usize>().unwrap() * 2
    } else {
        50
    };
    let read_count = if profile == "smoke" { 10 } else { 1000 };
    let delay = if cache == "slow" { 10 } else { 0 };
    let before = usage();
    let initial_rss = rss_kib();
    let before_load = load();
    let host_activity_before = command("ps", &["-Ao", "pid,pcpu,comm", "-r"]);
    let (facts, reads, corpus) = fixture(count, read_count);
    let oracle_start = Instant::now();
    let expected = oracle(&facts, &reads);
    let oracle_ms = oracle_start.elapsed().as_secs_f64() * 1000.0;
    let mut matcher = matcher::Matcher::default();
    for (i, r) in reads.iter().enumerate() {
        matcher.register(i as u64, std::slice::from_ref(&r.filter));
    }
    let after_fixture_rss = rss_kib();
    let timed_usage = usage();
    let start = Instant::now();
    let (tx, rx) = broadcast::channel::<Input>(CAPACITY);
    let cache_rx = if cache == "off" {
        None
    } else {
        Some(tx.subscribe())
    };
    let actual_receivers = tx.receiver_count();
    let processed = Arc::new(AtomicU64::new(0));
    let applied = Arc::new(AtomicU64::new(0));
    let sent_count = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let sampling_done = Arc::new(AtomicBool::new(false));
    let events = tokio::spawn(events_worker(
        rx,
        matcher,
        reads.clone(),
        processed.clone(),
        stop.clone(),
        if profile == "stall" { 1000 } else { 0 },
        start,
    ));
    let cache_task =
        cache_rx.map(|rx| tokio::spawn(cache_worker(rx, delay, applied.clone(), stop.clone())));
    let mut readers = Vec::new();
    for (i, r) in reads.iter().enumerate() {
        readers.push(tokio::spawn(reader(
            r.clone(),
            done.clone(),
            start,
            i == 6 && profile != "smoke" && profile != "sweep",
        )));
    }
    let p = processed.clone();
    let a = applied.clone();
    let s = sent_count.clone();
    let end = sampling_done.clone();
    let sampler = tokio::spawn(async move {
        let mut points = Vec::new();
        let mut ticker = tokio::time::interval(Duration::from_millis(100));
        while !end.load(Ordering::Acquire) {
            ticker.tick().await;
            let sent = s.load(Ordering::Acquire);
            let processed = p.load(Ordering::Acquire);
            points.push(json!({"elapsed_ms":start.elapsed().as_millis(),"sent":sent,"events_processed":processed,
                "cache_applied":a.load(Ordering::Acquire),"events_outstanding_counter":sent.saturating_sub(processed),"load":load()}));
        }
        points
    });
    let schedule = if profile == "sweep" {
        vec![(2000, args[3].parse::<usize>().unwrap())]
    } else if profile == "smoke" {
        vec![(1000, 50)]
    } else {
        vec![(10000, 50), (2000, 5000), (10000, 50)]
    };
    let mut lateness = Vec::new();
    let mut send_duration = Vec::new();
    let mut phase_results = Vec::new();
    let mut cursor = 0;
    let mut scheduled_ms = 0;
    for (duration_ms, rate) in schedule {
        let n = duration_ms * rate / 1000;
        let phase_start = Instant::now();
        let mut first = None;
        let mut last = None;
        for i in 0..n {
            let deadline =
                start + Duration::from_micros((scheduled_ms * 1000 + i * 1_000_000 / rate) as u64);
            tokio::time::sleep_until(deadline.into()).await;
            let now = Instant::now();
            lateness.push(now.saturating_duration_since(deadline).as_micros() as u64);
            let send_start = Instant::now();
            tx.send(Input {
                fact: facts[cursor].clone(),
                sent: now,
            })
            .unwrap();
            send_duration.push(elapsed_us(send_start));
            sent_count.fetch_add(1, Ordering::Release);
            cursor += 1;
            first.get_or_insert(now);
            last = Some(now);
        }
        let actual_ms = phase_start.elapsed().as_secs_f64() * 1000.0;
        phase_results.push(json!({"intended_duration_ms":duration_ms,"intended_rate":rate,"sent":n,"actual_phase_send_ms":actual_ms,
            "first_to_last_send_ms":last.unwrap().duration_since(first.unwrap()).as_secs_f64()*1000.0,
            "actual_first_to_last_rate":(n-1)as f64/last.unwrap().duration_since(first.unwrap()).as_secs_f64()}));
        scheduled_ms += duration_ms;
    }
    let end_input = Instant::now();
    let end_input_processed = processed.load(Ordering::Acquire);
    let end_input_applied = applied.load(Ordering::Acquire);
    drop(tx);
    let deadline_stop = stop.clone();
    let deadline = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        deadline_stop.store(true, Ordering::Release);
    });
    let events_result = events.await.unwrap();
    let events_drain_ms = end_input.elapsed().as_secs_f64() * 1000.0;
    done.store(true, Ordering::Release);
    for r in &reads {
        r.wake.notify_one();
    }
    let mut drain_results = Vec::new();
    for task in readers {
        drain_results.push(task.await.unwrap());
    }
    let cache_result = if let Some(task) = cache_task {
        Some(task.await.unwrap())
    } else {
        None
    };
    deadline.abort();
    sampling_done.store(true, Ordering::Release);
    let time_series = sampler.await.unwrap();
    let timed_wall = start.elapsed().as_secs_f64();
    let after = usage();
    let post_drain_rss = rss_kib();
    let mut wrong_reads = Vec::new();
    let mut transient_missing = 0;
    let mut transient_extra = 0;
    let mut current_entries = 0;
    let mut pending_entries = 0;
    let mut collapsed = 0;
    let mut offered = 0;
    let mut slow_peak = 0;
    let mut slow_peak_content = 0;
    let mut latency = Vec::new();
    let mut wakes = 0;
    let mut delivered = 0;
    let mut view_examples = Vec::new();
    let mut transient_missing_examples = Vec::new();
    let mut actual_sources = 0;
    let mut expected_sources = 0;
    for (i, r) in reads.iter().enumerate() {
        let state = r.state.lock().unwrap();
        let current: HashMap<_, _> = state
            .current
            .iter()
            .map(|(id, s)| (*id, (s.sources, s.targets)))
            .collect();
        if current != expected.current[i] {
            wrong_reads.push(i);
            if view_examples.len() < 10 {
                view_examples.push(
                    json!({"read":i,"difference":differences(&expected.current[i],&current)}),
                );
            }
        }
        actual_sources += current.len();
        expected_sources += expected.current[i].len();
        current_entries += state.current.len();
        pending_entries += state.pending.len() + state.transient.len();
        collapsed += state.collapsed;
        offered += state.offered;
        if i == 6 {
            slow_peak = state.peak_pending;
            slow_peak_content = state.peak_pending_content_bytes;
        }
        transient_missing += expected.transient[i]
            .difference(&drain_results[i].transient)
            .count();
        if transient_missing_examples.len() < 20 {
            for key in expected.transient[i]
                .difference(&drain_results[i].transient)
                .take(20 - transient_missing_examples.len())
            {
                transient_missing_examples.push(json!({"read":i,"key":key}));
            }
        }
        transient_extra += drain_results[i]
            .transient
            .difference(&expected.transient[i])
            .count();
        latency.extend_from_slice(&drain_results[i].latency);
        wakes += drain_results[i].wakes;
        delivered += drain_results[i].entries;
    }
    let cache_wrong = cache_result.as_ref().map(|c| {
        differences(
            &expected.held,
            &c.applied
                .iter()
                .map(|(id, s)| (*id, (s.sources, s.targets)))
                .collect(),
        )
    });
    let events_fact_difference = differences(
        &expected.held,
        &events_result
            .applied
            .iter()
            .map(|(id, s)| (*id, (s.sources, s.targets)))
            .collect(),
    );
    let mut probes = Vec::new();
    if profile == "smoke" {
        let probe_key = Keys::parse(&format!("{:064x}", 1)).unwrap();
        let probe_event = EventBuilder::new(Kind::RelayList, "")
            .tag(Tag::parse(["r", "wss://relay.example/", "write"]).unwrap())
            .custom_created_at(Timestamp::from_secs(1_800_000_000))
            .finalize(&probe_key)
            .unwrap();
        assert!(probe_event.verify_id() && probe_event.verify_signature());
        let probe_event = Arc::new(probe_event);
        for gated in [false, true] {
            for mode in [
                "relay-list",
                "no-list",
                "successful-ok",
                "refusal",
                "refusal-established",
            ] {
                for _ in 0..100 {
                    probes.push(completion_probe(gated, mode, probe_event.clone()).await);
                }
            }
        }
    }
    // Allocation identity proof is separate from the mixed workload volume measurement.
    let sharing = sharing_probe(facts[0].event.clone()).await;
    json!({"provenance":{"command":std::env::args().collect::<Vec<_>>(),"revision":command("git",&["rev-parse","HEAD"]),
        "dirty_status":command("git",&["status","--short"]),"rust":command("rustc",&["--version"]),"tokio":"1.53.1","nostr":"0.45.3",
        "matcher_source":"include of crates/fava-events/src/matcher.rs, unchanged", "build_profile":"release","os":command("uname",&["-a"]),
        "cpu":command("sysctl",&["-n","machdep.cpu.brand_string"]),"logical_cpus":std::thread::available_parallelism().unwrap().get(),
        "runtime_workers":4,"seed":20261009,"classification":if profile=="stall" {"forced-stall"}else{"synthetic-assumed"},
        "runner_source_hash":command("shasum",&["-a","256","experiments/communication-sol/runner/src/main.rs"]),
        "runner_binary_hash":command("shasum",&["-a","256",&std::env::current_exe().unwrap().to_string_lossy()]),
        "lockfile_hash":command("shasum",&["-a","256","experiments/communication-sol/runner/Cargo.lock"]),
        "profile":profile,"cache":cache,"manifest_hash":command("shasum",&["-a","256","experiments/communication-sol/manifest.json"]),
        "host_load_before":before_load,"host_load_after":load(),"host_activity_before":host_activity_before},
        "coverage":{"implemented":["one-broadcast","actual-indexed-matcher","exact-filter","scope","shared-current-pending",
            "duplicate-source-union","intended-versus-actual-relays","source-withdrawal","persistent-collapse","transient-occurrences","independent-cache","completion-probes"],
            "missing":["replacement","deletion-support","expiry","per-filter-limit-refill","read-opening-history-reconciliation","refilter-close-churn",
                "unsigned-to-signed-version","cache-policy-LRU","real-storage-durability","four-concurrent-writers","application-captured-workload",
                "allocator-live-bytes","per-component-memory","phase-current-RSS","indexed-candidate-entry-count"],
            "interpretation":"one ordered writer and mixed 1000-read fixture; not complete fava-events throughput or normal application load"},
        "fixture":corpus,"oracle_build_ms":oracle_ms,"producer":{"intended":count,"sent":cursor,"send_errors":0,
            "raw_receivers":actual_receivers,"phases":phase_results,"deadline_lateness":distribution(&lateness),"send_duration":distribution(&send_duration)},
        "events_receiver":events_result.summary(cursor),"cache_receiver":cache_result.as_ref().map(|r|r.summary(cursor)),
        "cache":{"backend":"synchronous in-memory neutral fact map; timer delay after receive before apply","delay_ms":delay,
            "policy_omissions":0,"transient_not_persisted":true,"write_failures":0,"saved_state_difference":cache_wrong},
        "selected_delivery":{"reads":reads.len(),"canonical_filters":events_result.canonical,"canonical_full_checks":events_result.checks,
            "candidate_lookup_calls":events_result.processed,"event_matched_read_offers":events_result.matched,"scope_rejections":events_result.rejected,
            "oracle_qualifying_input_read_pairs":expected.qualifying,"selected_updates":offered,"drained_entries":delivered,"wakes":wakes,
            "current_entries":current_entries,"pending_at_end":pending_entries,"persistent_pending_overwrites":collapsed,
            "paused_reader_index":6,"paused_reader_max_pending_entries":slow_peak,"paused_reader_pause_ms":if profile=="representative"||profile=="stall" {1000}else{0},
            "paused_reader_peak_pending_referenced_content_bytes":slow_peak_content,
            "pending_content_note":"summed content bytes referenced by pending entries; allocations shared, not physical memory consumed by this read",
            "send_to_selected_offer":distribution(&events_result.offers),"send_to_reader_drain":distribution(&latency)},
        "correctness":{"wrong_final_reads":wrong_reads,"expected_current_entries":expected_sources,"actual_current_entries":actual_sources,
            "transient_missing":transient_missing,"transient_extra":transient_extra,
            "actual_transient_deliveries":drain_results.iter().map(|d|d.transient.len()).sum::<usize>(),
            "expected_transient_deliveries":expected.transient.iter().map(BTreeSet::len).sum::<usize>()},
        "consequences":{"selected_view_examples":view_examples,"missing_transient_examples":transient_missing_examples,"events_held_fact_difference":events_fact_difference},
        "resources":{"initial_rss_kib":initial_rss,"baseline_after_fixture_rss_kib":after_fixture_rss,"post_drain_rss_kib":post_drain_rss,
            "process_peak_rss_bytes_darwin":after.2,"whole_process_user_cpu_seconds":after.0-before.0,"whole_process_system_cpu_seconds":after.1-before.1,
            "timed_path_user_cpu_seconds":after.0-timed_usage.0,"timed_path_system_cpu_seconds":after.1-timed_usage.1,"timed_wall_seconds":timed_wall,
            "baseline_contents":"prebuilt event corpus, independent oracle, matcher registrations, empty read states",
            "post_drain_contents":"corpus, oracle, fava-events/cache/current state and buffered latency samples retained; not a reclaimed-state memory measurement",
            "resource_sampler":"load and monotonic counters every 100ms; ps RSS before fixture, after fixture and after drain; Darwin getrusage peak"},
        "event_sharing":{"actual_read_identity_probe":sharing,
            "duplicate_allocations_in_fixture":count.div_ceil(10),"reference_bearing_current_entries":current_entries},
        "unfinished":{"end_input_events_processed":end_input_processed,"end_input_cache_applied":end_input_applied,
            "events_drain_after_input_ms":events_drain_ms,"end_events_unread":events_result.final_distance,
            "cache_unread":cache_result.as_ref().map(|r|r.final_distance),"cache_received_unapplied":cache_result.as_ref().map(|r|r.in_flight)},
        "completion_probes":probes,"time_series_100ms":time_series})
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let output = args
        .last()
        .filter(|s| s.ends_with(".json"))
        .cloned()
        .expect("last argument must be result JSON path");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let result = runtime.block_on(run(args));
    fs::create_dir_all(std::path::Path::new(&output).parent().unwrap()).unwrap();
    fs::write(&output, serde_json::to_vec_pretty(&result).unwrap()).unwrap();
    println!(
        "{}",
        json!({"result":output,"events_skipped":result["events_receiver"]["lagged_skipped"],
        "events_received":result["events_receiver"]["received"],"events_max_distance":result["events_receiver"]["max_cursor_distance"],
        "cache_skipped":result["cache_receiver"]["lagged_skipped"],"cache_unfinished":result["cache_receiver"]["final_cursor_distance"],
        "correctness":result["correctness"],"selected_latency":result["selected_delivery"]["send_to_reader_drain"],"resources":result["resources"]})
    );
}
