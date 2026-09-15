#![allow(dead_code)]
//! Derives the multiplexing benchmark's watch mixes, `W` sweep and relay
//! assignment from real signed events (design decision 9 of
//! `event-ingest-matching`), with a seeded synthetic fallback for unit
//! tests and for portability when no sample file is present.
//!
//! Included by `#[path]` into `crates/fava/tests/multiplexing.rs` (task
//! 1.2) and compiled as its own test binary here (task 1.1), so it depends
//! on nothing from either crate: only `nostr` and `rand`.

use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use nostr::prelude::*;
use rand::rngs::Xoshiro256PlusPlus;
use rand::seq::SliceRandom;
use rand::{Rng, RngExt, SeedableRng};

/// `W` values the multiplexing benchmark sweeps over the first seven mixes
/// (design decision 9's table).
pub const W_SWEEP: [usize; 4] = [10, 100, 1_000, 10_000];

/// The "identical" mix's fixed watch count; it runs alone, not swept.
pub const IDENTICAL_COUNT: usize = 10_000;

/// The "huge list" mix's fixed author-list size; it runs alone.
pub const HUGE_LIST_AUTHORS: usize = 50_000;

/// The default sample file, relative to the repository root.
pub const DEFAULT_EVENTS_PATH: &str = "tmp/bench/signed-1m.jsonl";

/// The sample file's path: `FAVA_BENCH_EVENTS`, or [`DEFAULT_EVENTS_PATH`].
pub fn events_path() -> PathBuf {
    env::var_os("FAVA_BENCH_EVENTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_EVENTS_PATH))
}

/// The nine watch mixes of design decision 9's table, in table order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MixKind {
    FollowFeed,
    Notifications,
    ThreadViews,
    ProfileWatches,
    Reactions,
    GroupFeeds,
    LiveKinds,
    Identical,
    HugeList,
}

impl MixKind {
    /// The seven mixes the `W` sweep draws from, in table order.
    pub const SWEPT: [MixKind; 7] = [
        Self::FollowFeed,
        Self::Notifications,
        Self::ThreadViews,
        Self::ProfileWatches,
        Self::Reactions,
        Self::GroupFeeds,
        Self::LiveKinds,
    ];

    /// All nine, in table order.
    pub const ALL: [MixKind; 9] = [
        Self::FollowFeed,
        Self::Notifications,
        Self::ThreadViews,
        Self::ProfileWatches,
        Self::Reactions,
        Self::GroupFeeds,
        Self::LiveKinds,
        Self::Identical,
        Self::HugeList,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FollowFeed => "follow feed",
            Self::Notifications => "notifications",
            Self::ThreadViews => "thread views",
            Self::ProfileWatches => "profile watches",
            Self::Reactions => "reactions",
            Self::GroupFeeds => "group feeds",
            Self::LiveKinds => "live kinds",
            Self::Identical => "identical",
            Self::HugeList => "huge list",
        }
    }
}

/// One derived watch. `LiveKinds`' filter carries no `since`: design
/// decision 11 sets it to "the second it opened", which only the caller
/// that opens the watch knows.
#[derive(Clone, Debug)]
pub struct Watch {
    pub kind: MixKind,
    pub filter: Filter,
}

/// The distinct values design decision 9's mixes draw filters from, kept
/// separate per the kind each value actually co-occurred with so a built
/// filter is guaranteed a candidate to match, never a value that only
/// happened to appear on an event of an unrelated kind.
#[derive(Clone, Debug, Default)]
pub struct Pools {
    /// Every event's author.
    pub authors: Vec<PublicKey>,
    /// Authors of at least one kind-1 (`TextNote`) or kind-6 (`Repost`)
    /// event: `follow feed`, `identical` and `huge list` draw from this,
    /// not `authors`, so their filters always match something.
    pub note_authors: Vec<PublicKey>,
    /// Authors of at least one kind-0 (`Metadata`) event: `profile
    /// watches`.
    pub profile_authors: Vec<PublicKey>,
    /// `e` values tagged on a kind-1 event: `thread views`' roots.
    pub thread_roots: Vec<EventId>,
    /// `e` values tagged on a kind-7 (`Reaction`) event: `reactions`'
    /// targets.
    pub reaction_targets: Vec<EventId>,
    /// `p` values tagged on a kind 1, 7 or 9735 event: `notifications`.
    pub notified: Vec<PublicKey>,
    /// `h` values tagged on a kind 9, 11 or 12 event: `group feeds`.
    pub h_values: Vec<String>,
}

