//! The engine: modes, prompting, the deadline, the session and the built-in commands.

use std::any::{Any as AnyValue, TypeId};
use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::future::Future;
use std::io::{self, IsTerminal, Write};
use std::marker::PhantomData;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use clap::error::ErrorKind;
use clap::{Command, FromArgMatches, Subcommand};
use fava::{Fava, Stores};
use fava_accounts::{Accounts, AccountsSnapshot};
use fava_event_store_sqlite::SqliteEventStore;
use fava_live::Live;
use fava_publications::MemoryUnpublishedQueue;
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use nostr::prelude::{PublicKey, ToBech32};

use crate::event::Feed;
use crate::input::{Reader, Script, Terminal};
use crate::line::{self, Variables, Word};
use crate::output::{CommandError, Output};

/// No command runs longer than this, whatever it does.
const DEADLINE: Duration = Duration::from_secs(30);

static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

/// The session's current account, readable by a policy that is built before
/// the session's `Fava` exists.
#[derive(Clone)]
pub struct CurrentAccount(Arc<OnceLock<Accounts>>);

impl CurrentAccount {
    /// The current account, or `None` while there is none or the session is
    /// still being built.
    pub fn get(&self) -> Option<PublicKey> {
        self.0.get().and_then(Accounts::current_account)
    }
}

/// The NIP-42 policy of a REPL that supplies none of its own: a relay's
/// challenge is answered as the account it requires, else as the current
/// account, and declined with neither.
struct AsCurrentAccount(CurrentAccount);

impl AuthenticationPolicy for AsCurrentAccount {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let account = challenge.required_account.or_else(|| self.0.get());
        Box::pin(async move {
            account.map_or(AuthenticationDecision::Decline, |account| {
                AuthenticationDecision::Authenticate { account }
            })
        })
    }
}

/// An app's own commands: one clap `Subcommand` enum for the whole vertical.
pub trait Commands: Subcommand + Send + 'static {
    /// Runs the command; its whole result is rendered and bound by the engine.
    fn run(
        self,
        session: &mut Session,
    ) -> impl Future<Output = Result<Output, CommandError>> + Send;

    /// Completes the session's `Fava` while it is built, on the runtime: an app
    /// that routes installs its routers here (`Fava::routers`). Every other app
    /// keeps the default, which returns `fava` as it is.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        Ok(fava)
    }

    /// The policy that answers relays' NIP-42 challenges, chosen while the
    /// session's `Fava` is built. The default answers as the account the relay
    /// requires, else as the current account, and declines with neither. An app
    /// that decides each challenge itself (a script answers it line by line)
    /// returns its own and keeps its half in `states`, the same values
    /// `Session::state` reads.
    fn auth_policy(current: CurrentAccount, _states: &mut States) -> impl AuthenticationPolicy {
        AsCurrentAccount(current)
    }
}

/// An app's own values that outlive a line: one `Default` value per type.
#[derive(Default)]
pub struct States(HashMap<TypeId, Box<dyn AnyValue + Send + Sync>>);

