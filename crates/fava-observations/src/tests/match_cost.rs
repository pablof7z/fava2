//! Release-only cost of matching one event against many observers, with kind 3 events that
//! carry 1000 `p` tags (a web-of-trust fetch: 1000 contact lists of 1000 follows). Run the
//! ignored test alone; it prints CSV lines.
//!
//! Three layers, so each cost has a name: `routing` is the candidate lookup plus filter match
//! inside `FavaObservations`; `full` is `FavaEvents::accept` end to end (verify, SQLite write,
//! routing, delivery) with the observers on top of an observer-free baseline; `mapped` is the
//! `flat_map` fold over the lists.

use super::burst::allocation_stats;
use super::support::{self, observed};
use crate::*;
use fava_event_builder::EventBuilder;
use fava_event_model::EventWithRelays;
use fava_primitives::{
    KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, SingleLetterTag, Tag, Timestamp,
};
use fava_test_support::TestAccount;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

const LISTS: usize = 1000;
const FOLLOWS: usize = 1000;
const POOL: u64 = 100_000;

fn next(state: &mut u64) -> u64 {
    // splitmix64
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
/// The `index`th key of the pool every list and every `#p` observer draws from.
fn pool_key(index: u64) -> PublicKey {
    let mut state = index ^ 0xA5A5;
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&next(&mut state).to_le_bytes());
    }
    PublicKey::from_byte_array(bytes)
}
fn random_key(state: &mut u64) -> PublicKey {
    pool_key(next(state) % POOL)
}

async fn contact_lists() -> Vec<Arc<Event>> {
    let mut state = 1;
    let mut events = Vec::new();
    for index in 0..LISTS as u64 {
        let author = TestAccount::new(&format!("list-{index}"));
        let tags: Vec<Tag> = (0..FOLLOWS)
            .map(|_| Tag::public_key(random_key(&mut state)))
            .collect();
        let event = EventBuilder::new()
            .kind(KIND_CONTACT_LIST)
            .created_at(Timestamp::from_secs(1_000 + index))
            .add_tags(tags)
            .finalize(author.public_key())
            .unwrap();
        events.push(Arc::new(author.sign(event).await));
    }
    events
}

fn p(samples: &mut [u64], percent: usize) -> f64 {
    samples.sort_unstable();
    samples[samples.len() * percent / 100] as f64 / 1000.0
}

/// The observer sets, by name.
fn observer_sets() -> Vec<(&'static str, Vec<Vec<FilterSnapshot>>)> {
    let mut state = 99;
    let upper_h = SingleLetterTag::from_char('H').unwrap();
    let alice = pool_key(7);
    let bob = TestAccount::new("bob").public_key();
    let five = vec![
        vec![FilterSnapshot::new().author(bob)],
        vec![FilterSnapshot::new().pubkey(alice)],
        vec![FilterSnapshot::new().event(EventId::from_byte_array([1; 32]))],
        vec![FilterSnapshot::new().custom_tag(upper_h, "monkey")],
        vec![FilterSnapshot::new().hashtags(["yup", "yap", "yyy"])],
    ];
    let p1: Vec<_> = (0..1000)
        .map(|_| vec![FilterSnapshot::new().pubkey(random_key(&mut state))])
        .collect();
    let p50: Vec<_> = (0..1000)
        .map(|_| vec![FilterSnapshot::new().pubkeys((0..50).map(|_| random_key(&mut state)))])
        .collect();
    let mixed: Vec<_> = (0..1000u64)
        .map(|index| {
            vec![match index % 4 {
                0 => FilterSnapshot::new().author(pool_key(index)),
                1 => FilterSnapshot::new().pubkey(random_key(&mut state)),
                2 => FilterSnapshot::new().event(EventId::from_byte_array([index as u8; 32])),
                _ => FilterSnapshot::new().hashtag(format!("topic-{index}")),
            }]
        })
        .collect();
    let kind3: Vec<_> = (0..1000)
        .map(|_| vec![FilterSnapshot::new().kind(KIND_CONTACT_LIST)])
        .collect();
    vec![
        ("5_observers", five),
        ("1000_p_one_key", p1),
        ("1000_p_fifty_keys", p50),
        ("1000_mixed", mixed),
        ("1000_kind3_worst", kind3),
    ]
}

/// Pablo's example: one event matches all five observers.
async fn five_observers_all_match() {
    let (_, sets) = observer_sets()
        .into_iter()
        .find(|(name, _)| *name == "5_observers")
        .unwrap();
    let bob = TestAccount::new("bob");
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags([
            Tag::public_key(pool_key(7)),
            Tag::event(EventId::from_byte_array([1; 32])),
            Tag::custom("H", ["monkey"]),
            Tag::hashtag("yyy"),
        ])
        .finalize(bob.public_key())
        .unwrap();
    let event = bob.sign(event).await;
    let mut routing = Routing::default();
    for (view, filters) in sets.iter().enumerate() {
        let filters: Vec<_> = filters.iter().cloned().map(Arc::new).collect();
        routing.insert(view, Generation::default(), &filters, None);
    }
    let prepared = PreparedEvent::new(&event);
    assert_eq!(routing.matching(&prepared, &[(0, 0)], None).len(), 5);
}

