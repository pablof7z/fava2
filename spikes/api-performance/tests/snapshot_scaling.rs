//! W1: Snapshot clone + index rebuild scaling.
//!
//! Measures:
//! - end-to-end `Events::accept` wall time (includes verify, transact containing
//!   clone+rebuild_indexes, signal send); private `decide_accept` and
//!   `rebuild_indexes` steps are not separately available.
//! - `Events::current` wall time (= one snapshot clone via MemoryEventStore::read).
//!
//! Not measured (private or unreachable):
//! - isolated `rebuild_indexes` duration
//! - isolated `decide_accept` clone vs rebuild split
//!
//! Large sizes (5_000, 10_000, 50_000) require LARGE=1.

use std::time::Instant;

use fava_api_perf_spike::{
    Stats, kind0, kind1, kind30023, large_mode, print_table, raw_output_path, write_raw_samples,
};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock, RelayUrl};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

fn relay() -> RelayUrl {
    RelayUrl::parse("wss://relay.example").unwrap()
}

/// Build and populate an event store with `n` events following the 80/10/10 mix.
/// Returns `(events_owner, accepted_count, visible_count)`.
/// Population time is measured separately and returned.
fn populate(
    n: usize,
    author_count: usize,
) -> (Events<MemoryEventStore, ManualClock>, usize, usize) {
    let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
    let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();

    let key_pool: Vec<Keys> = (0..author_count).map(|_| Keys::generate()).collect();

    let mut at: u64 = 1;
    for i in 0..n {
        let keys = &key_pool[i % author_count];
        let at_secs = at;
        at += 1;

        let event = match i % 10 {
            // 80% kind-1
            0..=7 => kind1(keys, at_secs, "text"),
            // 10% replaceable (kind-0)
            8 => kind0(keys, at_secs, "{}"),
            // 10% addressable (kind-30023)
            _ => kind30023(keys, at_secs, &format!("post-{i}")),
        };

        events.accept(event, None).unwrap();
    }

    let snap = events.current().unwrap();
    (events, snap.accepted_len(), snap.visible_len())
}

#[test]
fn snapshot_scaling() {
    let mut sizes: Vec<usize> = vec![100, 1_000];
    if large_mode() {
        sizes.extend([5_000, 10_000, 50_000]);
    }
    let author_configs = [("1-author", 1), ("100-authors", 100)];
    let warmup_iters = 3usize;
    let sample_iters = 10usize;

    println!();
    println!("## W1: Snapshot clone + index rebuild scaling");
    println!();
    println!("Build: {} (release)", std::env::consts::OS);
    println!("Note: accept_* covers verify + transact (clone+rebuild inside) + signal.");
    println!("      clone_* is Events::current() = MemoryEventStore::read() = one snapshot clone.");
    println!("      Isolated rebuild_indexes is private — not measured.");
    println!(
        "Warmup: {} accepts per configuration (not timed; excluded from samples).",
        warmup_iters
    );
    println!(
        "Keys: OS-random (secp256k1/OsRng); event IDs/signatures differ per run. Timing is key-independent."
    );
    println!();

    let headers = &[
        "n_events",
        "authors",
        "accepted",
        "visible",
        "accept_p50_us",
        "accept_p90_us",
        "accept_mean_us",
        "clone_p50_us",
        "clone_p90_us",
        "samples",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_accept: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();
    let mut raw_clone: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();

    for &n in &sizes {
        for &(author_label, author_count) in &author_configs {
            let t_setup = std::time::Instant::now();
            let (events, accepted, visible) = populate(n, author_count);
            let setup_ms = t_setup.elapsed().as_secs_f64() * 1000.0;
            println!(
                "  setup: populate({n}, {author_count}) accepted={accepted} visible={visible} in {setup_ms:.1}ms"
            );

            // Prepare sample events — each must be truly new (unique id).
            // We generate them ahead of time to not count key gen in timing.
            let sample_keys = Keys::generate();
            let sample_at_base: u64 = 2_000_000;

            // Warmup
            for w in 0..warmup_iters {
                let e = EventBuilder::new(Kind::TextNote, &format!("warmup-{w}"))
                    .custom_created_at(Timestamp::from_secs(sample_at_base - 1000 + w as u64))
                    .finalize(&sample_keys)
                    .unwrap();
                let _ = events.accept(e, None).unwrap();
                let _ = events.current().unwrap();
            }

            // Acceptance samples
            let mut accept_samples = Vec::with_capacity(sample_iters);
            for s in 0..sample_iters {
                let e = EventBuilder::new(Kind::TextNote, &format!("sample-{s}"))
                    .custom_created_at(Timestamp::from_secs(sample_at_base + s as u64))
                    .finalize(&sample_keys)
                    .unwrap();
                let t0 = Instant::now();
                let _ = events.accept(e, None).unwrap();
                accept_samples.push(t0.elapsed());
            }

            // Clone-only samples
            let mut clone_samples = Vec::with_capacity(sample_iters);
            for _ in 0..sample_iters {
                let t0 = Instant::now();
                let snap = events.current().unwrap();
                clone_samples.push(t0.elapsed());
                let _ = snap.accepted_len(); // consume result
            }

            let accept_stats = Stats::compute(accept_samples.clone());
            let clone_stats = Stats::compute(clone_samples.clone());
            raw_accept.push((
                vec![n.to_string(), author_label.to_string()],
                accept_samples,
            ));
            raw_clone.push((vec![n.to_string(), author_label.to_string()], clone_samples));

            rows.push(vec![
                n.to_string(),
                author_label.to_string(),
                accepted.to_string(),
                visible.to_string(),
                format!("{:.1}", accept_stats.p50_us()),
                format!("{:.1}", accept_stats.p90_us()),
                format!("{:.1}", accept_stats.mean_us()),
                format!("{:.1}", clone_stats.p50_us()),
                format!("{:.1}", clone_stats.p90_us()),
                sample_iters.to_string(),
            ]);
        }
    }

    print_table(headers, &rows);

    println!();
    println!("Proposed budget: clone+rebuild at 10k events < 5ms; at 50k events < 30ms.");
    println!("Above accept_* includes more than clone+rebuild (verify, lock, signal).");
    if !large_mode() {
        println!("Re-run with LARGE=1 for 5k/10k/50k sizes.");
    }

    write_raw_samples(
        &raw_output_path("w1_accept.csv"),
        &["n_events", "authors"],
        &raw_accept,
    );
    write_raw_samples(
        &raw_output_path("w1_clone.csv"),
        &["n_events", "authors"],
        &raw_clone,
    );
}
