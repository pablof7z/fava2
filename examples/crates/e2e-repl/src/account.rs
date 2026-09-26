//! The commands every vertical mounts: `/key` and `/account`.

use std::sync::Arc;

use clap::Subcommand;
use fava::{Scope, Update};
use fava_accounts::AccountsSnapshot;
use fava_live::Level;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind, PublicKey, ToBech32};

use crate::output::{CommandError, Output, event_output};
use crate::run::Session;
use crate::signed::Signed;

/// `/key`
#[derive(Subcommand)]
pub enum KeyCommand {
    /// Generates a key pair: `{ public_key, secret_key, public_key_hex }`. Tags
    /// name a key in hex.
    Generate,
}

impl KeyCommand {
    /// Runs the command.
    pub async fn run(self, _session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Generate => {
                let keys = Keys::generate();
                let secret = keys
                    .secret_key()
                    .to_bech32()
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([
                    ("public_key", keys.public_key().into()),
                    ("secret_key", secret.into()),
                    ("public_key_hex", keys.public_key().to_hex().into()),
                ]))
            }
        }
    }
}

/// `/account`: the `Accounts` transitions and reads, named after their methods.
#[derive(Subcommand)]
pub enum AccountCommand {
    /// Attaches a local signer for a secret key without selecting it.
    #[command(name = "add-signer")]
    AddSigner {
        /// The secret key, as nsec or hex.
        secret_key: String,
    },
    /// Makes an account known without a signer.
    Add {
        /// The account, as npub or hex.
        public_key: PublicKey,
    },
    /// Makes a known account current.
    Select {
        /// The account, as npub or hex.
        public_key: PublicKey,
    },
    /// Leaves no account current and keeps every account.
    #[command(name = "clear-current")]
    ClearCurrent,
    /// Removes an account and its signer; clears the current account if it was that one.
    Remove {
        /// The account, as npub or hex.
        public_key: PublicKey,
    },
    /// Reads the current account, the accounts and the revision. With `--account`,
    /// `accounts` holds only that account, so a script reads its `can_sign` at index 0.
    List {
        /// Show only this account.
        #[arg(long)]
        account: Option<PublicKey>,
    },
    /// Keeps a live view of the accounts past this line; returns its number.
    Watch,
    /// Waits for a watch's next change and rereads the accounts.
    Changed {
        /// The watch number `/account watch` returned.
        watch: u64,
    },
    /// Signs a new event without publishing it and keeps it by id, so
    /// `/event publish-signed` can publish it later.
    Sign {
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// Sign as this account instead of the current one.
        #[arg(long = "as")]
        account: Option<PublicKey>,
    },
}

impl AccountCommand {
    /// Runs the command.
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let accounts = session.fava().accounts();
        match self {
            Self::AddSigner { secret_key } => {
                let keys =
                    Keys::parse(&secret_key).map_err(|error| CommandError::from_error(&error))?;
                let added = accounts.add_signer(Arc::new(LocalSigner::new(keys)));
                let public_key = added.map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("public_key", public_key.into())]))
            }
            Self::Add { public_key } => {
                let added = accounts.add_account(public_key);
                added.map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("public_key", public_key.into())]))
            }
            Self::Select { public_key } => {
                let selected = accounts.select_account(public_key);
                selected.map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("current", public_key.into())]))
            }
            Self::ClearCurrent => {
                let cleared = accounts.clear_current_account();
                cleared.map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("current", Output::Null)]))
            }
            Self::Remove { public_key } => {
                let removed = accounts.remove_account(public_key);
                removed.map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("public_key", public_key.into())]))
            }
            Self::List { account } => Ok(Output::Record(level_fields(
                &accounts.live().level(),
                account,
            ))),
            Self::Watch => {
                let live = accounts.live();
                let level = live.level();
                let number = session.add_watch(live);
                Ok(watch_result(number, &level))
            }
            Self::Changed { watch } => {
                let live = session.watch(watch)?;
                // A closed producer ends the wait; the level still reads.
                let _ = live.changed().await;
                let level = live.level();
                if level.is_closed() {
                    session.remove_watch(watch);
                }
                Ok(watch_result(watch, &level))
            }
            Self::Sign {
                content,
                kind,
                account,
            } => {
                let scope = Scope {
                    account: account.map_or(Update::Inherit, |account| Update::set(Some(account))),
                    ..Scope::default()
                };
                let handle = session
                    .fava()
                    .scoped(scope)
                    .map_err(|error| CommandError::from_error(&error))?;
                let builder = EventBuilder::new(Kind::from(kind), content);
                let event = handle
                    .sign(builder)
                    .map_err(|error| CommandError::from_error(&error))?;
                Signed::keep(session, &event);
                Ok(event_output(&event))
            }
        }
    }
}

fn level_fields(level: &Level<AccountsSnapshot>, only: Option<PublicKey>) -> Vec<(String, Output)> {
    let snapshot = level.value();
    vec![
        ("revision".to_owned(), level.revision().into()),
        ("current".to_owned(), snapshot.current().into()),
        (
            "accounts".to_owned(),
            Output::List(
                snapshot
                    .accounts()
                    .iter()
                    .filter(|account| only.is_none_or(|only| account.public_key() == only))
                    .map(|account| {
                        Output::record([
                            ("public_key", account.public_key().into()),
                            ("can_sign", account.can_sign().into()),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]
}

fn watch_result(number: u64, level: &Level<AccountsSnapshot>) -> Output {
    let mut fields = vec![("watch".to_owned(), number.into())];
    fields.extend(level_fields(level, None));
    fields.push(("closed".to_owned(), level.is_closed().into()));
    Output::Record(fields)
}
