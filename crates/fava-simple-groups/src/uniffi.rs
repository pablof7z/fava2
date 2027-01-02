//! The Swift projection of relay-bound group reads, management and saved lists.

use std::sync::Arc;
use std::time::Duration;

use fava::uniffi::{LiveBackfill, LiveRelayRequests};
use fava::{Fava, LatestQuery, LatestSubscription, PublishBuilder, Session, SubscribeBuilder};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, EventId, ParseError, PublicKey, RelayUrl};

use crate::{
    SimpleGroup, SimpleGroupAdmin, SimpleGroupAdmins, SimpleGroupMembers, SimpleGroupMetadata,
    SimpleGroupMetadataEdit, SimpleGroupPin, SimpleGroupPublish, simple_group_chat_parent,
    simple_group_directory,
};

mod saved_list;

fava_uniffi::live!(
    /// A group's metadata on one relay, `nil` until matching metadata is known.
    pub(crate) LiveSimpleGroupMetadata, Option<SimpleGroupMetadata>
);

fava_uniffi::live!(
    /// A group's administrators on one relay, `nil` until a matching event is known.
    pub(crate) LiveSimpleGroupAdmins, Option<SimpleGroupAdmins>
);

fava_uniffi::live!(
    /// A group's members on one relay, `nil` until a matching event is known.
    pub(crate) LiveSimpleGroupMembers, Option<SimpleGroupMembers>
);

/// The selected relay's typed directory source. Read it through `Feed` and decode metadata with
/// `SimpleGroupMetadata.fromEvent`. The limit bounds the initial page.
#[fava_uniffi::export(name = "simpleGroupsOn")]
fn uniffi_simple_groups_on(fava: &Arc<Fava>, relay: RelayUrl, limit: u64) -> Arc<SubscribeBuilder> {
    Arc::new(simple_group_directory(fava, relay, Some(limit as usize)))
}

#[fava_uniffi::export(name = "simpleGroupChatParent")]
fn uniffi_simple_group_chat_parent(event: &Arc<Event>) -> Option<EventId> {
    simple_group_chat_parent(event)
}

