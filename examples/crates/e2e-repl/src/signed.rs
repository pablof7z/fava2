//! Signed events the session keeps by id, to publish or send later: `/signed`.

use std::collections::BTreeMap;

use clap::Subcommand;
use nostr::prelude::{Event, EventBuilder, EventId, FinalizeEvent, Keys, Kind};

use crate::output::{CommandError, Output};
use crate::run::Session;

/// The events signed so far, by id: what `/account sign` and `/signed create` return.
#[derive(Default)]
pub(crate) struct Signed(BTreeMap<EventId, Event>);

impl Signed {
    pub(crate) fn keep(session: &mut Session, event: &Event) {
        session.state::<Signed>().0.insert(event.id, event.clone());
    }
}

/// The event `/account sign` or `/signed create` returned under `id`.
pub fn signed_event(session: &mut Session, id: EventId) -> Result<Event, CommandError> {
    session
        .state::<Signed>()
        .0
        .get(&id)
        .cloned()
        .ok_or_else(|| CommandError::new(format!("no signed event {id}")))
}

/// `/signed`
#[derive(Subcommand)]
pub enum SignedCommand {
    /// Signs an event with this secret key, which is not added to Accounts, and keeps it:
    /// `{ event_id, author }`. Whether Accounts holds the author is the script's setup.
    Create {
        /// The secret key, as nsec or hex.
        secret_key: String,
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
    },
}

impl SignedCommand {
    /// Runs the command.
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let Self::Create {
            secret_key,
            content,
            kind,
        } = self;
        let keys = Keys::parse(&secret_key).map_err(|error| CommandError::from_error(&error))?;
        let event = EventBuilder::new(Kind::from(kind), content)
            .finalize(&keys)
            .map_err(|error| CommandError::from_error(&error))?;
        Signed::keep(session, &event);
        Ok(Output::record([
            ("event_id", event.id.into()),
            ("author", event.pubkey.into()),
        ]))
    }
}