#[derive(Default)]
struct PoolSets {
    authors: BTreeSet<PublicKey>,
    note_authors: BTreeSet<PublicKey>,
    profile_authors: BTreeSet<PublicKey>,
    thread_roots: BTreeSet<EventId>,
    reaction_targets: BTreeSet<EventId>,
    notified: BTreeSet<PublicKey>,
    h_values: BTreeSet<String>,
    ids: Vec<EventId>,
}

fn is_notification_kind(kind: Kind) -> bool {
    matches!(kind, Kind::TextNote | Kind::Reaction | Kind::ZapReceipt)
}

fn is_group_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Custom(9) | Kind::Custom(11) | Kind::Custom(12))
}

fn accumulate(event: &Event, sets: &mut PoolSets) {
    sets.authors.insert(event.pubkey);
    sets.ids.push(event.id);
    if matches!(event.kind, Kind::TextNote | Kind::Repost) {
        sets.note_authors.insert(event.pubkey);
    }
    if event.kind == Kind::Metadata {
        sets.profile_authors.insert(event.pubkey);
    }
    let notification_kind = is_notification_kind(event.kind);
    let group_kind = is_group_kind(event.kind);
    for tag in event.tags.iter() {
        let slice = tag.as_slice();
        if slice.len() < 2 {
            continue;
        }
        match slice[0].as_str() {
            "e" => {
                if let Ok(id) = EventId::from_hex(&slice[1]) {
                    if event.kind == Kind::TextNote {
                        sets.thread_roots.insert(id);
                    }
                    if event.kind == Kind::Reaction {
                        sets.reaction_targets.insert(id);
                    }
                }
            }
            "p" => {
                if notification_kind && let Ok(pk) = PublicKey::from_hex(&slice[1]) {
                    sets.notified.insert(pk);
                }
            }
            "h" => {
                if group_kind {
                    sets.h_values.insert(slice[1].clone());
                }
            }
            _ => {}
        }
    }
}

fn finish(sets: PoolSets) -> (Pools, Vec<EventId>) {
    let PoolSets {
        authors,
        mut note_authors,
        mut profile_authors,
        mut thread_roots,
        mut reaction_targets,
        mut notified,
        mut h_values,
        ids,
    } = sets;
    // A sparse real corpus may carry none of these; fall back to whatever
    // is not empty so a filter is still buildable, best effort (this
    // module's correctness guarantee, "every mix matches at least one
    // event", is asserted only against the fallback generator below,
    // which seeds every pool on purpose).
    if note_authors.is_empty() {
        note_authors = authors.clone();
    }
    if profile_authors.is_empty() {
        profile_authors = authors.clone();
    }
    if thread_roots.is_empty() {
        thread_roots = ids.iter().copied().collect();
    }
    if reaction_targets.is_empty() {
        reaction_targets = ids.iter().copied().collect();
    }
    if notified.is_empty() {
        notified = authors.clone();
    }
    if h_values.is_empty() {
        h_values.insert("general".to_string());
    }
    let pools = Pools {
        authors: authors.into_iter().collect(),
        note_authors: note_authors.into_iter().collect(),
        profile_authors: profile_authors.into_iter().collect(),
        thread_roots: thread_roots.into_iter().collect(),
        reaction_targets: reaction_targets.into_iter().collect(),
        notified: notified.into_iter().collect(),
        h_values: h_values.into_iter().collect(),
    };
    (pools, ids)
}