/// Projects a per-relay lazy state query (`LatestQuery<T>`) and its started handle
/// (`LatestSubscription<T>`).
macro_rules! state_read {
    (
        $query:ident,
        $subscription:ident,
        $live:ident,
        $snapshot:ty,
        $query_doc:literal,
        $sub_doc:literal
    ) => {
        #[doc = $query_doc]
        #[derive(::uniffi::Object)]
        pub(crate) struct $query {
            relay: RelayUrl,
            query: LatestQuery<$snapshot>,
        }

        impl $query {
            pub(crate) fn new(relay: RelayUrl, query: LatestQuery<$snapshot>) -> Arc<Self> {
                Arc::new(Self { relay, query })
            }

            fn with_query(&self, query: LatestQuery<$snapshot>) -> Arc<Self> {
                Arc::new(Self {
                    relay: self.relay.clone(),
                    query,
                })
            }
        }

        #[fava_uniffi::export]
        impl $query {
            #[uniffi::method(name = "relay")]
            pub(crate) fn uniffi_relay(&self) -> RelayUrl {
                self.relay.clone()
            }

            #[uniffi::method(name = "skipCache")]
            pub(crate) fn uniffi_skip_cache(&self) -> Arc<Self> {
                self.with_query(self.query.clone().skip_cache())
            }

            #[uniffi::method(name = "closeOnEose")]
            pub(crate) fn uniffi_close_on_eose(&self) -> Arc<Self> {
                self.with_query(self.query.clone().close_on_eose())
            }

            #[uniffi::method(name = "useRelays")]
            pub(crate) fn uniffi_use_relays(&self, use_relays: bool) -> Arc<Self> {
                self.with_query(self.query.clone().use_relays(use_relays))
            }

            #[uniffi::method(name = "withSession")]
            pub(crate) fn uniffi_with_session(&self, session: &Arc<Session>) -> Arc<Self> {
                self.with_query(self.query.clone().with_session(Session::clone(session)))
            }

            #[uniffi::method(name = "acceptedStaleness")]
            pub(crate) fn uniffi_accepted_staleness(&self, staleness: Duration) -> Arc<Self> {
                self.with_query(self.query.clone().accepted_staleness(staleness))
            }

            #[uniffi::method(name = "withoutAcceptedStaleness")]
            pub(crate) fn uniffi_without_accepted_staleness(&self) -> Arc<Self> {
                self.with_query(self.query.clone().without_accepted_staleness())
            }

            #[uniffi::method(name = "groupable")]
            pub(crate) fn uniffi_groupable(&self, groupable: bool) -> Arc<Self> {
                self.with_query(self.query.clone().groupable(groupable))
            }

            #[uniffi::method(name = "start")]
            pub(crate) fn uniffi_start(&self) -> Arc<$subscription> {
                Arc::new($subscription {
                    relay: self.relay.clone(),
                    subscription: self.query.clone().start(),
                })
            }
        }

        #[doc = $sub_doc]
        #[derive(::uniffi::Object)]
        pub(crate) struct $subscription {
            relay: RelayUrl,
            subscription: LatestSubscription<$snapshot>,
        }

        #[fava_uniffi::export]
        impl $subscription {
            #[uniffi::method(name = "relay")]
            pub(crate) fn uniffi_relay(&self) -> RelayUrl {
                self.relay.clone()
            }

            #[uniffi::method(name = "live")]
            pub(crate) fn uniffi_live(&self) -> Arc<$live> {
                $live::new(self.subscription.live())
            }

            #[uniffi::method(name = "requests")]
            pub(crate) fn uniffi_requests(&self) -> Arc<LiveRelayRequests> {
                LiveRelayRequests::new(self.subscription.requests())
            }

            #[uniffi::method(name = "backfill")]
            pub(crate) fn uniffi_backfill(&self) -> Arc<LiveBackfill> {
                LiveBackfill::new(self.subscription.backfill())
            }

            #[uniffi::method(name = "close")]
            pub(crate) fn uniffi_close(&self) {
                self.subscription.close();
            }

            #[uniffi::method(name = "stop")]
            pub(crate) fn uniffi_stop(&self) {
                self.subscription.stop();
            }
        }
    };
}

state_read!(
    SimpleGroupMetadataQuery,
    SimpleGroupMetadataSubscription,
    LiveSimpleGroupMetadata,
    SimpleGroupMetadata,
    "A lazy per-relay group metadata read (`kind: 39000`). Nothing starts until `start()`.",
    "A started per-relay group metadata read (`kind: 39000`)."
);

state_read!(
    SimpleGroupAdminsQuery,
    SimpleGroupAdminsSubscription,
    LiveSimpleGroupAdmins,
    SimpleGroupAdmins,
    "A lazy per-relay group administrators read (`kind: 39001`). Nothing starts until `start()`.",
    "A started per-relay group administrators read (`kind: 39001`)."
);

state_read!(
    SimpleGroupMembersQuery,
    SimpleGroupMembersSubscription,
    LiveSimpleGroupMembers,
    SimpleGroupMembers,
    "A lazy per-relay group members read (`kind: 39002`). Nothing starts until `start()`.",
    "A started per-relay group members read (`kind: 39002`)."
);

#[fava_uniffi::export]
impl SimpleGroup {
    /// A nonempty group id and its relay URLs.
    #[uniffi::constructor(name = "new")]
    pub(crate) fn uniffi_new(
        id: String,
        relays: Vec<String>,
    ) -> Result<Arc<Self>, Arc<ParseError>> {
        Self::new(id, relays).map(Arc::new).map_err(Arc::new)
    }

    #[uniffi::method(name = "id")]
    pub(crate) fn uniffi_id(&self) -> String {
        self.id().to_owned()
    }

