use fava::{Backfill, Fava, LatestQuery, LatestSubscription};
use fava_live::Live;
use fava_primitives::PublicKey;

use crate::{List, simple_group_list};

fn list_query(fava: &Fava, author: PublicKey) -> LatestQuery<List> {
    fava.subscribe(simple_group_list(author))
        .latest(|event| Some(List::from(event)))
}

/// Observe an account's latest saved group list. A missing value can still be loading.
pub fn saved_simple_group_list(fava: &Fava, author: PublicKey) -> Live<Option<List>> {
    list_query(fava, author).start().live()
}

/// Ask every selected relay for a fresh edit base, retaining newer cached or pending edits.
pub fn saved_simple_group_list_for_edit(fava: &Fava, author: PublicKey) -> SimpleGroupListEditRead {
    SimpleGroupListEditRead::start(list_query(fava, author))
}

/// Whether the selected relays supplied an edit base for an account list.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum SimpleGroupListEditStatus {
    Pending,
    Ready,
    Failed { message: String },
}

/// A fresh one-shot account list read. Only a ready read with no list means an empty edit base.
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupListEditRead {
    subscription: LatestSubscription<List>,
}

impl SimpleGroupListEditRead {
    fn start(query: LatestQuery<List>) -> Self {
        Self {
            // A live display query may already have seen EOSE. Do not inherit its answer.
            subscription: query
                .groupable(false)
                .without_accepted_staleness()
                .close_on_eose()
                .start(),
        }
    }

    /// The latest list, including any public rows and opaque encrypted content.
    pub fn live(&self) -> Live<Option<List>> {
        self.subscription.live()
    }

    /// An edit may use the observed list once every selected relay has answered.
    pub fn status(&self) -> Live<SimpleGroupListEditStatus> {
        self.subscription
            .backfill()
            .zip(&self.subscription.relay_errors())
            .map(|(backfill, errors)| match **backfill {
                Backfill::Complete => SimpleGroupListEditStatus::Ready,
                Backfill::NoRelays => SimpleGroupListEditStatus::Failed {
                    message: "no relay is available for the account list".into(),
                },
                Backfill::Pending => match errors.iter().find_map(|error| error.message.clone()) {
                    Some(message) => SimpleGroupListEditStatus::Failed { message },
                    None => SimpleGroupListEditStatus::Pending,
                },
            })
    }

    /// Release the subscription, including its local cache observation.
    pub fn stop(&self) {
        self.subscription.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava_event_builder::EventBuilder;
    use fava_primitives::{RelayUrl, Tag, Timestamp};
    use fava_relay::{ClientMessage, RelayMessage};
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use super::*;
    use crate::KIND_SIMPLE_GROUP_LIST;

    #[tokio::test]
    async fn edit_requires_its_own_eose_and_preserves_a_same_second_base() {
        let transport = MockTransport::new();
        let owner = TestAccount::new("account");
        let relay = RelayUrl::parse("wss://groups.example").unwrap();
        let mock = transport.relay(&relay);
        mock.stepped(true);
        let fava = crate::tests::fava(&transport);
        let query = list_query(&fava, owner.public_key()).only_on_relays([relay.clone()]);
        let display = query.clone().start();
        let session = tokio::time::timeout(Duration::from_secs(5), async {
            let session = mock.next_connect().await.accept();
            let ClientMessage::Req {
                subscription_id, ..
            } = mock.next_write().await.finish()
            else {
                panic!("expected the display REQ");
            };
            session.reply(RelayMessage::Eose { subscription_id }).await;
            let mut progress = display.requests().snapshot()[0].progress.clone();
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            session
        })
        .await
        .unwrap();

        let read = SimpleGroupListEditRead::start(query);
        let mut backfill = read.subscription.backfill();
        let live = read.live();
        let status = read.status();
        assert_eq!(*backfill.snapshot(), Backfill::Pending);
        assert_eq!(*status.snapshot(), SimpleGroupListEditStatus::Pending);
        assert!(live.snapshot().is_none());

        let timestamp = Timestamp::now();
        let saved = owner
            .sign(
                EventBuilder::new()
                    .kind(KIND_SIMPLE_GROUP_LIST)
                    .created_at(timestamp)
                    .set_content("opaque ciphertext")
                    .add_tags([
                        Tag::custom("group", ["pizza", "wss://groups.example", "Pizza"]),
                        Tag::custom("x", ["untouched"]),
                    ])
                    .finalize(owner.public_key())
                    .unwrap(),
            )
            .await;
        tokio::time::timeout(Duration::from_secs(5), async {
            let ClientMessage::Req {
                subscription_id, ..
            } = mock.next_write().await.finish()
            else {
                panic!("expected a fresh REQ for the edit");
            };
            session
                .reply(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event: saved,
                })
                .await;
            session.reply(RelayMessage::Eose { subscription_id }).await;
            assert!(matches!(
                mock.next_write().await.finish(),
                ClientMessage::Close { .. }
            ));
            while *backfill.snapshot() != Backfill::Complete {
                backfill.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        let observed = live
            .snapshot()
            .as_ref()
            .clone()
            .expect("EOSE follows the admitted list event");
        assert_eq!(*status.snapshot(), SimpleGroupListEditStatus::Ready);
        assert_eq!(observed.entries()[0].name.as_deref(), Some("Pizza"));
        assert!(observed.has_private_content());
        let updated = EventBuilder::from(observed.add_relay(&relay))
            .finalize(owner.public_key())
            .unwrap();
        assert!(updated.created_at > timestamp);
        assert_eq!(updated.content, "opaque ciphertext");
        assert!(updated.tags.iter().any(|tag| tag.kind() == "x"));
    }

    #[tokio::test]
    async fn relay_refusal_reports_an_unavailable_edit_base() {
        let transport = MockTransport::new();
        let relay = RelayUrl::parse("wss://groups.example").unwrap();
        let mock = transport.relay(&relay);
        mock.stepped(true);
        let fava = crate::tests::fava(&transport);
        let owner = TestAccount::new("account");
        let read = SimpleGroupListEditRead::start(
            list_query(&fava, owner.public_key()).only_on_relays([relay]),
        );
        let mut status = read.status();
        assert_eq!(*status.snapshot(), SimpleGroupListEditStatus::Pending);

        tokio::time::timeout(Duration::from_secs(5), async {
            let session = mock.next_connect().await.accept();
            let ClientMessage::Req {
                subscription_id, ..
            } = mock.next_write().await.finish()
            else {
                panic!("expected a fresh REQ for the edit");
            };
            session
                .reply(RelayMessage::Closed {
                    subscription_id,
                    message: "restricted: account lists unavailable".into(),
                })
                .await;
            while *status.snapshot() == SimpleGroupListEditStatus::Pending {
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            *status.snapshot(),
            SimpleGroupListEditStatus::Failed {
                message: "restricted: account lists unavailable".into(),
            }
        );
        assert!(read.live().snapshot().is_none());
    }
}