/// Derives pools from events already in memory.
pub fn pools_from_events<'a>(events: impl IntoIterator<Item = &'a Event>) -> (Pools, Vec<EventId>) {
    let mut sets = PoolSets::default();
    for event in events {
        accumulate(event, &mut sets);
    }
    finish(sets)
}

/// Streams `path` (JSONL, one event per line) without holding the whole
/// file in memory: each parsed event is dropped once its values are
/// folded into the pools and its id recorded.
pub fn pools_from_file(path: impl AsRef<Path>) -> io::Result<(Pools, Vec<EventId>)> {
    let file = File::open(path)?;
    let mut sets = PoolSets::default();
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let event = Event::from_json(&line).map_err(io::Error::other)?;
        accumulate(&event, &mut sets);
    }
    Ok(finish(sets))
}

fn choose<T: Clone>(pool: &[T], rng: &mut Xoshiro256PlusPlus) -> T {
    pool[rng.random_range(0..pool.len())].clone()
}

fn choose_many<T: Clone + Ord>(pool: &[T], n: usize, rng: &mut Xoshiro256PlusPlus) -> BTreeSet<T> {
    let n = n.clamp(1, pool.len());
    let mut indices: Vec<usize> = (0..pool.len()).collect();
    indices.shuffle(rng);
    indices
        .into_iter()
        .take(n)
        .map(|i| pool[i].clone())
        .collect()
}

fn build_filter(kind: MixKind, pools: &Pools, rng: &mut Xoshiro256PlusPlus) -> Filter {
    match kind {
        MixKind::FollowFeed => {
            let total = pools.note_authors.len().max(1);
            let hit_rate = rng.random_range(1..=5) as f64 / 100.0;
            let size = ((total as f64 * hit_rate).round() as usize).max(1);
            let authors = choose_many(&pools.note_authors, size, rng);
            Filter::new()
                .authors(authors)
                .kinds([Kind::TextNote, Kind::Repost])
        }
        MixKind::Notifications => {
            let user = choose(&pools.notified, rng);
            Filter::new()
                .pubkey(user)
                .kinds([Kind::TextNote, Kind::Reaction, Kind::ZapReceipt])
        }
        MixKind::ThreadViews => {
            let root = choose(&pools.thread_roots, rng);
            Filter::new().event(root).kind(Kind::TextNote)
        }
        MixKind::ProfileWatches => {
            let author = choose(&pools.profile_authors, rng);
            Filter::new().author(author).kind(Kind::Metadata)
        }
        MixKind::Reactions => {
            let size = 100usize.min(pools.reaction_targets.len()).max(1);
            let ids = choose_many(&pools.reaction_targets, size, rng);
            Filter::new().events(ids).kind(Kind::Reaction)
        }
        MixKind::GroupFeeds => {
            let group = choose(&pools.h_values, rng);
            Filter::new()
                .custom_tag(SingleLetterTag::LOWERCASE_H, group)
                .kinds([Kind::Custom(9), Kind::Custom(11), Kind::Custom(12)])
        }
        MixKind::LiveKinds => Filter::new().kind(Kind::TextNote),
        MixKind::Identical => {
            let author = choose(&pools.note_authors, rng);
            Filter::new().kind(Kind::TextNote).author(author)
        }
        MixKind::HugeList => {
            let size = HUGE_LIST_AUTHORS.min(pools.note_authors.len()).max(1);
            let authors = choose_many(&pools.note_authors, size, rng);
            Filter::new().authors(authors).kind(Kind::TextNote)
        }
    }
}

/// Builds `count` watches of `kind` against `pools`.
pub fn build_mix(
    kind: MixKind,
    pools: &Pools,
    count: usize,
    rng: &mut Xoshiro256PlusPlus,
) -> Vec<Watch> {
    (0..count)
        .map(|_| Watch {
            kind,
            filter: build_filter(kind, pools, rng),
        })
        .collect()
}

