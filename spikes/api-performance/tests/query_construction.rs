//! W3: Query construction cost — fresh vs cloned.
//!
//! Measures the real `Query` and `EventSelection` types from fava-subscriptions.
//! This is NOT a combined API type placeholder — the types exercised here are
//! the production implementation used in every subscribe() call.
//!
//! Live<T> reactive placeholder: the combined API spike contains only a type
//! stub with no runtime. It is not measured here; measuring it would produce
//! only empty-snapshot timing, not reactive execution cost.
//!
//! Allocation count is unavailable without an allocator shim. Only wall time
//! is reported.

use std::time::Instant;

use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_events::RelayUrl;
use fava_subscriptions::{EventSelection, Query, ReadRelays};
use nostr::prelude::{Filter, Keys, Kind};

fn make_authors(n: usize) -> Vec<nostr::prelude::PublicKey> {
    (0..n).map(|_| Keys::generate().public_key()).collect()
}

fn make_kinds(n: usize) -> Vec<Kind> {
    (0..n).map(|i| Kind::Custom(i as u16 + 1)).collect()
}

fn relay_set(n: usize) -> Vec<RelayUrl> {
    (0..n)
        .map(|i| RelayUrl::parse(&format!("wss://r{i}.example")).unwrap())
        .collect()
}

#[test]
fn query_construction() {
    let iterations = 10_000usize;
    let warmup = 200usize;

    println!();
    println!("## W3: Query construction — fresh vs cloned");
    println!();
    println!("Type: fava_subscriptions::Query (production implementation, not a placeholder).");
    println!(
        "Measurement: {} iterations, divide for per-call time.",
        iterations
    );
    println!(
        "Warmup: {} iterations per configuration (not timed).",
        warmup
    );
    println!("Allocation count: unavailable (no allocator shim); wall time only.");
    println!(
        "Keys/relay URLs: generated per configuration (OS-random pubkeys; deterministic relay URLs)."
    );
    println!("Live<T> reactive: type-only stub in combined spike — not measured.");
    println!();

    let author_counts = [0usize, 1, 5, 20];
    let kind_counts = [0usize, 1, 5, 20];
    let relay_counts = [0usize, 5];

    let headers = &[
        "authors",
        "kinds",
        "relays",
        "construct_p50_ns",
        "construct_p90_ns",
        "clone_p50_ns",
        "clone_p90_ns",
        "iters",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_construct: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();
    let mut raw_clone: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();

    for &n_authors in &author_counts {
        for &n_kinds in &kind_counts {
            for &n_relays in &relay_counts {
                let authors = make_authors(n_authors);
                let kinds = make_kinds(n_kinds);
                let relays = relay_set(n_relays);

                // Build a filter incorporating the requested fields.
                let build_filter = || -> Filter {
                    let mut f = Filter::new();
                    if !authors.is_empty() {
                        f = f.authors(authors.clone());
                    }
                    if !kinds.is_empty() {
                        f = f.kinds(kinds.clone());
                    }
                    f
                };

                // Build a Query (routed or explicit depending on relay count).
                let build_query = || -> Query {
                    if relays.is_empty() {
                        Query::routed([build_filter()]).unwrap()
                    } else {
                        Query::from([build_filter()], relays.clone()).unwrap()
                    }
                };

                // Pre-build a query for clone measurement.
                let template = build_query();

                // Warmup
                for _ in 0..warmup {
                    let q = build_query();
                    let _ = q.clone();
                    std::hint::black_box(q);
                }

                // Measure construction.
                let mut construct_samples = Vec::with_capacity(iterations);
                for _ in 0..iterations {
                    let t0 = Instant::now();
                    let q = build_query();
                    construct_samples.push(t0.elapsed());
                    std::hint::black_box(q);
                }

                // Measure clone.
                let mut clone_samples = Vec::with_capacity(iterations);
                for _ in 0..iterations {
                    let t0 = Instant::now();
                    let q = template.clone();
                    clone_samples.push(t0.elapsed());
                    std::hint::black_box(q);
                }

                let cs = Stats::compute(construct_samples.clone());
                let cls = Stats::compute(clone_samples.clone());
                let label = vec![
                    n_authors.to_string(),
                    n_kinds.to_string(),
                    n_relays.to_string(),
                ];
                raw_construct.push((label.clone(), construct_samples));
                raw_clone.push((label, clone_samples));

                rows.push(vec![
                    n_authors.to_string(),
                    n_kinds.to_string(),
                    n_relays.to_string(),
                    cs.p50_ns.to_string(),
                    cs.p90_ns.to_string(),
                    cls.p50_ns.to_string(),
                    cls.p90_ns.to_string(),
                    iterations.to_string(),
                ]);
            }
        }
    }

    print_table(headers, &rows);

    println!();
    println!("Budget: fresh construction < 1us at 20 authors; clone < 500ns at 5 relays.");

    write_raw_samples(
        &raw_output_path("w3_construct.csv"),
        &["authors", "kinds", "relays"],
        &raw_construct,
    );
    write_raw_samples(
        &raw_output_path("w3_clone.csv"),
        &["authors", "kinds", "relays"],
        &raw_clone,
    );
}
