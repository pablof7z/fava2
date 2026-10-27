//! The engine: modes, prompting, the deadline, the session and the built-in commands.

use std::any::{Any as AnyValue, TypeId};
use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::io::{self, IsTerminal, Write};
use std::marker::PhantomData;
use std::pin::Pin;
use std::process::ExitCode;
use std::time::Duration;

use crate::input::{Reader, Script, Terminal};
use crate::line::{self, Variables, Word};
use crate::output::{CommandError, Output};
use clap::error::ErrorKind;
use clap::{Command, FromArgMatches, Subcommand};
use e2e_support::MemoryPublicationStore;
use fava::Fava;
use fava_event_store::EventCache;
use fava_transport_websocket::WebSocketTransport;

/// No command runs longer than this, whatever it does.
const DEADLINE: Duration = Duration::from_secs(30);

/// An app's own commands: one clap `Subcommand` enum for the whole vertical.
pub trait Commands: Subcommand + Send + 'static {
    /// Runs the command; its whole result is rendered and bound by the engine.
    fn run(
        self,
        session: &mut Session,
    ) -> impl Future<Output = Result<Output, CommandError>> + Send;

    /// Completes the session's `Fava` while it is built. Apps needing their own
    /// setup do it here; the default keeps the assembled `Fava` unchanged.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        Ok(fava)
    }

    /// The event cache supplied while assembling the session's `Fava`.
    fn event_cache() -> Result<std::sync::Arc<dyn EventCache>, Box<dyn Error>> {
        Ok(memory_cache())
    }
}

pub(crate) fn memory_cache() -> std::sync::Arc<dyn EventCache> {
    std::sync::Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).unwrap(),
        ),
    ))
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

/// One REPL session: the app's `Fava` and its own state.
pub struct Session {
    fava: Fava,
    event_cache: std::sync::Arc<dyn EventCache>,
    /// One value per type, made on first use.
    state: States,
}

impl Session {
    /// Assembles the session's `Fava` through its current public construction path.
    pub(crate) fn new<C: Commands>() -> Result<Self, Box<dyn Error>> {
        let event_cache = C::event_cache()?;
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            event_cache.clone(),
            std::sync::Arc::new(WebSocketTransport::new()),
        )?;
        let fava = C::configure(fava)?;
        Ok(Self {
            fava,
            event_cache,
            state: States::default(),
        })
    }

    /// The app's `Fava`.
    pub fn fava(&self) -> &Fava {
        &self.fava
    }

    /// The event cache supplied when this session was assembled.
    pub fn event_cache(&self) -> &std::sync::Arc<dyn EventCache> {
        &self.event_cache
    }

    /// The app's own state of type `T`, kept across lines and made with
    /// `Default` the first time it is asked for. It is dropped when the
    /// session ends.
    pub fn state<T: Default + Send + Sync + 'static>(&mut self) -> &mut T {
        self.state.get()
    }

    /// The terminal prompt: the current account, shortened, or `fava`.
    fn prompt(&self) -> String {
        self.fava
            .accounts()
            .snapshot()
            .current()
            .map(|account| account.to_hex())
            .map_or_else(
                || "fava".to_owned(),
                |public_key| format!("{}…", &public_key[..12]),
            )
    }

    async fn finish(mut self) {
        self.state.clear();
    }
}

// Commands every REPL has.
#[derive(Subcommand)]
enum Builtin {
    /// Fails unless the comparison holds: `/expect <a> == <b>` or `/expect <a> != <b>`.
    Expect {
        /// The value read.
        actual: String,
        /// `==` or `!=`.
        #[arg(value_parser = ["==", "!="])]
        operator: String,
        /// The value compared with.
        expected: String,
    },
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
    fn new(session: Session, variables: Variables) -> Self {
        Self {
            session,
            variables,
            command: command_tree::<C>(),
            app: PhantomData,
        }
    }

