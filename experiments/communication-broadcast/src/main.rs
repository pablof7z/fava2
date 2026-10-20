//! Measures the proposed communication baseline for fava2: one bounded
//! broadcast of ordinary event-bearing changes, one indexed fava-events
//! matcher that owns per-read selection, many readers sharing those
//! selections, and an independent cache that is allowed to be slower.
//!
//! This is an experiment. It is not product code, nothing here is a
//! proposed public interface, and it is not wired into any crate.
//!
//! Run `cargo run --release -p communication-broadcast -- --help`.

// The real indexed matcher, taken from the product crate by path so the
// numbers below are its numbers and cannot drift from it.
#[path = "../../../crates/fava-events/src/matcher.rs"]
#[allow(dead_code)]
mod matcher;

// The realistic filter mixes and the deterministic corpus, likewise
// shared with the product crate's benchmark support.
#[path = "../../../crates/fava-events/tests/support/workload.rs"]
mod workload;

mod metrics;
mod provenance;
mod run;

use run::{Cache, Config, Mix, Phase};

fn phase(name: &str, rate: u64, seconds: f64) -> Phase {
    Phase {
        name: name.to_owned(),
        rate,
        seconds,
    }
}

fn base(label: &str, reads: usize, threads: usize) -> Config {
    Config {
        label: label.to_owned(),
        reads,
        capacity: 4_096,
        mix: Mix::Sweep,
        cache: Cache::Sqlite,
        cache_batch: 64,
        cache_extra_micros: 0,
        phases: vec![
            phase("sustained", 50, 10.0),
            phase("burst", 5_000, 2.0),
            phase("settle", 50, 3.0),
        ],
        relay_known_per_mille: 200,
        intended_per_mille: 50,
        withdrawn_per_mille: 10,
        restricted_share: 0.5,
        probes: 100,
        probe_phase: 0,
        reader_threads: threads,
        seed: 20_261_009,
    }
}

