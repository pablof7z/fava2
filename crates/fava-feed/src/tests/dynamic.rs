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

type WireRequest = (RelayUrl, String);

fn sent_to(harness: &Harness, name: &str) -> Vec<WireRequest> {
    harness
        .transport
        .reqs()
        .into_iter()
        .filter(|(relay, ..)| relay == &Harness::url(name))
        .map(|(relay, id, _)| (relay, id))
        .collect()
}

/// The last wire action for each relay/id pair. A later REQ reopens the pair, so an older CLOSE
/// cannot establish that the current request ended.
fn wire_requests(harness: &Harness) -> BTreeMap<WireRequest, Option<Vec<FilterSnapshot>>> {
    let mut requests = BTreeMap::new();
    for frame in harness.transport.sent() {
        match frame {
            Sent::Req { relay, id, filters } => {
                requests.insert((relay, id), Some(filters));
            }
            Sent::Close { relay, id } => {
                requests.insert((relay, id), None);
            }
            Sent::Event { .. } | Sent::Auth { .. } => {}
        }
    }
    requests
}

fn all_closed(harness: &Harness, requests: &[WireRequest]) -> bool {
    let current = wire_requests(harness);
    requests
        .iter()
        .all(|request| matches!(current.get(request), Some(None)))
}

#[tokio::test]
async fn closed_feed_refilters_loaded_pages_from_committed_filters_without_relay_work() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    let mut bobs = Vec::new();
    for at in [109, 107, 105, 103, 101] {
        bobs.push(bob.note("bob", at).await);
    }
    harness.relay("a").store(bobs);
    let peer = harness
        .on("a")
        .subscribe(Filter::new().authors(bob.public_key()))
        .groupable(false)
        .start();
    eventually("bob's rows cached independently", || {
        harness
            .on("a")
            .query(Filter::new().authors(bob.public_key()))
            .len()
            == 5
    })
    .await;
    peer.stop();

    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("alice head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    feed.load_older(2);
    eventually("alice page loaded", || {
        times(&events) == [110, 108, 106, 104]
    })
    .await;
    eventually("alice page answered", || row(&feed, "a").pages == 1).await;
    let source = Arc::clone(&feed.inner.sources.snapshot()[0]);
    let (window, lane, facts) = {
        let pages = source.pages.0.lock().unwrap();
        let page = &pages.pages[0];
        (
            (page.until, page.limit),
            page.lane.clone(),
            pages
                .lanes
                .get(&page.lane)
                .map(|answer| (answer.loaded, answer.oldest)),
        )
    };
    let owned = sent_to(&harness, "a");
    feed.close();
    eventually(
        "all source head/page requests closed on their relay",
        || all_closed(&harness, &owned),
    )
    .await;
    eventually("closed head has no requests", || {
        source.heads.lock().unwrap()[0]
            .subscription
            .requests()
            .snapshot()
            .is_empty()
    })
    .await;
    let wire_requests = harness.transport.reqs().len();
    authors.authors(bob.public_key());
    eventually("closed head and page select only bob", || {
        times(&events) == [109, 107, 105, 103]
    })
    .await;
    assert_eq!(harness.transport.reqs().len(), wire_requests);
    {
        let pages = source.pages.0.lock().unwrap();
        assert_eq!(pages.pages.len(), 1);
        assert_eq!((pages.pages[0].until, pages.pages[0].limit), window);
        assert_eq!(pages.pages[0].lane, lane);
        assert_eq!(
            pages
                .lanes
                .get(&lane)
                .map(|answer| (answer.loaded, answer.oldest)),
            facts
        );
    }

    // Both signals still work after demand closure: another live criterion change must also
    // reach the page, not just the first notification queued by close.
    authors.authors(harness.alice.public_key());
    eventually("closed page switches back to alice", || {
        times(&events) == [110, 108, 106, 104]
    })
    .await;
    assert_eq!(harness.transport.reqs().len(), wire_requests);
}