/// Draws `w` watches from the seven swept mixes, spread as evenly as `w`
/// allows (design decision 9: "W ∈ {10, 100, 1,000, 10,000} is drawn from
/// the first seven mixes").
pub fn draw_sweep(w: usize, pools: &Pools, rng: &mut Xoshiro256PlusPlus) -> Vec<Watch> {
    let kinds = MixKind::SWEPT;
    (0..w)
        .map(|i| {
            let kind = kinds[i % kinds.len()];
            Watch {
                kind,
                filter: build_filter(kind, pools, rng),
            }
        })
        .collect()
}

/// Assigns each of `event_ids` the relays that send it (design decision 9
/// / `docs/testing.md`'s `fan_in`): 25%, seeded, go to 2-5 relays chosen
/// uniformly without repeats; the rest go to exactly one relay, uniformly
/// chosen.
pub fn assign_relays<'a>(
    event_ids: impl IntoIterator<Item = &'a EventId>,
    relay_count: usize,
    rng: &mut Xoshiro256PlusPlus,
) -> HashMap<EventId, Vec<usize>> {
    assert!(relay_count >= 1, "assign_relays needs at least one relay");
    let mut assignment = HashMap::new();
    for id in event_ids {
        let max_copies = relay_count.min(5);
        let copies = if max_copies >= 2 && rng.random_bool(0.25) {
            rng.random_range(2..=max_copies)
        } else {
            1
        };
        let mut indices: Vec<usize> = (0..relay_count).collect();
        indices.shuffle(rng);
        indices.truncate(copies);
        assignment.insert(*id, indices);
    }
    assignment
}

/// Everything one benchmark run needs from a corpus: the pools mixes draw
/// from, and every event's id, in file order (light enough to hold in
/// full even over the 1M-event corpus, unlike the events themselves).
pub struct Corpus {
    pub pools: Pools,
    pub event_ids: Vec<EventId>,
}

impl Corpus {
    pub fn from_events<'a>(events: impl IntoIterator<Item = &'a Event>) -> Self {
        let (pools, event_ids) = pools_from_events(events);
        Self { pools, event_ids }
    }

    /// Reads [`events_path`], streaming it.
    pub fn load() -> io::Result<Self> {
        let (pools, event_ids) = pools_from_file(events_path())?;
        Ok(Self { pools, event_ids })
    }

    pub fn build_mix(
        &self,
        kind: MixKind,
        count: usize,
        rng: &mut Xoshiro256PlusPlus,
    ) -> Vec<Watch> {
        build_mix(kind, &self.pools, count, rng)
    }

    pub fn draw_sweep(&self, w: usize, rng: &mut Xoshiro256PlusPlus) -> Vec<Watch> {
        draw_sweep(w, &self.pools, rng)
    }

    /// Which relays send each event (design decision 9).
    pub fn relay_assignment(
        &self,
        relay_count: usize,
        rng: &mut Xoshiro256PlusPlus,
    ) -> HashMap<EventId, Vec<usize>> {
        assign_relays(self.event_ids.iter(), relay_count, rng)
    }
}

/// Deterministic keys from `rng`: `Keys::generate` reads OS entropy, which
/// would make two calls with the same seed diverge.
fn deterministic_keys(rng: &mut Xoshiro256PlusPlus) -> Keys {
    loop {
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        if let Ok(secret) = SecretKey::from_slice(&bytes) {
            return Keys::new(secret);
        }
    }
}

/// The number of hand-built events [`fallback_events`] always emits first,
/// one representative per pool a mix needs non-empty, so "every mix
/// matches at least one event" holds by construction however small
/// `count` is, not by chance of a random draw landing right.
const GUARANTEE_EVENTS: usize = 8;

