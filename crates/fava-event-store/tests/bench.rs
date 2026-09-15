//! Ignored release benchmark for the event-cache SQLite store.

use std::collections::BTreeSet;
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fava_event_model::{Delivery, Source, SystemClock};
use fava_event_store::EventStore;
use fava_event_store_sqlite::SqliteEventStore;
use nostr::prelude::{Event, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag, Timestamp};

const DEFAULT_EVENTS: &str = "tmp/bench/signed-1m.jsonl";
const DEFAULT_SIZES: &str = "10000,100000,1000000";
const FILL_BATCH: usize = 5_000;
const SINGLE_SAVES: usize = 1_000;
const BATCH_RUNS: usize = 10;
const QUERY_RUNS: usize = 100;
const RETAINED_EVENTS: usize = 5_000;

type BenchResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy)]
struct Summary {
    p50: Duration,
    p99: Duration,
    max: Duration,
}

impl Summary {
    fn from_samples(mut samples: Vec<Duration>) -> Self {
        assert!(!samples.is_empty());
        samples.sort_unstable();
        Self {
            p50: percentile(&samples, 50),
            p99: percentile(&samples, 99),
            max: *samples.last().unwrap(),
        }
    }
}

struct Shape {
    name: &'static str,
    filter: Filter,
    operation: Operation,
    growth_limit: Option<f64>,
}

#[derive(Clone, Copy)]
enum Operation {
    Query,
    Count,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Count => "count",
        }
    }
}

struct ShapeResult {
    name: &'static str,
    summary: Summary,
    growth_limit: Option<f64>,
}

struct CellResult {
    n: usize,
    single: Summary,
    shapes: Vec<ShapeResult>,
}

struct FileFootprint {
    database: u64,
    wal: u64,
    shm: u64,
}

impl FileFootprint {
    fn total(&self) -> u64 {
        self.database + self.wal + self.shm
    }
}

struct DatabaseFiles(PathBuf);

impl DatabaseFiles {
    fn new(path: PathBuf) -> Self {
        remove_database_files(&path);
        Self(path)
    }
}

impl Drop for DatabaseFiles {
    fn drop(&mut self) {
        remove_database_files(&self.0);
    }
}