    #[uniffi::method(name = "relays")]
    pub(crate) fn uniffi_relays(&self) -> Vec<RelayUrl> {
        self.relays().to_vec()
    }

    /// Lazy per-relay metadata reads (`kind: 39000`) in the group's supplied relay order.
    #[uniffi::method(name = "metadata")]
    pub(crate) fn uniffi_metadata(&self, fava: &Arc<Fava>) -> Vec<Arc<SimpleGroupMetadataQuery>> {
        self.metadata(fava)
            .into_iter()
            .map(|(relay, query)| SimpleGroupMetadataQuery::new(relay, query))
            .collect()
    }

    /// Lazy per-relay administrator reads (`kind: 39001`) in the group's supplied relay order.
    #[uniffi::method(name = "admins")]
    pub(crate) fn uniffi_admins(&self, fava: &Arc<Fava>) -> Vec<Arc<SimpleGroupAdminsQuery>> {
        self.admins(fava)
            .into_iter()
            .map(|(relay, query)| SimpleGroupAdminsQuery::new(relay, query))
            .collect()
    }

    /// Lazy per-relay member reads (`kind: 39002`) in the group's supplied relay order.
    #[uniffi::method(name = "members")]
    pub(crate) fn uniffi_members(&self, fava: &Arc<Fava>) -> Vec<Arc<SimpleGroupMembersQuery>> {
        self.members(fava)
            .into_iter()
            .map(|(relay, query)| SimpleGroupMembersQuery::new(relay, query))
            .collect()
    }

    /// Describes group content for a `Feed`. The limit bounds stored backfill.
    #[uniffi::method(name = "contentSubscribe")]
    fn uniffi_content_subscribe(
        &self,
        fava: &Arc<Fava>,
        kinds: Vec<u16>,
        limit: u64,
    ) -> Arc<SubscribeBuilder> {
        Arc::new(self.content_subscribe(fava, |filter| filter.kinds(kinds).limit(limit as usize)))
    }

    /// Adds the group tag and uses the group's relays. Call `start` on the returned builder.
    #[uniffi::method(name = "publish")]
    fn uniffi_publish(&self, fava: &Arc<Fava>, draft: &Arc<EventBuilder>) -> Arc<PublishBuilder> {
        Arc::new(self.publish(fava, EventBuilder::clone(draft)))
    }

    /// A join request draft, optionally with an invite code. Publish it through this handle.
    #[uniffi::method(name = "joinRequest")]
    fn uniffi_join_request(&self, code: Option<String>) -> Arc<EventBuilder> {
        Arc::new(self.join_request(code.as_deref()))
    }

    #[uniffi::method(name = "chat")]
    fn uniffi_chat(&self) -> Arc<EventBuilder> {
        Arc::new(self.chat())
    }

    #[uniffi::method(name = "chatReply")]
    fn uniffi_chat_reply(&self, target: &Arc<Event>) -> Arc<EventBuilder> {
        Arc::new(self.chat_reply(target))
    }

    #[uniffi::method(name = "leaveRequest")]
    fn uniffi_leave_request(&self) -> Arc<EventBuilder> {
        Arc::new(self.leave_request())
    }

    #[uniffi::method(name = "putUser")]
    fn uniffi_put_user(&self, user: PublicKey, roles: Vec<String>) -> Arc<EventBuilder> {
        Arc::new(self.put_user(user, roles))
    }

    #[uniffi::method(name = "removeUser")]
    fn uniffi_remove_user(&self, user: PublicKey) -> Arc<EventBuilder> {
        Arc::new(self.remove_user(user))
    }

    #[uniffi::method(name = "editMetadata")]
    fn uniffi_edit_metadata(
        &self,
        current: Option<Arc<SimpleGroupMetadata>>,
    ) -> Arc<SimpleGroupMetadataEdit> {
        Arc::new(self.edit_metadata(current.as_deref()))
    }

