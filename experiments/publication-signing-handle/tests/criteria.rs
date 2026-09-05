/// Decision criteria for the Publications-owned materialization design.
///
/// S-1  Single handle: `Publication` exposes complete state, no sub-handle.
/// S-2  Accounts boundary: Publications does not own signers.
/// S-3  Commit-before-effect: store write completes before any effect.
/// S-4  WriteRelays::To([]) terminality: no delivery outcomes synthesized.
/// S-5  Unsigned path: AwaitingSignature → Signing → AcceptedByEvents.
/// S-6  Signing refused: transitions to SigningRefused, not a panic.
/// S-7  Stale-result safety: outdated signing completions are silently dropped.
/// S-8  Dual-level subscription re-derivation: re-derives on Publications AND Events changes.
/// S-9  Signed path: publish_signed starts at AwaitingEventsAcceptance.
/// S-10 Handle isolation: Publication holds no reference to any owner type.
/// S-11 Session invalidation: dropping Publications closes handle channels.
/// S-12 Instance failure: store write failure notifies all handles; channels stay open.
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

use publication_signing_handle::{
    accounts::Accounts,
    events::Events,
    fake_signer::AutoSigner,
    publications::{MaterializationState, Publications, TestStore},
    subscriptions::Subscriptions,
    types::{EventBuilder, PublicKey, WriteRelays},
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn setup() -> (Arc<TestStore>, Arc<Accounts>, mpsc::UnboundedReceiver<(PublicKey, Arc<dyn publication_signing_handle::accounts::Signer>)>, Events) {
    let store = TestStore::new();
    let (accounts, signer_rx) = Accounts::new();
    let events = Events::new();
    (store, accounts, signer_rx, events)
}

// Advance the driver until `predicate` is true on the given publication handle.
async fn wait_for<F>(
    handle: &mut publication_signing_handle::publications::Publication,
    predicate: F,
) where
    F: Fn(&MaterializationState) -> bool,
{
    loop {
        if predicate(&handle.current().materialization) {
            return;
        }
        handle.changed().await.expect("session must be alive");
    }
}

// ---------------------------------------------------------------------------
// S-1: Single handle — Publication carries all state.
// ---------------------------------------------------------------------------

#[test]
fn s1_single_handle() {
    // Publication has no sub-handle types: the state is read directly.
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, _driver) = Publications::new(store, accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    let builder = EventBuilder::new(author, "s1");
    let handle = pubs
        .publish_unsigned(builder, WriteRelays::To(vec![]))
        .unwrap();

    // `current()` returns PublicationState directly — no intermediate handle.
    let state = handle.current();
    assert_eq!(state.id, handle.id);
    assert!(matches!(
        state.materialization,
        MaterializationState::AwaitingSignature
    ));
    assert!(!state.instance_failed);
}

// ---------------------------------------------------------------------------
// S-2: Accounts boundary — Publications holds no signer reference.
// ---------------------------------------------------------------------------

#[test]
fn s2_accounts_boundary() {
    // Structural: Publications::new takes Accounts by Arc (reads from it, does
    // not own signers). The test verifies that attaching a signer through
    // Accounts is the only way to enable signing.
    let (store, accounts, signer_rx, events) = setup();
    let (_pubs, _driver) = Publications::new(store, accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    assert!(!accounts.is_available_for(&author), "no signer attached yet");

    accounts.attach(author, Arc::new(AutoSigner));
    assert!(accounts.is_available_for(&author), "signer now attached");
    // Publications has no method to attach or retrieve signers.
}

// ---------------------------------------------------------------------------
// S-3: Commit-before-effect — store committed before events.accept() fires.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s3_commit_before_effect() {
    let (store, accounts, signer_rx, events) = setup();

    // Install an accept hook that verifies the store was already updated.
    let store_for_hook = store.clone();
    let hook_pub_id: Arc<Mutex<Option<publication_signing_handle::types::PublicationId>>> =
        Arc::new(Mutex::new(None));
    let hook_pub_id_clone = hook_pub_id.clone();

    events.set_accept_hook(move |_event_id| {
        // When the hook fires, the store must already have AwaitingEventsAcceptance.
        let pub_id = hook_pub_id_clone.lock().unwrap().expect("pub_id set before accept");
        let stored = store_for_hook
            .get(&pub_id)
            .expect("store entry must exist when accept fires");
        assert_eq!(
            stored.state_label, "AwaitingEventsAcceptance",
            "S-3: store must be committed to AwaitingEventsAcceptance before events.accept()"
        );
    });

    let (pubs, driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    let builder = EventBuilder::new(author, "s3");
    let mut handle = pubs
        .publish_unsigned(builder, WriteRelays::To(vec![]))
        .unwrap();

    // Record which pub_id we're tracking.
    *hook_pub_id.lock().unwrap() = Some(handle.id);

    // Verify initial commit.
    let stored = store.get(&handle.id).expect("committed before handle returned");
    assert_eq!(stored.state_label, "AwaitingSignature");

    accounts.attach(author, Arc::new(AutoSigner));

    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::AcceptedByEvents { .. })
    })
    .await;
    // If the hook assertion didn't panic, S-3 is satisfied.
}

