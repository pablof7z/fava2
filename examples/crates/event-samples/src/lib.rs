//! Generation and collection of verified JSONL event samples for cache benchmarks.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fava::{Fava, ObservationChange, Scope, Sources, Update};
use fava_accounts::Signer;
use fava_event_model::Event as ObservedEvent;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{ReqState, Transport};
use fava_signer_local::LocalSigner;
use futures_util::stream::{FuturesUnordered, StreamExt};
use nostr::prelude::RelayUrl;
use nostr::prelude::{
    Coordinate, Event, EventBuilder, EventId, Filter, FinalizeUnsignedEvent, Keys, Kind, PublicKey,
    SecretKey, Signature, Tag, Timestamp, UnsignedEvent,
};

pub const DEFAULT_RELAYS: [&str; 2] = ["wss://relay.damus.io", "wss://relay.primal.net"];
pub const FETCH_KINDS: [u16; 9] = [0, 1, 3, 5, 6, 7, 9735, 10002, 30023];

const AUTHOR_LIMIT: usize = 100_000;
const ZIPF_EXPONENT: f64 = 0.8;
const THIRTY_DAYS: u64 = 30 * 24 * 60 * 60;

type DynError = Box<dyn Error + Send + Sync>;

#[derive(Debug, Clone)]
pub struct SignOptions {
    pub count: usize,
    pub out: PathBuf,
    pub from: Option<PathBuf>,
}

impl SignOptions {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, DynError> {
        let mut count = None;
        let mut out = None;
        let mut from = None;
        let mut args = args.into_iter();
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--count" => count = Some(parse_usize("--count", args.next())?),
                "--out" => out = Some(PathBuf::from(value("--out", args.next())?)),
                "--from" => from = Some(PathBuf::from(value("--from", args.next())?)),
                "--help" | "-h" => return Err(usage_sign().into()),
                _ => return Err(format!("unknown argument {argument:?}; {}", usage_sign()).into()),
            }
        }
        Ok(Self {
            count: count.ok_or_else(|| io::Error::other(usage_sign()))?,
            out: out.ok_or_else(|| io::Error::other(usage_sign()))?,
            from,
        })
    }
}

#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub limit: usize,
    pub out: PathBuf,
}

impl FetchOptions {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, DynError> {
        let mut limit = 200_000;
        let mut out = None;
        let mut args = args.into_iter();
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--limit" => limit = parse_usize("--limit", args.next())?,
                "--out" => out = Some(PathBuf::from(value("--out", args.next())?)),
                "--help" | "-h" => return Err(usage_fetch().into()),
                _ => {
                    return Err(format!("unknown argument {argument:?}; {}", usage_fetch()).into());
                }
            }
        }
        Ok(Self {
            limit,
            out: out.ok_or_else(|| io::Error::other(usage_fetch()))?,
        })
    }
}

fn value(name: &str, value: Option<String>) -> Result<String, DynError> {
    value.ok_or_else(|| io::Error::other(format!("{name} requires a value")).into())
}

fn parse_usize(name: &str, argument: Option<String>) -> Result<usize, DynError> {
    Ok(value(name, argument)?
        .parse()
        .map_err(|_| io::Error::other(format!("{name} requires a non-negative integer")))?)
}

fn usage_sign() -> &'static str {
    "usage: sign-events --count N --out FILE [--from REAL.jsonl]"
}

fn usage_fetch() -> &'static str {
    "usage: fetch-events --out FILE [--limit N]"
}