    #[uniffi::method(name = "deleteEvent")]
    fn uniffi_delete_event(&self, id: EventId) -> Arc<EventBuilder> {
        Arc::new(self.delete_event(id))
    }

    #[uniffi::method(name = "createGroup")]
    fn uniffi_create_group(&self) -> Arc<EventBuilder> {
        Arc::new(self.create_group())
    }

    #[uniffi::method(name = "deleteGroup")]
    fn uniffi_delete_group(&self) -> Arc<EventBuilder> {
        Arc::new(self.delete_group())
    }

    #[uniffi::method(name = "createInvite")]
    fn uniffi_create_invite(&self, code: String) -> Arc<EventBuilder> {
        Arc::new(self.create_invite(code))
    }

    #[uniffi::method(name = "updatePinList")]
    fn uniffi_update_pin_list(&self, pins: Vec<SimpleGroupPin>) -> Arc<EventBuilder> {
        Arc::new(self.update_pin_list(pins))
    }
}

#[fava_uniffi::export]
impl SimpleGroupMetadataEdit {
    #[uniffi::method(name = "name")]
    fn uniffi_name(&self, value: Option<String>) -> Arc<Self> {
        Arc::new(self.clone().name(value))
    }

    #[uniffi::method(name = "picture")]
    fn uniffi_picture(&self, value: Option<String>) -> Arc<Self> {
        Arc::new(self.clone().picture(value))
    }

    #[uniffi::method(name = "banner")]
    fn uniffi_banner(&self, value: Option<String>) -> Arc<Self> {
        Arc::new(self.clone().banner(value))
    }

    #[uniffi::method(name = "about")]
    fn uniffi_about(&self, value: Option<String>) -> Arc<Self> {
        Arc::new(self.clone().about(value))
    }

    #[uniffi::method(name = "privateGroup")]
    fn uniffi_private(&self, value: bool) -> Arc<Self> {
        Arc::new(self.clone().private(value))
    }

    #[uniffi::method(name = "restricted")]
    fn uniffi_restricted(&self, value: bool) -> Arc<Self> {
        Arc::new(self.clone().restricted(value))
    }

    #[uniffi::method(name = "hidden")]
    fn uniffi_hidden(&self, value: bool) -> Arc<Self> {
        Arc::new(self.clone().hidden(value))
    }

    #[uniffi::method(name = "closed")]
    fn uniffi_closed(&self, value: bool) -> Arc<Self> {
        Arc::new(self.clone().closed(value))
    }

    #[uniffi::method(name = "livekit")]
    fn uniffi_livekit(&self, value: bool) -> Arc<Self> {
        Arc::new(self.clone().livekit(value))
    }

    #[uniffi::method(name = "supportedKinds")]
    fn uniffi_supported_kinds(&self, value: Option<Vec<u16>>) -> Arc<Self> {
        Arc::new(self.clone().supported_kinds(value))
    }

    #[uniffi::method(name = "parent")]
    fn uniffi_parent(&self, value: Option<String>) -> Arc<Self> {
        Arc::new(self.clone().parent(value))
    }

    #[uniffi::method(name = "draft")]
    fn uniffi_draft(&self) -> Arc<EventBuilder> {
        Arc::new(EventBuilder::from(self.clone()))
    }
}

#[fava_uniffi::export(name = "packageSimpleGroupMetadataFromEvent")]
pub(crate) fn uniffi_metadata_from_event(event: &Arc<Event>) -> Option<Arc<SimpleGroupMetadata>> {
    SimpleGroupMetadata::from_event(event).map(Arc::new)
}

#[fava_uniffi::export(name = "packageSimpleGroupAdminsFromEvent")]
pub(crate) fn uniffi_admins_from_event(event: &Arc<Event>) -> Option<Arc<SimpleGroupAdmins>> {
    SimpleGroupAdmins::from_event(event).map(Arc::new)
}