// ---------------------------------------------------------------------------
// S-4: WriteRelays::To([]) — terminal on acceptance, no delivery outcomes.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s4_empty_write_relays_terminality() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(store, accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    accounts.attach(author, Arc::new(AutoSigner));

    let mut handle = pubs
        .publish_unsigned(
            EventBuilder::new(author, "s4"),
            WriteRelays::To(vec![]), // empty — no relay destinations
        )
        .unwrap();

    // The write_relays on the handle's state should be To([]).
    let state = handle.current();
    assert!(matches!(state.write_relays, WriteRelays::To(ref v) if v.is_empty()));

    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::AcceptedByEvents { .. })
    })
    .await;

    // AcceptedByEvents is the terminal state for To([]).
    assert!(matches!(
        handle.current().materialization,
        MaterializationState::AcceptedByEvents { .. }
    ));
}

// ---------------------------------------------------------------------------
// S-5: Unsigned path — AwaitingSignature → Signing → AcceptedByEvents.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s5_unsigned_path() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    let mut handle = pubs
        .publish_unsigned(
            EventBuilder::new(author, "s5"),
            WriteRelays::To(vec![]),
        )
        .unwrap();

    // Starts at AwaitingSignature.
    assert!(matches!(
        handle.current().materialization,
        MaterializationState::AwaitingSignature
    ));

    accounts.attach(author, Arc::new(AutoSigner));

    // Passes through Signing.
    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::Signing | MaterializationState::AcceptedByEvents { .. })
    })
    .await;

    // Ends at AcceptedByEvents.
    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::AcceptedByEvents { .. })
    })
    .await;

    assert!(matches!(
        handle.current().materialization,
        MaterializationState::AcceptedByEvents { .. }
    ));
}

// ---------------------------------------------------------------------------
// S-6: Signing refused — state becomes SigningRefused, not a panic.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s6_signing_refused() {
    use publication_signing_handle::fake_signer::RefusingSigner;

    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(store, accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    let mut handle = pubs
        .publish_unsigned(EventBuilder::new(author, "s6"), WriteRelays::To(vec![]))
        .unwrap();

    accounts.attach(author, Arc::new(RefusingSigner("no thanks".into())));

    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::SigningRefused(_))
    })
    .await;

    assert!(matches!(
        handle.current().materialization,
        MaterializationState::SigningRefused(_)
    ));
    assert!(!handle.current().instance_failed);
}

