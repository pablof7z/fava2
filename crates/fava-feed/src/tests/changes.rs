//! The feed's list delivered as positional steps: [`FeedChange`] and [`FeedChanges`].

use super::*;

/// A deterministic source of choices.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn change_of(added: &[&Arc<Event>], removed: &[&Arc<Event>]) -> ObservationChange {
    let mut change = ObservationChange::default();
    for event in added {
        change.added_or_updated.push(Arc::clone(event));
    }
    for event in removed {
        change.removed.push(event.id);
    }
    change
}

fn same_list(left: &[Arc<Event>], right: &[Arc<Event>]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// Takes what a listener's queue holds, without waiting.
fn drain(queue: &Queue) -> Vec<FeedChange> {
    std::mem::take(&mut *queue.waiting.lock().unwrap())
}

fn key(id: u64) -> Key {
    Key { source: 0, id }
}

async fn pool(harness: &Harness, size: usize) -> Vec<Arc<Event>> {
    // Few distinct seconds, so ties are common.
    let mut events = Vec::new();
    for index in 0..size {
        let at = 100 + (index as u64 * 7) % 13;
        events.push(Arc::new(harness.alice.note(&format!("n{index}"), at).await));
    }
    events
}

#[tokio::test]
async fn a_step_lists_removals_before_and_insertions_after_with_upgrades_in_place() {
    let harness = Harness::new();
    let events = pool(&harness, 6).await;
    let mut by_slot: Vec<_> = events.iter().collect();
    by_slot.sort_by_key(|event| (Reverse(event.created_at), event.id));
    let (a, b, c, d, e, f) = (
        by_slot[0], by_slot[1], by_slot[2], by_slot[3], by_slot[4], by_slot[5],
    );

    let mut state = State::default();
    state.open(key(1));
    let queue = state.listen();
    assert!(
        drain(&queue).is_empty(),
        "an empty list has no first change"
    );

    assert!(state.apply(key(1), change_of(&[b, d, e], &[])));
    assert_eq!(
        drain(&queue),
        [FeedChange {
            inserted: vec![(0, Arc::clone(b)), (1, Arc::clone(d)), (2, Arc::clone(e))],
            ..FeedChange::default()
        }]
    );

    // Before: b d e. Out goes d (position 1 before). After: a b c e f, so a, c and f join at 0,
    // 2 and 4, and e, upgraded, sits at 3.
    let upgraded = Arc::new(Event::clone(e));
    assert!(state.apply(key(1), change_of(&[a, c, f, &upgraded], &[d])));
    let steps = drain(&queue);
    assert_eq!(
        steps,
        [FeedChange {
            removed: vec![1],
            inserted: vec![(0, Arc::clone(a)), (2, Arc::clone(c)), (4, Arc::clone(f)),],
            updated: vec![(3, Arc::clone(&upgraded))],
        }]
    );
}

#[tokio::test]
async fn an_event_another_observation_holds_does_not_leave_and_a_same_arc_is_no_change() {
    let harness = Harness::new();
    let events = pool(&harness, 2).await;
    let mut state = State::default();
    state.open(key(1));
    state.open(key(2));
    let queue = state.listen();
    assert!(state.apply(key(1), change_of(&[&events[0]], &[])));
    assert!(
        !state.apply(key(2), change_of(&[&events[0]], &[])),
        "held by a second"
    );
    assert!(
        !state.apply(key(1), change_of(&[], &[&events[0]])),
        "still held by the second"
    );
    assert!(state.apply(key(2), change_of(&[], &[&events[0]])));
    let steps = drain(&queue);
    assert_eq!(
        steps.len(),
        2,
        "a step that changed nothing is not delivered"
    );
    assert_eq!(steps[1].removed, [0]);
}

#[tokio::test]
async fn dropping_an_observation_is_one_step_with_all_its_removals() {
    let harness = Harness::new();
    let events = pool(&harness, 5).await;
    let mut state = State::default();
    state.open(key(1));
    state.open(key(2));
    state.apply(
        key(1),
        change_of(&[&events[0], &events[1], &events[2]], &[]),
    );
    state.apply(
        key(2),
        change_of(&[&events[2], &events[3], &events[4]], &[]),
    );
    let mut mirror = state.list();
    let queue = state.listen();
    let first = drain(&queue);
    assert_eq!(first.len(), 1);

    assert!(state.drop_key(key(1)));
    let steps = drain(&queue);
    assert_eq!(steps.len(), 1, "one transition, one change");
    let mut after = Vec::new();
    first[0].apply(&mut after);
    assert!(same_list(&after, &mirror));
    steps[0].apply(&mut mirror);
    assert!(same_list(&mirror, &state.list()));
    assert_eq!(mirror.len(), 3);
}

#[tokio::test]
async fn applying_every_step_to_an_empty_list_gives_the_feeds_list_after_random_transitions() {
    let harness = Harness::new();
    let events = pool(&harness, 40).await;
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for _round in 0..30 {
        let mut state = State::default();
        let mut open = BTreeSet::new();
        let (mut early, mut mirror_early) = (state.listen(), Vec::new());
        let mut late: Option<(Arc<Queue>, Vec<Arc<Event>>)> = None;
        for step in 0..120 {
            if step == 60 {
                // A listener that joins mid-way starts from the whole list.
                late = Some((state.listen(), Vec::new()));
            }
            let id = 1 + dice.roll(4) as u64;
            if dice.roll(12) == 0 {
                state.drop_key(key(id));
                open.remove(&id);
            } else {
                if open.insert(id) {
                    state.open(key(id));
                }
                let mut change = ObservationChange::default();
                let mut touched = BTreeSet::new();
                for _ in 0..dice.roll(6) {
                    let event = &events[dice.roll(events.len())];
                    if !touched.insert(event.id) {
                        continue;
                    }
                    match dice.roll(3) {
                        0 => change.removed.push(event.id),
                        1 => change.added_or_updated.push(Arc::new(Event::clone(event))),
                        _ => change.added_or_updated.push(Arc::clone(event)),
                    }
                }
                state.apply(key(id), change);
            }
            for queue in [
                Some((&mut early, &mut mirror_early)),
                late.as_mut().map(|(q, m)| (q, m)),
            ]
            .into_iter()
            .flatten()
            {
                for change in drain(queue.0) {
                    change.apply(queue.1);
                }
                assert!(same_list(queue.1, &state.list()), "step {step}");
            }
        }
    }
}

/// Applies what the feed delivers until the copy reads like the feed's list.
async fn mirrored(
    changes: &mut FeedChanges,
    mirror: &mut Vec<Arc<Event>>,
    events: &Live<Vec<Arc<Event>>>,
) {
    for _ in 0..400 {
        while let Ok(batch) = tokio::time::timeout(Duration::from_millis(5), changes.next()).await {
            for change in batch {
                change.apply(mirror);
            }
        }
        if same_list(mirror, &events.snapshot()) {
            return;
        }
    }
    panic!("the delivered changes did not reproduce the list");
}

#[tokio::test]
async fn a_listener_starts_from_the_whole_list_and_follows_arrivals_deletions_and_pages() {
    let harness = Harness::new();
    let history = harness.notes(&[10, 20, 30, 40, 50, 60, 70, 80]).await;
    harness.relay("a").store(history.clone());
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 3).await;

    let mut changes = feed.changes();
    let first = tokio::time::timeout(Duration::from_secs(2), changes.next())
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].inserted.len(), 3);
    assert!(first[0].removed.is_empty() && first[0].updated.is_empty());
    let mut mirror = Vec::new();
    first[0].apply(&mut mirror);
    assert!(same_list(&mirror, &events.snapshot()));

    let mut dice = Dice(0xdead_beef_cafe_f00d);
    let mut known: Vec<Event> = history.clone();
    for round in 0..25u64 {
        match dice.roll(3) {
            0 => {
                let arrival = harness.alice.note("arrival", 100 + round).await;
                known.push(arrival.clone());
                harness.relay("a").push(arrival).await;
            }
            1 => {
                let target = known[dice.roll(known.len())].clone();
                let deletion = harness.deletion(&target, 200 + round).await;
                harness.relay("a").push(deletion).await;
            }
            _ => feed.load_older(2),
        }
        mirrored(&mut changes, &mut mirror, &events).await;
    }
    assert!(!mirror.is_empty());
}

#[tokio::test]
async fn two_listeners_each_get_their_own_whole_list_and_a_dropped_one_is_forgotten() {
    let harness = Harness::new();
    harness.relay("a").store(harness.notes(&[10, 20, 30]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes())]);
    let events = feed.events();
    eventually("backfill", || events.snapshot().len() == 3).await;

    let (mut one, mut two) = (feed.changes(), feed.changes());
    let (mut copy_one, mut copy_two) = (Vec::new(), Vec::new());
    mirrored(&mut one, &mut copy_one, &events).await;
    mirrored(&mut two, &mut copy_two, &events).await;
    drop(one);
    let arrival = harness.alice.note("arrival", 40).await;
    harness.relay("a").push(arrival).await;
    mirrored(&mut two, &mut copy_two, &events).await;
    assert_eq!(copy_two.len(), 4);
    let state = feed.inner.shared.state.lock().unwrap();
    assert_eq!(
        state
            .listeners
            .iter()
            .filter(|queue| queue.strong_count() > 0)
            .count(),
        1
    );
}
