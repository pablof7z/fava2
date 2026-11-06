//! The boundary: which relays `load_older` asks, and where the pages land.

use super::*;

/// Five relays, `limit: 10` each. Relay 1 holds 10 notes within the last five minutes and ten
/// more twelve hours back; relays 2 to 5 each hold ten notes ending ten hours back and ten more
/// near eleven hours.
#[tokio::test]
async fn five_relays_are_paged_one_boundary_at_a_time_and_the_list_stays_sorted() {
    const NOW: u64 = 2_000_000;
    const HOUR: u64 = 3600;
    let harness = Harness::new();
    let mut r1: Vec<u64> = (0..10).map(|i| NOW - 100 - 20 * i).collect();
    r1.extend((0..10).map(|i| NOW - 12 * HOUR - 60 * i));
    harness.relay("r1").store(harness.notes(&r1).await);
    for k in 2..=5u64 {
        let mut stamps: Vec<u64> = (0..10)
            .map(|j| NOW - 10 * HOUR + 10 * k + 100 * j)
            .collect();
        stamps.extend((0..10).map(|j| NOW - 11 * HOUR + 10 * k + 100 * j));
        harness
            .relay(&format!("r{k}"))
            .store(harness.notes(&stamps).await);
    }
    let filter = harness.alice_notes().limit(10);
    let feed = Feed::new((1..=5).map(|k| harness.on(&format!("r{k}")).subscribe(filter.clone())));
    let events = feed.events();
    let boundary = feed.boundary();
    eventually("fifty events", || events.snapshot().len() == 50).await;
    head_answered(&feed).await;
    let sorted = || times(&events).windows(2).all(|pair| pair[0] >= pair[1]);
    assert!(sorted());
    eventually("the boundary", || {
        *boundary.snapshot() == Some(Timestamp::from_secs(NOW - 100 - 20 * 9))
    })
    .await;

    // Relay 1's oldest event is the newest of the five: only it is asked.
    let mut asked = Vec::new();
    let mut before = *boundary.snapshot();
    let mut last_rows = Vec::new();
    for round in 0..5 {
        feed.load_older(10);
        eventually("page events in", || {
            events.snapshot().len() == 50 + 10 * (round + 1)
        })
        .await;
        eventually("the boundary moved", || *boundary.snapshot() != before).await;
        assert!(
            *boundary.snapshot() < before,
            "round {round}: the boundary only moves older"
        );
        before = *boundary.snapshot();
        let pages = harness.transport.page_requests();
        assert_eq!(pages.len(), round + 1, "one relay asked per call");
        asked.push(pages[round].0.clone());
        assert!(sorted(), "round {round}");
        last_rows.push(times(&events).last().copied().unwrap());
    }
    assert_eq!(
        asked,
        [
            Harness::url("r1"),
            Harness::url("r5"),
            Harness::url("r4"),
            Harness::url("r3"),
            Harness::url("r2")
        ],
        "the relay whose oldest event is the newest goes first"
    );
    // Relay 1's page reached twelve hours back, below everything the others sent: it holds the
    // last row while the others page, which is why an app pages on the boundary.
    assert_eq!(last_rows[0], NOW - 12 * HOUR - 540);
    assert_eq!(last_rows[1], last_rows[0]);
}

/// A view reports each row that appears; Rust compares it with the boundary.
#[tokio::test]
async fn row_appeared_pages_only_for_a_row_at_or_older_than_the_boundary() {
    let harness = Harness::new();
    let (feed, events) = two_relays_with_history(&harness).await;
    assert_eq!(*feed.boundary().snapshot(), Some(Timestamp::from_secs(106)));

    feed.row_appeared(Timestamp::from_secs(110), 2);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        harness.transport.page_requests().is_empty(),
        "a row newer than the boundary asks nothing"
    );

    feed.row_appeared(Timestamp::from_secs(106), 2);
    eventually("relay A's page", || events.snapshot().len() == 8).await;
    assert_eq!(harness.transport.page_requests().len(), 1);
}

/// The list fits the screen before any relay can page: the rows appeared with no boundary, and
/// no row appears again.
#[tokio::test]
async fn row_appeared_before_any_relay_can_page_pages_when_one_can() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104, 102]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    assert_eq!(*feed.boundary().snapshot(), None);

    feed.row_appeared(Timestamp::from_secs(106), 2);

    let events = feed.events();
    eventually("the page the early row asked for", || {
        events.snapshot().len() == 5
    })
    .await;
    assert_eq!(harness.transport.page_requests().len(), 1);
}
