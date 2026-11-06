use std::sync::Mutex;
use std::time::Duration;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::KIND_TEXT_NOTE;
use fava_test_support::TestAccount;
use tokio::sync::mpsc;

use super::*;
use crate::tests::quiet_fava;

/// A listener written in Rust, standing in for the app's Swift class: it records what Rust pushed.
struct Recorder(Mutex<mpsc::UnboundedSender<Arc<ObservationChange>>>);

impl ChangeListener for Recorder {
    fn changed(&self, change: Arc<ObservationChange>) {
        let _ = self.0.lock().unwrap().send(change);
    }
}

async fn next<T>(received: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(3), received.recv())
        .await
        .expect("pushed in time")
        .expect("the sender lives")
}

#[tokio::test]
async fn a_change_listener_is_pushed_what_the_filter_selects_after_a_log_in() {
    let fava = Arc::new(quiet_fava());
    let alice = TestAccount::new("alice");
    let (sender, mut changes) = mpsc::unbounded_channel();

    // The authors are the logged-in key, as it changes: the filter holds the live value.
    let filter = Filter::uniffi_new()
        .uniffi_kinds(vec![KIND_TEXT_NOTE])
        .uniffi_authors(PublicKeyValues::Live(fava.uniffi_current_pubkey()));
    let _subscription = fava
        .uniffi_subscribe(vec![filter])
        .uniffi_use_relays(false)
        .uniffi_on_change(Arc::new(Recorder(Mutex::new(sender))))
        .uniffi_start();
    fava.uniffi_log_in(&Arc::new(Session::from(alice.signer())));

    let note = alice.note("pushed", 1).await;
    let id = note.id;
    fava.uniffi_publish(Publishable::Event(Arc::new(note)))
        .uniffi_start()
        .unwrap();

    let change = next(&mut changes).await;
    assert!(
        change
            .added_or_updated
            .iter()
            .map(|event| event.id)
            .eq([id])
    );
    assert!(change.removed.is_empty());
}

#[tokio::test]
async fn a_builder_step_returns_a_changed_copy_and_leaves_the_builder_as_it_was() {
    let fava = quiet_fava();
    fava.log_in(TestAccount::new("alice").signer());
    let base = fava.uniffi_publish(Publishable::Builder(EventBuilder::new().kind(1)));
    let off = base.uniffi_use_relays(false);

    // The copy does no relay work, so it has nowhere to deliver; the original is as it was.
    assert!(matches!(
        off.uniffi_start(),
        Err(PublishError::NoDeliveryPath)
    ));
    assert!(base.uniffi_start().is_ok());
}
