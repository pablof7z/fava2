//! Static configured relay candidates; installation assigns their routing role.
use fava_events::RelayUrl;
use fava_live::Live;
use fava_routing::{RoutePortion, Router, RouterOutput};
use std::collections::BTreeSet;
pub struct AppRelays(BTreeSet<RelayUrl>);
impl AppRelays {
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}
impl Router for AppRelays {
    fn request(&self, _: &RoutePortion) -> Live<RouterOutput> {
        RouterOutput::fixed(self.0.iter().cloned())
    }
}
