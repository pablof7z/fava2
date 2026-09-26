//! The flags every publishing and reading command shares.

use clap::Args;
use fava::{EventInput, FavaHandle, Request, Results, Scope, Sent, Sources, Update};
use fava_live::{Level, Live};
use nostr::prelude::{Event, EventBuilder, Filter, PublicKey, RelayUrl, Tag, Timestamp};

use crate::output::{CommandError, Output, event_output};
use crate::run::Session;
use crate::wait::wait_until;

/// `--relay <url>`..., `--as <public_key>`, `--tag <name> <value>...` and
/// `--created-at <seconds>`: where, as whom and with what to publish.
#[derive(Args)]
pub struct PublishArgs {
    /// A relay to publish to. Give one or more.
    #[arg(long = "relay", required = true)]
    relays: Vec<RelayUrl>,
    /// Publish as this account instead of the current one.
    #[arg(long = "as")]
    account: Option<PublicKey>,
    /// The tags: each its name then its values, tags separated by a `;` word
    /// (`--tags p <hex key> ; d <id>`).
    #[arg(long, num_args = 1.., value_name = "WORD")]
    tags: Vec<String>,
    /// The event's creation time in seconds; the time of publishing when absent.
    #[arg(long)]
    created_at: Option<u64>,
}

impl PublishArgs {
    /// Publishes the builder to exactly the named relays and returns once every
    /// destination has answered: `{ event_id, event, published, destinations, answers }`.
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
        let mut builder = builder;
        if !self.tags.is_empty() {
            for row in self.tags.split(|word| word == ";") {
                let tag = Tag::parse(row).map_err(|error| CommandError::from_error(&error))?;
                builder = builder.tag(tag);
            }
        }
        if let Some(seconds) = self.created_at {
            builder = builder.custom_created_at(Timestamp::from_secs(seconds));
        }
        publish_in(session, scope, builder).await
    }
}

/// Publishes the builder under `scope` and returns once the publication is
/// terminal: `{ event_id, event, published, destinations, answers }`. The one
/// publishing door of every command, whether the destinations are named
/// relays or a protocol's own (a group's host).
pub async fn publish_in(
    session: &Session,
    scope: Scope,
    event: impl Into<EventInput>,
) -> Result<Output, CommandError> {
    let handle = session
        .fava()
        .scoped(scope)
        .map_err(|error| CommandError::from_error(&error))?;
    let publication = handle
        .publish(event)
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
        ("event", event_output(state.event())),
        ("published", state.published().into()),
        (
            "destinations",
            Output::List(state.destinations().map(Into::into).collect()),
        ),
        ("answers", Output::List(answers)),
    ]))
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
        wait_until(live, |results| Ok(self.answered(results))).await
    }
}
