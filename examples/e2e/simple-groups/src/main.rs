//! The simple-groups REPL: NIP-29 groups on their host relays. Manage a group, post
//! one event into several, watch group state and saved-group lists, and check what
//! each relay sent.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Subcommand};
use e2e_repl::{
    AccountCommand, CommandError, Commands, EventCommand, KeyCommand, Output, Session,
    event_output, publish_in, sent_by, wait_until,
};
use fava::{Fava, Subscription};
use fava_live::Live;
use fava_publications::EventBuilderExt;
use fava_simple_groups::{
    MetadataEdit, SimpleGroup, SimpleGroupState, SimpleGroupUser, create_group, edit_metadata,
    events_in, put_users, saved_by, scope as group_scope, state_of,
};
use nostr::prelude::{EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl};

/// The fixture's control socket answers within this.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Subcommand)]
enum GroupApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Events of any kind, published as and read for accounts.
    #[command(subcommand)]
    Event(EventCommand),
    /// NIP-29 groups: management, posting, state, saved lists and provenance.
    #[command(subcommand)]
    Group(GroupCommand),
}

impl Commands for GroupApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
            Self::Group(command) => command.run(session).await,
        }
    }
}

/// A group: its id, then its host relay.
#[derive(Args, Clone)]
struct GroupArg {
    /// The group id.
    id: String,
    /// The group's host relay.
    relay: String,
    /// Further hosts of this same group ID. Repeat for each selected host.
    #[arg(long = "on-relay")]
    on_relays: Vec<String>,
}

impl GroupArg {
    fn group(&self) -> Result<SimpleGroup, CommandError> {
        SimpleGroup::new(
            &self.id,
            std::iter::once(&self.relay).chain(&self.on_relays),
        )
        .map_err(|error| CommandError::from_error(&error))
    }
}

/// `--group <id> <relay>` pairs, each a group.
fn pairs(words: &[String]) -> Result<Vec<SimpleGroup>, CommandError> {
    words
        .chunks(2)
        .map(|pair| {
            SimpleGroup::new(&pair[0], [&pair[1]]).map_err(|error| CommandError::from_error(&error))
        })
        .collect()
}

#[derive(Subcommand)]
enum GroupCommand {
    /// Creates a group at its host (kind 9007), signed as the current account.
    Create {
        #[command(flatten)]
        group: GroupArg,
    },
    /// Edits a group's metadata (kind 9002).
    Metadata {
        #[command(flatten)]
        group: GroupArg,
        /// The new name.
        #[arg(long)]
        name: Option<String>,
        /// The new description.
        #[arg(long)]
        about: Option<String>,
    },
    /// Puts users into a group (kind 9000) with the same roles each.
    #[command(name = "put-user")]
    PutUser {
        #[command(flatten)]
        group: GroupArg,
        /// The users.
        #[arg(required = true)]
        users: Vec<PublicKey>,
        /// A role each user gets. Repeat.
        #[arg(long)]
        role: Vec<String>,
    },
    /// Publishes one event of a kind into every group given: one `h` tag each, sent
    /// to each group's host.
    Post {
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// A group to post into: its id, then its host relay. Repeat.
        #[arg(long, num_args = 2, value_names = ["ID", "RELAY"], required = true)]
        group: Vec<String>,
    },
    /// Opens `state_of` for a group if the session holds none, then waits until the
    /// each selected host has metadata (with the name and member given, if any):
    /// `{ states: [{ relay, metadata_id, metadata_author, name, members }], revision }`.
    State {
        #[command(flatten)]
        group: GroupArg,
        /// Wait until the metadata has this name.
        #[arg(long)]
        name: Option<String>,
        /// Wait until this key is a member.
        #[arg(long)]
        member: Option<PublicKey>,
        /// Read what is shown now, without waiting.
        #[arg(long)]
        now: bool,
    },
    /// Drops the session's `state_of` for a group and waits until its selected hosts
    /// are no longer connected, so a new operation connects anew.
    Release {
        #[command(flatten)]
        group: GroupArg,
    },
    /// Opens `events_in` for a group if the session holds none, then waits until the
    /// selected hosts answered the request and, given an event, until it is the one event shown
    /// and its signature verifies: `{ events }`.
    Content {
        #[command(flatten)]
        group: GroupArg,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// Wait until this event is the only one shown.
        #[arg(long)]
        event: Option<EventId>,
    },
    /// Waits for the relay's NIP-11 document and returns `{ relay, self }`: the
    /// document's `self` key, or null while it has none with `--absent`.
    #[command(name = "host-key")]
    HostKey {
        /// The relay.
        relay: RelayUrl,
        /// Wait until the document has no `self`, instead of one.
        #[arg(long)]
        absent: bool,
    },
    /// Asks only the relay for an event: `{ relay, event, sent }`, whether it sent it.
    #[command(name = "sent-by")]
    SentBy {
        /// The relay.
        relay: RelayUrl,
        /// The event.
        event: EventId,
    },
    /// Opens `saved_by` for an author if the session holds none, then waits until it
    /// shows exactly the groups given, and after the revision given:
    /// `{ revision, groups }`.
    Saved {
        /// The author whose kind-10009 list it is.
        author: PublicKey,
        /// A group the list must show: its id, then its host relay. Repeat.
        #[arg(long, num_args = 2, value_names = ["ID", "RELAY"])]
        group: Vec<String>,
        /// Fail unless the revision is greater than this one.
        #[arg(long)]
        after: Option<u64>,
    },
    /// Tells the relay fixture to serve `self` in its NIP-11 document, through its
    /// control socket. Fixture lifecycle only; every read stays a fava2 call.
    #[command(name = "enable-host-key")]
    EnableHostKey {
        /// The fixture's control socket path.
        socket: String,
    },
}

