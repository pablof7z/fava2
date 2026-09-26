//! The replaceable-update REPL: edit a follow list from the record the app selected, and
//! publish the complete edit later, whatever replaced the list in between.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, CommandError, Commands, EventCommand, KeyCommand, Output, PublishArgs,
    ScopeCommand, Session, event_output, tags_output, wait_until,
};
use fava::{EventRecord, Subscription};
use fava_follows::{follow, follow_lists, unfollow};
use fava_live::Live;
use nostr::prelude::{EventBuilder, EventId, PublicKey};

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
            Self::Event(command) => command.run(session).await,
            Self::Scope(command) => command.run(session).await,
            Self::Follow(command) => command.run(session).await,
        }
    }
}

#[derive(Subcommand)]
enum FollowCommand {
    /// Follows an author's list (`follow_lists`) if it is not followed yet, waits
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
        publish: PublishArgs,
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
        let results = lists.live().snapshot();
        let mut shown = results.events.values();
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
                    let lists = follow_lists(&fava, Live::fixed(BTreeSet::from([author])))
                        .map_err(|error| CommandError::from_error(&error))?;
                    slot.insert(lists);
                }
                let mut live = follows.lists[&author].live();
                let level = wait_until(&mut live, |results| match results.events.get(&event) {
                    Some(_) if results.events.len() != 1 => Err(CommandError::new(
                        "the follow-list subscription shows several winners",
                    )),
                    Some(record) => Ok(record.event().verify_signature()),
                    None => Ok(false),
                })
                .await?;
                let record = &level.value().events[&event];
                Ok(event_output(record.event()))
            }
            Self::Add { author, keys } => {
                let follows = session.state::<Follows>();
                let selected = follows.selected(author)?;
                Ok(follows.keep(follow(selected.as_ref(), keys)))
            }
            Self::Remove { author, keys } => {
                let follows = session.state::<Follows>();
                let selected = follows
                    .selected(author)?
                    .ok_or_else(|| CommandError::new("no list is shown to remove from"))?;
                Ok(follows.keep(unfollow(&selected, keys)))
            }
            Self::Publish { edit, publish } => {
                let built = session
                    .state::<Follows>()
                    .edits
                    .remove(&edit)
                    .ok_or_else(|| CommandError::new(format!("no built edit {edit}")))?;
                publish.publish(session, built).await
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<UpdateApp>()
}