fn create_parent(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignReport {
    pub events: usize,
    pub authors: usize,
    pub bytes: u64,
}

struct AuthorSchedule {
    authors: usize,
    cdf: Vec<f64>,
}

impl AuthorSchedule {
    fn new(count: usize) -> Self {
        let authors = count.min(AUTHOR_LIMIT);
        let mut cdf = Vec::with_capacity(authors);
        let mut sum = 0.0;
        for rank in 1..=authors {
            sum += 1.0 / (rank as f64).powf(ZIPF_EXPONENT);
            cdf.push(sum);
        }
        for value in &mut cdf {
            *value /= sum;
        }
        Self { authors, cdf }
    }

    fn author(&self, event: usize) -> usize {
        if event < self.authors {
            return event;
        }
        let random = splitmix64(event as u64 ^ 0xa076_1d64_78bd_642f);
        let unit = (random as f64) / (u64::MAX as f64);
        self.cdf
            .partition_point(|boundary| *boundary < unit)
            .min(self.authors - 1)
    }
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn signer(index: usize) -> Result<LocalSigner, DynError> {
    let mut bytes = [0; 32];
    bytes[24..].copy_from_slice(&((index as u64) + 1).to_be_bytes());
    Ok(LocalSigner::new(Keys::new(SecretKey::from_slice(&bytes)?)))
}

/// Signs `unsigned` with `signer` and assembles the finalized event. fava-accounts
/// owns this same assembly for scoped signing; this tool signs directly
/// because it has no scoped account to sign under.
fn finalize_signed(signer: &LocalSigner, mut unsigned: UnsignedEvent) -> Result<Event, DynError> {
    unsigned.ensure_id();
    let signature = Signature::from_hex(&signer.sign(unsigned.clone())?)?;
    Ok(Event::new(
        unsigned.id.expect("ensure_id sets the id"),
        unsigned.pubkey,
        unsigned.created_at,
        unsigned.kind,
        unsigned.tags,
        unsigned.content,
        signature,
    ))
}

#[derive(Clone)]
struct Template {
    kind: Kind,
    content: String,
    tags: Vec<Tag>,
}

struct RealTemplates {
    path: PathBuf,
    reader: BufReader<File>,
    pass_events: usize,
}

impl RealTemplates {
    fn open(path: &Path) -> Result<Self, DynError> {
        Ok(Self {
            path: path.to_owned(),
            reader: BufReader::new(File::open(path)?),
            pass_events: 0,
        })
    }

    fn next(&mut self) -> Result<Template, DynError> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                if self.pass_events == 0 {
                    return Err(io::Error::other(format!(
                        "{} contains no events",
                        self.path.display()
                    ))
                    .into());
                }
                self.reader = BufReader::new(File::open(&self.path)?);
                self.pass_events = 0;
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            let event: Event = serde_json::from_str(&line)?;
            event.verify()?;
            self.pass_events += 1;
            return Ok(Template {
                kind: event.kind,
                content: event.content,
                tags: event.tags.to_vec(),
            });
        }
    }
}