/// What the session keeps across lines: its live operations, by what they watch.
#[derive(Default)]
struct Groups {
    states: BTreeMap<SimpleGroup, Live<Vec<SimpleGroupState>>>,
    contents: BTreeMap<SimpleGroup, Subscription>,
    saved: BTreeMap<PublicKey, Live<BTreeSet<SimpleGroup>>>,
}

/// Publishes an event that is not a management event into `groups`: one `h` tag
/// each, sent to each group's host. A management builder already carries its
/// group's `h` tag.
async fn post_into(
    session: &Session,
    groups: &[SimpleGroup],
    mut builder: EventBuilder,
) -> Result<Output, CommandError> {
    for group in groups {
        builder = builder
            .tag_value(group.clone())
            .map_err(|error| CommandError::from_error(&error))?;
    }
    publish_in(session, group_scope(groups), builder).await
}

impl GroupCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Create { group } => {
                let group = group.group()?;
                publish_in(session, group_scope([&group]), create_group(&group)).await
            }
            Self::Metadata { group, name, about } => {
                let group = group.group()?;
                let edit = edit_metadata(
                    &group,
                    MetadataEdit {
                        name,
                        about,
                        ..MetadataEdit::default()
                    },
                );
                publish_in(session, group_scope([&group]), edit).await
            }
            Self::PutUser { group, users, role } => {
                let group = group.group()?;
                let users = users
                    .into_iter()
                    .map(|user| SimpleGroupUser::new(user, role.clone()));
                let put = put_users(&group, users);
                publish_in(session, group_scope([&group]), put).await
            }
            Self::Post {
                content,
                kind,
                group,
            } => {
                let groups = pairs(&group)?;
                let post = EventBuilder::new(Kind::from(kind), content);
                post_into(session, &groups, post).await
            }
            Self::State {
                group,
                name,
                member,
                now,
            } => {
                let group = group.group()?;
                let states = session.state::<Groups>().state_op(&fava, &group)?;
                let level = if now {
                    states.level()
                } else {
                    wait_until(states, |states| {
                        Ok(group.relays.iter().all(|relay| {
                            states
                                .iter()
                                .find(|state| state.group == group && &state.relay == relay)
                                .is_some_and(|state| {
                                    state.metadata.as_ref().is_some_and(|metadata| {
                                        name.as_ref().is_none_or(|name| {
                                            metadata.value.name.as_ref() == Some(name)
                                        })
                                    }) && member.is_none_or(|member| {
                                        state
                                            .members
                                            .as_ref()
                                            .is_some_and(|members| members.value.contains(&member))
                                    })
                                })
                        }))
                    })
                    .await?
                };
                let states = level
                    .value()
                    .iter()
                    .map(|state| {
                        let metadata = state.metadata.as_ref();
                        let members = state
                            .members
                            .as_ref()
                            .map(|members| members.value.clone())
                            .unwrap_or_default();
                        Output::record([
                            ("relay", (&state.relay).into()),
                            ("metadata_id", metadata.map(|state| state.event.id).into()),
                            (
                                "metadata_author",
                                metadata.map(|state| state.event.pubkey).into(),
                            ),
                            (
                                "name",
                                metadata.and_then(|state| state.value.name.clone()).into(),
                            ),
                            ("members", members.into()),
                        ])
                    })
                    .collect();
                Ok(Output::record([
                    ("states", Output::List(states)),
                    ("revision", level.revision().into()),
                ]))
            }
            Self::Release { group } => {
                let group = group.group()?;
                let held = session.state::<Groups>().states.remove(&group);
                if held.is_none() {
                    return Err(CommandError::new(format!(
                        "no state is open for {}: run /group state first",
                        group.id
                    )));
                }
                drop(held);
                for relay in &group.relays {
                    let mut connected = fava.relays().relay(relay.clone(), None).connected();
                    wait_until(&mut connected, |connected| Ok(!*connected)).await?;
                }
                Ok(Output::record([
                    (
                        "relays",
                        Output::List(group.relays.iter().map(Output::from).collect()),
                    ),
                    ("connected", false.into()),
                ]))
            }
            Self::Content { group, kind, event } => {
                let group = group.group()?;
                let content =
                    session
                        .state::<Groups>()
                        .content_op(&fava, &group, Kind::from(kind))?;
                let mut live = content.live();
                let level = wait_until(&mut live, |results| {
                    if let Some(error) = &results.error {
                        return Err(CommandError::new(error.clone()));
                    }
                    for relay in &group.relays {
                        let Some(reply) = results.relays.get(relay) else {
                            return Ok(false);
                        };
                        if let Some(message) = &reply.closed {
                            return Err(CommandError::new(format!(
                                "{relay} closed the REQ: {message:?}"
                            )));
                        }
                        if !reply.eosed {
                            return Ok(false);
                        }
                    }
                    Ok(event.is_none_or(|id| {
                        results.events.len() == 1
                            && results
                                .events
                                .get(&id)
                                .is_some_and(|record| record.event().verify_signature())
                    }))
                })
                .await?;
                let mut records: Vec<_> = level.value().events.values().collect();
                records.sort_by_key(|record| (record.event().created_at, record.event().id));
                let events: Vec<Output> = records
                    .into_iter()
                    .map(|record| event_output(record.event()))
                    .collect();
                Ok(Output::record([("events", Output::List(events))]))
            }
            Self::HostKey { relay, absent } => {
                let mut document = fava.relays().relay(relay.clone(), None).nip11();
                let level = wait_until(&mut document, |state| match state {
                    None => Ok(false),
                    Some(Err(reason)) => Err(CommandError::new(reason.clone())),
                    Some(Ok(document)) => Ok(document.self_key.is_none() == absent),
                })
                .await?;
                let key = level
                    .value()
                    .as_ref()
                    .and_then(|state| state.as_ref().ok())
                    .and_then(|document| document.self_key);
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("self", key.into()),
                ]))
            }
            Self::SentBy { relay, event } => {
                let sent = sent_by(&fava, &relay, Filter::new().id(event)).await?;
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("event", event.into()),
                    ("sent", sent.iter().any(|sent| sent.id == event).into()),
                ]))
            }
            Self::Saved {
                author,
                group,
                after,
            } => {
                let wanted: BTreeSet<SimpleGroup> = pairs(&group)?.into_iter().collect();
                let saved = session.state::<Groups>().saved_op(&fava, author)?;
                let level = wait_until(saved, |saved| Ok(*saved == wanted)).await?;
                if let Some(after) = after
                    && level.revision() <= after
                {
                    return Err(CommandError::new(format!(
                        "the saved groups did not change after revision {after}: revision {}",
                        level.revision()
                    )));
                }
                let groups = level
                    .value()
                    .iter()
                    .map(|group| {
                        Output::record([
                            ("id", group.id.as_str().into()),
                            (
                                "relays",
                                Output::List(group.relays.iter().map(Output::from).collect()),
                            ),
                        ])
                    })
                    .collect();
                Ok(Output::record([
                    ("revision", level.revision().into()),
                    ("groups", Output::List(groups)),
                ]))
            }
            Self::EnableHostKey { socket } => {
                let control = |error: std::io::Error| CommandError::from_error(&error);
                let mut stream = UnixStream::connect(&socket).map_err(control)?;
                stream
                    .set_read_timeout(Some(CONTROL_TIMEOUT))
                    .map_err(control)?;
                stream
                    .set_write_timeout(Some(CONTROL_TIMEOUT))
                    .map_err(control)?;
                stream.write_all(b"enable-self\n").map_err(control)?;
                stream.flush().map_err(control)?;
                let mut response = String::new();
                BufReader::new(stream)
                    .read_line(&mut response)
                    .map_err(control)?;
                if response.trim_end() != "self-enabled" {
                    return Err(CommandError::new(format!(
                        "the fixture returned {:?}, expected self-enabled",
                        response.trim_end()
                    )));
                }
                Ok(Output::record([("self_enabled", true.into())]))
            }
        }
    }
}