#[tokio::test]
async fn a_new_source_pages_its_distinct_history_after_an_existing_source_is_exhausted() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 100, 90]).await);
    harness
        .relay("b")
        .store(harness.notes(&[130, 115, 105, 95, 85]).await);
    harness
        .relay("discovery")
        .store([selection(&harness, &["a"], 100).await]);
    let feed = dynamic_feed(&harness);
    let events = feed.events();
    let relays = feed.relays();
    let boundary = feed.boundary();
    eventually("a head", || times(&events) == [110]).await;
    head_answered(&feed).await;
    feed.load_older(10);
    eventually("a's history loaded", || times(&events) == [110, 100, 90]).await;
    head_answered(&feed).await;
    feed.load_older(10);
    eventually("a exhausted", || {
        row(&feed, "a").status == RelayStatus::Ended
    })
    .await;
    let original = Arc::clone(&feed.inner.sources.snapshot()[0]);
    let original_pages = original.pages.keys();
    let original_row = row(&feed, "a");
    let a_requests = sent_to(&harness, "a");
    assert!(boundary.snapshot().is_none());

    harness
        .relay("discovery")
        .push(selection(&harness, &["a", "b"], 101).await)
        .await;
    eventually("b head joins through existing views", || {
        times(&events) == [130, 110, 100, 90]
            && relays.snapshot().len() == 2
            && *boundary.snapshot() == Some(Timestamp::from_secs(130))
    })
    .await;
    for next in [115, 105, 95, 85] {
        feed.load_older(1);
        eventually("new source's next distinct page", || {
            times(&events).contains(&next)
                && *boundary.snapshot() == Some(Timestamp::from_secs(next))
        })
        .await;
    }
    assert_eq!(times(&events), [130, 115, 110, 105, 100, 95, 90, 85]);
    assert!(Arc::ptr_eq(&original, &feed.inner.sources.snapshot()[0]));
    assert_eq!(original.pages.keys(), original_pages);
    assert_eq!(row(&feed, "a"), original_row);
    assert_eq!(sent_to(&harness, "a"), a_requests);
    let asked: Vec<_> = harness
        .transport
        .page_requests()
        .into_iter()
        .filter(|(relay, ..)| relay == &Harness::url("b"))
        .map(|(_, _, filters)| filters[0].until.unwrap().as_secs())
        .collect();
    assert_eq!(asked, [130, 115, 105, 95]);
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
    eventually("all a demands close", || all_closed(&harness, &a_requests)).await;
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

    let b_requests = sent_to(&harness, "b");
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
    eventually("last child requests closed on b", || {
        all_closed(&harness, &b_requests)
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
    let owned: Vec<_> = harness
        .transport
        .reqs()
        .into_iter()
        .map(|(relay, id, _)| (relay, id))
        .collect();
    feed.close();
    eventually(
        "discovery and initial child closed on their own relays",
        || all_closed(&harness, &owned),
    )
    .await;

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
    let owned: Vec<_> = sent_to(&harness, "discovery")
        .into_iter()
        .chain(sent_to(&harness, "a"))
        .collect();
    feed.close();
    eventually("feed requests closed", || all_closed(&harness, &owned)).await;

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
    let owned: Vec<_> = harness
        .transport
        .reqs()
        .into_iter()
        .map(|(relay, id, _)| (relay, id))
        .collect();
    feed.stop();
    eventually(
        "stopped discovery and child requests closed per relay",
        || all_closed(&harness, &owned),
    )
    .await;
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
    eventually("prior stopped and peer requests all closed", || {
        wire_requests(&harness).values().all(Option::is_none)
    })
    .await;

    harness.relay("b").store(notes.clone());
    let live_feed = dynamic_feed(&harness);
    let last = live_feed.events();
    eventually("fresh graph has an open discovery request", || {
        wire_requests(&harness)
            .iter()
            .any(|((relay, _), filters)| relay == &Harness::url("discovery") && filters.is_some())
    })
    .await;
    eventually("b now requested by a fresh graph", || {
        !sent_to(&harness, "b").is_empty()
    })
    .await;
    head_answered(&live_feed).await;
    harness.transport.silent(true);
    live_feed.load_older(1);
    eventually("fresh graph has an in-flight page on b", || {
        wire_requests(&harness).iter().any(|((relay, _), filters)| {
            relay == &Harness::url("b")
                && filters
                    .as_ref()
                    .is_some_and(|filters| filters.iter().any(|filter| filter.until.is_some()))
        })
    })
    .await;
    let open = wire_requests(&harness);
    assert!(
        open.iter().any(|((relay, _), filters)| {
            relay == &Harness::url("discovery") && filters.is_some()
        }),
        "discovery remains open while its head and page are held: {open:#?}"
    );
    assert!(open.iter().any(|((relay, _), filters)| {
        relay == &Harness::url("b")
            && filters.as_ref().is_some_and(|filters| {
                !filters.is_empty() && filters.iter().all(|filter| filter.until.is_none())
            })
    }));
    let requests: Vec<_> = open
        .into_iter()
        .filter_map(|(request, filters)| filters.map(|_| request))
        .collect();
    drop(live_feed);
    let held = wire_requests(&harness);
    assert!(
        requests
            .iter()
            .all(|request| { matches!(held.get(request), Some(Some(_))) })
    );
    drop(last);
    eventually("last view releases every request", || {
        all_closed(&harness, &requests)
    })
    .await;
}
