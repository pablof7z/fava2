//! The reactive feed's REPL: the current account feeds its follow list, whose
//! authors feed their saved groups, and each group's state.

use std::collections::BTreeSet;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Subcommand};
use e2e_repl::{
    AccountCommand, CommandError, Commands, EventCommand, KeyCommand, Output, ScopeCommand,
    Session, wait_until,
};
use fava::{Fava, Request, Scope, Source, Sources};
use fava_follows::{followed_keys, follows};
use fava_live::Live;
use fava_simple_groups::{SimpleGroup, SimpleGroupState, saved_by, state_of};
use nostr::prelude::{Event, Filter, Kind, PublicKey, RelayUrl};

const SAVED_GROUPS: Kind = Kind::Custom(10009);

type GroupSet = BTreeSet<(String, RelayUrl)>;

#[derive(Subcommand)]
enum FeedApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Events of any kind, published as and read for accounts.
    #[command(subcommand)]
    Event(EventCommand),
    /// What operations ask by default.
    #[command(subcommand)]
    Scope(ScopeCommand),
    /// The feed: follows, saved groups and group state of the current account.
    #[command(subcommand)]
    Feed(FeedCommand),
}

impl Commands for FeedApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
            Self::Scope(command) => command.run(session).await,
            Self::Feed(command) => command.run(session).await,
        }
    }
}

#[derive(Subcommand)]
enum FeedCommand {
    /// Composes the feed from the current account, live: the account feeds
    /// `follows`, whose keys feed `saved_by`.
    Open,
    /// Waits for the saved groups to equal the groups given, replaces the
    /// group-state operation with one over that fixed list, and waits for its
    /// groups and the relays' connections to equal the ones given: `{ revision,
    /// groups, connections }`, the groups in the order given.
    Level(Level),
    /// Checks that relays sent what the feed shows: the discovery relay the
    /// current account's follow list and the followed authors' saved lists, and
    /// each group's host the metadata shown for it.
    Provenance {
        /// The relay that holds follow lists and saved-group lists.
        #[arg(long)]
        discovery: RelayUrl,
    },
}

#[derive(Args)]
struct Level {
    /// A group the feed must show: its id, then its host relay. Repeat.
    #[arg(long, num_args = 2, value_names = ["ID", "RELAY"])]
    group: Vec<String>,
    /// A relay `Fava` must hold a connection to. Repeat.
    #[arg(long)]
    connected: Vec<RelayUrl>,
    /// A relay `Fava` must not hold a connection to. Repeat.
    #[arg(long)]
    disconnected: Vec<RelayUrl>,
}

/// The live composition and the current fixed-group state operation.
struct Chain {
    followed: Live<BTreeSet<PublicKey>>,
    saved: Live<BTreeSet<SimpleGroup>>,
    states: Option<Live<Vec<SimpleGroupState>>>,
}

#[derive(Default)]
struct FeedState(Option<Chain>);

impl FeedCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Open => {
                let state = session.state::<FeedState>();
                if state.0.is_some() {
                    return Err(CommandError::new("a feed is already open"));
                }
                let selected = fava
                    .accounts()
                    .live()
                    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
                let followed =
                    follows(&fava, selected).map_err(|error| CommandError::from_error(&error))?;
                let saved = saved_by(&fava, followed.clone())
                    .map_err(|error| CommandError::from_error(&error))?;
                state.0 = Some(Chain {
                    followed,
                    saved,
                    states: None,
                });
                Ok(Output::record([("open", true.into())]))
            }
            Self::Level(level) => level.run(&fava, chain(session)?).await,
            Self::Provenance { discovery } => provenance(&fava, chain(session)?, &discovery).await,
        }
    }
}

fn chain(session: &mut Session) -> Result<&mut Chain, CommandError> {
    session
        .state::<FeedState>()
        .0
        .as_mut()
        .ok_or_else(|| CommandError::new("no feed is open: run /feed open"))
}