fn matrix(threads: usize) -> Vec<Config> {
    let mut all = Vec::new();

    all.push(base("baseline-R100", 100, threads));
    all.push(base("baseline-R1000", 1_000, threads));

    let mut no_cache = base("nocache-R1000", 1_000, threads);
    no_cache.cache = Cache::Off;
    all.push(no_cache);

    // One filter, held by every read, matching a large share of the
    // load: the fan-out the matcher cannot reduce.
    let mut shared = base("shared-filter-R1000", 1_000, threads);
    shared.mix = Mix::Shared;
    all.push(shared);

    // A cache whose backend is an order of magnitude slower than local
    // SQLite: the question is whether its own loss reaches the matcher.
    let mut slow_cache = base("slowcache-R1000", 1_000, threads);
    slow_cache.cache_extra_micros = 20_000;
    slow_cache.phases = vec![
        phase("sustained", 50, 2.0),
        phase("burst", 5_000, 2.0),
        phase("settle", 50, 2.0),
    ];
    slow_cache.probe_phase = 1;
    all.push(slow_cache);

    let mut probe_burst = base("probe-under-burst-R1000", 1_000, threads);
    probe_burst.phases = vec![phase("sustained", 50, 2.0), phase("burst", 5_000, 2.0)];
    probe_burst.probe_phase = 1;
    all.push(probe_burst);

    let mut small_ring = base("capacity-256-R1000", 1_000, threads);
    small_ring.capacity = 256;
    small_ring.phases = vec![
        phase("sustained", 50, 2.0),
        phase("burst", 5_000, 2.0),
        phase("settle", 50, 2.0),
    ];
    small_ring.probe_phase = 1;
    all.push(small_ring);

    // The ceiling: one burst rate per run, so any loss belongs to that
    // rate and nothing else.
    for (reads, rate) in [
        (1_000, 10_000),
        (1_000, 20_000),
        (1_000, 30_000),
        (1_000, 40_000),
        (100, 40_000),
        (100, 100_000),
    ] {
        let mut ramp = base(&format!("ramp-{}k-R{reads}", rate / 1_000), reads, threads);
        ramp.phases = vec![
            phase("sustained", 50, 1.0),
            phase("burst", rate, 2.0),
            phase("settle", 50, 2.0),
        ];
        ramp.probe_phase = 1;
        all.push(ramp);
    }

    // Writers never paced at all: how fast a runaway writer laps the ring
    // and what that costs every reader of it.
    let mut overrun = base("overrun-R1000", 1_000, threads);
    overrun.phases = vec![phase("sustained", 50, 1.0), phase("overrun", 0, 2.0)];
    overrun.probe_phase = 1;
    all.push(overrun);

    all
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--help") {
        println!(
            "commbench [--only <label>[,<label>]] [--out <path>] [--quick] [--list]\n\
             \n\
             Measures backlog, loss, delay, processor time, memory and\n\
             completion ordering on the broadcast -> fava-events matcher ->\n\
             shared reader path, with an independent cache."
        );
        return;
    }

    let threads = std::thread::available_parallelism()
        .map(|count| count.get().saturating_sub(2).max(2))
        .unwrap_or(2);
    let mut configs = matrix(threads);

    if arguments.iter().any(|argument| argument == "--list") {
        for config in &configs {
            println!("{}", config.label);
        }
        return;
    }

    if let Some(index) = arguments.iter().position(|argument| argument == "--only") {
        let wanted: Vec<&str> = arguments[index + 1].split(',').collect();
        configs.retain(|config| wanted.contains(&config.label.as_str()));
        assert!(!configs.is_empty(), "no scenario matched --only");
    }
    if arguments.iter().any(|argument| argument == "--quick") {
        for config in &mut configs {
            config.probes = 40;
            for phase in &mut config.phases {
                phase.seconds = (phase.seconds / 5.0).max(1.0);
            }
        }
    }
    let out = arguments
        .iter()
        .position(|argument| argument == "--out")
        .map(|index| arguments[index + 1].clone());

    let mut results = Vec::new();
    for config in &configs {
        eprintln!("running {} ({} reads)", config.label, config.reads);
        let result = run::run(config);
        println!("{}", summary_line(&result));
        results.push(result);
    }

    let document = serde_json::json!({
        "source": provenance::source(),
        "host": {
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "available_parallelism": std::thread::available_parallelism()
                .map(|count| count.get()).unwrap_or(0),
            "reader_threads": threads,
        },
        "runs": results,
    });
    let text = serde_json::to_string_pretty(&document).expect("report encodes");
    if let Some(path) = out {
        std::fs::write(&path, format!("{text}\n")).expect("report writes");
        eprintln!("wrote {path}");
    } else {
        println!("{text}");
    }
}

fn summary_line(result: &serde_json::Value) -> String {
    let worker = &result["worker"];
    let readers = &result["readers"];
    let cache = &result["cache"];
    format!(
        "{label:<24} offered={offered:>7} processed={processed:>7} worker_lost={lost:>7} \
         cache_lost={cache_lost:>7} match_p99={match_p99:>6}us reader_p99={reader_p99:>8}us \
         backlog_max={backlog:>5} worker_cpu={worker_cpu}s rss_peak={rss}MiB \
         probe_stale={stale}/{observed}",
        label = result["label"].as_str().unwrap_or("?"),
        offered = result["offered_total"],
        processed = worker["processed"],
        lost = worker["lost_messages"],
        cache_lost = cache
            .get("skipped_broadcast_messages")
            .map_or_else(|| "-".to_owned(), ToString::to_string),
        match_p99 = worker["enqueue_to_matched_us"]["p99"],
        reader_p99 = readers["enqueue_to_reader_us"]["p99"],
        backlog = worker["backlog_after_recv"]["max"],
        worker_cpu = worker["cpu_seconds"],
        rss = result["resources"]["rss_peak_bytes"].as_u64().unwrap_or(0) / (1024 * 1024),
        stale = result["completion_probe"]["stale_list"]
            .as_u64()
            .unwrap_or(0)
            + result["completion_probe"]["missing_current_list"]
                .as_u64()
                .unwrap_or(0),
        observed = result["completion_probe"]["probes_observed"],
    )
}
