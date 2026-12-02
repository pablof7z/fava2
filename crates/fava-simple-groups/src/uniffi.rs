//! The Swift projection of relay-bound group reads, posts and join requests.

use std::sync::Arc;

use fava::{Fava, PublishBuilder, SubscribeBuilder};
use fava_event_builder::EventBuilder;
use fava_primitives::ParseError;

use crate::{SimpleGroup, SimpleGroupMetadata, SimpleGroupPublish};

fava_uniffi::live!(
    /// A group's metadata, `nil` until matching metadata is known.
    LiveSimpleGroupMetadata, Option<SimpleGroupMetadata>
);

#[fava_uniffi::export]
impl SimpleGroup {
    /// A nonempty group id and its relay URLs.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(id: String, relays: Vec<String>) -> Result<Arc<Self>, Arc<ParseError>> {
        Self::new(id, relays).map(Arc::new).map_err(Arc::new)
    }

    #[uniffi::method(name = "id")]
    fn uniffi_id(&self) -> String {
        self.id().to_owned()
    }

    /// Holding this live value keeps the metadata read open.
    #[uniffi::method(name = "metadata")]
    fn uniffi_metadata(&self, fava: &Arc<Fava>) -> Arc<LiveSimpleGroupMetadata> {
        LiveSimpleGroupMetadata::new(self.metadata(fava).start().live())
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
}

#[fava_uniffi::export]
impl SimpleGroupMetadata {
    #[uniffi::method(name = "name")]
    fn uniffi_name(&self) -> Option<String> {
        self.name.clone()
    }

    #[uniffi::method(name = "about")]
    fn uniffi_about(&self) -> Option<String> {
        self.about.clone()
    }
}
