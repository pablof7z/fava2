use std::sync::Arc;

use fava::uniffi::{LiveBackfill, LiveRelayRequests};
use fava::{Backfill, Fava, LatestQuery, LatestSubscription};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, PublicKey, RelayUrl, Timestamp};

use crate::{KIND_SIMPLE_GROUP_LIST, List, SimpleGroup, simple_group_list};

fava_uniffi::live!(
    /// The account's latest saved group list, `nil` until a matching list is known.
    pub(crate) LiveSimpleGroupList, Option<SimpleGroupList>
);

/// Whether the selected relays supplied an edit base for an account list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub(crate) enum SimpleGroupListEditStatus {
    Pending,
    Ready,
    Failed { message: String },
}

fava_uniffi::live!(
    /// Edit-time backfill and relay failures, live.
    pub(crate) LiveSimpleGroupListEditStatus, clone SimpleGroupListEditStatus
);

/// One saved group row, which can carry its own display name.
#[derive(uniffi::Record)]
pub(crate) struct SavedSimpleGroup {
    pub group: Arc<SimpleGroup>,
    pub name: Option<String>,
}

/// A kind-10009 list draft based on an optional observed event.
#[derive(Clone, uniffi::Object)]
pub(crate) struct SimpleGroupList {
    list: List,
    base: Option<Timestamp>,
}

impl SimpleGroupList {
    fn query(fava: &Fava, author: PublicKey) -> LatestQuery<Self> {
        fava.subscribe(simple_group_list(author))
            .latest(Self::from_event)
    }

    fn from_event(event: &Event) -> Option<Self> {
        (event.kind == KIND_SIMPLE_GROUP_LIST).then(|| Self {
            list: List::from(event),
            base: Some(event.created_at),
        })
    }

    fn edit(&self, edit: impl FnOnce(List) -> List) -> Arc<Self> {
        Arc::new(Self {
            list: edit(self.list.clone()),
            base: self.base,
        })
    }
}

#[fava_uniffi::export]
impl SimpleGroupList {
    /// Starts an empty saved group list.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self {
            list: List::new(),
            base: None,
        })
    }

    #[uniffi::method(name = "entries")]
    fn uniffi_entries(&self) -> Vec<SavedSimpleGroup> {
        self.list
            .entries()
            .into_iter()
            .map(|entry| SavedSimpleGroup {
                group: Arc::new(entry.group),
                name: entry.name,
            })
            .collect()
    }

    #[uniffi::method(name = "groups")]
    fn uniffi_groups(&self) -> Vec<Arc<SimpleGroup>> {
        self.list.groups().into_iter().map(Arc::new).collect()
    }

    #[uniffi::method(name = "relays")]
    fn uniffi_relays(&self) -> Vec<RelayUrl> {
        self.list.relays()
    }

    #[uniffi::method(name = "hasPrivateContent")]
    fn uniffi_has_private_content(&self) -> bool {
        self.list.has_private_content()
    }

    #[uniffi::method(name = "addGroup")]
    fn uniffi_add_group(&self, group: &Arc<SimpleGroup>) -> Arc<Self> {
        self.edit(|list| list.add_group(group))
    }

    #[uniffi::method(name = "removeGroup")]
    fn uniffi_remove_group(&self, group: &Arc<SimpleGroup>) -> Arc<Self> {
        self.edit(|list| list.remove_group(group))
    }

    #[uniffi::method(name = "addRelay")]
    fn uniffi_add_relay(&self, relay: RelayUrl) -> Arc<Self> {
        self.edit(|list| list.add_relay(&relay))
    }

    #[uniffi::method(name = "removeRelay")]
    fn uniffi_remove_relay(&self, relay: RelayUrl) -> Arc<Self> {
        self.edit(|list| list.remove_relay(&relay))
    }

    /// A draft timestamped after its observed base, for the ordinary publisher.
    #[uniffi::method(name = "draft")]
    fn uniffi_draft(&self) -> Arc<EventBuilder> {
        let draft = EventBuilder::from(self.list.clone());
        let Some(base) = self.base else {
            return Arc::new(draft);
        };
        let Some(next) = base.as_secs().checked_add(1) else {
            return Arc::new(draft.refuse("saved group list timestamp is exhausted"));
        };
        Arc::new(draft.created_at(Timestamp::now().max(Timestamp::from_secs(next))))
    }
}

/// Starts a live read of the specified author's public kind-10009 list.
#[fava_uniffi::export(name = "savedSimpleGroupList")]
fn uniffi_saved_simple_group_list(fava: &Arc<Fava>, author: PublicKey) -> Arc<LiveSimpleGroupList> {
    LiveSimpleGroupList::new(SimpleGroupList::query(fava, author).start().live())
}

