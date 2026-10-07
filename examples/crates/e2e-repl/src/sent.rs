//! What one relay sent, read with a subscription that asks only that relay.

use std::collections::BTreeSet;
use std::sync::Arc;

use fava::{Fava, Request, Scope, Source, Sources, Update};
use nostr::prelude::{Event, Filter, RelayUrl};

use crate::output::CommandError;
use crate::wait::wait_until;

/// The events matching `filter` that `relay` sent, read once it has sent EOSE
/// to a subscription asking only it. Fails if the relay closes the REQ.
pub async fn sent_by(
    fava: &Fava,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Vec<Arc<Event>>, CommandError> {
    let subscription = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .subscribe(Request::new([filter]))
        .map_err(|error| CommandError::from_error(&error))?;
    let mut live = subscription.live();
    let level = wait_until(&mut live, |results| match results.relays.get(relay) {
        Some(reply) => {
            if let Some(message) = &reply.closed {
                return Err(CommandError::new(format!(
                    "{relay} closed the REQ: {message:?}"
                )));
            }
            Ok(reply.eosed)
        }
        None => Ok(false),
    })
    .await?;
    let source = Source::Relay(relay.clone());
    Ok(level
        .value()
        .events
        .values()
        .filter(|record| record.sources().contains(&source))
        .map(|record| record.event_arc())
        .collect())
}
