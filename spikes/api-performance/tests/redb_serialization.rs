//! W8: redb snapshot serialization scaling.
//!
//! Measures encode-only, decode-only, and end-to-end store write/read timing
//! separately. Does NOT present a combined encode+write measurement as
//! "fsync-only" or subtract independent medians to invent stage durations.
//!
//! Serialized blob size is reported; this informs whether the full-blob-per-
//! commit model is viable at production scale.
//!
//! Not measured (private or unavailable):
//!   - Internal fsync vs write-buffer duration (redb does not expose this).
//!   - Separate "just fsync" timing — subtract is not valid; reported as
//!     "write_txn includes commit + fsync".

use std::time::Instant;

use fava_api_perf_spike::{Stats, kind30023, print_table, raw_output_path, write_raw_samples};
use fava_event_store_redb::RedbEventStore;
use fava_events::{
    EventStore, Events, ManualClock, decode_events_snapshot, encode_events_snapshot,
};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};

fn build_snapshot(n: usize, large_events: bool) -> (fava_events::EventsSnapshot, Vec<Keys>) {
    let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
    let events =
        Events::with_clock(fava_event_store_memory::MemoryEventStore::new(), clock).unwrap();
    let keys = Keys::generate();
    let content = if large_events {
        "x".repeat(5_000)
    } else {
        "short content (50 bytes approx)".to_string()
    };
    for i in 0..n {
        let e = EventBuilder::new(Kind::TextNote, &content)
            .custom_created_at(Timestamp::from_secs(i as u64 + 1))
            .finalize(&keys)
            .unwrap();
        events.accept(e, None).unwrap();
    }
    (events.current().unwrap(), vec![keys])
}

