use std::sync::Arc;

use fava::Fava;
use fava_event_builder::EventBuilder;
use fava_primitives::{PublicKey, RelayUrl};

use crate::{
    List as SimpleGroupList, SavedSimpleGroup, SimpleGroup, SimpleGroupListEditRead,
    SimpleGroupListEditStatus, saved_simple_group_list, saved_simple_group_list_for_edit,
};

fava_uniffi::by_value!(SimpleGroup);

fava_uniffi::live!(
    /// The account's latest saved group list, `nil` until a matching list is known.
    pub(crate) LiveSimpleGroupList, Option<SimpleGroupList>
);

fava_uniffi::live!(
    /// Edit-time backfill and relay failures, live.
    pub(crate) LiveSimpleGroupListEditStatus, clone SimpleGroupListEditStatus
);

#[fava_uniffi::export]
impl SimpleGroupList {
    /// Starts an empty saved group list.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self::new())
    }

    #[uniffi::method(name = "entries")]
    fn uniffi_entries(&self) -> Vec<SavedSimpleGroup> {
        self.entries()
    }

    #[uniffi::method(name = "relays")]
    fn uniffi_relays(&self) -> Vec<RelayUrl> {
        self.relays()
    }

    #[uniffi::method(name = "hasPrivateContent")]
    fn uniffi_has_private_content(&self) -> bool {
        self.has_private_content()
    }

    #[uniffi::method(name = "addRelay")]
    fn uniffi_add_relay(&self, relay: RelayUrl) -> Arc<Self> {
        Arc::new(self.clone().add_relay(&relay))
    }

    #[uniffi::method(name = "removeRelay")]
    fn uniffi_remove_relay(&self, relay: RelayUrl) -> Arc<Self> {
        Arc::new(self.clone().remove_relay(&relay))
    }

    /// A draft timestamped after its observed base, for the ordinary publisher.
    #[uniffi::method(name = "draft")]
    fn uniffi_draft(&self) -> Arc<EventBuilder> {
        Arc::new(self.clone().into())
    }
}

/// Starts a live read of the specified author's public kind-10009 list.
#[fava_uniffi::export(name = "savedSimpleGroupList")]
fn uniffi_saved_simple_group_list(fava: &Arc<Fava>, author: PublicKey) -> Arc<LiveSimpleGroupList> {
    LiveSimpleGroupList::new(saved_simple_group_list(fava, author))
}

#[fava_uniffi::export]
impl SimpleGroupListEditRead {
    #[uniffi::method(name = "live")]
    fn uniffi_live(&self) -> Arc<LiveSimpleGroupList> {
        LiveSimpleGroupList::new(self.live())
    }

    #[uniffi::method(name = "status")]
    fn uniffi_status(&self) -> Arc<LiveSimpleGroupListEditStatus> {
        LiveSimpleGroupListEditStatus::new(self.status())
    }

    #[uniffi::method(name = "stop")]
    fn uniffi_stop(&self) {
        self.stop();
    }
}

/// Starts a fresh one-shot read for an account list edit. A complete backfill with no list
/// identifies an empty starting point; pending backfill and no selected relays do not.
#[fava_uniffi::export(name = "savedSimpleGroupListForEdit")]
fn uniffi_saved_simple_group_list_for_edit(
    fava: &Arc<Fava>,
    author: PublicKey,
) -> Arc<SimpleGroupListEditRead> {
    Arc::new(saved_simple_group_list_for_edit(fava, author))
}
