//! The flags every publishing and reading command shares.

use std::collections::BTreeSet;

use clap::Args;
use fava::{Request, Scope, Sent, Sources, Update};
use nostr::prelude::{Event, EventBuilder, Filter, PublicKey, RelayUrl};

use crate::output::{CommandError, Output};
use crate::run::Session;

/// `--relay <url>`... and `--as <public_key>`: where and as whom to publish.
#[derive(Args)]
pub struct PublishArgs {
    /// A relay to publish to. Give one or more.
    #[arg(long = "relay", required = true)]
    relays: Vec<RelayUrl>,
    /// Publish as this account instead of the current one.
    #[arg(long = "as")]
    account: Option<PublicKey>,
}

impl PublishArgs {
    /// Publishes the builder to exactly the named relays and returns once every
    /// destination has answered: `{ event_id, accepted, destinations, answers }`.
    pub async fn publish(
        &self,
        session: &Session,
        builder: EventBuilder,
    ) -> Result<Output, CommandError> {
        let scope = Scope {
            account: self
                .account
                .map_or(Update::Inherit, |account| Update::set(Some(account))),
            sources: Sources {
                on_relays: Some(self.relays.iter().cloned().collect()),
                ..Sources::default()
            },
        };
        let handle = session
            .fava()
            .scoped(scope)
            .map_err(|error| CommandError::from_error(&error))?;
        let publication = handle
            .publish(builder)
            .map_err(|error| CommandError::from_error(&error))?;
        let state = loop {
            let state = publication
                .current()
                .ok_or_else(|| CommandError::new("the publication disappeared"))?;
            if state.is_terminal() {
                break state;
            }
            if !publication.changed().await {
                return Err(CommandError::new("the publication observation closed"));
            }
        };
        if let Some(error) = state.error() {
            return Err(CommandError::from_error(error));
        }
        let answers = state
            .answers()
            .map(|(relay, sent)| {
                let (accepted, message) = match sent {
                    Sent::Accepted { message } => (true, message),
                    Sent::Refused { message } => (false, message),
                };
                Output::record([
                    ("relay", relay.into()),
                    ("accepted", accepted.into()),
                    ("message", message.as_str().into()),
                ])
            })
            .collect();
        Ok(Output::record([
            ("event_id", state.event().id.into()),
            ("accepted", state.all_destinations_accepted().into()),
            (
                "destinations",
                Output::List(state.destinations().map(Into::into).collect()),
            ),
            ("answers", Output::List(answers)),
        ]))
    }
}

/// `--relay <url>`... and `--no-cache`: where to read from.
#[derive(Args)]
pub struct ReadArgs {
    /// A relay to ask. With none, no relay is asked.
    #[arg(long = "relay")]
    relays: Vec<RelayUrl>,
    /// Neither read nor write the event cache.
    #[arg(long)]
    no_cache: bool,
}

impl ReadArgs {
    /// The newest event matching `filter`.
    ///
    /// With relays, asks exactly those and returns once each has sent EOSE or
    /// closed the request. Without, asks no relay and reads at once. With
    /// `--no-cache` and no relay there is nothing to read.
    pub async fn newest(
        &self,
        session: &Session,
        filter: Filter,
    ) -> Result<Option<Event>, CommandError> {
        let relays: BTreeSet<RelayUrl> = self.relays.iter().cloned().collect();
        let scope = Scope {
            sources: Sources {
                cache: self.no_cache.then_some(false),
                exclusive_relays: if relays.is_empty() {
                    Update::Inherit
                } else {
                    Update::set(Some(relays.clone()))
                },
                ..Sources::default()
            },
            ..Scope::default()
        };
        let handle = session
            .fava()
            .scoped(scope)
            .map_err(|error| CommandError::from_error(&error))?;
        let events: Vec<Event> = if relays.is_empty() {
            let records = handle
                .query(&[filter])
                .map_err(|error| CommandError::from_error(&error))?;
            records
                .iter()
                .map(|record| record.event().clone())
                .collect()
        } else {
            let subscription = handle
                .subscribe(Request::new([filter]))
                .map_err(|error| CommandError::from_error(&error))?;
            let mut live = subscription.live();
            loop {
                let level = live.level();
                let results = level.value();
                let answered = relays.iter().all(|relay| {
                    results.relays.get(relay).is_some_and(|reply| {
                        reply.status == fava::RelayStatus::Eosed || reply.closed.is_some()
                    })
                });
                if answered {
                    break results
                        .events
                        .values()
                        .map(|record| record.event().clone())
                        .collect();
                }
                live.changed()
                    .await
                    .map_err(|_| CommandError::new("the subscription closed"))?;
            }
        };
        Ok(events.into_iter().max_by_key(|event| event.created_at))
    }
}