/// The seeded synthetic fallback (design decision 9: "a fallback seeded
/// with `rand::rngs::Xoshiro256PlusPlus` for unit tests"): at least
/// `count` events (more, when `count` is smaller than
/// [`GUARANTEE_EVENTS`]) over a bounded pool of deterministic accounts,
/// tagged so every one of [`Pools`]' fields has a candidate.
pub fn fallback_events(seed: u64, count: usize) -> Vec<Event> {
    let total = count.max(GUARANTEE_EVENTS);
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    let pool_size = total.clamp(1, 2_000);
    let accounts: Vec<Keys> = (0..pool_size)
        .map(|_| deterministic_keys(&mut rng))
        .collect();
    let groups: Vec<String> = (0..20).map(|i| format!("group-{i}")).collect();

    let mut events: Vec<Event> = Vec::with_capacity(total);
    let at = |offset: u64| Timestamp::from_secs(1_700_000_000 + offset);
    let account = |i: usize| &accounts[i % pool_size];

    let base_note = EventBuilder::new(Kind::TextNote, "root")
        .custom_created_at(at(0))
        .finalize(account(0))
        .unwrap();
    events.push(base_note.clone());

    events.push(
        EventBuilder::new(Kind::TextNote, "reply")
            .custom_created_at(at(1))
            .tag(Tag::parse(["e", &base_note.id.to_string()]).unwrap())
            .finalize(account(1))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::TextNote, "mention")
            .custom_created_at(at(2))
            .tag(Tag::parse(["p", &account(2).public_key().to_string()]).unwrap())
            .finalize(account(0))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::Reaction, "+")
            .custom_created_at(at(3))
            .tag(Tag::parse(["e", &base_note.id.to_string()]).unwrap())
            .finalize(account(3))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::Metadata, "{}")
            .custom_created_at(at(4))
            .finalize(account(4))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::Custom(9), "hi")
            .custom_created_at(at(5))
            .tag(Tag::parse(["h", &groups[0]]).unwrap())
            .finalize(account(5))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::ZapReceipt, "")
            .custom_created_at(at(6))
            .tag(Tag::parse(["p", &account(6).public_key().to_string()]).unwrap())
            .finalize(account(0))
            .unwrap(),
    );
    events.push(
        EventBuilder::new(Kind::Repost, "")
            .custom_created_at(at(7))
            .finalize(account(7))
            .unwrap(),
    );
    debug_assert_eq!(events.len(), GUARANTEE_EVENTS);

    while events.len() < total {
        let index = events.len();
        let author = account(index);
        let kind = *[
            Kind::TextNote,
            Kind::TextNote,
            Kind::Metadata,
            Kind::Reaction,
            Kind::Repost,
            Kind::ZapReceipt,
            Kind::Custom(9),
        ]
        .get(rng.random_range(0..7))
        .unwrap();
        let mut builder = EventBuilder::new(kind, format!("event {index}"))
            .custom_created_at(at(10 + index as u64));
        if kind == Kind::TextNote && rng.random_bool(0.3) {
            let target_index = rng.random_range(0..events.len());
            builder = builder.tag(Tag::parse(["e", &events[target_index].id.to_string()]).unwrap());
        }
        if kind == Kind::Reaction {
            let target_index = rng.random_range(0..events.len());
            builder = builder.tag(Tag::parse(["e", &events[target_index].id.to_string()]).unwrap());
        }
        if is_notification_kind(kind) && rng.random_bool(0.3) {
            let target = account(rng.random_range(0..pool_size));
            builder = builder.tag(Tag::parse(["p", &target.public_key().to_string()]).unwrap());
        }
        if is_group_kind(kind) && rng.random_bool(0.5) {
            let group = &groups[rng.random_range(0..groups.len())];
            builder = builder.tag(Tag::parse(["h", group]).unwrap());
        }
        events.push(builder.finalize(author).unwrap());
    }
    events.truncate(total);
    events
}

