use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use e2e_support::MemoryPublicationStore;
use fava_accounts::Accounts;
use fava_event_model::{Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{Publications, PublishOptions};
use fava_relay::Relay;
use fava_relay::channel_transport::ChannelTransport;
use fava_relay_pools::RelayPool;
use fava_routing::Routing;
use fava_subscriptions::Subscriptions;
use nostr::prelude::*;

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn percentile(samples: &mut [Duration], p: f64) -> Duration {
    samples.sort_unstable();
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

#[tokio::test(flavor = "current_thread")]
#[ignore]
async fn sync_bench() {
    let path = std::env::temp_dir().join(format!(
        "fava-sync-bench-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let events =
        Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap());
    let keys = Keys::generate();
    for base in (0..10_000).step_by(100) {
        let deliveries: Vec<_> = (base..base + 100)
            .map(|index| {
                EventBuilder::new(Kind::TextNote, format!("seed {index}"))
                    .custom_created_at(Timestamp::from_secs(index as u64 + 1))
                    .finalize(&keys)
                    .unwrap()
            })
            .collect();
        assert!(
            events
                .accept(deliveries, Source::Local)
                .into_iter()
                .all(|result| result.is_ok())
        );
    }
    let (transport, _control) = ChannelTransport::new();
    let relay_events = events.clone();
    let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        Accounts::new(),
        events.clone(),
        pool,
        Routing::new(),
        fava_publications::default_done_when,
    )
    .unwrap();
    let local = EventBuilder::new(Kind::Metadata, "retained")
        .custom_created_at(Timestamp::from_secs(20_000))
        .finalize(&Keys::generate())
        .unwrap();
    let malformed = Event::new(
        local.id,
        local.pubkey,
        local.created_at,
        local.kind,
        local.tags.clone(),
        local.content.clone(),
        Signature::from_byte_array([1; 64]),
    );
    let _retained = publications
        .publish(malformed, PublishOptions::default())
        .unwrap();
    let subscription = Subscriptions::new(events.clone(), publications)
        .subscribe(
            Filter::new().kind(Kind::TextNote),
            fava_subscriptions::SubscribeOptions::default(),
        )
        .unwrap();
    assert_eq!(subscription.live().snapshot().events.len(), 10_000);

    let mut updates = Vec::with_capacity(1_000);
    let mut reads = Vec::with_capacity(1_000);
    for index in 10_000..11_000 {
        let event = EventBuilder::new(Kind::TextNote, format!("measured {index}"))
            .custom_created_at(Timestamp::from_secs(index as u64 + 1))
            .finalize(&keys)
            .unwrap();
        assert!(
            events
                .accept([event], Source::Local)
                .into_iter()
                .next()
                .unwrap()
                .is_ok()
        );
        let live = subscription.live();
        let started = Instant::now();
        let results = live.snapshot();
        updates.push(started.elapsed());
        let started = Instant::now();
        let again = live.snapshot();
        reads.push(started.elapsed());
        assert!(Arc::ptr_eq(&results, &again));
    }
    let update_p99 = percentile(&mut updates, 0.99);
    let read_p99 = percentile(&mut reads, 0.99);
    println!(
        "subscription R=10000: one-event update p99={update_p99:?}, results read p99={read_p99:?}"
    );
    assert!(
        update_p99 <= Duration::from_micros(50),
        "subscription update p99 {update_p99:?} exceeds 50 us"
    );
    assert!(
        read_p99 <= Duration::from_micros(1),
        "results read p99 {read_p99:?} exceeds 1 us"
    );
}
