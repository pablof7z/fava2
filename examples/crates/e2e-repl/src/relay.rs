//! `/relay`: a relay's NIP-11 document, what it sends, and the state of the relay pool.

use std::sync::Arc;

use clap::Subcommand;
use fava::Fava;
use fava_event_store::EventCache;
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl, Timestamp};
use fava_relay::{ReqState, RelaySubscription};

use crate::{
    Binding, CommandError, Output, Session, parse_public_key, subscribe_on, wait_for_events,
    wait_until,
};

/// `/relay`, shared by each REPL that reads relays or inspects the pool.
#[derive(Subcommand)]
pub enum RelayCommand {
    /// Waits for the relay's NIP-11 document: `{ relay, name }`.
    Document {
        /// The relay.
        relay: RelayUrl,
    },
    /// What the relay itself sends for a filter, read once it has sent EOSE:
    /// `{ relay, events: [{ id, created_at, occurrences }] }`.
    Sent {
        /// The relay to ask, and only it.
        relay: RelayUrl,
        /// Only this event.
        #[arg(long)]
        id: Option<EventId>,
        /// Only this kind.
        #[arg(long)]
        kind: Option<u16>,
        /// Only this author's events.
        #[arg(long, value_parser = parse_public_key)]
        author: Option<PublicKey>,
        /// Only events created within this many seconds before now.
        #[arg(long)]
        within_seconds: Option<u64>,
        /// At most this many events.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Every relay the pool holds: `[{ relay, account, connected }]`. Creates nothing.
    List,
    /// One relay the pool holds: `{ relay, account, connected, subscriptions }`, each
    /// subscription `{ id, filters, holders, state, message, eose }`. Fails, creating nothing,
    /// when the pool holds no relay for that URL and account.
    Show {
        /// The relay.
        relay: RelayUrl,
        /// The account the relay requires; none when absent.
        #[arg(long, value_parser = parse_public_key)]
        account: Option<PublicKey>,
    },
}

impl RelayCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Document { relay } => document(&fava, relay).await,
            Self::Sent {
                relay,
                id,
                kind,
                author,
                within_seconds,
                limit,
            } => {
                let mut filter = Filter::new();
                if let Some(id) = id {
                    filter = filter.id(id);
                }
                if let Some(kind) = kind {
                    filter = filter.kind(Kind::from(kind));
                }
                if let Some(author) = author {
                    filter = filter.author(author);
                }
                if let Some(seconds) = within_seconds {
                    filter = filter.since(Timestamp::from_secs(
                        Timestamp::now().as_secs().saturating_sub(seconds),
                    ));
                }
                if let Some(limit) = limit {
                    filter = filter.limit(limit);
                }
                let (sent, mut records) = subscribe_on(&fava, relay.clone(), filter);
                let level = wait_for_events(&sent, &mut records, |_, _| true).await?;
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    (
                        "events",
                        listed_events(level.value().iter(), session.event_cache().as_ref()),
                    ),
                ])
                .into())
            }
            Self::List => {
                let relays = fava.relays().relays().snapshot();
                Ok(Output::List(
                    relays
                        .iter()
                        .map(|((url, account), relay)| {
                            Output::record([
                                ("relay", url.into()),
                                ("account", (*account).into()),
                                ("connected", (*relay.connected().snapshot()).into()),
                            ])
                        })
                        .collect(),
                )
                .into())
            }
            Self::Show { relay, account } => {
                let relays = fava.relays().relays().snapshot();
                let held = relays.get(&(relay.clone(), account)).ok_or_else(|| {
                    CommandError::new(format!(
                        "the pool holds no relay for {relay} and {}",
                        account.map_or_else(|| "no account".to_owned(), |key| key.to_string())
                    ))
                })?;
                let subscriptions = held
                    .subscriptions()
                    .snapshot()
                    .iter()
                    .map(subscription_output)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("account", account.into()),
                    ("connected", (*held.connected().snapshot()).into()),
                    ("subscriptions", Output::List(subscriptions)),
                ])
                .into())
            }
        }
    }
}

async fn document(fava: &Fava, relay: RelayUrl) -> Result<Binding, CommandError> {
    let mut document = fava.relays().relay(relay.clone(), None).nip11();
    let level = wait_until(&mut document, |state| match state {
        None => Ok(false),
        Some(Ok(_)) => Ok(true),
        Some(Err(reason)) => Err(CommandError::new(format!(
            "the NIP-11 request failed: {reason}"
        ))),
    })
    .await?;
    let name = level
        .value()
        .as_ref()
        .and_then(|state| state.as_ref().ok())
        .and_then(|document| document.fields.get("name"))
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    Ok(Output::record([("relay", (&relay).into()), ("name", name.into())]).into())
}

fn subscription_output(subscription: &RelaySubscription) -> Result<Output, CommandError> {
    let (state, message) = match &subscription.progress.state {
        ReqState::Pending => ("pending", None),
        ReqState::Active => ("active", None),
        ReqState::Closed(message) => ("closed", Some(message.clone())),
    };
    let filters = subscription
        .filters
        .iter()
        .map(|filter| {
            Output::from_json(
                serde_json::to_value(filter).map_err(|error| CommandError::from_error(&error))?,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Output::record([
        ("id", subscription.id.clone().into()),
        ("filters", Output::List(filters)),
        ("holders", (subscription.holders as u64).into()),
        ("state", state.into()),
        ("message", message.into()),
        ("eose", subscription.progress.eose.into()),
    ]))
}

/// Events as `{ id, created_at, occurrences }`, each with the relays the cache saw it on.
pub fn listed_events<'a>(
    records: impl IntoIterator<Item = &'a Arc<Event>>,
    cache: &dyn EventCache,
) -> Output {
    let mut records: Vec<_> = records.into_iter().collect();
    records.sort_by_key(|record| (record.created_at, record.id));
    Output::List(
        records
            .into_iter()
            .map(|event| {
                let relays = cache
                    .query(&[Filter::new().id(event.id)])
                    .first()
                    .map(|held| held.relays.clone())
                    .unwrap_or_default();
                Output::record([
                    ("id", event.id.into()),
                    ("created_at", event.created_at.as_secs().into()),
                    (
                        "occurrences",
                        Output::List(relays.iter().map(Into::into).collect()),
                    ),
                ])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use fava_relay::ReqProgress;

    use super::*;

    #[test]
    fn a_subscription_reads_as_id_filters_holders_state_message_and_eose() {
        let subscription = RelaySubscription {
            id: "fava-3".into(),
            filters: vec![Filter::new().kind(Kind::TEXT_NOTE)],
            holders: 2,
            progress: ReqProgress {
                state: ReqState::Closed("auth-required".into()),
                eose: false,
            },
        };
        assert_eq!(
            subscription_output(&subscription).unwrap().to_json(),
            serde_json::json!({
                "id": "fava-3",
                "filters": [{"kinds": [1]}],
                "holders": 2,
                "state": "closed",
                "message": "auth-required",
                "eose": false,
            })
        );
    }
}
