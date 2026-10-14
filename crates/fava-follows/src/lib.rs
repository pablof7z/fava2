//! Live NIP-02 follow sets.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;

use fava::{Request, Scoped};
use fava_live::Live;
use nostr::prelude::{Filter, Kind, PublicKey, Tag};

/// The keys named by the current kind-3 contact lists of `authors`.
///
/// The supplied scope owns the contact-list subscription's relay and cache policy. Fava owns
/// selection and replacement of those events; this function only ignores malformed and unrelated
/// tag rows while mapping the selected records into one key set.
pub fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>> {
    let filters = authors.map(|authors| {
        (!authors.is_empty())
            .then(|| {
                vec![
                    Filter::new()
                        .kind(Kind::ContactList)
                        .authors(authors.iter().copied()),
                ]
            })
            .unwrap_or_default()
    });
    let records = scope.subscribe(Request::live(filters)).records();
    records.map(|records| {
        records
            .iter()
            .flat_map(|record| record.event().tags.iter().filter_map(followed_key))
            .collect()
    })
}

fn followed_key(tag: &Tag) -> Option<PublicKey> {
    let row = tag.as_slice();
    (row.first().is_some_and(|name| name == "p"))
        .then(|| row.get(1))
        .flatten()
        .and_then(|key| PublicKey::from_hex(key).ok())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use fava::{Fava, Scope, Sources, Update};
    use fava_live::Value;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, RelayUrl, Timestamp};
    use serde_json::Value as JsonValue;
    use tokio::sync::{mpsc, oneshot};

    use super::*;

    #[derive(Clone, Default)]
    struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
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

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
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

    fn list(author: &Keys, created_at: u64, keys: &[PublicKey]) -> Event {
        EventBuilder::new(Kind::ContactList, "")
            .tags(keys.iter().map(|key| {
                Tag::parse(["p".to_owned(), key.to_hex()]).expect("a public key is a p tag")
            }))
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(author)
            .unwrap()
    }

    #[tokio::test]
    async fn follows_moves_viewers_and_releases_the_empty_request() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryStore::default(),
            None,
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = fava.scoped(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let first_viewer = Keys::generate();
        let second_viewer = Keys::generate();
        let first_follow = Keys::generate().public_key();
        let second_follow = Keys::generate().public_key();
        let viewers = Value::new(BTreeSet::from([first_viewer.public_key()]));
        let following = follows(&scope, viewers.live());
        let mut changed = following.changes();

        let connection = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            connection
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );
        let (first_subscription_id, filters) =
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id,
                    filters,
                } => (subscription_id, filters),
                frame => panic!("expected contact-list request, got {frame:?}"),
            };
        assert_eq!(
            filters,
            vec![
                Filter::new()
                    .kind(Kind::ContactList)
                    .author(first_viewer.public_key())
            ]
        );

        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: first_subscription_id.clone(),
                event: list(&first_viewer, 1, &[first_follow]),
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([first_follow]));

        viewers
            .set(BTreeSet::from([second_viewer.public_key()]))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(following.snapshot().is_empty());

        let mut second_subscription_id = None;
        let mut first_was_closed = false;
        for _ in 0..2 {
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id,
                    filters,
                } => {
                    assert!(second_subscription_id.is_none());
                    assert_eq!(
                        filters,
                        vec![
                            Filter::new()
                                .kind(Kind::ContactList)
                                .author(second_viewer.public_key())
                        ]
                    );
                    second_subscription_id = Some(subscription_id);
                }
                OutboundFrame::Close { subscription_id } => {
                    assert_eq!(subscription_id, first_subscription_id);
                    first_was_closed = true;
                }
                frame => panic!("expected a contact-list transition, got {frame:?}"),
            }
        }
        assert!(first_was_closed);
        let second_subscription_id = second_subscription_id.unwrap();

        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: second_subscription_id.clone(),
                event: list(&second_viewer, 2, &[second_follow]),
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([second_follow]));

        viewers.set(BTreeSet::new()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(following.snapshot().is_empty());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap(),
            OutboundFrame::Close {
                subscription_id: second_subscription_id,
            }
        );
        tokio::task::yield_now().await;
        assert!(matches!(
            outbound.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty
                | tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ));
    }
}