impl States {
    /// The value of type `T`, made with `Default` the first time it is asked for.
    pub fn get<T: Default + Send + Sync + 'static>(&mut self) -> &mut T {
        self.0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("the entry under a type's id holds that type")
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

/// One REPL session: the app's `Fava`, the account watches kept across lines
/// and the app's own state.
pub struct Session {
    fava: Fava,
    watches: BTreeMap<u64, Live<AccountsSnapshot>>,
    feeds: BTreeMap<u64, Feed>,
    /// One value per type, made on first use.
    state: States,
    /// Watches and feeds share one numbering.
    last_watch: u64,
    shut_down: bool,
    store: PathBuf,
}

impl Session {
    /// Assembles the session's `Fava` over a per-process temporary event store.
    pub(crate) fn new<C: Commands>() -> Result<Self, Box<dyn Error>> {
        let store = std::env::temp_dir().join(format!(
            "fava2-e2e-repl-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        let event_store: SqliteEventStore = SqliteEventStore::create(&store, Default::default())?;
        let accounts = Arc::new(OnceLock::new());
        let mut state = States::default();
        let fava = Fava::builder(Stores {
            event_cache: event_store,
            unpublished_queue: MemoryUnpublishedQueue::new(),
        })
        .auth_policy(C::auth_policy(
            CurrentAccount(Arc::clone(&accounts)),
            &mut state,
        ))
        .build()?;
        let fava = C::configure(fava)?;
        let _ = accounts.set(fava.accounts().clone());
        Ok(Self {
            fava,
            watches: BTreeMap::new(),
            feeds: BTreeMap::new(),
            state,
            last_watch: 0,
            shut_down: false,
            store,
        })
    }

    /// The app's `Fava`.
    pub fn fava(&self) -> &Fava {
        &self.fava
    }

    /// The app's own state of type `T`, kept across lines and made with
    /// `Default` the first time it is asked for. It is dropped when the
    /// session ends, before `Fava` shuts down.
    pub fn state<T: Default + Send + Sync + 'static>(&mut self) -> &mut T {
        self.state.get()
    }

    /// The terminal prompt: the current account, shortened, or `fava`.
    fn prompt(&self) -> String {
        self.fava
            .accounts()
            .snapshot()
            .current()
            .and_then(|account| account.to_bech32().ok())
            .map_or_else(|| "fava".to_owned(), |npub| format!("{}…", &npub[..12]))
    }

    /// Keeps `watch` past this line and returns the number later lines name it by.
    pub(crate) fn add_watch(&mut self, watch: Live<AccountsSnapshot>) -> u64 {
        self.last_watch += 1;
        self.watches.insert(self.last_watch, watch);
        self.last_watch
    }

    /// The watch under `number`.
    pub(crate) fn watch(
        &mut self,
        number: u64,
    ) -> Result<&mut Live<AccountsSnapshot>, CommandError> {
        self.watches
            .get_mut(&number)
            .ok_or_else(|| CommandError::new(format!("no account watch {number}")))
    }

    /// Keeps `feed` past this line and returns the number later lines name it by.
    pub(crate) fn add_feed(&mut self, feed: Feed) -> u64 {
        self.last_watch += 1;
        self.feeds.insert(self.last_watch, feed);
        self.last_watch
    }

    /// The feed under `number`.
    pub(crate) fn feed(&mut self, number: u64) -> Result<&mut Feed, CommandError> {
        self.feeds
            .get_mut(&number)
            .ok_or_else(|| CommandError::new(format!("no event feed {number}")))
    }

    /// Stops keeping the watch under `number`.
    pub(crate) fn remove_watch(&mut self, number: u64) {
        self.watches.remove(&number);
    }

    async fn shutdown(&mut self) {
        if !self.shut_down {
            self.shut_down = true;
            self.fava.shutdown().await;
        }
    }

    /// Ends the session: drops every watch, then shuts `Fava` down unless
    /// `/shutdown` already did.
    async fn finish(mut self) {
        self.watches.clear();
        self.feeds.clear();
        self.state.clear();
        self.shutdown().await;
        let _ = std::fs::remove_file(&self.store);
    }
}

// Commands every REPL has.
#[derive(Subcommand)]
enum Builtin {
    /// Fails unless the two arguments have the same text.
    Expect {
        /// The value read.
        actual: String,
        /// The value it must equal.
        expected: String,
    },
    /// Runs the rest of the line, which must fail, and returns its message.
    #[command(name = "expect-failure")]
    ExpectFailure {
        /// A command line, starting with `/`.
        #[arg(num_args = 1.., trailing_var_arg = true, allow_hyphen_values = true)]
        line: Vec<String>,
    },
    /// Shuts the app's `Fava` down; the session keeps reading lines.
    Shutdown,
}

#[derive(Subcommand)]
enum Any<C: Subcommand> {
    #[command(flatten)]
    Builtin(Builtin),
    #[command(flatten)]
    App(C),
}

/// What a line produced.
enum Reply {
    /// No result to print or bind.
    Silent,
    /// Help text, printed as it is.
    Help(String),
    Result(Output),
}

struct Repl<C> {
    session: Session,
    variables: Variables,
    command: Command,
    app: PhantomData<fn() -> C>,
}

type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// The clap command tree of an app: the built-ins and its own commands.
fn command_tree<C: Commands>() -> Command {
    let mut command = Any::<C>::augment_subcommands(
        Command::new("")
            .no_binary_name(true)
            .subcommand_required(true)
            .disable_version_flag(true)
            .about("One command per line, starting with `/`.")
            .override_usage("/<command> [arguments]"),
    );
    command.build();
    command
}

impl<C: Commands> Repl<C> {
    fn new(session: Session) -> Self {
        Self {
            session,
            variables: Variables::default(),
            command: command_tree::<C>(),
            app: PhantomData,
        }
    }

