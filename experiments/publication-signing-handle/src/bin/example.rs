/// Single-handle app demo: publish an unsigned event and observe it through
/// all materialization phases via one Publication handle.
use std::sync::Arc;
use publication_signing_handle::{
    accounts::Accounts,
    events::Events,
    fake_signer::AutoSigner,
    publications::{MaterializationState, Publications, TestStore},
    types::{EventBuilder, PublicKey, WriteRelays},
};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let store = TestStore::new();
    let (accounts, signer_rx) = Accounts::new();
    let events = Events::new();

    let (pubs, driver) = Publications::new(
        store.clone(),
        accounts.clone(),
        signer_rx,
        events.clone(),
    );

    // Run the driver in the background.
    let driver_handle = tokio::spawn(driver.run());

    // Create an author identity and publish.
    let author = PublicKey::new();
    let builder = EventBuilder::new(author, "hello nostr");

    let mut pub_handle = pubs
        .publish_unsigned(builder, WriteRelays::To(vec![]))
        .expect("instance is healthy");

    println!("pub id: {}", pub_handle.id);
    println!("initial state: {:?}", pub_handle.current().materialization);
    // Should be AwaitingSignature (no signer attached yet).

    // Attach a signer — the driver will pick it up and start signing.
    accounts.attach(author, Arc::new(AutoSigner));

    // Wait for state to advance past AwaitingSignature.
    loop {
        pub_handle.changed().await.expect("session alive");
        let state = pub_handle.current();
        println!("state: {:?}", state.materialization);
        match state.materialization {
            MaterializationState::AcceptedByEvents { event_id } => {
                println!("done — event accepted: {event_id}");
                break;
            }
            MaterializationState::SigningRefused(ref r) => {
                eprintln!("signing refused: {r}");
                break;
            }
            MaterializationState::EventRefused | MaterializationState::EventAcceptanceFailed => {
                eprintln!("event step failed");
                break;
            }
            _ => continue,
        }
    }

    drop(driver_handle);
}
