//! The flags every publishing and reading command shares.

use clap::Args;
use fava::{FavaHandle, Request, Results, Scope, Sent, Sources, Update};
use fava_live::{Level, Live};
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
    /// destination has answered: `{ event_id, published, destinations, answers }`.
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
            ("published", state.published().into()),
            (
                "destinations",
                Output::List(state.destinations().map(Into::into).collect()),
            ),
            ("answers", Output::List(answers)),
        ]))
    }
}

/// `--relay <url>`... and `--no-cache`: where to read from.
#[derive(Args, Clone)]
pub struct ReadArgs {
    /// A relay to ask. With none, no relay is asked.
    #[arg(long = "relay")]
    relays: Vec<RelayUrl>,
    /// Neither read nor write the event cache.
    #[arg(long)]
    no_cache: bool,
}

impl ReadArgs {
    /// A handle whose reads ask exactly the named relays and honour `--no-cache`.
    fn handle(&self, session: &Session) -> Result<FavaHandle, CommandError> {
        let scope = Scope {
            sources: Sources {
                cache: self.no_cache.then_some(false),
                exclusive_relays: if self.relays.is_empty() {
                    Update::Inherit
                } else {
                    Update::set(Some(self.relays.iter().cloned().collect()))
                },
                ..Sources::default()
            },
            ..Scope::default()
        };
        session
            .fava()
            .scoped(scope)
            .map_err(|error| CommandError::from_error(&error))
    }

    /// Whether every named relay has sent EOSE or closed the request.
    fn answered(&self, results: &Results) -> bool {
        self.relays.iter().all(|relay| {
            results
                .relays
                .get(relay)
                .is_some_and(|reply| reply.eosed || reply.closed.is_some())
        })
    }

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
        let handle = self.handle(session)?;
        let events: Vec<Event> = if self.relays.is_empty() {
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
            self.settled(&mut live)
                .await?
                .value()
                .events
                .values()
                .map(|record| record.event().clone())
                .collect()
        };
        Ok(events.into_iter().max_by_key(|event| event.created_at))
    }

    /// Opens a subscription the session keeps past this line.
    pub(crate) fn subscribe(
        &self,
        session: &Session,
        request: Request,
    ) -> Result<Live<Results>, CommandError> {
        let subscription = self
            .handle(session)?
            .subscribe(request)
            .map_err(|error| CommandError::from_error(&error))?;
        Ok(subscription.live())
    }

    /// The results once every named relay has answered.
    pub(crate) async fn settled(
        &self,
        live: &mut Live<Results>,
    ) -> Result<Level<Results>, CommandError> {
        loop {
            let level = live.level();
            if self.answered(level.value()) {
                return Ok(level);
            }
            live.changed()
                .await
                .map_err(|_| CommandError::new("the subscription closed"))?;
        }
    }
}