    async fn line(&mut self, text: &str, reader: &mut Reader) -> Result<Reply, CommandError> {
        let Some(parsed) = line::parse(text)? else {
            return Ok(Reply::Silent);
        };
        let reply = self.words(parsed.words, reader).await?;
        if let (Some(name), Reply::Result(output)) = (parsed.binding, &reply) {
            self.variables.bind(name, output.clone());
        }
        Ok(reply)
    }

    fn words<'a>(
        &'a mut self,
        words: Vec<Word>,
        reader: &'a mut Reader,
    ) -> Pending<'a, Result<Reply, CommandError>> {
        Box::pin(async move {
            let Some(name) = words
                .first()
                .filter(|word| !word.quoted)
                .and_then(|word| word.text.strip_prefix('/'))
                .filter(|name| !name.is_empty())
            else {
                return Err(CommandError::new("a command starts with `/`"));
            };
            let name = name.to_owned();
            if name == "expect-failure" {
                return self.expect_failure(words[1..].to_vec(), reader).await;
            }
            let mut argv = vec![name];
            for word in &words[1..] {
                argv.push(
                    self.variables
                        .resolve(word, &|name| std::env::var(name).ok())?,
                );
            }
            self.dispatch(argv, reader).await
        })
    }

    async fn expect_failure(
        &mut self,
        inner: Vec<Word>,
        reader: &mut Reader,
    ) -> Result<Reply, CommandError> {
        if inner.is_empty() {
            return Err(CommandError::new("missing the command line to run"));
        }
        match self.words(inner, reader).await {
            Ok(_) => Err(CommandError::new(
                "the line was expected to fail and succeeded",
            )),
            Err(error) => Ok(Reply::Result(Output::record([(
                "message",
                error.message().into(),
            )]))),
        }
    }

    async fn dispatch(
        &mut self,
        mut argv: Vec<String>,
        reader: &mut Reader,
    ) -> Result<Reply, CommandError> {
        let mut asked = false;
        let matches = loop {
            let error = match self.command.clone().try_get_matches_from(&argv) {
                Ok(matches) => break matches,
                Err(error) => error,
            };
            match error.kind() {
                ErrorKind::DisplayHelp => return Ok(Reply::Help(error.to_string())),
                ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand if reader.interactive() => {
                    return Ok(Reply::Help(error.to_string()));
                }
                ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    let path = subcommand_path(&self.command, &argv);
                    return Err(CommandError::new(format!("/{path}: missing a subcommand")));
                }
                ErrorKind::MissingRequiredArgument => {
                    let (path, missing) = missing(&self.command, &argv);
                    if missing.is_empty() {
                        return Err(clap_error(&error));
                    }
                    if !reader.interactive() || asked {
                        let names: Vec<&str> =
                            missing.iter().map(|item| item.name.as_str()).collect();
                        return Err(CommandError::new(format!(
                            "/{path}: missing {}",
                            names.join(", ")
                        )));
                    }
                    asked = true;
                    for item in missing {
                        let answer = reader.answer(&item.name).await.ok_or_else(|| {
                            CommandError::new(format!("/{path}: missing {}", item.name))
                        })?;
                        if item.option {
                            argv.push(format!("--{}", item.name));
                        }
                        argv.push(answer);
                    }
                }
                _ => return Err(clap_error(&error)),
            }
        };
        let path = subcommand_path(&self.command, &argv);
        let command = Any::<C>::from_arg_matches(&matches)
            .map_err(|error| CommandError::new(error.to_string()))?;
        let outcome = tokio::time::timeout(DEADLINE, async {
            match command {
                Any::Builtin(Builtin::Expect { actual, expected }) => {
                    Self::expect(actual, &expected)
                }
                Any::Builtin(Builtin::ExpectFailure { .. }) => {
                    unreachable!("`/expect-failure` is run before its words are parsed")
                }
                Any::Builtin(Builtin::Shutdown) => {
                    self.session.shutdown().await;
                    Ok(Output::Null)
                }
                Any::App(command) => command.run(&mut self.session).await,
            }
        })
        .await;
        match outcome {
            Ok(result) => result.map(Reply::Result),
            Err(_) => Err(CommandError::new(format!(
                "/{path}: did not finish within the {} s command deadline",
                DEADLINE.as_secs()
            ))),
        }
    }

    fn expect(actual: String, expected: &str) -> Result<Output, CommandError> {
        if actual == expected {
            return Ok(Output::Text(actual));
        }
        Err(CommandError::new(format!(
            "expected {expected}, got {actual}"
        )))
    }
}