#[fava_uniffi::export(name = "packageSimpleGroupMembersFromEvent")]
pub(crate) fn uniffi_members_from_event(event: &Arc<Event>) -> Option<Arc<SimpleGroupMembers>> {
    SimpleGroupMembers::from_event(event).map(Arc::new)
}

#[fava_uniffi::export]
impl SimpleGroupMetadata {
    #[uniffi::method(name = "eventId")]
    pub(crate) fn uniffi_event_id(&self) -> EventId {
        self.event_id
    }

    #[uniffi::method(name = "relayPubkey")]
    pub(crate) fn uniffi_relay_pubkey(&self) -> PublicKey {
        self.relay_pubkey
    }

    #[uniffi::method(name = "id")]
    pub(crate) fn uniffi_id(&self) -> String {
        self.id.clone()
    }

    #[uniffi::method(name = "name")]
    pub(crate) fn uniffi_name(&self) -> Option<String> {
        self.name.clone()
    }

    #[uniffi::method(name = "picture")]
    pub(crate) fn uniffi_picture(&self) -> Option<String> {
        self.picture.clone()
    }

    #[uniffi::method(name = "banner")]
    pub(crate) fn uniffi_banner(&self) -> Option<String> {
        self.banner.clone()
    }

    #[uniffi::method(name = "about")]
    pub(crate) fn uniffi_about(&self) -> Option<String> {
        self.about.clone()
    }

    #[uniffi::method(name = "isPrivate")]
    pub(crate) fn uniffi_is_private(&self) -> bool {
        self.private
    }

    #[uniffi::method(name = "isRestricted")]
    pub(crate) fn uniffi_is_restricted(&self) -> bool {
        self.restricted
    }

    #[uniffi::method(name = "isHidden")]
    pub(crate) fn uniffi_is_hidden(&self) -> bool {
        self.hidden
    }

    #[uniffi::method(name = "isClosed")]
    pub(crate) fn uniffi_is_closed(&self) -> bool {
        self.closed
    }

    #[uniffi::method(name = "isLivekit")]
    pub(crate) fn uniffi_is_livekit(&self) -> bool {
        self.livekit
    }

    #[uniffi::method(name = "supportedKinds")]
    pub(crate) fn uniffi_supported_kinds(&self) -> Option<Vec<u16>> {
        self.supported_kinds.clone()
    }

    #[uniffi::method(name = "parent")]
    pub(crate) fn uniffi_parent(&self) -> Option<String> {
        self.parent.clone()
    }

    #[uniffi::method(name = "children")]
    pub(crate) fn uniffi_children(&self) -> Vec<String> {
        self.children.clone()
    }

    #[uniffi::method(name = "tags")]
    pub(crate) fn uniffi_tags(&self) -> Vec<Vec<String>> {
        self.tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }
}

#[fava_uniffi::export]
impl SimpleGroupAdmins {
    #[uniffi::method(name = "eventId")]
    pub(crate) fn uniffi_event_id(&self) -> EventId {
        self.event_id
    }

    #[uniffi::method(name = "relayPubkey")]
    pub(crate) fn uniffi_relay_pubkey(&self) -> PublicKey {
        self.relay_pubkey
    }

    #[uniffi::method(name = "admins")]
    pub(crate) fn uniffi_admins(&self) -> Vec<SimpleGroupAdmin> {
        self.admins.clone()
    }
}

#[fava_uniffi::export]
impl SimpleGroupMembers {
    #[uniffi::method(name = "eventId")]
    pub(crate) fn uniffi_event_id(&self) -> EventId {
        self.event_id
    }

    #[uniffi::method(name = "relayPubkey")]
    pub(crate) fn uniffi_relay_pubkey(&self) -> PublicKey {
        self.relay_pubkey
    }

    #[uniffi::method(name = "members")]
    pub(crate) fn uniffi_members(&self) -> Vec<PublicKey> {
        self.members.clone()
    }
}