/// The fallback's events, paired with the [`Corpus`] derived from them.
pub fn fallback(seed: u64, count: usize) -> (Vec<Event>, Corpus) {
    let events = fallback_events(seed, count);
    let corpus = Corpus::from_events(&events);
    (events, corpus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_gives_the_same_mixes_and_the_same_relay_assignment() {
        let (events_a, corpus_a) = fallback(42, 500);
        let (events_b, corpus_b) = fallback(42, 500);
        // Schnorr signing draws its own auxiliary randomness (BIP-340), so
        // two signed copies of the same event differ in `sig`; determinism
        // is about everything a filter or a relay assignment can see: the
        // id (hashed from the unsigned fields, so it does not move) and
        // the value shape.
        let shape = |events: &[Event]| -> Vec<(EventId, PublicKey, Kind, Vec<Tag>)> {
            events
                .iter()
                .map(|e| (e.id, e.pubkey, e.kind, e.tags.iter().cloned().collect()))
                .collect()
        };
        assert_eq!(
            shape(&events_a),
            shape(&events_b),
            "fallback_events must be a pure function of (seed, count)"
        );
        assert_eq!(corpus_a.event_ids, corpus_b.event_ids);

        let mut rng_a = Xoshiro256PlusPlus::seed_from_u64(7);
        let mut rng_b = Xoshiro256PlusPlus::seed_from_u64(7);
        for kind in MixKind::ALL {
            let mix_a = corpus_a.build_mix(kind, 5, &mut rng_a);
            let mix_b = corpus_b.build_mix(kind, 5, &mut rng_b);
            let filters_a: Vec<&Filter> = mix_a.iter().map(|w| &w.filter).collect();
            let filters_b: Vec<&Filter> = mix_b.iter().map(|w| &w.filter).collect();
            assert_eq!(
                filters_a,
                filters_b,
                "{} mix differed across identical seeds",
                kind.name()
            );
        }

        let mut relay_rng_a = Xoshiro256PlusPlus::seed_from_u64(9);
        let mut relay_rng_b = Xoshiro256PlusPlus::seed_from_u64(9);
        let assignment_a = corpus_a.relay_assignment(10, &mut relay_rng_a);
        let assignment_b = corpus_b.relay_assignment(10, &mut relay_rng_b);
        assert_eq!(assignment_a, assignment_b);
    }

    #[test]
    fn every_mix_matches_at_least_one_event() {
        let (events, corpus) = fallback(11, 300);
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(3);
        for kind in MixKind::ALL {
            let watch = corpus.build_mix(kind, 1, &mut rng).pop().unwrap();
            let matched = events
                .iter()
                .any(|event| watch.filter.match_event(event, MatchEventOptions::new()));
            assert!(
                matched,
                "{} matched no event: {:?}",
                kind.name(),
                watch.filter
            );
        }
    }

    #[test]
    fn over_100_000_events_the_multi_relay_share_is_25_percent_within_one_point() {
        let events = fallback_events(5, 100_000);
        assert_eq!(events.len(), 100_000);
        let ids: Vec<EventId> = events.iter().map(|event| event.id).collect();
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(99);
        let assignment = assign_relays(ids.iter(), 10, &mut rng);
        assert_eq!(
            assignment.len(),
            ids.len(),
            "every event must be assigned relays"
        );
        let multi = assignment
            .values()
            .filter(|relays| relays.len() >= 2)
            .count();
        let share = multi as f64 / assignment.len() as f64;
        assert!(
            (share - 0.25).abs() <= 0.01,
            "share of events sent by 2-5 relays was {share}, expected 0.25 +/- 0.01"
        );
        for relays in assignment.values() {
            assert!(relays.len() == 1 || (2..=5).contains(&relays.len()));
            let unique: BTreeSet<usize> = relays.iter().copied().collect();
            assert_eq!(unique.len(), relays.len(), "relay indices must not repeat");
        }
    }

    #[test]
    fn fallback_events_with_a_tiny_count_still_emits_the_guarantee_events() {
        let events = fallback_events(1, 1);
        assert_eq!(events.len(), GUARANTEE_EVENTS);
    }
}