impl Groups {
    fn state_op(
        &mut self,
        fava: &Fava,
        group: &SimpleGroup,
    ) -> Result<&mut Live<Vec<SimpleGroupState>>, CommandError> {
        match self.states.entry(group.clone()) {
            Entry::Occupied(held) => Ok(held.into_mut()),
            Entry::Vacant(slot) => Ok(slot.insert(
                state_of(fava, BTreeSet::from([group.clone()]))
                    .map_err(|error| CommandError::from_error(&error))?,
            )),
        }
    }

    fn content_op(
        &mut self,
        fava: &Fava,
        group: &SimpleGroup,
        kind: Kind,
    ) -> Result<&Subscription, CommandError> {
        match self.contents.entry(group.clone()) {
            Entry::Occupied(held) => Ok(held.into_mut()),
            Entry::Vacant(slot) => Ok(slot.insert(
                events_in(
                    fava,
                    BTreeSet::from([group.clone()]),
                    Filter::new().kind(kind),
                )
                .map_err(|error| CommandError::from_error(&error))?,
            )),
        }
    }

    fn saved_op(
        &mut self,
        fava: &Fava,
        author: PublicKey,
    ) -> Result<&mut Live<BTreeSet<SimpleGroup>>, CommandError> {
        match self.saved.entry(author) {
            Entry::Occupied(held) => Ok(held.into_mut()),
            Entry::Vacant(slot) => Ok(slot.insert(
                saved_by(fava, Live::fixed(BTreeSet::from([author])))
                    .map_err(|error| CommandError::from_error(&error))?,
            )),
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<GroupApp>()
}