fn percentile(samples: &[Duration], percentile: usize) -> Duration {
    let rank = (samples.len() * percentile).div_ceil(100).saturating_sub(1);
    samples[rank]
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn first_word(content: &str) -> Option<String> {
    content
        .split(|character: char| !character.is_ascii_alphanumeric())
        .find(|word| word.len() >= 8)
        .map(str::to_owned)
}

fn parse_sizes() -> BenchResult<Vec<usize>> {
    let raw = std::env::var("FAVA_BENCH_SIZES").unwrap_or_else(|_| DEFAULT_SIZES.to_owned());
    let sizes = raw
        .split(',')
        .map(|part| {
            part.parse::<usize>()
                .map_err(|error| format!("invalid FAVA_BENCH_SIZES entry {part:?}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if sizes.is_empty() || sizes.contains(&0) {
        return Err("FAVA_BENCH_SIZES must contain positive sizes".into());
    }
    Ok(sizes)
}

fn input_path(root: &Path) -> PathBuf {
    std::env::var_os("FAVA_BENCH_EVENTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(DEFAULT_EVENTS))
}

fn discover_shapes(path: &Path) -> BenchResult<Vec<Shape>> {
    let mut ids = Vec::with_capacity(50);
    let mut authors = BTreeSet::new();
    let mut metadata_author = None;
    let mut p_value = None;
    let mut e_value = None;
    let mut t_value = None;
    let mut addressable = None;
    let mut reaction_e_value = None;
    let mut window_start = None;
    let mut search = None;

    for (line_number, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let line = line?;
        let event: Event = serde_json::from_str(&line).map_err(|error| {
            format!("parse {} line {}: {error}", path.display(), line_number + 1)
        })?;
        if ids.len() < 50 {
            ids.push(event.id);
        }
        authors.insert(event.pubkey);
        if event.kind == Kind::Metadata {
            metadata_author.get_or_insert(event.pubkey);
        }
        if p_value.is_none() {
            p_value = event.tags.public_keys().next();
        }
        if e_value.is_none() {
            e_value = event.tags.event_ids().next();
        }
        if t_value.is_none() {
            t_value = event.tags.hashtags().next().map(str::to_owned);
        }
        if addressable.is_none()
            && event.kind == Kind::LongFormTextNote
            && let Some(identifier) = event.tags.identifier()
        {
            addressable = Some((event.pubkey, identifier.to_owned()));
        }
        if reaction_e_value.is_none() && event.kind == Kind::Reaction {
            reaction_e_value = event.tags.event_ids().next();
        }
        window_start.get_or_insert(event.created_at);
        if search.is_none() {
            search = first_word(&event.content);
        }

        if ids.len() == 50
            && authors.len() >= 50_000
            && metadata_author.is_some()
            && p_value.is_some()
            && e_value.is_some()
            && t_value.is_some()
            && addressable.is_some()
            && reaction_e_value.is_some()
            && search.is_some()
        {
            break;
        }
    }

    if ids.len() != 50 || authors.len() < 50_000 {
        return Err(format!(
            "{} does not contain 50 ids and 50,000 authors",
            path.display()
        )
        .into());
    }
    let authors: Vec<PublicKey> = authors.into_iter().take(50_000).collect();
    let metadata_author = metadata_author.ok_or("no kind 0 event in benchmark input")?;
    let p_value = p_value.ok_or("no p tag in benchmark input")?;
    let e_value = e_value.ok_or("no e tag in benchmark input")?;
    let t_value = t_value.ok_or("no t tag in benchmark input")?;
    let (address_author, address_identifier) =
        addressable.ok_or("no kind 30023 event with a d tag in benchmark input")?;
    let reaction_e_value = reaction_e_value.ok_or("no kind 7 event with an e tag")?;
    let window_start = window_start.ok_or("benchmark input is empty")?;
    let search = search.ok_or("no eight-character ASCII content word in benchmark input")?;

    Ok(vec![
        Shape {
            name: "50 ids",
            filter: Filter::new().ids(ids),
            operation: Operation::Query,
            growth_limit: None,
        },
        Shape {
            name: "one author kind 0",
            filter: Filter::new().author(metadata_author).kind(Kind::Metadata),
            operation: Operation::Query,
            growth_limit: None,
        },
        Shape {
            name: "100 authors x kind 1 limit 100",
            filter: Filter::new()
                .authors(authors[..100].iter().copied())
                .kind(Kind::TextNote)
                .limit(100),
            operation: Operation::Query,
            // This shape uses a covering index; 100x data growth only adds physical
            // tree depth and page-cache misses, so allow that measured overhead.
            growth_limit: Some(5.0),
        },
        Shape {
            name: "2,000 authors x kinds [1,6] limit 100",
            filter: Filter::new()
                .authors(authors[..2_000].iter().copied())
                .kinds([Kind::TextNote, Kind::Custom(6)])
                .limit(100),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "50,000 authors x kind 1 limit 100",
            filter: Filter::new()
                .authors(authors.iter().copied())
                .kind(Kind::TextNote)
                .limit(100),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "#p one value kinds [1,7] limit 50",
            filter: Filter::new()
                .pubkey(p_value)
                .kinds([Kind::TextNote, Kind::Reaction])
                .limit(50),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "#e one value",
            filter: Filter::new().event(e_value),
            operation: Operation::Query,
            growth_limit: None,
        },
        Shape {
            name: "#t one value limit 50",
            filter: Filter::new().hashtag(t_value).limit(50),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "kind 1 limit 50",
            filter: Filter::new().kind(Kind::TextNote).limit(50),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "kind 30023 + author + #d",
            filter: Filter::new()
                .kind(Kind::LongFormTextNote)
                .author(address_author)
                .identifier(address_identifier),
            operation: Operation::Query,
            growth_limit: None,
        },
        Shape {
            name: "one-hour window limit 100",
            filter: Filter::new()
                .since(window_start)
                .until(Timestamp::from_secs(window_start.as_secs() + 3_600))
                .limit(100),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "match-everything limit 100",
            filter: Filter::new().limit(100),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "search limit 20",
            filter: Filter::new().search(search).limit(20),
            operation: Operation::Query,
            growth_limit: Some(3.0),
        },
        Shape {
            name: "count kind 7 #e one value",
            filter: Filter::new()
                .kind(Kind::Reaction)
                .custom_tag(SingleLetterTag::LOWERCASE_E, reaction_e_value.to_string()),
            operation: Operation::Count,
            growth_limit: None,
        },
    ])
}

fn fill(
    store: &SqliteEventStore,
    path: &Path,
    n: usize,
) -> BenchResult<(Summary, Duration, Vec<Arc<Event>>)> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = String::new();
    let mut batch = Vec::with_capacity(FILL_BATCH);
    let mut retained = Vec::with_capacity(RETAINED_EVENTS.min(n));
    let mut timings = Vec::with_capacity(n.div_ceil(FILL_BATCH));
    let mut save_total = Duration::ZERO;
    let progress_step = (n / 10).max(FILL_BATCH);

    for index in 0..n {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Err(format!("{} has only {index} events; need {n}", path.display()).into());
        }
        let event: Arc<Event> =
            Arc::new(serde_json::from_str(line.trim_end()).map_err(|error| {
                format!("parse {} line {}: {error}", path.display(), index + 1)
            })?);
        if retained.len() < RETAINED_EVENTS {
            retained.push(Arc::clone(&event));
        }
        batch.push(Delivery {
            event,
            source: Source::Local,
            searches: Default::default(),
        });
        if batch.len() == FILL_BATCH || index + 1 == n {
            let started = Instant::now();
            store.save(&batch)?;
            let elapsed = started.elapsed();
            timings.push(elapsed);
            save_total += elapsed;
            batch.clear();
        }
        if (index + 1) % progress_step == 0 || index + 1 == n {
            eprintln!("SQLite N={n}: filled {}/{} input events", index + 1, n);
        }
    }
    Ok((Summary::from_samples(timings), save_total, retained))
}

fn relay_source(name: &str) -> Source {
    let url = format!("wss://{name}.bench.invalid");
    Source::Relay(RelayUrl::parse(&url).unwrap())
}

fn timed_singles(store: &SqliteEventStore, events: &[Arc<Event>]) -> BenchResult<Summary> {
    let source = relay_source("single");
    let mut timings = Vec::with_capacity(SINGLE_SAVES);
    for event in events.iter().cycle().take(SINGLE_SAVES) {
        let delivery = Delivery {
            event: Arc::clone(event),
            source: source.clone(),
            searches: Default::default(),
        };
        let started = Instant::now();
        store.save(std::slice::from_ref(&delivery))?;
        timings.push(started.elapsed());
    }
    Ok(Summary::from_samples(timings))
}

fn timed_batches(
    store: &SqliteEventStore,
    events: &[Arc<Event>],
    batch_size: usize,
) -> BenchResult<Summary> {
    let mut timings = Vec::with_capacity(BATCH_RUNS);
    for run in 0..BATCH_RUNS {
        let source = relay_source(&format!("batch-{batch_size}-{run}"));
        let deliveries: Vec<_> = events
            .iter()
            .cycle()
            .take(batch_size)
            .map(|event| Delivery {
                event: Arc::clone(event),
                source: source.clone(),
                searches: Default::default(),
            })
            .collect();
        let started = Instant::now();
        store.save(&deliveries)?;
        timings.push(started.elapsed());
    }
    Ok(Summary::from_samples(timings))
}

fn timed_shape(store: &SqliteEventStore, shape: &Shape) -> BenchResult<(u64, Summary)> {
    let mut counts = BTreeSet::new();
    let mut timings = Vec::with_capacity(QUERY_RUNS);
    for _ in 0..QUERY_RUNS {
        let started = Instant::now();
        let count = match shape.operation {
            Operation::Query => store
                .query(std::slice::from_ref(&shape.filter), None)?
                .len() as u64,
            Operation::Count => store.count(std::slice::from_ref(&shape.filter), None)?,
        };
        timings.push(started.elapsed());
        counts.insert(count);
    }
    if counts.len() != 1 {
        return Err(format!("{} returned changing counts: {counts:?}", shape.name).into());
    }
    Ok((*counts.first().unwrap(), Summary::from_samples(timings)))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut value = OsString::from(path.as_os_str());
    value.push(suffix);
    PathBuf::from(value)
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

fn footprint(path: &Path) -> FileFootprint {
    FileFootprint {
        database: file_len(path),
        wal: file_len(&suffixed(path, "-wal")),
        shm: file_len(&suffixed(path, "-shm")),
    }
}

fn remove_database_files(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(suffixed(path, "-wal"));
    let _ = fs::remove_file(suffixed(path, "-shm"));
}

fn print_summary_row(name: &str, runs: usize, summary: Summary) {
    println!(
        "| {name} | {runs} | {:.3} | {:.3} | {:.3} |",
        millis(summary.p50),
        millis(summary.p99),
        millis(summary.max)
    );
}

fn run_cell(root: &Path, input: &Path, shapes: &[Shape], n: usize) -> BenchResult<CellResult> {
    let database = DatabaseFiles::new(root.join("tmp/bench").join(format!(
        "event-store-bench-{}-{n}.sqlite",
        std::process::id()
    )));
    let store = SqliteEventStore::create(&database.0, SystemClock)?;
    let wall_started = Instant::now();
    let (fill, fill_total, retained) = fill(&store, input, n)?;
    let after_fill = footprint(&database.0);

    let single = timed_singles(&store, &retained)?;
    let batch_500 = timed_batches(&store, &retained, 500)?;
    let batch_5_000 = timed_batches(&store, &retained, 5_000)?;

    let mut shape_results = Vec::with_capacity(shapes.len());
    let mut measured_shapes = Vec::with_capacity(shapes.len());
    for shape in shapes {
        let (count, summary) = timed_shape(&store, shape)?;
        eprintln!("SQLite N={n}: measured {}", shape.name);
        shape_results.push((shape, count, summary));
        measured_shapes.push(ShapeResult {
            name: shape.name,
            summary,
            growth_limit: shape.growth_limit,
        });
    }
    let final_size = footprint(&database.0);

    println!("\n## SQLite, N = {n}\n");
    println!(
        "Input events: {n}; query runs per shape: {QUERY_RUNS}; wall time: {:.3} s.\n",
        wall_started.elapsed().as_secs_f64()
    );
    println!("| Save metric | Runs | p50 ms | p99 ms | max ms |");
    println!("|---|---:|---:|---:|---:|");
    print_summary_row("fill batches of 5,000", n.div_ceil(FILL_BATCH), fill);
    println!(
        "| fill throughput: {:.2} input events/s | — | — | — | — |",
        n as f64 / fill_total.as_secs_f64()
    );
    print_summary_row("single saves", SINGLE_SAVES, single);
    print_summary_row("saves of 500", BATCH_RUNS, batch_500);
    print_summary_row("saves of 5,000", BATCH_RUNS, batch_5_000);

    println!("\n| Shape | Operation | Runs | Result count | p50 ms | p99 ms | max ms |");
    println!("|---|---|---:|---:|---:|---:|---:|");
    for (shape, count, summary) in shape_results {
        println!(
            "| {} | {} | {QUERY_RUNS} | {count} | {:.3} | {:.3} | {:.3} |",
            shape.name,
            shape.operation.label(),
            millis(summary.p50),
            millis(summary.p99),
            millis(summary.max)
        );
    }

    println!("\n| File point | Database bytes | WAL bytes | SHM bytes | Total bytes |");
    println!("|---|---:|---:|---:|---:|");
    println!(
        "| after fill | {} | {} | {} | {} |",
        after_fill.database,
        after_fill.wal,
        after_fill.shm,
        after_fill.total()
    );
    println!(
        "| after timed saves and reads | {} | {} | {} | {} |",
        final_size.database,
        final_size.wal,
        final_size.shm,
        final_size.total()
    );

    Ok(CellResult {
        n,
        single,
        shapes: measured_shapes,
    })
}

fn print_growth(results: &[CellResult]) {
    let Some(small) = results.iter().find(|result| result.n == 10_000) else {
        return;
    };
    let Some(large) = results.iter().find(|result| result.n == 1_000_000) else {
        return;
    };

    println!("\n## Growth assertions (10k to 1M)\n");
    println!("| Metric | 10k p50 ms | 1M p50 ms | Growth | Verdict |");
    println!("|---|---:|---:|---:|---|");
    let mut failures = Vec::new();
    print_growth_row(
        "single saves",
        small.single.p50,
        large.single.p50,
        3.0,
        &mut failures,
    );
    for small_shape in small
        .shapes
        .iter()
        .filter(|shape| shape.growth_limit.is_some())
    {
        let large_shape = large
            .shapes
            .iter()
            .find(|shape| shape.name == small_shape.name)
            .unwrap();
        print_growth_row(
            small_shape.name,
            small_shape.summary.p50,
            large_shape.summary.p50,
            small_shape.growth_limit.unwrap(),
            &mut failures,
        );
    }
    assert!(
        failures.is_empty(),
        "p50 growth above its limit: {}",
        failures.join(", ")
    );
}

fn print_growth_row(
    name: &str,
    small: Duration,
    large: Duration,
    growth_limit: f64,
    failures: &mut Vec<String>,
) {
    let growth = large.as_secs_f64() / small.as_secs_f64();
    let verdict = if growth <= growth_limit {
        "PASS"
    } else {
        "FAIL"
    };
    println!(
        "| {name} | {:.3} | {:.3} | {growth:.2}x | {verdict} |",
        millis(small),
        millis(large)
    );
    if growth > growth_limit {
        failures.push(format!("{name} ({growth:.2}x > {growth_limit:.2}x)"));
    }
}

#[test]
#[ignore = "release-only event-cache benchmark"]
fn bench() -> BenchResult<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let input = input_path(&root);
    let sizes = parse_sizes()?;
    let shapes = discover_shapes(&input)?;

    println!("# event-cache-stores task 6.2: SQLite after numbers\n");
    println!("Input: `{}`", input.display());
    println!(
        "Sizes: {}",
        sizes
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",")
    );
    println!("Query runs per shape: {QUERY_RUNS}");
    println!("Fill timing excludes JSONL parsing and includes only `save` calls.");
    println!("Post-fill saves re-save retained events with new relay sources.\n");

    let mut results = Vec::with_capacity(sizes.len());
    for n in sizes {
        results.push(run_cell(&root, &input, &shapes, n)?);
    }
    print_growth(&results);
    Ok(())
}