fn routing_layer(name: &str, sets: &[Vec<FilterSnapshot>], events: &[Arc<Event>]) {
    let mut routing = Routing::default();
    for (view, filters) in sets.iter().enumerate() {
        let filters: Vec<_> = filters.iter().cloned().map(Arc::new).collect();
        routing.insert(view, Generation::default(), &filters, None);
    }
    let (mut prepare, mut matching) = (Vec::new(), Vec::new());
    let (mut lookups, mut hits) = (0, 0);
    let calls = allocation_stats().3;
    let start = Instant::now();
    for event in events {
        let t0 = Instant::now();
        let prepared = PreparedEvent::new(event);
        let t1 = Instant::now();
        let found = routing.matching(&prepared, &[(0, 0)], None);
        let t2 = Instant::now();
        lookups += prepared.tag_values().count();
        hits += found.len();
        prepare.push((t1 - t0).as_nanos() as u64);
        matching.push((t2 - t1).as_nanos() as u64);
    }
    let total = start.elapsed();
    let calls = (allocation_stats().3 - calls) / events.len();
    println!(
        "routing,{name},{},{},{},{},{:.1},{:.1},{:.1},{:.1},{}",
        sets.len(),
        events.len(),
        lookups / events.len(),
        hits / events.len(),
        p(&mut prepare, 50),
        p(&mut matching, 50),
        p(&mut matching, 95),
        total.as_secs_f64() * 1000.0,
        calls,
    );
}

fn full_layer(name: &str, sets: &[Vec<FilterSnapshot>], events: &[Arc<Event>], from_relay: bool) {
    let cache = support::TestCache::new();
    let registry = support::observations(cache.clone());
    let outputs = Arc::new(AtomicUsize::new(0));
    let _views: Vec<_> = sets
        .iter()
        .map(|filters| {
            let outputs = Arc::clone(&outputs);
            registry.0.observe(
                Live::fixed(filters.clone()),
                None,
                true,
                Arc::new(move |_| {
                    outputs.fetch_add(1, Ordering::Relaxed);
                    ObservationAdmission::Accepted
                }),
            )
        })
        .collect();
    let relay = RelayUrl::parse("wss://a.example").unwrap();
    let mut samples = Vec::new();
    let start = Instant::now();
    for event in events {
        let arrival = EventWithRelays {
            event: Arc::clone(event),
            relays: if from_relay {
                [relay.clone()].into()
            } else {
                Default::default()
            },
        };
        let t = Instant::now();
        registry.events.accept(arrival);
        cache.settle(&registry.events);
        samples.push(t.elapsed().as_nanos() as u64);
    }
    let total = start.elapsed();
    println!(
        "full_{},{name},{},{},{},{:.1},{:.1},{:.1}",
        if from_relay { "relay" } else { "local" },
        sets.len(),
        events.len(),
        outputs.load(Ordering::Relaxed),
        p(&mut samples, 50),
        p(&mut samples, 95),
        total.as_secs_f64() * 1000.0,
    );
}

fn lists_of(event: &Event) -> Vec<PublicKey> {
    fava_primitives::public_keys(event)
}

fn mapped_layer(events: &[Arc<Event>]) {
    let start = Instant::now();
    let total: usize = events.iter().map(|event| lists_of(event).len()).sum();
    println!(
        "mapped_f_only,{LISTS},{total}_keys,{:.1}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );

    // One change holding every list, as a backfill delivers them.
    let Mapped {
        on_change: callback,
        values: output,
        ..
    } = mapped(lists_of);
    let all: Vec<&Arc<Event>> = events.iter().collect();
    let start = Instant::now();
    callback(observed(&all, &[]));
    println!(
        "mapped_backfill_one_change,{LISTS},{},distinct,{:.1}ms",
        output.snapshot().len(),
        start.elapsed().as_secs_f64() * 1000.0
    );

    // One change per list, as live arrivals deliver them.
    let Mapped {
        on_change: callback,
        values: output,
        ..
    } = mapped(lists_of);
    let mut samples = Vec::new();
    let start = Instant::now();
    for event in events {
        let t = Instant::now();
        callback(observed(&[event], &[]));
        samples.push(t.elapsed().as_nanos() as u64);
    }
    let total = start.elapsed();
    let last = *samples.last().unwrap() as f64 / 1000.0;
    println!(
        "mapped_one_change_per_list,{LISTS},{},distinct,total {:.1}ms,p50 {:.1}us,last {:.1}us",
        output.snapshot().len(),
        total.as_secs_f64() * 1000.0,
        p(&mut samples, 50),
        last,
    );
}

#[tokio::test]
#[ignore = "release matching measurement; run alone with --nocapture --test-threads=1"]
async fn match_cost() {
    if cfg!(debug_assertions) {
        panic!("run with tools/bazelw test -c opt //crates/fava-observations:tests");
    }
    five_observers_all_match().await;
    let events = contact_lists().await;
    // Roughly the JSON size of the tags: each string plus its quotes and comma.
    println!(
        "event_tag_json_bytes_approx,{}",
        events[0]
            .tags
            .iter()
            .map(|tag| tag.as_slice().iter().map(|s| s.len() + 3).sum::<usize>() + 2)
            .sum::<usize>()
    );

    let start = Instant::now();
    for event in &events {
        event.verify().unwrap();
    }
    println!(
        "verify_id_and_signature,{LISTS},total {:.1}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let start = Instant::now();
    for event in &events {
        std::hint::black_box(event.compute_id());
    }
    println!(
        "compute_id_sha256_only,{LISTS},total {:.1}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );

    println!(
        "layer,observers_name,observers,events,p_lookups_per_event,hits_per_event,prepare_p50_us,match_p50_us,match_p95_us,total_ms,alloc_calls_per_event"
    );
    let sets = observer_sets();
    for (name, filters) in &sets {
        routing_layer(name, filters, &events);
    }
    println!("layer,observers_name,observers,events,deliveries,p50_us,p95_us,total_ms");
    full_layer("0_observers", &[], &events, true);
    full_layer("0_observers", &[], &events, false);
    for (name, filters) in &sets {
        full_layer(name, filters, &events, true);
    }
    mapped_layer(&events);
}