/// An edit-time read that waits for all selected relays before treating an absent list as empty.
#[derive(uniffi::Object)]
pub(crate) struct SimpleGroupListEditRead {
    subscription: LatestSubscription<SimpleGroupList>,
}

impl SimpleGroupListEditRead {
    fn start(query: LatestQuery<SimpleGroupList>) -> Self {
        Self {
            subscription: query.close_on_eose().without_accepted_staleness().start(),
        }
    }
}

#[fava_uniffi::export]
impl SimpleGroupListEditRead {
    #[uniffi::method(name = "live")]
    fn uniffi_live(&self) -> Arc<LiveSimpleGroupList> {
        LiveSimpleGroupList::new(self.subscription.live())
    }

    #[uniffi::method(name = "backfill")]
    fn uniffi_backfill(&self) -> Arc<LiveBackfill> {
        LiveBackfill::new(self.subscription.backfill())
    }

    /// An edit may use the observed list once every selected relay has answered.
    #[uniffi::method(name = "status")]
    fn uniffi_status(&self) -> Arc<LiveSimpleGroupListEditStatus> {
        LiveSimpleGroupListEditStatus::new(
            self.subscription
                .backfill()
                .zip(&self.subscription.relay_errors())
                .map(|(backfill, errors)| match **backfill {
                    Backfill::Complete => SimpleGroupListEditStatus::Ready,
                    Backfill::NoRelays => SimpleGroupListEditStatus::Failed {
                        message: "no relay is available for the account list".into(),
                    },
                    Backfill::Pending => {
                        match errors.iter().find_map(|error| error.message.clone()) {
                            Some(message) => SimpleGroupListEditStatus::Failed { message },
                            None => SimpleGroupListEditStatus::Pending,
                        }
                    }
                }),
        )
    }

    #[uniffi::method(name = "requests")]
    fn uniffi_requests(&self) -> Arc<LiveRelayRequests> {
        LiveRelayRequests::new(self.subscription.requests())
    }

    #[uniffi::method(name = "stop")]
    fn uniffi_stop(&self) {
        self.subscription.stop();
    }
}

/// Starts a fresh one-shot read for an account list edit. A complete backfill with no list
/// identifies an empty starting point; pending backfill and no selected relays do not.
#[fava_uniffi::export(name = "savedSimpleGroupListForEdit")]
fn uniffi_saved_simple_group_list_for_edit(
    fava: &Arc<Fava>,
    author: PublicKey,
) -> Arc<SimpleGroupListEditRead> {
    Arc::new(SimpleGroupListEditRead::start(SimpleGroupList::query(
        fava, author,
    )))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava_primitives::Tag;
    use fava_relay::{ClientMessage, RelayMessage};
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use super::*;

    #[tokio::test]
    async fn edit_waits_for_eose_and_preserves_a_same_second_base() {
        let transport = MockTransport::new();
        let owner = TestAccount::new("account");
        let relay = RelayUrl::parse("wss://groups.example").unwrap();
        let mock = transport.relay(&relay);
        mock.stepped(true);
        let fava = crate::tests::fava(&transport);
        let read = SimpleGroupListEditRead::start(
            SimpleGroupList::query(&fava, owner.public_key()).only_on_relays([relay.clone()]),
        );
        let mut backfill = read.subscription.backfill();
        let live = read.uniffi_live();
        let status = read.uniffi_status();
        assert_eq!(*backfill.snapshot(), Backfill::Pending);
        assert_eq!(status.snapshot(), SimpleGroupListEditStatus::Pending);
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
            let session = mock.next_connect().await.accept();
            let ClientMessage::Req {
                subscription_id, ..
            } = mock.next_write().await.finish()
            else {
                panic!("expected a REQ for the saved list");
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
            .expect("EOSE follows the admitted list event");
        assert_eq!(status.snapshot(), SimpleGroupListEditStatus::Ready);
        assert_eq!(observed.uniffi_entries()[0].name.as_deref(), Some("Pizza"));
        assert!(observed.uniffi_has_private_content());
        let updated = observed
            .uniffi_add_relay(relay)
            .uniffi_draft()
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
            SimpleGroupList::query(&fava, owner.public_key()).only_on_relays([relay]),
        );
        let mut status = read.uniffi_status().live.clone();
        assert_eq!(*status.snapshot(), SimpleGroupListEditStatus::Pending);

        tokio::time::timeout(Duration::from_secs(5), async {
            let session = mock.next_connect().await.accept();
            let ClientMessage::Req {
                subscription_id, ..
            } = mock.next_write().await.finish()
            else {
                panic!("expected a REQ for the saved list");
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
        assert!(read.uniffi_live().snapshot().is_none());
    }
}