fn temp_db_path() -> std::path::PathBuf {
    let dir = std::env::var("TMPDIR").unwrap_or_else(|_| "/private/tmp/claude-501".to_string());
    std::path::Path::new(&dir).join(format!(
        "fava-perf-redb-{}.redb",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn redb_serialization() {
    let mut sizes: Vec<usize> = vec![100, 1_000];
    if fava_api_perf_spike::large_mode() {
        sizes.extend([5_000, 10_000]);
    }
    let size_classes = [("short", false), ("large_5kb", true)];
    let sample_count = 5usize;
    let warmup = 1usize;

    println!();
    println!("## W8: redb snapshot serialization scaling");
    println!();
    println!(
        "Setup: build_snapshot(n, large) — accepts n events into MemoryEventStore (not timed)."
    );
    println!(
        "Warmup: {} encode/decode cycle per (n, size_class) before measurement.",
        warmup
    );
    println!("Keys: OS-random (secp256k1/OsRng) per config; event IDs differ per run.");
    println!("Measurements:");
    println!("  encode_*: encode_events_snapshot() only (JSON serialization).");
    println!("  decode_*: decode_events_snapshot() only (JSON parse + index rebuild).");
    println!("  redb_accept_*: Events::accept() on RedbEventStore — timer covers the");
    println!("    entire accept() call including read existing snapshot, verify event,");
    println!("    clone+rebuild+encode, write to redb, commit (fsync), and signal.");
    println!("    No sub-stage timing; all stages are internal and inseparable.");
    println!("  read_txn_*: RedbEventStore::read() (decode + index rebuild).");
    println!();
    println!("Note: redb_accept timer start = accept() call; end = accept() return.");
    println!("      Isolated fsync not separable without redb internals — not reported.");
    println!("      decode includes JSON parse AND rebuild_indexes (private, unavoidable).");
    println!();

    let headers = &[
        "n_events",
        "size_class",
        "blob_bytes",
        "encode_p50_ms",
        "decode_p50_ms",
        "redb_accept_p50_ms",
        "read_txn_p50_ms",
        "samples",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_encode: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();
    let mut raw_decode: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();
    let mut raw_redb_accept: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();
    let mut raw_read: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();

    for &n in &sizes {
        for &(size_label, large) in &size_classes {
            let t_setup = Instant::now();
            let (snapshot, _) = build_snapshot(n, large);
            println!(
                "  setup: build_snapshot({n}, {size_label}) in {:.1}ms",
                t_setup.elapsed().as_secs_f64() * 1000.0
            );

            // Warmup encode/decode
            for _ in 0..warmup {
                let b = encode_events_snapshot(&snapshot).unwrap();
                let _ = decode_events_snapshot(&b).unwrap();
            }

            // Encode samples
            let mut encode_samples = Vec::with_capacity(sample_count);
            let mut blob_bytes = 0usize;
            for _ in 0..sample_count {
                let t0 = Instant::now();
                let b = encode_events_snapshot(&snapshot).unwrap();
                encode_samples.push(t0.elapsed());
                blob_bytes = b.len();
                std::hint::black_box(&b);
            }

            // Decode samples
            let encoded = encode_events_snapshot(&snapshot).unwrap();
            let mut decode_samples = Vec::with_capacity(sample_count);
            for _ in 0..sample_count {
                let t0 = Instant::now();
                let s = decode_events_snapshot(&encoded).unwrap();
                decode_samples.push(t0.elapsed());
                std::hint::black_box(s.accepted_len());
            }

            // redb_accept: full Events::accept() on RedbEventStore
            let mut redb_accept_samples = Vec::with_capacity(sample_count);
            let mut read_samples = Vec::with_capacity(sample_count);

            for s in 0..sample_count {
                let path = temp_db_path();
                let store = RedbEventStore::create(&path).unwrap();
                let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
                let ev_owner = Events::with_clock(store.clone(), clock).unwrap();

                // Pre-populate (setup, not measured)
                let keys = Keys::generate();
                let setup_content = if large {
                    "x".repeat(5_000)
                } else {
                    "y".to_string()
                };
                for i in 0..n {
                    let e = EventBuilder::new(Kind::TextNote, &setup_content)
                        .custom_created_at(Timestamp::from_secs(i as u64 + 1))
                        .finalize(&keys)
                        .unwrap();
                    ev_owner.accept(e, None).unwrap();
                }

                // Measure Events::accept() on RedbEventStore: timer covers entire call.
                let new_event = EventBuilder::new(Kind::TextNote, &format!("new-{s}"))
                    .custom_created_at(Timestamp::from_secs(2_000_000 + s as u64))
                    .finalize(&keys)
                    .unwrap();
                let t0 = Instant::now();
                ev_owner.accept(new_event, None).unwrap();
                redb_accept_samples.push(t0.elapsed());

                // Measure read transaction (decode + index rebuild)
                let t0 = Instant::now();
                let snap = store.read().unwrap();
                read_samples.push(t0.elapsed());
                std::hint::black_box(snap.accepted_len());

                let _ = std::fs::remove_file(&path);
            }

            let enc = Stats::compute(encode_samples.clone());
            let dec = Stats::compute(decode_samples.clone());
            let acc = Stats::compute(redb_accept_samples.clone());
            let rdt = Stats::compute(read_samples.clone());
            let label = vec![n.to_string(), size_label.to_string()];
            raw_encode.push((label.clone(), encode_samples));
            raw_decode.push((label.clone(), decode_samples));
            raw_redb_accept.push((label.clone(), redb_accept_samples));
            raw_read.push((label, read_samples));

            rows.push(vec![
                n.to_string(),
                size_label.to_string(),
                blob_bytes.to_string(),
                format!("{:.2}", enc.p50_ms()),
                format!("{:.2}", dec.p50_ms()),
                format!("{:.2}", acc.p50_ms()),
                format!("{:.2}", rdt.p50_ms()),
                sample_count.to_string(),
            ]);
        }
    }

    print_table(headers, &rows);

    println!();
    println!("Budget: encode at 10k short events < 50ms.");
    println!("Blob size at 10k short events: see table (viability of full-blob-per-commit).");
    if !fava_api_perf_spike::large_mode() {
        println!("Re-run with LARGE=1 for 5k/10k sizes.");
    }

    write_raw_samples(
        &raw_output_path("w8_encode.csv"),
        &["n_events", "size_class"],
        &raw_encode,
    );
    write_raw_samples(
        &raw_output_path("w8_decode.csv"),
        &["n_events", "size_class"],
        &raw_decode,
    );
    write_raw_samples(
        &raw_output_path("w8_redb_accept.csv"),
        &["n_events", "size_class"],
        &raw_redb_accept,
    );
    write_raw_samples(
        &raw_output_path("w8_read_txn.csv"),
        &["n_events", "size_class"],
        &raw_read,
    );
}