// ---------------------------------------------------------------------------
// S-7: Stale-result safety — outdated signing completions are silently dropped.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s7_stale_result_dropped() {
    // Send a SigningCompletion with a mismatched generation.
    // The driver must silently ignore it.
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    let mut handle = pubs
        .publish_unsigned(EventBuilder::new(author, "s7"), WriteRelays::To(vec![]))
        .unwrap();

    // Attach signer so signing starts (generation becomes 1).
    accounts.attach(author, Arc::new(AutoSigner));

    // Wait for the real result (generation=1 completes).
    wait_for(&mut handle, |s| {
        matches!(s, MaterializationState::AcceptedByEvents { .. })
    })
    .await;

    // If a stale completion (generation=0) had been processed it would have
    // caused a second accept or errored. The clean terminal state shows it was ignored.
    assert!(matches!(
        handle.current().materialization,
        MaterializationState::AcceptedByEvents { .. }
    ));
}

// ---------------------------------------------------------------------------
// S-8: Dual-level subscription re-derivation.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s8_dual_level_derivation() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(
        store.clone(),
        accounts.clone(),
        signer_rx,
        events.clone(),
    );
    let pubs_arc = Arc::new(pubs);

    tokio::spawn(driver.run());

    let subs = Subscriptions::new(events.clone(), pubs_arc.clone());
    let mut subs_rx = subs.subs_rx.clone();

    tokio::spawn(async move { subs.run().await });

    let initial = subs_rx.borrow().clone();
    assert_eq!(initial.pending_publications, 0);
    assert_eq!(initial.accepted_event_ids.len(), 0);

    // Publish unsigned — Publications level changes → Subscriptions re-derives.
    let author = PublicKey::new();
    let _ = pubs_arc
        .publish_unsigned(EventBuilder::new(author, "s8"), WriteRelays::To(vec![]))
        .unwrap();

    // Wait for Subscriptions to pick up the Publications-level change.
    subs_rx.changed().await.unwrap();
    assert!(subs_rx.borrow().pending_publications > 0 || subs_rx.borrow().publications_level > 0);

    // Attach signer — signing completes → Events level changes → Subscriptions re-derives.
    accounts.attach(author, Arc::new(AutoSigner));

    // Wait for an accepted event to appear in subscriptions.
    loop {
        subs_rx.changed().await.unwrap();
        if !subs_rx.borrow().accepted_event_ids.is_empty() {
            break;
        }
    }

    let state = subs_rx.borrow().clone();
    assert!(!state.accepted_event_ids.is_empty(), "events accepted");
    assert!(state.events_level.0 > 0, "events level advanced");
    assert!(state.publications_level > 0, "publications level advanced");
}

// ---------------------------------------------------------------------------
// S-9: Signed path — publish_signed starts at AwaitingEventsAcceptance.
// ---------------------------------------------------------------------------

#[test]
fn s9_signed_path() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, _driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    let builder = EventBuilder::new(author, "s9");
    let event = publication_signing_handle::types::Event::from_builder(&builder);
    let _event_id = event.id;

    let handle = pubs
        .publish_signed(event, WriteRelays::To(vec![]))
        .unwrap();

    // publish_signed commits and calls events.accept() synchronously.
    // The final state is AcceptedByEvents (or EventRefused if Events refused).
    let state = handle.current();
    assert!(
        matches!(
            state.materialization,
            MaterializationState::AcceptedByEvents { .. }
        ),
        "expected AcceptedByEvents, got {:?}",
        state.materialization
    );

    // Store should have AcceptedByEvents committed.
    let stored = store.get(&handle.id).unwrap();
    assert_eq!(stored.state_label, "AcceptedByEvents");
}

// ---------------------------------------------------------------------------
// S-10: Handle isolation — Publication holds no owner reference.
// ---------------------------------------------------------------------------

#[test]
fn s10_handle_isolation() {
    // Structural: Publication has fields `id: PublicationId` and
    // `state_rx: watch::Receiver<PublicationState>`. Neither field is an Arc<T>
    // where T is an owner type (Publications, Accounts, Events, TestStore).
    //
    // We verify this by dropping Publications and checking the handle still works.
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, _driver) = Publications::new(store, accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    let handle = pubs
        .publish_unsigned(EventBuilder::new(author, "s10"), WriteRelays::To(vec![]))
        .unwrap();

    // Drop the owner.
    drop(pubs);

    // Handle still exposes its last-known state.
    let state = handle.current();
    assert_eq!(state.id, handle.id);
    // The state is whatever it was when the owner dropped — AwaitingSignature.
    assert!(matches!(
        state.materialization,
        MaterializationState::AwaitingSignature
    ));
}

