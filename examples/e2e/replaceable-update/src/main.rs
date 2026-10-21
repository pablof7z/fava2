//! The replaceable-update REPL: edit a follow list from the record the app selected, and
//! publish the complete edit later, whatever replaced the list in between.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Subcommand};
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, ScopeCommand, Session,
    event_output, tags_output, wait_until,
};
use fava::{Scope, Sources, Subscription, Update};
use fava_event_model::EventRecord;
use fava_follows::{follow, unfollow};
use nostr::prelude::{EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl, Tag, Timestamp};

#[derive(Args)]
struct PublicationOptions {
    #[arg(long = "relay", required = true)]
    relays: Vec<RelayUrl>,
    #[arg(long)]
    created_at: Option<u64>,
}

impl PublicationOptions {
    fn publish(self, session: &Session, mut builder: EventBuilder) -> Result<Output, CommandError> {
        if let Some(at) = self.created_at {
            builder = builder.custom_created_at(Timestamp::from_secs(at));
        }
        let scoped = session.fava().scoped(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(self.relays.into_iter().collect())),
                ..Default::default()
            },
            ..Default::default()
        });
        let signed = scoped
            .sign(builder)
            .map_err(|e| CommandError::from_error(&e))?;
        let output = event_output(&signed);
        let event_id = signed.id;
        let publication = scoped
            .publish(EventRecord::new(Arc::new(signed.into()), BTreeMap::new()))
            .map_err(|e| CommandError::from_error(&e))?;
        Ok(Output::record([
            ("event_id", event_id.into()),
            ("event", output),
            ("publication", publication.to_string().into()),
        ]))
    }
}

#[derive(Subcommand)]
enum EventCommand {
    Publish {
        content: String,
        #[arg(long)]
        kind: u16,
        #[arg(long, num_args = 1..)]
        tags: Vec<String>,
        #[command(flatten)]
        options: PublicationOptions,
    },
}
impl EventCommand {
    fn run(self, session: &Session) -> Result<Output, CommandError> {
        let Self::Publish {
            content,
            kind,
            tags,
            options,
        } = self;
        let mut builder = EventBuilder::new(Kind::from(kind), content);
        for row in tags.split(|word| word == ";") {
            if !row.is_empty() {
                builder = builder.tag(Tag::parse(row).map_err(|e| CommandError::from_error(&e))?);
            }
        }
        options.publish(session, builder)
    }
}

#[derive(Subcommand)]
enum UpdateApp {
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
    /// Follow lists and edits of them.
    #[command(subcommand)]
    Follow(FollowCommand),
}

impl Commands for UpdateApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session),
            Self::Scope(command) => command.run(session).await,
            Self::Follow(command) => command.run(session).await,
        }
    }
}

#[derive(Subcommand)]
enum FollowCommand {
    /// Opens an author's kind-3 subscription if needed, waits
    /// until the event given is the one list shown, signed, and returns it.
    Winner {
        /// The author whose follow list it is.
        author: PublicKey,
        /// The event that must be the one list shown.
        event: EventId,
    },
    /// Builds the edit `follow` makes of the list shown for an author, adding keys
    /// (a new list when none is shown): `{ edit, content, tags }`.
    Add {
        /// The author whose list is edited; `/follow winner` opened it.
        author: PublicKey,
        /// The keys to add.
        #[arg(required = true)]
        keys: Vec<PublicKey>,
    },
    /// Builds the edit `unfollow` makes of the list shown for an author, removing
    /// keys: `{ edit, content, tags }`.
    Remove {
        /// The author whose list is edited; `/follow winner` opened it.
        author: PublicKey,
        /// The keys to remove.
        #[arg(required = true)]
        keys: Vec<PublicKey>,
    },
    /// Publishes a built edit as it was built, whatever the list has become since.
    Publish {
        /// The number `/follow add` or `/follow remove` returned.
        edit: u64,
        #[command(flatten)]
        publish: PublicationOptions,
    },
}

/// The follow-list subscriptions opened, by author, and the edits built.
#[derive(Default)]
struct Follows {
    lists: BTreeMap<PublicKey, Subscription>,
    edits: BTreeMap<u64, EventBuilder>,
    last_edit: u64,
}

impl Follows {
    /// The one list shown for `author`, if any.
    fn selected(&self, author: PublicKey) -> Result<Option<EventRecord>, CommandError> {
        let lists = self.lists.get(&author).ok_or_else(|| {
            CommandError::new("that author's list is not followed: run /follow winner first")
        })?;
        let results = lists.records().snapshot();
        let mut shown = results.iter();
        match (shown.next(), shown.next()) {
            (None, _) => Ok(None),
            (Some(record), None) => Ok(Some(record.clone())),
            (Some(_), Some(_)) => Err(CommandError::new("several lists are shown")),
        }
    }

    fn keep(&mut self, edit: EventBuilder) -> Output {
        self.last_edit += 1;
        let output = Output::record([
            ("edit", self.last_edit.into()),
            ("content", edit.content.as_str().into()),
            ("tags", tags_output(&edit.tags)),
        ]);
        self.edits.insert(self.last_edit, edit);
        output
    }
}

impl FollowCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Winner { author, event } => {
                let fava = session.fava().clone();
                let follows = session.state::<Follows>();
                if let Entry::Vacant(slot) = follows.lists.entry(author) {
                    let lists = fava
                        .default()
                        .subscribe(Filter::new().kind(Kind::ContactList).author(author));
                    slot.insert(lists);
                }
                let mut live = follows.lists[&author].records();
                let level = wait_until(&mut live, |results| {
                    match results.iter().find(|record| record.id() == event) {
                        Some(_) if results.len() != 1 => Err(CommandError::new(
                            "the follow-list subscription shows several winners",
                        )),
                        Some(record) => Ok(record.event().sig.is_some()
                            && record.relays().values().any(Option::is_some)),
                        None => Ok(false),
                    }
                })
                .await?;
                let record = level
                    .value()
                    .iter()
                    .find(|record| record.id() == event)
                    .unwrap();
                Ok(event_output(
                    &record
                        .event()
                        .to_signed_event()
                        .expect("observed event is signed"),
                ))
            }
            Self::Add { author, keys } => {
                let follows = session.state::<Follows>();
                let selected = follows.selected(author)?;
                Ok(follows.keep(follow(
                    selected.as_ref().map(|record| record.event().as_ref()),
                    keys,
                )))
            }
            Self::Remove { author, keys } => {
                let follows = session.state::<Follows>();
                let selected = follows
                    .selected(author)?
                    .ok_or_else(|| CommandError::new("no list is shown to remove from"))?;
                Ok(follows.keep(unfollow(selected.event(), keys)))
            }
            Self::Publish { edit, publish } => {
                let built = session
                    .state::<Follows>()
                    .edits
                    .remove(&edit)
                    .ok_or_else(|| CommandError::new(format!("no built edit {edit}")))?;
                publish.publish(session, built)
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<UpdateApp>()
}