fn synthetic_template(index: usize) -> Template {
    const KINDS: [u16; 10] = [30023, 1, 7, 6, 9735, 10002, 3, 5, 0, 1];
    const CONTENTS: [&str; 6] = [
        "A practical note about building small, reliable systems.",
        "Shipping today; details and measurements follow.",
        "The weather changed, so the afternoon plan changed with it.",
        "A useful benchmark should be reproducible and representative.",
        "Reading, writing, and testing one event at a time.",
        "Thanks for sharing this with the network.",
    ];
    let kind = Kind::from_u16(KINDS[index % KINDS.len()]);
    let mut tags = vec![
        Tag::parse(["p", "placeholder"]).expect("static tag"),
        Tag::parse(["e", "placeholder"]).expect("static tag"),
        Tag::parse(["a", "placeholder"]).expect("static tag"),
        Tag::parse(["t", "benchmark"]).expect("static tag"),
    ];
    if kind.is_addressable() {
        tags.push(Tag::identifier(format!("sample-{index}")));
    }
    Template {
        kind,
        content: if kind == Kind::Metadata {
            format!(r#"{{"name":"benchmark-{index}"}}"#)
        } else if kind == Kind::ContactList {
            String::new()
        } else {
            CONTENTS[index % CONTENTS.len()].to_owned()
        },
        tags,
    }
}

fn rewrite_tags(
    template: Template,
    index: usize,
    authors: &[PublicKey],
    event_ids: &[EventId],
    coordinates: &[Coordinate],
) -> Result<Vec<Tag>, DynError> {
    let mut tags = Vec::with_capacity(template.tags.len());
    for tag in template.tags {
        let mut raw = tag.to_vec();
        match raw[0].as_str() {
            "p" if template.kind == Kind::ContactList => continue,
            "p" => {
                let author = authors[splitmix64(index as u64 ^ 0x11) as usize % authors.len()];
                replace_tag_value(&mut raw, author.to_string());
            }
            "e" => {
                if event_ids.is_empty() {
                    continue;
                }
                let event = event_ids[splitmix64(index as u64 ^ 0x22) as usize % event_ids.len()];
                replace_tag_value(&mut raw, event.to_string());
            }
            "a" => {
                if coordinates.is_empty() {
                    continue;
                }
                let coordinate =
                    &coordinates[splitmix64(index as u64 ^ 0x33) as usize % coordinates.len()];
                replace_tag_value(&mut raw, coordinate.to_string());
            }
            _ => {}
        }
        tags.push(Tag::parse(raw)?);
    }
    if template.kind == Kind::ContactList {
        // Rank zero contributes about two percent of this exponent-0.8 sample.
        tags.push(Tag::public_key(authors[0]));
    }
    Ok(tags)
}

fn replace_tag_value(tag: &mut Vec<String>, value: String) {
    if tag.len() == 1 {
        tag.push(value);
    } else {
        tag[1] = value;
    }
}

pub fn sign_events(options: &SignOptions) -> Result<SignReport, DynError> {
    if options.count == 0 {
        create_parent(&options.out)?;
        File::create(&options.out)?;
        return Ok(SignReport {
            events: 0,
            authors: 0,
            bytes: 0,
        });
    }
    create_parent(&options.out)?;
    let schedule = AuthorSchedule::new(options.count);
    let signers = (0..schedule.authors)
        .map(signer)
        .collect::<Result<Vec<_>, _>>()?;
    let authors = signers.iter().map(Signer::public_key).collect::<Vec<_>>();
    let mut real = options
        .from
        .as_deref()
        .map(RealTemplates::open)
        .transpose()?;
    let end = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let start = end.saturating_sub(THIRTY_DAYS);
    let mut writer = BufWriter::new(File::create(&options.out)?);
    let mut event_ids = Vec::with_capacity(options.count);
    let mut coordinates = Vec::new();

    for index in 0..options.count {
        let template = match &mut real {
            Some(real) => real.next()?,
            None => synthetic_template(index),
        };
        let kind = template.kind;
        let content = template.content.clone();
        let tags = rewrite_tags(template, index, &authors, &event_ids, &coordinates)?;
        let offset = match index {
            0 => 0,
            1 => THIRTY_DAYS,
            _ => splitmix64(index as u64 ^ 0xe703_7ed1_a0b4_28db) % (THIRTY_DAYS + 1),
        };
        let signer = &signers[schedule.author(index)];
        let unsigned = EventBuilder::new(kind, content)
            .tags(tags)
            .custom_created_at(Timestamp::from(start + offset))
            .finalize_unsigned(signer.public_key());
        let event = finalize_signed(signer, unsigned)?;
        serde_json::to_writer(&mut writer, &event)?;
        writer.write_all(b"\n")?;
        event_ids.push(event.id);
        if let Some(coordinate) = event.coordinate() {
            coordinates.push(coordinate);
        }
    }
    writer.flush()?;
    drop(writer);
    Ok(SignReport {
        events: options.count,
        authors: schedule.authors,
        bytes: fs::metadata(&options.out)?.len(),
    })
}

struct AppendState {
    writer: BufWriter<File>,
    total: usize,
    ids: BTreeSet<EventId>,
    counts: BTreeMap<RelayUrl, usize>,
    counted: BTreeSet<(EventId, RelayUrl)>,
    error: Option<String>,
}

/// Appends admitted events from relay-scoped subscriptions to a capped,
/// globally deduplicated JSONL file and counts each relay's admitted IDs once.
struct VerifiedAppender {
    limit: usize,
    state: Mutex<AppendState>,
}

impl VerifiedAppender {
    fn create(path: &Path, limit: usize, relays: &[RelayUrl]) -> Result<Self, DynError> {
        create_parent(path)?;
        Ok(Self {
            limit,
            state: Mutex::new(AppendState {
                writer: BufWriter::new(File::create(path)?),
                total: 0,
                ids: BTreeSet::new(),
                counts: relays.iter().cloned().map(|relay| (relay, 0)).collect(),
                counted: BTreeSet::new(),
                error: None,
            }),
        })
    }

    fn total(&self) -> usize {
        self.state.lock().expect("event output poisoned").total
    }

    fn append(&self, event: &ObservedEvent, relay: &RelayUrl) {
        let mut state = self.state.lock().expect("event output poisoned");
        if state.ids.contains(&event.id) {
            if state.counted.insert((event.id, relay.clone())) {
                *state.counts.entry(relay.clone()).or_default() += 1;
            }
            return;
        }
        if state.total >= self.limit {
            return;
        }
        let write = serde_json::to_writer(&mut state.writer, event)
            .map_err(io::Error::other)
            .and_then(|()| state.writer.write_all(b"\n"));
        match write {
            Ok(()) => {
                state.total += 1;
                state.ids.insert(event.id);
                state.counted.insert((event.id, relay.clone()));
                *state.counts.entry(relay.clone()).or_default() += 1;
            }
            Err(error) => state.error = Some(error.to_string()),
        }
    }

    fn finish(&self) -> Result<(usize, BTreeMap<RelayUrl, usize>), DynError> {
        let mut state = self.state.lock().expect("event output poisoned");
        state.writer.flush()?;
        if let Some(error) = state.error.take() {
            return Err(io::Error::other(error).into());
        }
        Ok((state.total, state.counts.clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayFetchReport {
    pub url: RelayUrl,
    pub events: usize,
    pub outcome: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchReport {
    pub total: usize,
    pub bytes: u64,
    pub timed_out: bool,
    pub relays: Vec<RelayFetchReport>,
}

/// Publishes nothing: `fetch-events` only ever reads. `Fava` still requires a
/// store to assemble, since publication is one of its composed owners.
struct NoPublications;

impl PublicationStore for NoPublications {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _publication: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

pub async fn fetch_events(
    transport: Arc<dyn Transport>,
    relays: Vec<RelayUrl>,
    out: &Path,
    limit: usize,
    timeout: Duration,
) -> Result<FetchReport, DynError> {
    let appender = Arc::new(VerifiedAppender::create(out, limit, &relays)?);
    if limit == 0 || relays.is_empty() {
        appender.finish()?;
        return Ok(FetchReport {
            total: 0,
            bytes: fs::metadata(out)?.len(),
            timed_out: false,
            relays: relays
                .into_iter()
                .map(|url| RelayFetchReport {
                    url,
                    events: 0,
                    outcome: "limit reached".into(),
                })
                .collect(),
        });
    }

    let filter = Filter::new()
        .kinds(FETCH_KINDS.map(Kind::from_u16))
        .limit(limit);
    let cache = std::sync::Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).unwrap(),
        ),
    ));
    let fava = Fava::new(NoPublications, cache, transport)?;
    let (timed_out, outcomes) =
        fetch_until_done(&fava, &relays, filter, &appender, limit, timeout).await;
    let (total, counts) = appender.finish()?;
    let relays = relays
        .into_iter()
        .map(|url| RelayFetchReport {
            events: counts.get(&url).copied().unwrap_or(0),
            outcome: outcomes.get(&url).cloned().unwrap_or_default(),
            url,
        })
        .collect();
    Ok(FetchReport {
        total,
        bytes: fs::metadata(out)?.len(),
        timed_out,
        relays,
    })
}

/// Reads `relays` directly (no router discovery) until `limit` events have
/// been admitted, every relay's REQ is CLOSED, or `timeout` elapses. EOSE is
/// not a stopping condition: it only means a relay has caught up with its
/// stored events so far, not that every accepted occurrence has reached this
/// observation, and a relay may still stream further live events after it.
/// CLOSED is the one per-relay signal that is actually final.
async fn fetch_until_done(
    fava: &Fava,
    relays: &[RelayUrl],
    filter: Filter,
    appender: &VerifiedAppender,
    limit: usize,
    timeout: Duration,
) -> (bool, BTreeMap<RelayUrl, String>) {
    let (received, mut events) = tokio::sync::mpsc::unbounded_channel();
    let subscriptions: Vec<_> = relays
        .iter()
        .map(|relay| {
            let scoped = fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::new()),
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            });
            let observed_on = relay.clone();
            let received = received.clone();
            (
                relay,
                scoped.subscribe(
                    filter.clone(),
                    Arc::new(move |change| {
                        if let ObservationChange::AddedOrUpdated(event) = change {
                            let _ = received.send((observed_on.clone(), event));
                        }
                    }),
                ),
            )
        })
        .collect();
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let timed_out = loop {
        let mut complete = true;
        let mut changes: FuturesUnordered<fava_relay::BoxFuture<()>> = FuturesUnordered::new();
        for (_, subscription) in &subscriptions {
            let mut demands = subscription.requests();
            let current_demands = demands.snapshot();
            complete &= !current_demands.is_empty();
            for demand in current_demands.iter() {
                let mut progress = demand.progress.clone();
                let current = progress.capture();
                complete &= matches!(current.value().state, ReqState::Closed(_));
                changes.push(Box::pin(async move {
                    let _ = progress.changed().await;
                }));
            }
            changes.push(Box::pin(async move {
                let _ = demands.changed().await;
            }));
        }
        if appender.total() >= limit || complete {
            break false;
        }
        tokio::select! {
            _ = changes.next() => {}
            Some((relay, event)) = events.recv() => appender.append(&event, &relay),
            () = &mut deadline => break true,
        }
    };

    let default_outcome = if timed_out {
        "timed out"
    } else if appender.total() >= limit {
        "limit reached"
    } else {
        "connection ended"
    };
    let mut outcomes: BTreeMap<RelayUrl, String> = relays
        .iter()
        .cloned()
        .map(|relay| (relay, default_outcome.to_owned()))
        .collect();
    for (_, subscription) in &subscriptions {
        for demand in subscription.requests().snapshot().iter() {
            let progress = demand.progress.snapshot();
            let outcome = match &progress.state {
                ReqState::Closed(message) => format!("closed: {message}"),
                _ if progress.eose => "eose".to_owned(),
                _ => default_outcome.to_owned(),
            };
            outcomes.insert(demand.relay.clone(), outcome);
        }
    }
    drop(subscriptions);
    while let Ok((relay, event)) = events.try_recv() {
        appender.append(&event, &relay);
    }
    (timed_out, outcomes)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::atomic::{AtomicU64, Ordering};

    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use nostr::prelude::{FinalizeEvent, PublicKey};
    use tokio::sync::{mpsc, oneshot};

    use super::*;

    #[test]
    fn relay_counts_deduplicate_independently_of_jsonl() {
        let path = temp_path("relay-counts");
        let a: RelayUrl = "wss://a.example".parse().unwrap();
        let b: RelayUrl = "wss://b.example".parse().unwrap();
        let signed = EventBuilder::new(Kind::TextNote, "shared")
            .finalize(&Keys::generate())
            .unwrap();
        let event: ObservedEvent = signed.clone().into();
        let appender = VerifiedAppender::create(&path, 1, &[a.clone(), b.clone()]).unwrap();
        appender.append(&event, &a);
        appender.append(&event, &a);
        appender.append(&event, &b);
        appender.append(&event, &b);
        let (total, counts) = appender.finish().unwrap();
        assert_eq!(total, 1);
        assert_eq!(counts, BTreeMap::from([(a, 1), (b, 1)]));
        assert_eq!(read_events(&path), [signed]);
        fs::remove_file(path).unwrap();
    }

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "event-samples-{name}-{}-{}.jsonl",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn read_events(path: &Path) -> Vec<Event> {
        BufReader::new(File::open(path).unwrap())
            .lines()
            .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn signed_output_verifies_and_all_references_resolve() {
        let path = temp_path("signed");
        let report = sign_events(&SignOptions {
            count: 500,
            out: path.clone(),
            from: None,
        })
        .unwrap();
        let events = read_events(&path);
        assert_eq!(events.len(), 500);
        assert_eq!(report.events, 500);
        let ids = events.iter().map(|event| event.id).collect::<BTreeSet<_>>();
        let authors = events
            .iter()
            .map(|event| event.pubkey)
            .collect::<BTreeSet<_>>();
        let coordinates = events
            .iter()
            .filter_map(Event::coordinate)
            .collect::<BTreeSet<_>>();
        let mut reference_counts = HashMap::new();
        for event in &events {
            event.verify().unwrap();
            for tag in event.tags.iter() {
                match tag.kind() {
                    "p" => {
                        *reference_counts.entry("p").or_insert(0) += 1;
                        assert!(
                            authors.contains(&PublicKey::parse(tag.content().unwrap()).unwrap())
                        );
                    }
                    "e" => {
                        *reference_counts.entry("e").or_insert(0) += 1;
                        assert!(ids.contains(&EventId::parse(tag.content().unwrap()).unwrap()));
                    }
                    "a" => {
                        *reference_counts.entry("a").or_insert(0) += 1;
                        assert!(
                            coordinates
                                .contains(&Coordinate::parse(tag.content().unwrap()).unwrap())
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(reference_counts.values().all(|count| *count > 0));
        let timestamps = events
            .iter()
            .map(|event| event.created_at.as_secs())
            .collect::<Vec<_>>();
        assert_eq!(
            timestamps.iter().max().unwrap() - timestamps.iter().min().unwrap(),
            THIRTY_DAYS
        );
        assert!(timestamps.windows(2).any(|pair| pair[0] > pair[1]));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn one_million_schedule_has_at_least_one_hundred_thousand_zipf_authors() {
        let schedule = AuthorSchedule::new(1_000_000);
        let mut counts = vec![0usize; schedule.authors];
        for event in 0..1_000_000 {
            counts[schedule.author(event)] += 1;
        }
        assert_eq!(counts.iter().filter(|count| **count > 0).count(), 100_000);
        assert!(counts[0] > counts[99]);
        assert!(counts[99] > counts[9_999]);
        let leading_share = counts[0] as f64 / 1_000_000.0;
        assert!((0.01..=0.05).contains(&leading_share));
    }

    /// `limit: 1` makes completion deterministic without any wall-clock
    /// margin: `appender.total() >= limit` is only ever observed true in
    /// the same loop iteration that already called `appender.append`, so
    /// seeing that break is itself the positive evidence the valid record
    /// was admitted and written — not an assumption that EOSE (or CLOSED)
    /// implies it. No Eose/Closed is sent at all, so `"limit reached"` is
    /// the one possible outcome, not a race between it and `"eose"`.
    #[tokio::test]
    async fn fetch_with_test_transport_writes_only_verified_events() {
        let path = temp_path("fetched");
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let fetch_path = path.clone();
        let fetch_relay = relay.clone();
        let fetch = tokio::spawn(async move {
            fetch_events(
                transport,
                vec![fetch_relay],
                &fetch_path,
                1,
                Duration::from_secs(5),
            )
            .await
        });

        let session = tokio::time::timeout(Duration::from_secs(2), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok(),
            "test relay dropped the connection"
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(2), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };

        let valid = EventBuilder::new(Kind::TextNote, "verified")
            .finalize(&Keys::generate())
            .unwrap();
        let mut invalid = valid.clone();
        invalid.content.push_str(" tampered");
        for event in [invalid, valid.clone()] {
            incoming
                .send(Ok(InboundFrame::Event {
                    subscription_id: subscription_id.clone(),
                    event,
                }))
                .await
                .unwrap();
        }

        let report = tokio::time::timeout(Duration::from_secs(5), fetch)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(report.total, 1);
        assert!(
            !report.timed_out,
            "the limit, not the deadline, must end this fetch"
        );
        assert_eq!(report.relays[0].events, 1);
        assert_eq!(report.relays[0].outcome, "limit reached");
        assert_eq!(read_events(&path), [valid]);
        fs::remove_file(path).unwrap();
    }

    /// CLOSED is the one per-relay signal this crate treats as final
    /// (`fetch_until_done`'s doc comment). Exercised with zero events, so
    /// there is nothing racing a background admission thread: closing
    /// alone must end the fetch and report it accurately.
    #[tokio::test]
    async fn fetch_reports_a_relay_that_closes_without_ever_sending_an_event() {
        let path = temp_path("fetched-closed");
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let fetch_path = path.clone();
        let fetch_relay = relay.clone();
        let fetch = tokio::spawn(async move {
            fetch_events(
                transport,
                vec![fetch_relay],
                &fetch_path,
                10,
                Duration::from_secs(5),
            )
            .await
        });

        let session = tokio::time::timeout(Duration::from_secs(2), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok(),
            "test relay dropped the connection"
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(2), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Closed {
                subscription_id,
                message: "rejected".into(),
            }))
            .await
            .unwrap();

        let report = tokio::time::timeout(Duration::from_secs(5), fetch)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(report.total, 0);
        assert!(
            !report.timed_out,
            "CLOSED, not the deadline, must end this fetch"
        );
        assert_eq!(report.relays[0].events, 0);
        assert_eq!(report.relays[0].outcome, "closed: rejected");
        fs::remove_file(path).unwrap();
    }
}