/// The names a line of clap words gives, down to the deepest subcommand.
fn subcommand_path(command: &Command, words: &[String]) -> String {
    walk(command, words).0
}

fn walk<'a>(command: &'a Command, words: &'a [String]) -> (String, &'a Command, &'a [String]) {
    let mut command = command;
    let mut rest = words;
    let mut path = Vec::new();
    while let Some((first, tail)) = rest.split_first() {
        let Some(sub) = command.find_subcommand(first) else {
            break;
        };
        path.push(sub.get_name().to_owned());
        command = sub;
        rest = tail;
    }
    (path.join(" "), command, rest)
}

struct Missing {
    name: String,
    option: bool,
}

/// Which required arguments of the deepest subcommand the words leave out.
fn missing(command: &Command, words: &[String]) -> (String, Vec<Missing>) {
    let (path, command, rest) = walk(command, words);
    let mut given = Vec::new();
    let mut positionals = 0;
    let mut rest = rest.iter();
    while let Some(word) = rest.next() {
        if let Some(long) = word.strip_prefix("--") {
            let (long, inline) = long
                .split_once('=')
                .map_or((long, false), |(long, _)| (long, true));
            given.push(long.to_owned());
            let takes_value = command
                .get_arguments()
                .find(|arg| arg.get_long() == Some(long))
                .is_some_and(|arg| arg.get_action().takes_values());
            if takes_value && !inline {
                rest.next();
            }
        } else {
            positionals += 1;
        }
    }
    let mut missing = Vec::new();
    for (index, arg) in command.get_positionals().enumerate() {
        if arg.is_required_set() && index >= positionals {
            missing.push(Missing {
                name: arg.get_id().to_string(),
                option: false,
            });
        }
    }
    for arg in command.get_arguments().filter(|arg| !arg.is_positional()) {
        let Some(long) = arg.get_long() else {
            continue;
        };
        if arg.is_required_set() && !given.iter().any(|name| name == long) {
            missing.push(Missing {
                name: long.to_owned(),
                option: true,
            });
        }
    }
    (path, missing)
}

/// clap's message without its usage block.
fn clap_error(error: &clap::Error) -> CommandError {
    let text = error.to_string();
    let first = text.split("\n\n").next().unwrap_or(&text);
    CommandError::new(first.trim().trim_start_matches("error: ").to_owned())
}

