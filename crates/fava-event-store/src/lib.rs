//! Physical storage of event records and their support facts.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::error::Error;

use fava_event_model::{EventRecord, Names, Supporting};
use nostr::prelude::{EventId, Filter};

/// The physical operations an event-cache adapter provides.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error>;
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error>;
    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error>;
    fn count(&self) -> Result<u64, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error>;
}