    async fn line(&mut self, text: &str, reader: &mut Reader) -> Result<Reply, CommandError> {
        let Some(parsed) = line::parse(text)? else {
            return Ok(Reply::Silent);
        };
        let capture = parsed.binding.is_some();
        let reply = self.words(parsed.words, capture, reader).await?;
        if let (Some(name), Reply::Result(output)) = (parsed.binding, &reply) {
            self.variables.bind(name, output.clone());
        }
        Ok(reply)
    }

    fn words<'a>(
        &'a mut self,
        words: Vec<Word>,
        capture: bool,
        reader: &'a mut Reader,
    ) -> Pending<'a, Result<Reply, CommandError>> {
        Box::pin(async move {
            // A line of one reference prints the value it names.
            if let [word] = words.as_slice()
                && !word.text.starts_with('/')
            {
                return match self
                    .variables
                    .reference(word, &|name| std::env::var(name).ok())?
                {
                    Some(value) => Ok(Reply::Result(value)),
                    None => Err(CommandError::new(format!(
                        "`{}` is not a command or a variable",
                        word.text
                    ))),
                };
            }
            let Some(name) = words
                .first()
                .filter(|word| !word.quoted)
                .and_then(|word| word.text.strip_prefix('/'))
                .filter(|name| !name.is_empty())
            else {
                return Err(CommandError::new("a command starts with `/`"));
            };
            let name = name.to_owned();
            let mut argv = vec![name];
            for word in &words[1..] {
                argv.push(
                    self.variables
                        .resolve(word, &|name| std::env::var(name).ok())?,
                );
            }
            self.dispatch(argv, capture, reader).await
        })
    }

    async fn dispatch(
        &mut self,
        mut argv: Vec<String>,
        capture: bool,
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
                Any::Builtin(Builtin::Expect {
                    actual,
                    operator,
                    expected,
                }) => Self::expect(actual, &operator, &expected),
                // A binding captures only the app command's own failure.
                Any::App(command) => match command.run(&mut self.session).await {
                    Err(error) if capture => Ok(Output::record([
                        ("error", true.into()),
                        ("message", error.message().into()),
                    ])),
                    result => result,
                },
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

    fn expect(actual: String, operator: &str, expected: &str) -> Result<Output, CommandError> {
        match (operator, actual == expected) {
            ("==", true) | ("!=", false) => Ok(Output::Text(actual)),
            ("==", false) => Err(CommandError::new(format!(
                "expected {expected}, got {actual}"
            ))),
            _ => Err(CommandError::new(format!(
                "expected a value other than {expected}, got {actual}"
            ))),
        }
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
    let variables = Variables::default();
    let reader = if io::stdin().is_terminal() {
        Reader::spawn(Terminal::new(command_tree::<C>(), variables.clone()))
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
            Ok(session) => {
                let (mut out, mut err) = (io::stdout(), io::stderr());
                drive::<C>(session, variables, reader, &mut out, &mut err).await
            }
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
    variables: Variables,
    mut reader: Reader,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> bool {
    let interactive = reader.interactive();
    let styled = reader.styled();
    let mut repl = Repl::<C>::new(session, variables);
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
        /// Returns a list of two.
        List,
    }

    impl Commands for Test {
        async fn run(self, _session: &mut Session) -> Result<Output, CommandError> {
            match self {
                Self::Say { text } => Ok(Output::record([("text", text.into())])),
                Self::Label { label } => Ok(Output::record([("label", label.into())])),
                Self::Keep { value } => Ok(value.into()),
                Self::Boom => Err(CommandError::new("Boom")),
                Self::Hang => std::future::pending().await,
                Self::List => Ok(Output::record([("items", vec!["a", "b"].into())])),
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
        let session = Session::new::<Test>().unwrap();
        let passed = drive::<Test>(session, Variables::default(), reader, &mut out, &mut err).await;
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
            "/expect $a.text == hello",
        ])
        .await;
        assert!(outcome.passed);
        assert_eq!(
            outcome.out,
            "> $a = /say hello\n{\"text\":\"hello\"}\n> /expect $a.text == hello\n\"hello\"\n"
        );
        assert_eq!(outcome.err, "");
    }

    #[tokio::test]
    async fn a_line_of_one_reference_prints_the_value() {
        let outcome = script(&["$a = /say hello", "$a", "$a.text", "$env.NOT_SET_E2E"]).await;
        assert_eq!(
            outcome.out,
            "> $a = /say hello\n{\"text\":\"hello\"}\n> $a\n{\"text\":\"hello\"}\n> $a.text\n\"hello\"\n> $env.NOT_SET_E2E\n"
        );
        assert!(outcome.err.contains("NOT_SET_E2E"), "{}", outcome.err);
        let outcome = script(&["$nobody"]).await;
        assert!(
            outcome.err.contains("`$nobody` is not bound"),
            "{}",
            outcome.err
        );
        let outcome = script(&["$5"]).await;
        assert!(outcome.err.contains("not a command"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_failing_line_ends_the_script() {
        let outcome = script(&["/say one", "/boom", "/say three"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 2: Boom"), "{}", outcome.err);
        assert!(!outcome.out.contains("three"));
    }

    #[tokio::test]
    async fn a_failing_app_command_is_captured_by_a_binding() {
        let outcome = script(&[
            "$e = /boom",
            "/expect $e.error == true",
            "/expect $e.message == Boom",
            "$ok = /say hi",
            "/expect $ok.error == true",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 5:"), "{}", outcome.err);
        assert!(outcome.err.contains("no field `error`"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn errors_before_the_command_runs_are_never_captured() {
        for line in [
            "$e = /nothing",
            "$e = /say",
            "$e = /say $nobody.x",
            "$e = /expect a == b",
            "$e = /expect a",
            "$e = nonsense",
        ] {
            let outcome = script(&[line, "/say after"]).await;
            assert!(!outcome.passed, "{line}");
            assert!(outcome.err.starts_with("line 1:"), "{line}: {}", outcome.err);
            assert!(!outcome.out.contains("after"), "{line}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_deadline_is_never_captured() {
        let outcome = script(&["$e = /hang", "/say later"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("command deadline"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_failed_capture_replaces_the_old_value() {
        let outcome = script(&[
            "$a = /say one",
            "$a = /boom",
            "/expect $a.error == true",
            "/expect $a.text == one",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 4:"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn count_is_the_length_of_a_list() {
        let outcome = script(&[
            "$l = /list",
            "/expect $l.items.count == 2",
            "/expect $l.items.count != 3",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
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
    async fn expect_compares_with_a_required_operator() {
        let outcome = script(&["/expect a == a", "/expect a != b"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.out.contains("\"a\""));
        let outcome = script(&["/expect a == b"]).await;
        assert!(outcome.err.starts_with("line 1: expected b, got a"));
        let outcome = script(&["/expect a != a"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("other than a"), "{}", outcome.err);
        let outcome = script(&["/expect a a"]).await;
        assert!(!outcome.passed);
        let outcome = script(&["/expect a = a"]).await;
        assert!(!outcome.passed);
    }

    #[tokio::test]
    async fn expect_of_a_missing_variable_field_or_index_is_an_error() {
        for line in [
            "/expect $nobody.x == 1",
            "/expect $nobody.x != 1",
            "/expect $a.text.nope != 1",
            "/expect $a.nope != 1",
            "/expect $l.items.5 != 1",
        ] {
            let outcome = script(&["$a = /say hi", "$l = /list", line]).await;
            assert!(!outcome.passed, "{line}");
            assert!(outcome.err.starts_with("line 3:"), "{line}: {}", outcome.err);
        }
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
        assert!(outcome.out.contains("expect"), "{}", outcome.out);
    }

    #[tokio::test]
    async fn app_state_is_kept_per_type_across_calls() {
        let mut session = Session::new::<Test>().unwrap();
        *session.state::<Vec<u8>>() = vec![7];
        assert_eq!(*session.state::<String>(), "");
        assert_eq!(*session.state::<Vec<u8>>(), vec![7]);
        session.finish().await;
    }
}
