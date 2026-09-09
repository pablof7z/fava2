//! Shared helpers for the API performance stress-test spike.

use std::time::Duration;

use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

/// One signed Nostr event built from the given parameters.
pub fn make_event(
    keys: &Keys,
    at_secs: u64,
    kind: Kind,
    content: &str,
    extra_tags: &[&[&str]],
) -> nostr::prelude::Event {
    let mut builder =
        EventBuilder::new(kind, content).custom_created_at(Timestamp::from_secs(at_secs));
    for raw in extra_tags {
        let owned: Vec<String> = raw.iter().map(|s| s.to_string()).collect();
        builder = builder.tag(Tag::parse(owned).expect("valid tag"));
    }
    builder.finalize(keys).expect("sign event")
}

/// Kind-1 text note.
pub fn kind1(keys: &Keys, at_secs: u64, content: &str) -> nostr::prelude::Event {
    make_event(keys, at_secs, Kind::TextNote, content, &[])
}

/// Kind-0 metadata (replaceable). All same-author kind-0 events share one winner.
pub fn kind0(keys: &Keys, at_secs: u64, content: &str) -> nostr::prelude::Event {
    make_event(keys, at_secs, Kind::Metadata, content, &[])
}

/// Kind-10002 relay list metadata (replaceable).
pub fn kind10002(keys: &Keys, at_secs: u64) -> nostr::prelude::Event {
    make_event(keys, at_secs, Kind::Custom(10002), "{}", &[])
}

/// Kind-30023 long-form content (addressable).
pub fn kind30023(keys: &Keys, at_secs: u64, identifier: &str) -> nostr::prelude::Event {
    make_event(
        keys,
        at_secs,
        Kind::Custom(30023),
        "content",
        &[&["d", identifier]],
    )
}

/// Timing statistics over a sample slice (nanoseconds).
#[derive(Debug, Clone)]
pub struct Stats {
    pub count: usize,
    pub min_ns: u64,
    pub p50_ns: u64,
    pub p90_ns: u64,
    pub max_ns: u64,
    pub mean_ns: u64,
}

impl Stats {
    pub fn compute(mut samples: Vec<Duration>) -> Self {
        assert!(!samples.is_empty(), "stats require at least one sample");
        samples.sort_unstable();
        let count = samples.len();
        let to_ns = |d: Duration| d.as_nanos() as u64;
        let min_ns = to_ns(*samples.first().unwrap());
        let max_ns = to_ns(*samples.last().unwrap());
        let p50_ns = to_ns(samples[count / 2]);
        let p90_ns = to_ns(samples[count * 9 / 10]);
        let mean_ns =
            (samples.iter().map(|d| d.as_nanos() as u128).sum::<u128>() / count as u128) as u64;
        Self {
            count,
            min_ns,
            p50_ns,
            p90_ns,
            max_ns,
            mean_ns,
        }
    }

    pub fn p50_us(&self) -> f64 {
        self.p50_ns as f64 / 1000.0
    }

    pub fn p90_us(&self) -> f64 {
        self.p90_ns as f64 / 1000.0
    }

    pub fn max_us(&self) -> f64 {
        self.max_ns as f64 / 1000.0
    }

    pub fn mean_us(&self) -> f64 {
        self.mean_ns as f64 / 1000.0
    }

    pub fn p50_ms(&self) -> f64 {
        self.p50_ns as f64 / 1_000_000.0
    }
}

/// Write raw per-sample durations to a CSV file.
///
/// `label_headers`: names of label columns (e.g. `["workload", "n_events"]`).
/// `rows`: each entry is `(label_values, per-sample durations)`.
/// The CSV gains two trailing columns: `sample_idx` and `duration_ns`.
pub fn write_raw_samples(
    path: &str,
    label_headers: &[&str],
    rows: &[(Vec<String>, Vec<std::time::Duration>)],
) {
    use std::io::Write;
    let p = std::path::Path::new(path);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let mut f = std::fs::File::create(p).expect("create raw samples CSV");
    let mut hdr: Vec<&str> = label_headers.to_vec();
    hdr.extend_from_slice(&["sample_idx", "duration_ns"]);
    writeln!(f, "{}", hdr.join(",")).unwrap();
    for (labels, samples) in rows {
        for (i, d) in samples.iter().enumerate() {
            let mut row = labels.clone();
            row.push(i.to_string());
            row.push(d.as_nanos().to_string());
            writeln!(f, "{}", row.join(",")).unwrap();
        }
    }
}

/// Print a markdown table to stdout.
pub fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let col_max = rows
                .iter()
                .map(|r| r.get(i).map_or(0, |s| s.len()))
                .max()
                .unwrap_or(0);
            h.len().max(col_max)
        })
        .collect();

    let row_str = |cells: &[&str]| -> String {
        let cols: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| format!(" {:<w$} ", c, w = widths[i]))
            .collect();
        format!("|{}|", cols.join("|"))
    };
    let sep: Vec<String> = widths
        .iter()
        .map(|w| format!(" {:-<w$} ", "", w = w))
        .collect();
    println!("{}", row_str(headers));
    println!("|{}|", sep.join("|"));
    for row in rows {
        let strs: Vec<&str> = row.iter().map(String::as_str).collect();
        println!("{}", row_str(&strs));
    }
}

/// Returns the directory for raw CSV output.
///
/// Reads `PERF_RUN_DIR` at runtime; defaults to `{CARGO_MANIFEST_DIR}/raw`.
/// Set `PERF_RUN_DIR` to a timestamped path before a run to preserve baselines:
/// ```sh
/// PERF_RUN_DIR="$(pwd)/raw/runs/$(date +%Y-%m-%dT%H%M%S)" cargo test ...
/// ```
pub fn raw_output_path(filename: &str) -> String {
    let base = std::env::var("PERF_RUN_DIR")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/raw").to_string());
    format!("{}/{}", base, filename)
}

/// Env-var opt-in flag. Returns true if LARGE=1 is set.
pub fn large_mode() -> bool {
    std::env::var("LARGE").as_deref() == Ok("1")
}
