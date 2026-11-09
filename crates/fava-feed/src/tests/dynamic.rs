//! Native source descriptions changing after a feed's views were obtained.

use super::*;
use fava::LiveQuery;

fn selections(harness: &Harness) -> LiveQuery<RelayUrl> {
    harness
        .on("discovery")
        .subscribe(
            Filter::new()
                .authors(harness.alice.public_key())
                .kinds(30000)
                .identifier("sources"),
        )
        .flat_map(|event| {
            event
                .tags
                .iter()
                .filter_map(|tag| match tag.as_slice() {
                    [name, relay, ..] if name == "r" => RelayUrl::parse(relay).ok(),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
}

async fn selection(harness: &Harness, relays: &[&str], at: u64) -> Event {
    let mut event = EventBuilder::new()
        .kind(30000)
        .created_at(Timestamp::from_secs(at))
        .tag(Tag::parse(["d", "sources"]).unwrap());
    for name in relays {
        event = event.tag(Tag::parse(["r".to_owned(), Harness::url(name).to_string()]).unwrap());
    }
    harness
        .alice
        .sign(event.finalize(harness.alice.public_key()).unwrap())
        .await
}

fn dynamic_feed(harness: &Harness) -> Feed {
    let keys = selections(harness);
    // A child also captures a projection of its upstream query. Its host scope must not move
    // the discovery query from discovery.example to that host.
    let alice = harness.alice.public_key();
    let authors = keys.clone().flat_map(move |_| [alice]);
    let fava = harness.fava.clone();
    Feed::new(keys.subscriptions(move |relay| {
        fava.subscribe(Filter::new().authors(authors.clone()).kinds(1).limit(1))
            .only_on_relays([relay.clone()])
    }))
}

fn sent_to(harness: &Harness, name: &str) -> Vec<String> {
    harness
        .transport
        .reqs()
        .into_iter()
        .filter(|(relay, ..)| relay == &Harness::url(name))
        .map(|(_, id, _)| id)
        .collect()
}

#[tokio::test]
async fn cold_source_graph_updates_old_views_preserves_pages_and_releases_only_removed_holders() {
    let harness = Harness::new();
    let notes = harness.notes(&[10, 20, 30, 40]).await;
    harness.relay("a").store(notes.clone());
    harness.relay("b").store([notes[3].clone()]);

    let feed = dynamic_feed(&harness);
    let events = feed.events();
    let relays = feed.relays();
    let boundary = feed.boundary();
    let mut changes = feed.changes();
    assert!(events.snapshot().is_empty());
    assert!(relays.snapshot().is_empty());
    assert!(boundary.snapshot().is_none());
    eventually("discovery requested", || {
        !sent_to(&harness, "discovery").is_empty()
    })
    .await;

    harness
        .relay("discovery")
        .push(selection(&harness, &["a"], 100).await)
        .await;
    eventually("source a and its relay view", || {
        ids(&events) == [notes[3].id] && relays.snapshot().len() == 1
    })
    .await;
    eventually("source a boundary", || {
        *boundary.snapshot() == Some(Timestamp::from_secs(40))
    })
    .await;
    let mut displayed = Vec::new();
    for change in changes.next().await {
        change.apply(&mut displayed);
    }
    assert_eq!(displayed[0].id, notes[3].id);

    feed.load_older(1);
    eventually("one loaded page", || {
        ids(&events) == [notes[3].id, notes[2].id]
    })
    .await;
    let original = Arc::clone(&feed.inner.sources.snapshot()[0]);
    let a_requests = sent_to(&harness, "a");
    let pages = original.pages.keys();
    assert!(!pages.is_empty());

    harness
        .relay("discovery")
        .push(selection(&harness, &["a", "b"], 101).await)
        .await;
    eventually("new source b in old relay view", || {
        relays.snapshot().len() == 2
    })
    .await;
    eventually("both sources hold the overlapping event", || {
        feed.inner
            .shared
            .state
            .lock()
            .unwrap()
            .entries
            .get(&notes[3].id)
            .is_some_and(|entry| {
                entry
                    .holders
                    .iter()
                    .map(|key| key.source)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == 2
            })
    })
    .await;
    assert_eq!(ids(&events), [notes[3].id, notes[2].id]);
    assert!(Arc::ptr_eq(&original, &feed.inner.sources.snapshot()[0]));
    assert_eq!(
        original.pages.keys(),
        pages,
        "unchanged source keeps its pages"
    );
    assert_eq!(sent_to(&harness, "a"), a_requests, "no restart of source a");
    assert!(
        harness.transport.reqs().iter().all(|(relay, _, filters)| {
            relay == &Harness::url("discovery")
                || filters
                    .iter()
                    .all(|filter| filter.kinds == Some(BTreeSet::from([1])))
        }),
        "captured discovery never leaks into a content host"
    );

    harness
        .relay("discovery")
        .push(selection(&harness, &["b"], 102).await)
        .await;
    eventually("a leaves but b keeps the shared event", || {
        ids(&events) == [notes[3].id]
            && relays.snapshot().len() == 1
            && relays.snapshot()[0].relay == Harness::url("b")
    })
    .await;
    eventually("all a demands close", || {
        a_requests.iter().all(|id| harness.transport.closed(id))
    })
    .await;
    assert_eq!(
        harness
            .on("a")
            .query(Filter::new().ids(notes[2].id))
            .iter()
            .map(|event| event.id)
            .collect::<Vec<_>>(),
        [notes[2].id],
        "source removal leaves the cache untouched"
    );

    harness
        .relay("discovery")
        .push(selection(&harness, &[], 103).await)
        .await;
    eventually("empty again through the same views", || {
        events.snapshot().is_empty()
            && relays.snapshot().is_empty()
            && boundary.snapshot().is_none()
    })
    .await;
    for change in changes.next().await {
        change.apply(&mut displayed);
    }
    assert!(
        displayed.is_empty(),
        "positional changes include source removal"
    );

    harness.relay("c").store([notes[0].clone()]);
    harness
        .relay("discovery")
        .push(selection(&harness, &["c"], 104).await)
        .await;
    eventually("discovery survives removing its last child", || {
        ids(&events) == [notes[0].id]
            && relays.snapshot().len() == 1
            && relays.snapshot()[0].relay == Harness::url("c")
    })
    .await;
}

#[tokio::test]
async fn a_future_closed_source_cannot_reopen_an_explicitly_enabled_nested_query() {
    let harness = Harness::new();
    harness
        .relay("discovery")
        .store([selection(&harness, &["a"], 100).await]);
    harness.relay("a").store(harness.notes(&[20]).await);
    let nested = harness
        .on("nested")
        .subscribe(Filter::new().kinds(0))
        .use_relays(true)
        .flat_map(|event| [event.pubkey]);
    let fava = harness.fava.clone();
    let alice = harness.alice.public_key();
    let b = Harness::url("b");
    let feed = Feed::new(selections(&harness).subscriptions(move |relay| {
        let filter = if relay == &b {
            Filter::new().authors((alice, nested.clone())).kinds(1)
        } else {
            Filter::new().authors(alice).kinds(1)
        };
        fava.subscribe(filter).only_on_relays([relay.clone()])
    }));
    eventually("initial source", || !feed.events().snapshot().is_empty()).await;
    assert!(sent_to(&harness, "nested").is_empty());
    feed.close();

    let next = selection(&harness, &["a", "b"], 101).await;
    let peer = harness
        .on("discovery")
        .subscribe(Filter::new().ids(next.id))
        .groupable(false)
        .start();
    harness.relay("discovery").push(next).await;
    eventually(
        "closed child containing explicit nested relay work started",
        || feed.inner.sources.snapshot().len() == 2,
    )
    .await;
    assert!(sent_to(&harness, "b").is_empty());
    assert!(sent_to(&harness, "nested").is_empty());
    peer.stop();
}

#[tokio::test]
async fn closing_feed_keeps_cache_observers_but_later_sources_and_pages_send_no_requests() {
    let harness = Harness::new();
    let notes = harness.notes(&[20, 30]).await;
    harness.relay("a").store([notes[0].clone()]);
    harness.relay("b").store([notes[1].clone()]);
    harness
        .relay("discovery")
        .store([selection(&harness, &["a"], 100).await]);
    let feed = dynamic_feed(&harness);
    let events = feed.events();
    eventually("a selected", || ids(&events) == [notes[0].id]).await;
    let discovery = sent_to(&harness, "discovery");
    let a = sent_to(&harness, "a");
    feed.close();
    eventually("feed requests closed", || {
        discovery
            .iter()
            .chain(&a)
            .all(|id| harness.transport.closed(id))
    })
    .await;

    // Other readers can still put events in the shared cache after the feed closes.
    let b_reader = harness
        .on("b")
        .subscribe(harness.alice_notes())
        .groupable(false)
        .start();
    eventually("b cached by peer", || {
        !harness.on("b").query(harness.alice_notes()).is_empty()
    })
    .await;
    let next = selection(&harness, &["a", "b"], 101).await;
    let key_reader = harness
        .on("discovery")
        .subscribe(Filter::new().ids(next.id))
        .groupable(false)
        .start();
    eventually("peer key request opened", || {
        harness.transport.reqs().iter().any(|(relay, _, filters)| {
            relay == &Harness::url("discovery")
                && filters.iter().any(|filter| {
                    filter
                        .ids
                        .as_ref()
                        .is_some_and(|ids| ids.contains(&next.id))
                })
        })
    })
    .await;
    let before = harness.transport.reqs().len();
    harness.relay("discovery").push(next).await;
    eventually("new key creates only a cache reader", || {
        feed.inner.sources.snapshot().len() == 2 && ids(&events) == [notes[1].id, notes[0].id]
    })
    .await;
    feed.load_older(10);
    feed.row_appeared(Timestamp::from_secs(0), 10);
    assert_eq!(harness.transport.reqs().len(), before);
    assert!(feed.relays().snapshot().is_empty());
    b_reader.stop();
    key_reader.stop();
}

#[tokio::test]
async fn stopping_freezes_and_last_derived_view_releases_discovery_and_children() {
    let harness = Harness::new();
    let notes = harness.notes(&[20, 30]).await;
    harness.relay("a").store([notes[0].clone()]);
    harness
        .relay("discovery")
        .store([selection(&harness, &["a"], 100).await]);
    let feed = dynamic_feed(&harness);
    let events = feed.events();
    eventually("initial a", || ids(&events) == [notes[0].id]).await;
    feed.stop();
    let next = selection(&harness, &["b"], 101).await;
    let next_id = next.id;
    let peer = harness
        .on("discovery")
        .subscribe(Filter::new().ids(next_id))
        .groupable(false)
        .start();
    harness.relay("discovery").push(next).await;
    eventually("new selection processed by peer", || {
        !harness
            .on("discovery")
            .query(Filter::new().ids(next_id))
            .is_empty()
    })
    .await;
    feed.load_older(10);
    assert!(sent_to(&harness, "b").is_empty());
    assert_eq!(ids(&events), [notes[0].id]);
    peer.stop();

    let live_feed = dynamic_feed(&harness);
    let last = live_feed.events();
    eventually("b now requested by a fresh graph", || {
        !sent_to(&harness, "b").is_empty()
    })
    .await;
    let requests: Vec<_> = harness
        .transport
        .reqs()
        .into_iter()
        .map(|(_, id, _)| id)
        .collect();
    drop(live_feed);
    assert!(requests.iter().any(|id| !harness.transport.closed(id)));
    drop(last);
    eventually("last view releases every request", || {
        requests.iter().all(|id| harness.transport.closed(id))
    })
    .await;
}
