//! The engine: modes, prompting, the deadline, the session and the built-in commands.

use std::any::{Any as AnyValue, TypeId};
use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::io::{self, IsTerminal, Write};
use std::marker::PhantomData;
use std::process::ExitCode;
use std::time::Duration;

use crate::foundation::account_output;
use crate::input::{Passwords, Reader, Script, Terminal};
use crate::line::{
    self, Argument, Json, Parsed, Part, Path, Statement, Template, Value, Variables,
};
use crate::object::{self, Binding, Edit, ObjectId, ObjectRef, ObjectTable, Objects, Operand};
use crate::output::{CommandError, Output};
use clap::error::ErrorKind;
use clap::{Command, FromArgMatches, Subcommand};
use e2e_support::MemoryPublicationStore;
use fava::Fava;
use fava_event_store::EventCache;
use fava_transport_websocket::WebSocketTransport;
use tokio::time::Instant;

/// No command runs longer than this, whatever it does.
const DEADLINE: Duration = Duration::from_secs(30);

/// An app's own commands: one clap `Subcommand` enum for the whole vertical.
pub trait Commands: Subcommand + Send + 'static {
    /// Runs the command; its whole result is rendered and bound by the engine. An ordinary
    /// result is an [`Output`] snapshot (`.into()`); an object result is a reference, printed as
    /// its current state while the binding keeps the object.
    fn run(
        self,
        session: &mut Session,
    ) -> impl Future<Output = Result<Binding, CommandError>> + Send;

    /// Completes the session's `Fava` while it is built, and may put values in the session's
    /// state (see [`install_routers`](crate::install_routers)). Apps needing their own setup do
    /// it here; the default keeps the assembled `Fava` unchanged.
    fn configure(fava: Fava, _state: &mut States) -> Result<Fava, Box<dyn Error>> {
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
    /// The module that owns each object.
    objects: ObjectTable,
    /// How a command asks for a password, once `drive` has an input to ask through.
    passwords: Option<Passwords>,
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
        let mut state = States::default();
        let fava = C::configure(fava, &mut state)?;
        Ok(Self {
            fava,
            event_cache,
            state,
            objects: ObjectTable::default(),
            passwords: None,
        })
    }

    /// Asks the person for one password, typed without echo. It fails without asking when the
    /// input has no person, and when the person cancels. Time spent here does not count against
    /// the command deadline.
    pub(crate) async fn password(&mut self) -> Result<String, CommandError> {
        let passwords = self
            .passwords
            .as_ref()
            .filter(|passwords| passwords.interactive())
            .ok_or_else(|| {
                CommandError::new("a password is needed but this input cannot ask for one")
            })?;
        passwords
            .password()
            .await
            .ok_or_else(|| CommandError::new("password entry cancelled"))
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

    /// A new object owned by the module whose state is `T`. The module keeps the object in its
    /// state under the returned id; `$` reads and edits of the object reach `T`'s [`Objects`].
    /// Objects live until the session ends.
    pub fn new_object<T: Objects>(&mut self) -> ObjectId {
        self.objects.create::<T>()
    }

    fn inspect_object(&mut self, object: ObjectId) -> Result<Output, CommandError> {
        self.objects.inspect(object)?(self, object)
    }

    fn edit_object(
        &mut self,
        object: ObjectId,
        field: &str,
        edit: Edit,
    ) -> Result<(), CommandError> {
        self.objects.edit(object)?(self, object, field, edit)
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
    /// Prints a frozen copy of what a `$` reference shows now, such as `/inspect $event1`. Bind
    /// it to keep the copy: later edits do not change it.
    Inspect {
        /// A `$` reference.
        reference: String,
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
    /// A result: `value` is what a binding keeps, `shown` what is printed.
    Result { value: Binding, shown: Output },
}

struct Repl<C> {
    session: Session,
    variables: Variables,
    command: Command,
    app: PhantomData<fn() -> C>,
}

const LINES: &str = "Lines:
  /command arguments                   runs a command
  $name = /command arguments           binds its result; an object result binds the object
  $name, $name.field.0, $list.count    prints a value; an object's fields are read now
  /command {\"json\": [1]} \"text\"        an object, an array or a string is one argument
  $name.field = <JSON or $reference>   replaces one field of an object; its result is the value
  $name.field << <JSON or $reference>  appends one item to an object's list field
  $e = <command or edit>               binds { error, message } if the command or edit fails
  \"hi ${name.field}\"                   a string interpolates `${reference}`; `\\$` is a literal `$`
  An open string, object or array, or a trailing `\\`, continues on the next line.";

/// The clap command tree of an app: the built-ins and its own commands.
fn command_tree<C: Commands>() -> Command {
    let mut command = Any::<C>::augment_subcommands(
        Command::new("")
            .no_binary_name(true)
            .subcommand_required(true)
            .disable_version_flag(true)
            .about("One command per line, starting with `/`.")
            .override_usage("/<command> [arguments]")
            .after_help(LINES),
    );
    command.build();
    command
}

/// What a binding keeps when a command or an edit fails.
fn captured(error: &CommandError) -> Binding {
    Output::record([("error", true.into()), ("message", error.message().into())]).into()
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
        let parsed = match line::parse(text)? {
            Parsed::Nothing => return Ok(Reply::Silent),
            Parsed::Unfinished => {
                return Err(CommandError::new(
                    "the input ends inside a string or container, or after a trailing `\\`",
                ));
            }
            Parsed::Line(line) => line,
        };
        // A binding captures the failure of the command or edit it binds.
        let capture = parsed.binding.is_some();
        let reply = match parsed.statement {
            Statement::Read(path) => {
                let value = self.read(&path)?;
                self.result(value)?
            }
            Statement::Edit {
                target,
                field,
                append,
                value,
            } => self.edit(&target, &field, append, value, capture)?,
            Statement::Command { name, arguments } => {
                self.command(name, arguments, capture, reader).await?
            }
        };
        if let (Some(name), Reply::Result { value, .. }) = (parsed.binding, &reply) {
            self.variables.bind(name, value.clone());
        }
        Ok(reply)
    }

    /// A result whose printed form is the value's current state.
    fn result(&mut self, value: Binding) -> Result<Reply, CommandError> {
        let shown = self.show(&value)?;
        Ok(Reply::Result { value, shown })
    }

    /// What a reference names now: a snapshot, or an object when it names a whole object.
    fn read(&mut self, path: &Path) -> Result<Binding, CommandError> {
        if path.name == "env" {
            let [variable] = path.fields.as_slice() else {
                return Err(CommandError::new(format!(
                    "`{path}`: `$env` is read as `$env.NAME`"
                )));
            };
            return std::env::var(variable)
                .map(|value| Output::Text(value).into())
                .map_err(|_| {
                    CommandError::new(format!("environment variable `{variable}` is not set"))
                });
        }
        let binding = self
            .variables
            .get(&path.name)
            .ok_or_else(|| CommandError::new(format!("`${}` is not bound", path.name)))?;
        if path.fields.is_empty() {
            return Ok(binding);
        }
        let current = self.show(&binding)?;
        Ok(line::walk(current, path)?.into())
    }

    /// A string's text with each interpolation replaced by its value: text as it is, anything
    /// else as one line of JSON.
    fn text_of(&mut self, template: &Template) -> Result<String, CommandError> {
        let mut text = String::new();
        for part in &template.0 {
            match part {
                Part::Text(part) => text.push_str(part),
                Part::Reference(path) => {
                    let binding = self.read(path)?;
                    match self.show(&binding)? {
                        Output::Text(value) => text.push_str(&value),
                        value => text.push_str(&value.render()),
                    }
                }
            }
        }
        Ok(text)
    }

    /// A JSON value with its strings interpolated.
    fn json_of(&mut self, json: &Json) -> Result<serde_json::Value, CommandError> {
        Ok(match json {
            Json::Null => serde_json::Value::Null,
            Json::Bool(value) => serde_json::Value::Bool(*value),
            Json::Number(number) => serde_json::Value::Number(number.clone()),
            Json::String(template) => serde_json::Value::String(self.text_of(template)?),
            Json::Array(items) => serde_json::Value::Array(
                items
                    .iter()
                    .map(|item| self.json_of(item))
                    .collect::<Result<_, _>>()?,
            ),
            Json::Object(members) => {
                let mut object = serde_json::Map::new();
                for (key, value) in members {
                    object.insert(self.text_of(key)?, self.json_of(value)?);
                }
                serde_json::Value::Object(object)
            }
        })
    }

    /// What a value shows now: a snapshot as it is, an object in its current state.
    fn show(&mut self, value: &Binding) -> Result<Output, CommandError> {
        match value {
            Binding::Output(output) => Ok(output.clone()),
            Binding::Reference(ObjectRef::Account(public_key)) => Ok(account_output(*public_key)),
            Binding::Reference(ObjectRef::App(object)) => self.session.inspect_object(*object),
        }
    }

    /// One clap argument: a word's text, a string's text, a container's compact JSON or a
    /// reference's value.
    fn argument(&mut self, argument: &Argument) -> Result<String, CommandError> {
        match argument {
            Argument::Text(text) => Ok(text.clone()),
            Argument::String(template) => self.text_of(template),
            Argument::Json(json) => Ok(self.json_of(json)?.to_string()),
            Argument::Reference(path) => {
                let value = self.read(path)?;
                Self::argument_text(&path.to_string(), value)
            }
        }
    }

    /// A value as one clap argument: a scalar as its text, an account as its public key, an
    /// object in the engine's private encoding.
    fn argument_text(name: &str, value: Binding) -> Result<String, CommandError> {
        match value {
            Binding::Reference(ObjectRef::Account(public_key)) => Ok(public_key.to_hex()),
            Binding::Reference(ObjectRef::App(object)) => Ok(object::encode(object)),
            Binding::Output(Output::Null) => Ok("null".to_owned()),
            Binding::Output(Output::Bool(value)) => Ok(value.to_string()),
            Binding::Output(Output::Number(value)) => Ok(value.to_string()),
            Binding::Output(Output::Text(text)) => Ok(text),
            Binding::Output(Output::Record(_)) => {
                Err(CommandError::new(format!("`{name}` is a record")))
            }
            Binding::Output(Output::List(_)) => {
                Err(CommandError::new(format!("`{name}` is a list")))
            }
        }
    }

    /// `$target.field = value` or `<<`: the object's module applies it.
    fn edit(
        &mut self,
        target: &str,
        field: &str,
        append: bool,
        value: Value,
        capture: bool,
    ) -> Result<Reply, CommandError> {
        let (object, id) = match self.variables.get(target) {
            None => {
                return Err(CommandError::new(format!("`${target}` is not bound")));
            }
            Some(Binding::Output(_)) => {
                return Err(CommandError::new(format!(
                    "`${target}` holds a result; only an object's fields can be edited"
                )));
            }
            Some(Binding::Reference(ObjectRef::Account(_))) => {
                return Err(CommandError::new(format!(
                    "`${target}` is an account; accounts have no editable fields"
                )));
            }
            Some(Binding::Reference(object @ ObjectRef::App(id))) => (object, id),
        };
        let operand = match value {
            Value::Json(json) => Operand::Value(self.json_of(&json)?),
            Value::Reference(path) => match self.read(&path)? {
                Binding::Reference(reference) => Operand::Object(reference),
                Binding::Output(output) => Operand::Value(output.to_json()),
            },
        };
        // An assignment yields what was assigned. It is made before the edit, so an operand
        // an `Output` cannot hold fails the line with the object unchanged.
        let assigned = if append {
            Ok(object.into())
        } else {
            Self::assigned(&operand)
        };
        let edit = if append {
            Edit::Append(operand)
        } else {
            Edit::Assign(operand)
        };
        let outcome = assigned.and_then(|result| {
            self.session.edit_object(id, field, edit)?;
            Ok(result)
        });
        match outcome {
            Err(error) if capture => self.result(captured(&error)),
            Err(error) => Err(error),
            Ok(result) => self.result(result),
        }
    }

    /// What an assignment yields: the value as a snapshot, or the object the operand refers to.
    fn assigned(operand: &Operand) -> Result<Binding, CommandError> {
        match operand {
            Operand::Value(json) => Ok(Output::from_json(json.clone())?.into()),
            Operand::Object(reference) => Ok((*reference).into()),
        }
    }

    async fn command(
        &mut self,
        name: String,
        arguments: Vec<Argument>,
        capture: bool,
        reader: &mut Reader,
    ) -> Result<Reply, CommandError> {
        // `/inspect` reads a reference whole, so its argument is not flattened to text first.
        let flag =
            |argument: &Argument| matches!(argument, Argument::Text(text) if text.starts_with('-'));
        if name == "inspect" && !arguments.iter().any(flag) {
            return self.inspect(&arguments, reader).await;
        }
        let mut argv = vec![name];
        for argument in &arguments {
            argv.push(self.argument(argument)?);
        }
        self.dispatch(argv, capture, reader).await
    }

    async fn inspect(
        &mut self,
        arguments: &[Argument],
        reader: &mut Reader,
    ) -> Result<Reply, CommandError> {
        let not_a_reference = || CommandError::new("/inspect reads one `$` reference");
        let path = match arguments {
            [Argument::Reference(path)] => path.clone(),
            [_] => return Err(not_a_reference()),
            [] if reader.interactive() => {
                let answer = reader
                    .answer("reference")
                    .await
                    .ok_or_else(|| CommandError::new("/inspect: missing reference"))?;
                line::reference(answer.trim()).ok_or_else(not_a_reference)?
            }
            [] => return Err(CommandError::new("/inspect: missing reference")),
            _ => return Err(not_a_reference()),
        };
        let value = self.read(&path)?;
        let shown = self.show(&value)?;
        Ok(Reply::Result {
            value: shown.clone().into(),
            shown,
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
                        // An answer that is a reference is read like one typed in a line; any
                        // other answer stays one argument, verbatim.
                        argv.push(match line::reference(answer.trim()) {
                            Some(path) => {
                                let value = self.read(&path)?;
                                Self::argument_text(&path.to_string(), value)?
                            }
                            None => answer,
                        });
                    }
                }
                _ => return Err(clap_error(&error)),
            }
        };
        let path = subcommand_path(&self.command, &argv);
        let command = Any::<C>::from_arg_matches(&matches)
            .map_err(|error| CommandError::new(error.to_string()))?;
        // Password waiting is not command time: the deadline moves by what this command waited.
        let passwords = self.session.passwords.clone();
        let waited = || passwords.as_ref().map_or(Duration::ZERO, Passwords::waited);
        let baseline = waited();
        let start = Instant::now();
        let session = &mut self.session;
        let mut work = Box::pin(async move {
            match command {
                Any::Builtin(Builtin::Expect {
                    actual,
                    operator,
                    expected,
                }) => Self::expect(actual, &operator, &expected).map(Binding::from),
                // `/inspect` with a reference never gets here.
                Any::Builtin(Builtin::Inspect { .. }) => {
                    Err(CommandError::new("`/inspect` reads one `$` reference"))
                }
                // A binding captures only the app command's own failure.
                Any::App(command) => match command.run(session).await {
                    Err(error) if capture => Ok(captured(&error)),
                    result => result,
                },
            }
        });
        let mut deadline = start + DEADLINE;
        let outcome = loop {
            match tokio::time::timeout_at(deadline, &mut work).await {
                Ok(result) => break Some(result),
                Err(_) => {
                    deadline = start + DEADLINE + waited().saturating_sub(baseline);
                    if deadline <= Instant::now() {
                        break None;
                    }
                }
            }
        };
        drop(work);
        match outcome {
            Some(result) => self.result(result?),
            None => Err(CommandError::new(format!(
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
    let text = error.to_string().replace(object::OBJECT, "object #");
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
    repl.session.passwords = Some(reader.passwords());
    let mut number = 0;
    let mut passed = true;
    while let Some(text) = reader.line(&repl.session.prompt()).await {
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        let is_command = !text.trim().is_empty() && !text.trim_start().starts_with('#');
        if !interactive && is_command {
            for line in text.split('\n') {
                let _ = writeln!(out, "> {line}");
            }
        }
        match repl.line(&text, &mut reader).await {
            Ok(Reply::Silent) => {}
            Ok(Reply::Help(help)) => {
                let _ = writeln!(out, "{}", help.trim_end());
            }
            Ok(Reply::Result { shown, .. }) if styled => {
                let _ = writeln!(out, "{}", shown.render_styled());
            }
            Ok(Reply::Result { shown, .. }) => {
                let _ = writeln!(out, "{}", shown.render());
            }
            Err(error) if styled => {
                let _ = writeln!(err, "\x1b[1;31merror:\x1b[0m \x1b[31m{error}\x1b[0m");
            }
            Err(error) if interactive => {
                let _ = writeln!(err, "error: {error}");
            }
            Err(error) => {
                let _ = writeln!(err, "line {start}: {error}");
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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use crate::input::Input;
    use fava_signer_local::LocalSigner;

    use super::*;

    use crate::{AccountCommand, parse_object};

    /// The test module's objects: JSON records edited field by field.
    #[derive(Default)]
    struct Records(std::collections::BTreeMap<ObjectId, serde_json::Value>);

    impl Objects for Records {
        fn inspect(&self, object: ObjectId) -> Result<Output, CommandError> {
            Output::from_json(self.0[&object].clone())
        }

        fn edit(&mut self, object: ObjectId, field: &str, edit: Edit) -> Result<(), CommandError> {
            let record = self.0.get_mut(&object).unwrap();
            let slot = record
                .get_mut(field)
                .ok_or_else(|| CommandError::new(format!("no field `{field}`")))?;
            match edit {
                Edit::Assign(Operand::Value(value)) => *slot = value,
                Edit::Append(Operand::Value(value)) => slot
                    .as_array_mut()
                    .ok_or_else(|| CommandError::new("not a list"))?
                    .push(value),
                // Test objects link to each other by assignment, to try a reference result.
                Edit::Assign(Operand::Object(ObjectRef::App(_))) => *slot = "linked".into(),
                Edit::Assign(Operand::Object(object)) | Edit::Append(Operand::Object(object)) => {
                    return Err(CommandError::new(format!("cannot take {object:?}")));
                }
            }
            Ok(())
        }
    }

    #[derive(Subcommand)]
    enum Test {
        /// Makes a record object with a name, a list and a number.
        Make,
        /// Returns the same object.
        Same {
            #[arg(value_parser = parse_object)]
            record: ObjectId,
        },
        #[command(subcommand)]
        Account(AccountCommand),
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
        /// Asks for a password and returns it.
        Ask,
        /// Runs 20 s, waits for a password, then never finishes.
        Budget,
    }

    impl Commands for Test {
        async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
            match self {
                Self::Make => {
                    let object = session.new_object::<Records>();
                    session.state::<Records>().0.insert(
                        object,
                        serde_json::json!({ "name": "first", "list": [], "number": 1 }),
                    );
                    Ok(ObjectRef::App(object).into())
                }
                Self::Same { record } => Ok(ObjectRef::App(record).into()),
                Self::Account(command) => command.run(session).await,
                Self::Say { text } => Ok(Output::record([("text", text.into())]).into()),
                Self::Label { label } => Ok(Output::record([("label", label.into())]).into()),
                Self::Keep { value } => Ok(Output::from(value).into()),
                Self::Boom => Err(CommandError::new("Boom")),
                Self::Hang => std::future::pending().await,
                Self::List => Ok(Output::record([("items", vec!["a", "b"].into())]).into()),
                Self::Ask => {
                    let password = session.password().await?;
                    Ok(Output::record([("password", password.into())]).into())
                }
                Self::Budget => {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                    session.password().await?;
                    BUDGET_ANSWERED.store(true, Ordering::SeqCst);
                    std::future::pending().await
                }
            }
        }
    }

    struct TestInput {
        lines: VecDeque<String>,
        answers: VecDeque<String>,
        passwords: VecDeque<String>,
        /// Holds a password back until the test releases it.
        gate: Option<Gate>,
        interactive: bool,
        asked: Arc<Mutex<Vec<String>>>,
    }

    /// A password read that announces it has started and then waits to be released.
    struct Gate {
        entered: Arc<tokio::sync::Notify>,
        release: std::sync::mpsc::Receiver<()>,
    }

    /// Set once `/budget` has its password.
    static BUDGET_ANSWERED: AtomicBool = AtomicBool::new(false);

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

        fn password(&mut self) -> Option<String> {
            self.asked.lock().unwrap().push("Password".to_owned());
            if let Some(gate) = &self.gate {
                gate.entered.notify_one();
                let _ = gate.release.recv();
            }
            self.passwords.pop_front()
        }
    }

    struct Outcome {
        passed: bool,
        out: String,
        err: String,
        asked: Vec<String>,
    }

    async fn play(interactive: bool, lines: &[&str], answers: &[&str]) -> Outcome {
        play_with(interactive, lines, answers, &[], None).await
    }

    async fn play_with(
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
        gate: Option<Gate>,
    ) -> Outcome {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let reader = Reader::spawn(TestInput {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            passwords: passwords.iter().map(|line| (*line).to_owned()).collect(),
            gate,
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
    async fn a_string_interpolates_text_numbers_and_records() {
        let outcome = script(&[
            "$a = /say hello",
            "$n = /keep 7",
            "/say \"x ${a.text} ${n} ${a} \\${a.text} $a\"",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .out
                .ends_with("{\"text\":\"x hello 7 {\\\"text\\\":\\\"hello\\\"} ${a.text} $a\"}\n"),
            "{}",
            outcome.out
        );
        let outcome = script(&["/say \"${nobody}\""]).await;
        assert!(
            outcome.err.contains("`$nobody` is not bound"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_container_argument_reaches_the_command_as_compact_json() {
        let outcome = script(&[
            "$a = /say hello",
            "/say {\"b\": [1,\n 2], \"a\": \"${a.text}\"}",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .out
                .ends_with("{\"text\":\"{\\\"a\\\":\\\"hello\\\",\\\"b\\\":[1,2]}\"}\n"),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn an_error_points_at_the_line_a_statement_starts_on() {
        let outcome = script(&["# comment", "/say \"one\ntwo ${nobody}\""]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 2: "), "{}", outcome.err);
        assert!(outcome.out.contains("> /say \"one\n> two ${nobody}\"\n"));
        let outcome = script(&["/say ok", "/say \"never closed"]).await;
        assert!(outcome.err.starts_with("line 2: "), "{}", outcome.err);
        let outcome = script(&["/say \"a\nb\"", "/say \"${nobody}\""]).await;
        assert!(outcome.err.starts_with("line 3: "), "{}", outcome.err);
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
        assert!(outcome.err.contains("expected"), "{}", outcome.err);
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
            assert!(
                outcome.err.starts_with("line 1:"),
                "{line}: {}",
                outcome.err
            );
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
            assert!(
                outcome.err.starts_with("line 3:"),
                "{line}: {}",
                outcome.err
            );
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

    #[tokio::test]
    async fn an_object_prints_its_current_state_and_edits_replace_and_append() {
        let outcome = script(&[
            "$r = /make",
            "$r.name = \"second\"",
            "$r.list << 5",
            "$r.list << [6, \"x\"]",
            "/expect $r.list.1.1 == x",
            "/expect $r.list.count == 2",
            "$r",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> $r = /make\n{\"list\":[],\"name\":\"first\",\"number\":1}\n\
             > $r.name = \"second\"\n\"second\"\n\
             > $r.list << 5\n{\"list\":[5],\"name\":\"second\",\"number\":1}\n\
             > $r.list << [6, \"x\"]\n{\"list\":[5,[6,\"x\"]],\"name\":\"second\",\"number\":1}\n\
             > /expect $r.list.1.1 == x\n\"x\"\n\
             > /expect $r.list.count == 2\n\"2\"\n\
             > $r\n{\"list\":[5,[6,\"x\"]],\"name\":\"second\",\"number\":1}\n"
        );
    }

    #[tokio::test]
    async fn a_reference_sees_the_current_state_and_an_inspection_stays_frozen() {
        let outcome = script(&[
            "$r = /make",
            "$before = /inspect $r",
            "$name = $r.name",
            "$r.name = \"changed\"",
            "/expect $before.name == first",
            "/expect $name == first",
            "/expect $r.name == changed",
            "$alias = $r",
            "$alias.number = 7",
            "/expect $r.number == 7",
            "$alias = /make",
            "/expect $r.number == 7",
            "/expect $alias.number == 1",
            "$same = /same $r",
            "$same.number = 9",
            "/expect $r.number == 9",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn an_edit_can_be_captured_and_leaves_the_object_alone() {
        let outcome = script(&[
            "$r = /make",
            "$f = $r.nope = 1",
            "/expect $f.error == true",
            "/expect $f.message == \"no field `nope`\"",
            "$f = $r.number << 1",
            "/expect $f.message == \"not a list\"",
            "/expect $r.number == 1",
            "$ok = $r.number = 2",
            "/expect $ok == 2",
            "/expect $r.number == 2",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["$r = /make", "$r.nope = 1", "/say after"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 2: no field"),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("after"));
    }

    #[tokio::test]
    async fn an_assignment_prints_and_binds_what_was_assigned() {
        let outcome = script(&[
            "$r = /make",
            "$r.number = 7",
            "$r.list = [1, \"a\"]",
            "$x = $r.number = 8",
            "$r.number = 9",
            "/expect $x == 8",
            "/expect $r.number == 9",
            "$name = $r.name = \"second\"",
            "/expect $name == second",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> $r = /make\n{\"list\":[],\"name\":\"first\",\"number\":1}\n\
             > $r.number = 7\n7\n\
             > $r.list = [1, \"a\"]\n[1,\"a\"]\n\
             > $x = $r.number = 8\n8\n\
             > $r.number = 9\n9\n\
             > /expect $x == 8\n\"8\"\n\
             > /expect $r.number == 9\n\"9\"\n\
             > $name = $r.name = \"second\"\n\"second\"\n\
             > /expect $name == second\n\"second\"\n"
        );
    }

    #[tokio::test]
    async fn an_assigned_object_reference_is_the_result() {
        let outcome = script(&[
            "$r = /make",
            "$s = /make",
            "$link = $r.name = $s",
            "$s.number = 5",
            "/expect $link.number == 5",
            "/expect $r.name == linked",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn an_append_still_yields_the_object() {
        let outcome = script(&[
            "$r = /make",
            "$same = $r.list << 5",
            "$r.list << 6",
            "/expect $same.list.count == 2",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains(
                "> $same = $r.list << 5\n{\"list\":[5],\"name\":\"first\",\"number\":1}\n"
            ),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn a_failed_assignment_changes_nothing() {
        for line in [
            "$f = $r.number = -1",
            "$f = $r.number = 1.5",
            "$f = $r.list = [1, 2.5]",
            "$f = $r.nope = 1",
        ] {
            let outcome = script(&[
                "$r = /make",
                line,
                "/expect $f.error == true",
                "$after = /inspect $r",
                "/expect $after.number == 1",
                "/expect $after.list.count == 0",
            ])
            .await;
            assert!(outcome.passed, "{line}: {}", outcome.err);
        }
        let outcome = script(&["$r = /make", "$r.number = 1.5", "/say after"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("1.5"), "{}", outcome.err);
        assert!(!outcome.out.contains("after"));
    }

    #[tokio::test]
    async fn errors_before_the_edit_reaches_its_module_are_never_captured() {
        for line in [
            "$f = $nobody.x = 1",
            "$f = $s.name = 1",
            "$f = $a.x = 1",
            "$f = $r.x = $nobody",
            "$f = $r.x = hello",
            "$f = $r.x.y = 1",
        ] {
            let outcome = script(&[
                "$r = /make",
                "$s = /inspect $r",
                "$a = /account new",
                line,
                "/say after",
            ])
            .await;
            assert!(!outcome.passed, "{line}");
            assert!(
                outcome.err.starts_with("line 4:"),
                "{line}: {}",
                outcome.err
            );
            assert!(!outcome.out.contains("after"), "{line}");
        }
    }

    #[tokio::test]
    async fn operands_keep_their_types_until_the_module() {
        let outcome = script(&[
            "$r = /make",
            "$a = /account new",
            "$f = $r.name = $a",
            "/expect $f.error == true",
            "$r.name = $a.npub",
            "$r.list << $a.pubkey",
            "$r.number = $a.pubkey",
            "$r.name = \"$a\"",
            "/expect $r.name == \"$a\"",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["$r = /make", "$a = /account new", "$f = $r.name = $a"]).await;
        assert!(outcome.out.contains("\"error\":true"));
        assert!(
            outcome.out.contains("cannot take Account("),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn references_become_arguments_and_quoted_references_stay_text() {
        let outcome = script(&[
            "$r = /make",
            "$a = /account new",
            "/say $a",
            "/say \"$a\"",
            "/account select $r",
        ])
        .await;
        assert!(!outcome.passed);
        let lines: Vec<&str> = outcome.out.lines().collect();
        assert_eq!(
            lines[5].len(),
            "{\"text\":\"\"}".len() + 64,
            "{}",
            outcome.out
        );
        assert_eq!(lines[7], "{\"text\":\"$a\"}");
        assert!(outcome.err.contains("object #1"), "{}", outcome.err);
        assert!(!outcome.err.contains('\u{E000}'), "{}", outcome.err);
        let outcome = script(&["$a = /account new", "/same $a"]).await;
        assert!(
            outcome.err.contains("expected an object reference"),
            "{}",
            outcome.err
        );
        let outcome = script(&["/same typed"]).await;
        assert!(!outcome.passed);
    }

    #[tokio::test]
    async fn a_new_account_selects_nothing() {
        let mut session = Session::new::<Test>().unwrap();
        let Binding::Reference(ObjectRef::Account(first)) =
            AccountCommand::New.run(&mut session).await.unwrap()
        else {
            panic!("an account is returned by reference");
        };
        let Binding::Reference(ObjectRef::Account(second)) =
            AccountCommand::New.run(&mut session).await.unwrap()
        else {
            panic!("an account is returned by reference");
        };
        assert_ne!(first, second);
        assert_eq!(session.fava().accounts().current_account(), None);
        assert!(
            session
                .fava()
                .accounts()
                .snapshot()
                .account(first)
                .is_some()
        );
        session.finish().await;
    }

    #[tokio::test]
    async fn inspect_copies_one_reference() {
        let outcome = script(&["$a = /account new", "/inspect $a", "/inspect $env.PATH"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        for (lines, message) in [
            (vec!["/inspect"], "/inspect: missing reference"),
            (vec!["/inspect hello"], "/inspect reads one `$` reference"),
            (
                vec!["$r = /make", "/inspect $r $r"],
                "reads one `$` reference",
            ),
            (vec!["/inspect --nope"], "unexpected argument"),
        ] {
            let outcome = script(&lines).await;
            assert!(!outcome.passed, "{lines:?}");
            assert!(outcome.err.contains(message), "{lines:?}: {}", outcome.err);
        }
        let outcome = script(&["/inspect --help"]).await;
        assert!(
            outcome.passed && outcome.out.contains("frozen copy"),
            "{}",
            outcome.out
        );
        let outcome = play(true, &["$r = /make", "/inspect"], &["$r"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, vec!["reference".to_owned()]);
        assert!(
            outcome
                .out
                .ends_with("{\"list\":[],\"name\":\"first\",\"number\":1}\n")
        );
    }

    #[tokio::test]
    async fn a_prompt_answer_is_one_argument_that_may_be_a_reference() {
        let outcome = play(
            true,
            &["$r = /make", "/say", "/same", "/say"],
            &["{\"a\": 1, \"b\": [2]}", "$r", "$r.name"],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let lines: Vec<&str> = outcome.out.lines().collect();
        assert_eq!(lines[1], "{\"text\":\"{\\\"a\\\": 1, \\\"b\\\": [2]}\"}");
        assert_eq!(lines[2], "{\"list\":[],\"name\":\"first\",\"number\":1}");
        assert_eq!(lines[3], "{\"text\":\"first\"}");
    }

    #[tokio::test]
    async fn help_lists_the_line_forms_and_inspect() {
        let outcome = script(&["/help"]).await;
        for text in [
            "inspect",
            "$name.field = <JSON or $reference>",
            "$name.field << ",
        ] {
            assert!(outcome.out.contains(text), "{text}: {}", outcome.out);
        }
    }

    #[tokio::test]
    async fn the_environment_is_read_by_name() {
        let outcome = script(&["/expect $env.PATH != x", "$env.NOT_SET_E2E_X"]).await;
        assert!(outcome.err.contains("NOT_SET_E2E_X"), "{}", outcome.err);
        let outcome = script(&["$env"]).await;
        assert!(outcome.err.contains("$env.NAME"), "{}", outcome.err);
        let outcome = script(&["$env.X = 1"]).await;
        assert!(outcome.err.contains("cannot be edited"), "{}", outcome.err);
    }

    const KEY: [u8; 32] = [7; 32];

    /// Spaces at both ends, a `$name` and quotes: none may be trimmed or interpreted.
    const VERBATIM: &str = "  $a \"q\" 'r'  ";

    fn ncryptsec() -> String {
        ncryptsec_for("pw")
    }

    fn ncryptsec_for(password: &str) -> String {
        fava_nip49::encrypt(KEY, password, 4, fava_nip49::KeySecurity::Untracked).unwrap()
    }

    /// A password read held until `release`, announcing through `entered` that it started.
    fn gate() -> (std::sync::mpsc::Sender<()>, Arc<tokio::sync::Notify>, Gate) {
        let (release, receiver) = std::sync::mpsc::channel();
        let entered = Arc::new(tokio::sync::Notify::new());
        let gate = Gate {
            entered: Arc::clone(&entered),
            release: receiver,
        };
        (release, entered, gate)
    }

    fn public_hex() -> String {
        use fava_accounts::Signer;
        LocalSigner::from_private_key_bytes(KEY)
            .unwrap()
            .public_key()
            .to_hex()
    }

    #[tokio::test]
    async fn an_ncryptsec_is_decrypted_with_the_password_asked_once() {
        let add = format!("$a = /account add-signer {}", ncryptsec());
        let check = format!("/expect $a.pubkey == {}", public_hex());
        let outcome = play_with(true, &[&add, &check], &[], &["pw"], None).await;
        assert!(outcome.passed && outcome.err.is_empty(), "{}", outcome.err);
        assert_eq!(outcome.asked, vec!["Password".to_owned()]);
    }

    #[tokio::test]
    async fn a_wrong_or_cancelled_password_attaches_nothing() {
        let add = format!("/account add-signer {}", ncryptsec());
        let select = format!("/account select {}", public_hex());
        let outcome = play_with(true, &[&add, &select], &[], &["wrong"], None).await;
        assert!(
            outcome
                .err
                .contains("password is wrong or ncryptsec was modified"),
            "{}",
            outcome.err
        );
        assert_eq!(outcome.err.matches("error:").count(), 2, "{}", outcome.err);
        let outcome = play_with(true, &[&add, &select], &[], &[], None).await;
        assert!(
            outcome.err.contains("password entry cancelled"),
            "{}",
            outcome.err
        );
        assert_eq!(outcome.err.matches("error:").count(), 2, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_script_never_asks_and_the_next_command_is_not_a_password() {
        let add = ncryptsec();
        let hex: String = KEY.iter().map(|byte| format!("{byte:02x}")).collect();
        let outcome = play_with(
            false,
            &[
                &format!("$e = /account add-signer {add}"),
                "/expect $e.error == true",
                "/expect $e.message == \"a password is needed but this input cannot ask for one\"",
                &format!("/account add-signer {hex}"),
            ],
            &[],
            &["pw"],
            None,
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.asked.is_empty());
        assert!(outcome.out.contains(&public_hex()), "{}", outcome.out);
        let outcome = script(&[&format!("/account add-signer {add}")]).await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 1: a password is needed"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_password_is_taken_verbatim() {
        let add = format!("$b = /account add-signer {}", ncryptsec_for(VERBATIM));
        let check = format!("/expect $b.pubkey == {}", public_hex());
        let outcome = play_with(
            true,
            &["$a = /account new", &add, &check],
            &[],
            &[VERBATIM],
            None,
        )
        .await;
        assert!(outcome.passed && outcome.err.is_empty(), "{}", outcome.err);
    }

    #[tokio::test(start_paused = true)]
    async fn an_abandoned_password_request_stops_its_wait_and_leaves_the_input_running() {
        let (release, entered, gate) = gate();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut reader = Reader::spawn(TestInput {
            lines: VecDeque::from(["next".to_owned()]),
            answers: VecDeque::new(),
            passwords: VecDeque::from(["pw".to_owned()]),
            gate: Some(gate),
            interactive: true,
            asked: Arc::clone(&asked),
        });
        let passwords = reader.passwords();
        let mut request = Box::pin(passwords.password());
        // The input thread is inside the password read, held at the gate.
        tokio::select! {
            _ = &mut request => panic!("the password was answered before its release"),
            () = entered.notified() => {}
        }
        tokio::time::advance(Duration::from_secs(5)).await;
        let waited = passwords.waited();
        assert!(waited >= Duration::from_secs(5));
        // Abandon the request, then let the read finish into the dropped receiver.
        drop(request);
        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(passwords.waited(), waited);
        release.send(()).unwrap();
        assert_eq!(reader.line("fava").await.as_deref(), Some("next"));
    }

    #[tokio::test(start_paused = true)]
    async fn the_same_command_keeps_only_the_budget_it_had_left() {
        let (release, entered, gate) = gate();
        let started = Instant::now();
        let driving = play_with(true, &["/budget"], &[], &["pw"], Some(gate));
        // The command ran 20 s before it asked, so 10 s of its 30 s remain after its password
        // wait, whenever the input thread's entry notice reaches the test.
        let waiting = async {
            entered.notified().await;
            let entered_at = Instant::now();
            tokio::time::sleep(Duration::from_secs(25)).await;
            release.send(()).unwrap();
            let released_at = Instant::now();
            // Time stands still until the command has its password.
            while !BUDGET_ANSWERED.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
            (entered_at, released_at)
        };
        let (outcome, (entered_at, released_at)) = tokio::join!(driving, waiting);
        let failed_at = Instant::now();
        assert!(
            outcome
                .err
                .contains("/budget: did not finish within the 30 s command deadline"),
            "{}",
            outcome.err
        );
        // The command did its 20 s of work before it asked.
        assert!(entered_at - started >= Duration::from_secs(20));
        // After the release exactly the remaining 10 s of execution budget are left.
        let remaining = failed_at - released_at;
        assert!(
            remaining >= Duration::from_secs(10) && remaining < Duration::from_secs(11),
            "{remaining:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn password_waiting_does_not_spend_a_later_commands_deadline() {
        let (release, entered, gate) = gate();
        let driving = play_with(true, &["/ask", "/hang"], &[], &["secret"], Some(gate));
        let waiting = async {
            entered.notified().await;
            tokio::time::sleep(Duration::from_secs(45)).await;
            release.send(()).unwrap();
        };
        let (outcome, ()) = tokio::join!(driving, waiting);
        assert!(
            outcome.out.contains("{\"password\":\"secret\"}"),
            "{}",
            outcome.out
        );
        assert_eq!(
            outcome.err.trim_end(),
            "error: /hang: did not finish within the 30 s command deadline"
        );
    }
}