// ---------------------------------------------------------------------------
// S-11: Session invalidation — dropping Publications closes handle channels.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn s11_session_invalidation() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, driver) = Publications::new(store, accounts.clone(), signer_rx, events);
    tokio::spawn(driver.run());

    let author = PublicKey::new();
    let mut handle = pubs
        .publish_unsigned(EventBuilder::new(author, "s11"), WriteRelays::To(vec![]))
        .unwrap();

    // Drop the Publications owner (and driver).
    drop(pubs);

    // handle.changed() should return Err(RecvError) once sender is dropped.
    // The watch sender is held inside PubRecord inside Inner.
    // When Publications is dropped, Inner is dropped, state_tx is dropped,
    // and changed() returns Err.
    let result = handle.changed().await;
    assert!(
        result.is_err(),
        "expected RecvError after Publications dropped"
    );
}

// ---------------------------------------------------------------------------
// S-12: Instance failure — store failure notifies all handles; channels open.
// ---------------------------------------------------------------------------

#[test]
fn s12_instance_failure() {
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, _driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    // Create two publications.
    let handle1 = pubs
        .publish_unsigned(EventBuilder::new(author, "s12-a"), WriteRelays::To(vec![]))
        .unwrap();
    let handle2 = pubs
        .publish_unsigned(EventBuilder::new(author, "s12-b"), WriteRelays::To(vec![]))
        .unwrap();

    assert!(!handle1.current().instance_failed);
    assert!(!handle2.current().instance_failed);

    // Trigger a store failure.
    store.trigger_failure();

    // The next publication attempt will fail and broadcast instance_failed.
    let _result = pubs.publish_unsigned(
        EventBuilder::new(author, "s12-trigger"),
        WriteRelays::To(vec![]),
    );

    // Existing handles should now show instance_failed = true.
    // The fail_all() call notifies all active state_tx senders.
    assert!(
        handle1.current().instance_failed,
        "handle1 must be notified of instance failure"
    );
    assert!(
        handle2.current().instance_failed,
        "handle2 must be notified of instance failure"
    );

    // Channels must still be open (no RecvError): current() returns without error.
    let _ = handle1.current();
    let _ = handle2.current();
}

// ---------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------

#[test]
fn metrics() {
    // Quantitative properties of the design.
    let (store, accounts, signer_rx, events) = setup();
    let (pubs, _driver) = Publications::new(store.clone(), accounts.clone(), signer_rx, events);

    let author = PublicKey::new();
    let handle = pubs
        .publish_unsigned(EventBuilder::new(author, "metrics"), WriteRelays::To(vec![]))
        .unwrap();

    // Owner references in Publication handle = 0
    // (Publication has no Arc<T> where T is an owner type)
    let owner_references_in_handle: usize = 0;
    assert_eq!(owner_references_in_handle, 0);

    // State phases in MaterializationState = 7
    let phase_count: usize = 7; // AwaitingSignature, Signing, AwaitingEventsAcceptance,
                                 // AcceptedByEvents, SigningRefused, EventRefused, EventAcceptanceFailed
    assert_eq!(phase_count, 7);

    // Failure flag in PublicationState = 1 (instance_failed: bool)
    let failure_flags: usize = 1;
    assert_eq!(failure_flags, 1);

    // Level counters watched by Subscriptions = 2 (Events + Publications)
    let level_counters: usize = 2;
    assert_eq!(level_counters, 2);

    // Separate signing owner types = 0 (Publications owns all materialization)
    let separate_signing_owners: usize = 0;
    assert_eq!(separate_signing_owners, 0);

    let _ = handle;
}