/// Runs the app's REPL on standard input and returns the exit status.
///
/// A terminal runs interactively. Any other input runs as a script: each
/// command line is echoed, and the run stops at the first failure.
pub fn run<C: Commands>() -> ExitCode {
    let reader = if io::stdin().is_terminal() {
        Reader::spawn(Terminal::new(command_tree::<C>()))
    } else {
        Reader::spawn(Script(io::BufReader::new(io::stdin())))
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let passed = runtime.block_on(async {
        // fava2 starts its tasks when it is built, so it is built on the runtime.
        match Session::new::<C>() {
            Ok(session) => drive::<C>(session, reader, &mut io::stdout(), &mut io::stderr()).await,
            Err(error) => {
                eprintln!("error: {error}");
                false
            }
        }
    });
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Reads lines until the input ends or, in a script, a line fails.
async fn drive<C: Commands>(
    session: Session,
    mut reader: Reader,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> bool {
    let interactive = reader.interactive();
    let styled = reader.styled();
    let mut repl = Repl::<C>::new(session);
    let mut number = 0;
    let mut passed = true;
    while let Some(text) = reader.line(&repl.session.prompt()).await {
        number += 1;
        let is_command = !text.trim().is_empty() && !text.trim_start().starts_with('#');
        if !interactive && is_command {
            let _ = writeln!(out, "> {text}");
        }
        match repl.line(&text, &mut reader).await {
            Ok(Reply::Silent) => {}
            Ok(Reply::Help(help)) => {
                let _ = writeln!(out, "{}", help.trim_end());
            }
            Ok(Reply::Result(output)) if styled => {
                let _ = writeln!(out, "{}", output.render_styled());
            }
            Ok(Reply::Result(output)) => {
                let _ = writeln!(out, "{}", output.render());
            }
            Err(error) if styled => {
                let _ = writeln!(err, "\x1b[1;31merror:\x1b[0m \x1b[31m{error}\x1b[0m");
            }
            Err(error) if interactive => {
                let _ = writeln!(err, "error: {error}");
            }
            Err(error) => {
                let _ = writeln!(err, "line {number}: {error}");
                passed = false;
            }
        }
        let _ = out.flush();
        let _ = err.flush();
        if !passed {
            break;
        }
    }
    repl.session.finish().await;
    passed
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use crate::input::Input;

    use super::*;

    #[derive(Subcommand)]
    enum Test {
        /// Returns its text.
        Say { text: String },
        /// Needs an option.
        Label {
            #[arg(long)]
            label: String,
        },
        /// Takes a positional.
        Keep { value: String },
        /// Fails.
        Boom,
        /// Never finishes.
        Hang,
    }

    impl Commands for Test {
        async fn run(self, _session: &mut Session) -> Result<Output, CommandError> {
            match self {
                Self::Say { text } => Ok(Output::record([("text", text.into())])),
                Self::Label { label } => Ok(Output::record([("label", label.into())])),
                Self::Keep { value } => Ok(value.into()),
                Self::Boom => Err(CommandError::new("Boom")),
                Self::Hang => std::future::pending().await,
            }
        }
    }

    struct TestInput {
        lines: VecDeque<String>,
        answers: VecDeque<String>,
        interactive: bool,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Input for TestInput {
        fn interactive(&self) -> bool {
            self.interactive
        }

        fn line(&mut self, _label: &str) -> Option<String> {
            self.lines.pop_front()
        }

        fn answer(&mut self, name: &str) -> Option<String> {
            self.asked.lock().unwrap().push(name.to_owned());
            self.answers.pop_front()
        }
    }

    struct Outcome {
        passed: bool,
        out: String,
        err: String,
        asked: Vec<String>,
    }

    async fn play(interactive: bool, lines: &[&str], answers: &[&str]) -> Outcome {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let reader = Reader::spawn(TestInput {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            interactive,
            asked: Arc::clone(&asked),
        });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let passed =
            drive::<Test>(Session::new::<Test>().unwrap(), reader, &mut out, &mut err).await;
        Outcome {
            passed,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            asked: asked.lock().unwrap().clone(),
        }
    }

    async fn script(lines: &[&str]) -> Outcome {
        play(false, lines, &[]).await
    }

    #[tokio::test]
    async fn a_passing_script_echoes_each_command_and_exits_cleanly() {
        let outcome = script(&[
            "# a comment",
            "",
            "$a = /say hello",
            "/expect $a.text hello",
        ])
        .await;
        assert!(outcome.passed);
        assert_eq!(
            outcome.out,
            "> $a = /say hello\n{\"text\":\"hello\"}\n> /expect $a.text hello\n\"hello\"\n"
        );
        assert_eq!(outcome.err, "");
    }

    #[tokio::test]
    async fn a_failing_line_ends_the_script() {
        let outcome = script(&["/say one", "/boom", "/say three"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 2: Boom"), "{}", outcome.err);
        assert!(!outcome.out.contains("three"));
    }

    #[tokio::test]
    async fn a_failed_command_leaves_the_old_value() {
        let mut repl = Repl::<Test>::new(Session::new::<Test>().unwrap());
        let mut reader = Reader::spawn(TestInput {
            lines: VecDeque::new(),
            answers: VecDeque::new(),
            interactive: false,
            asked: Arc::default(),
        });
        repl.line("$a = /say one", &mut reader).await.unwrap();
        assert!(repl.line("$a = /boom", &mut reader).await.is_err());
        assert!(repl.line("/expect $a.text one", &mut reader).await.is_ok());
        assert!(repl.line("$b = /boom", &mut reader).await.is_err());
        assert!(repl.line("/expect $b.text one", &mut reader).await.is_err());
        repl.session.finish().await;
    }

    #[tokio::test]
    async fn a_script_omitting_a_positional_or_an_option_fails_naming_it() {
        let outcome = script(&["/say"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("missing text"), "{}", outcome.err);
        assert!(outcome.asked.is_empty());
        let outcome = script(&["/label"]).await;
        assert!(outcome.err.contains("missing label"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_person_is_asked_for_a_positional_and_an_option() {
        let outcome = play(true, &["/say", "/label"], &["hi", "tag"]).await;
        assert!(outcome.passed);
        assert_eq!(outcome.out, "{\"text\":\"hi\"}\n{\"label\":\"tag\"}\n");
        assert_eq!(outcome.asked, vec!["text".to_owned(), "label".to_owned()]);
    }

    #[tokio::test]
    async fn an_interactive_error_shows_and_reading_continues() {
        let outcome = play(true, &["/boom", "/say after"], &[]).await;
        assert!(outcome.passed);
        assert!(outcome.err.starts_with("error: Boom"));
        assert!(outcome.out.contains("after"));
    }

    #[tokio::test]
    async fn expect_returns_its_value_and_a_mismatch_shows_both() {
        let outcome = script(&["/expect a a", "/expect a b"]).await;
        assert!(outcome.out.contains("\"a\""));
        assert!(outcome.err.starts_with("line 2: expected b, got a"));
        assert!(!outcome.passed);
    }

    #[tokio::test]
    async fn an_expected_failure_binds_its_message_and_a_success_fails() {
        let outcome = script(&[
            "$e = /expect-failure /boom",
            "/expect $e.message Boom",
            "/expect-failure /expect $nobody.x 1",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["/expect-failure /say hi"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("expected to fail"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_that_never_finishes_fails_naming_the_deadline() {
        let outcome = script(&["/hang", "/say later"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 1: /hang"), "{}", outcome.err);
        assert!(outcome.err.contains("30 s command deadline"));
        assert!(!outcome.out.contains("later"));
    }

    #[tokio::test]
    async fn an_unknown_command_and_help_are_clap_s() {
        let outcome = script(&["/nothing"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("nothing"), "{}", outcome.err);
        let outcome = script(&["/help"]).await;
        assert!(outcome.passed);
        assert!(outcome.out.contains("expect-failure"), "{}", outcome.out);
    }

    #[tokio::test]
    async fn app_state_is_kept_per_type_across_calls() {
        let mut session = Session::new::<Test>().unwrap();
        *session.state::<Vec<u8>>() = vec![7];
        assert_eq!(*session.state::<String>(), "");
        assert_eq!(*session.state::<Vec<u8>>(), vec![7]);
        session.finish().await;
    }

    #[tokio::test]
    async fn account_watches_are_reached_by_number() {
        let mut session = Session::new::<Test>().unwrap();
        let accounts = session.fava().accounts();
        let first = session.add_watch(accounts.live());
        assert_eq!(first, 1);
        assert!(session.watch(first).is_ok());
        let error = session.watch(99).err().unwrap();
        assert!(error.message().contains("99"));
        session.remove_watch(first);
        let error = session.watch(first).err().unwrap();
        assert!(error.message().contains('1'));
        let second = session.add_watch(accounts.live());
        assert!(second > first);
        assert!(session.watch(first).is_err());
        assert!(session.watch(second).is_ok());
        session.finish().await;
    }
}
