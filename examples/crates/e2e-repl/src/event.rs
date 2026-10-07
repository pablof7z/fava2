//! The commands every vertical mounts to publish and read events of any kind: `/event`.

use std::collections::BTreeSet;

use clap::{Args, Subcommand};
use fava::{LiveFilter, Request, Results, Scope, Sources};
use fava_live::{Level, Live};
use nostr::prelude::{EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl};

use crate::args::{PublishArgs, ReadArgs, publish_in};
use crate::output::{CommandError, Output, event_output};
use crate::run::Session;
use crate::signed::signed_event;

/// A subscription the session keeps across lines, with the relays it waits on.
pub(crate) struct Feed {
    live: Live<Results>,
    read: ReadArgs,
}

/// `/event`: any kind, never a default one.
#[derive(Subcommand)]
pub enum EventCommand {
    /// Publishes an event as the current account and returns the publication once
    /// every destination answered.
    Publish {
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        #[command(flatten)]
        publish: PublishArgs,
    },
    /// Publishes an event signed earlier (`/account sign`, `/signed create`) exactly as
    /// signed, whoever its author is, and returns the publication once every destination
    /// answered.
    #[command(name = "publish-signed")]
    PublishSigned {
        /// The event id `/account sign` or `/signed create` returned.
        event_id: EventId,
        /// A relay to publish to. Give one or more.
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
    /// Hands an event signed earlier to the event level as local (`Fava::accept`) without
    /// publishing it: `{ id, author, kind, created_at, content }`.
    #[command(name = "accept-signed")]
    AcceptSigned {
        /// The event id `/account sign` or `/signed create` returned.
        event_id: EventId,
    },
    /// Counts the events the event level holds, published or not, that match the
    /// filters given (`Fava::count`). Every filter is optional; none counts all.
    Count {
        /// Only this kind.
        #[arg(long)]
        kind: Option<u16>,
        /// Only this author's events.
        #[arg(long)]
        author: Option<PublicKey>,
    },
    /// Reads the newest event of a kind: `{ id, author, kind, created_at, content }` or null.
    Read {
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// Only this author's events.
        #[arg(long)]
        author: Option<PublicKey>,
        #[command(flatten)]
        read: ReadArgs,
    },
    /// Keeps a subscription to the current account's events of a kind past this
    /// line; it follows the account across a switch. Returns its number.
    Follow(Follow),
    /// Waits for a followed subscription's next change and rereads it.
    Changed {
        /// The number `/event follow` returned.
        watch: u64,
    },
}

/// `/event follow`
#[derive(Args)]
pub struct Follow {
    /// The event kind.
    #[arg(long)]
    kind: u16,
    #[command(flatten)]
    read: ReadArgs,
}

impl EventCommand {
    /// Runs the command.
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Publish {
                content,
                kind,
                publish,
            } => {
                publish
                    .publish(session, EventBuilder::new(Kind::from(kind), content))
                    .await
            }
            Self::PublishSigned { event_id, relays } => {
                let event = signed_event(session, event_id)?;
                let scope = Scope {
                    sources: Sources {
                        exclusive_relays: fava::Update::set(Some(relays.into_iter().collect())),
                        ..Sources::default()
                    },
                    ..Scope::default()
                };
                publish_in(session, scope, event).await
            }
            Self::AcceptSigned { event_id } => {
                let event = signed_event(session, event_id)?;
                session
                    .fava()
                    .accept(event.clone())
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(event_output(&event))
            }
            Self::Count { kind, author } => {
                let mut filter = Filter::new();
                if let Some(kind) = kind {
                    filter = filter.kind(Kind::from(kind));
                }
                if let Some(author) = author {
                    filter = filter.author(author);
                }
                let count = session
                    .fava()
                    .count(&[filter])
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(count.into())
            }
            Self::Read { kind, author, read } => {
                let mut filter = Filter::new().kind(Kind::from(kind));
                if let Some(author) = author {
                    filter = filter.author(author);
                }
                Ok(read
                    .newest(session, filter)
                    .await?
                    .map_or(Output::Null, |event| event_output(&event)))
            }
            Self::Follow(Follow { kind, read }) => {
                let current = session
                    .fava()
                    .accounts()
                    .live()
                    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
                let filter =
                    LiveFilter::from(Filter::new().kind(Kind::from(kind))).authors(current);
                let mut live = read.subscribe(session, Request::new([filter]))?;
                let level = read.settled(&mut live).await?;
                let number = session.add_feed(Feed { live, read });
                Ok(feed_result(number, &level))
            }
            Self::Changed { watch } => {
                let Feed { live, read } = session.feed(watch)?;
                // A closed subscription ends the wait; the level still reads.
                let _ = live.changed().await;
                let level = read.settled(live).await?;
                Ok(feed_result(watch, &level))
            }
        }
    }
}

fn feed_result(number: u64, level: &Level<Results>) -> Output {
    let mut records: Vec<_> = level.value().events.values().collect();
    records.sort_by_key(|record| (record.event().created_at, record.event().id));
    Output::record([
        ("watch", number.into()),
        ("revision", level.revision().into()),
        (
            "events",
            Output::List(
                records
                    .into_iter()
                    .map(|record| event_output(record.event()))
                    .collect(),
            ),
        ),
    ])
}