impl Level {
    async fn run(self, fava: &Fava, chain: &mut Chain) -> Result<Output, CommandError> {
        let wanted = self.wanted_groups()?;
        wait_until(&mut chain.saved, |saved| {
            Ok(saved_group_set(saved) == wanted.iter().cloned().collect::<GroupSet>())
        })
        .await?;
        // Each level explicitly replaces the group-state operation from a saved-list
        // snapshot, making its relay demand fixed for that operation.
        drop(chain.states.take());
        let states = chain.states.insert(
            state_of(fava, chain.saved.snapshot().as_ref().clone())
                .map_err(|error| CommandError::from_error(&error))?,
        );
        let wanted_set: GroupSet = wanted.iter().cloned().collect();
        let level = wait_until(states, |states| Ok(group_set(states) == wanted_set)).await?;

        let relays: Vec<(&RelayUrl, bool)> = self
            .connected
            .iter()
            .map(|relay| (relay, true))
            .chain(self.disconnected.iter().map(|relay| (relay, false)))
            .collect();
        let mut connections = Live::fixed(
            relays
                .iter()
                .map(|(relay, _)| fava.relays().relay((*relay).clone(), None).connected())
                .collect::<Vec<_>>(),
        )
        .all();
        wait_until(&mut connections, |connected| {
            Ok(connected
                .iter()
                .zip(&relays)
                .all(|(connected, (_, wanted))| **connected == *wanted))
        })
        .await?;

        let shown = level.value();
        let groups = wanted
            .iter()
            .map(|(id, relay)| {
                let state = shown
                    .iter()
                    .find(|state| state.group.id.as_str() == id && &state.group.relay == relay)
                    .ok_or_else(|| CommandError::new(format!("{id} vanished from the feed")))?;
                let metadata = state.metadata.as_ref();
                Ok(Output::record([
                    ("id", id.as_str().into()),
                    ("relay", relay.into()),
                    ("metadata_id", metadata.map(|state| state.event.id).into()),
                    (
                        "metadata_author",
                        metadata.map(|state| state.event.pubkey).into(),
                    ),
                    (
                        "name",
                        metadata.and_then(|state| state.value.name.clone()).into(),
                    ),
                ]))
            })
            .collect::<Result<Vec<_>, CommandError>>()?;
        Ok(Output::record([
            ("revision", level.revision().into()),
            ("groups", Output::List(groups)),
            (
                "connections",
                Output::List(
                    relays
                        .iter()
                        .map(|(relay, connected)| {
                            Output::record([
                                ("relay", (*relay).into()),
                                ("connected", (*connected).into()),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]))
    }

    fn wanted_groups(&self) -> Result<Vec<(String, RelayUrl)>, CommandError> {
        self.group
            .chunks(2)
            .map(|pair| {
                let relay = pair[1]
                    .parse::<RelayUrl>()
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok((pair[0].clone(), relay))
            })
            .collect()
    }
}

fn group_set(states: &[SimpleGroupState]) -> GroupSet {
    states
        .iter()
        .map(|state| {
            (
                state.group.id.as_str().to_owned(),
                state.group.relay.clone(),
            )
        })
        .collect()
}

fn saved_group_set(groups: &BTreeSet<SimpleGroup>) -> GroupSet {
    groups
        .iter()
        .map(|group| (group.id.as_str().to_owned(), group.relay.clone()))
        .collect()
}

fn saved_rows(event: &Event) -> GroupSet {
    event
        .tags
        .iter()
        .map(|tag| tag.as_slice())
        .filter(|row| row.first().is_some_and(|name| name == "group"))
        .filter_map(|row| Some((row.get(1)?.clone(), row.get(2)?.parse::<RelayUrl>().ok()?)))
        .collect()
}

/// What reaches a subscription asking only `relay`, up to its EOSE.
async fn sent_by(
    fava: &Fava,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Vec<Arc<Event>>, CommandError> {
    let subscription = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .map_err(|error| CommandError::from_error(&error))?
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

async fn provenance(
    fava: &Fava,
    chain: &Chain,
    discovery: &RelayUrl,
) -> Result<Output, CommandError> {
    let selected = fava
        .accounts()
        .current_account()
        .ok_or_else(|| CommandError::new("no account is selected"))?;
    let states = chain
        .states
        .as_ref()
        .ok_or_else(|| CommandError::new("no level was settled: run /feed level"))?
        .snapshot();
    let followed = chain.followed.snapshot();

    let lists = sent_by(
        fava,
        discovery,
        Filter::new().kind(Kind::ContactList).author(selected),
    )
    .await?;
    let newest = lists.iter().max_by_key(|list| list.created_at);
    let sent_follows = newest
        .map(|list| followed_keys(list).into_iter().collect::<BTreeSet<_>>())
        .unwrap_or_default();
    if &sent_follows != followed.as_ref() {
        return Err(CommandError::new(format!(
            "discovery sent follows {sent_follows:?}, the chain follows {followed:?}"
        )));
    }

    let mut saved = GroupSet::new();
    if !followed.is_empty() {
        let lists = sent_by(
            fava,
            discovery,
            Filter::new()
                .kind(SAVED_GROUPS)
                .authors(followed.iter().copied()),
        )
        .await?;
        for author in followed.iter() {
            if let Some(list) = lists
                .iter()
                .filter(|list| list.pubkey == *author)
                .max_by_key(|list| list.created_at)
            {
                saved.extend(saved_rows(list));
            }
        }
    }
    if saved != group_set(&states) {
        return Err(CommandError::new(format!(
            "discovery sent saved groups {saved:?}, the chain shows {:?}",
            group_set(&states)
        )));
    }

    for state in states.iter() {
        let metadata = state.metadata.as_ref().ok_or_else(|| {
            CommandError::new(format!("{} has state but no metadata", state.group.id))
        })?;
        let sent = sent_by(
            fava,
            &state.group.relay,
            Filter::new().id(metadata.event.id),
        )
        .await?;
        if !sent.iter().any(|event| event.id == metadata.event.id) {
            return Err(CommandError::new(format!(
                "{} did not send the metadata shown for {}",
                state.group.relay, state.group.id
            )));
        }
    }
    Ok(Output::record([
        ("selected", selected.into()),
        (
            "follows",
            Output::List(followed.iter().map(|key| (*key).into()).collect()),
        ),
        ("groups", (states.len() as u64).into()),
    ]))
}

fn main() -> ExitCode {
    e2e_repl::run::<FeedApp>()
}
