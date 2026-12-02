//! The interpreter of the object-shaped language (`docs/specs/e2e-apps.md`, A67 to A72): it
//! evaluates statements against the session's variables and the mounted modules, with Rust's
//! ownership (A69) and the 30 s command deadline (A16).

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path as FilePath, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fava_live::Changes;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use tokio::time::Instant;

use crate::commands;
use crate::console::{Console, FormField, Printed};
use crate::error::CommandError;
use crate::module::{Call, Failure, Function, Named, Receiver, Registry};
use crate::pane::{self, PaneHandle, PaneOptions};
use crate::run::{Reply, ScriptLocation, Source, StatementFile, statements};
use crate::syntax::{
    self, Comparison, Expr, HelpTarget, Kind, Macro, Parsed, Part, Path, Statement, Template,
};
use crate::value::{LiveView, Native, Value};
use crate::widget::{Drawing, Presentation, Shown};

/// No statement runs longer than this, whatever it does.
const DEADLINE: Duration = Duration::from_secs(30);
pub(crate) const HELP_COMMAND: &str = "help";

/// What a name holds: a value, or the place it was moved: `line N`, or `<file> line N` inside a
/// command.
#[derive(Clone)]
pub(crate) enum Slot {
    Value(Value),
    Moved(String),
}

/// Whether `name` is a command argument: `1`, `2`, ...
fn is_positional(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

/// The session's variables. Clones share one set: the engine binds and reads, the terminal's
/// completer reads.
#[derive(Clone)]
pub(crate) struct Bindings(Arc<BindingStore>);

struct BindingStore {
    slots: Mutex<BTreeMap<String, Slot>>,
    revision: fava_live::Value<()>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self(Arc::new(BindingStore {
            slots: Mutex::new(BTreeMap::new()),
            revision: fava_live::Value::new(()),
        }))
    }
}

/// An explicit binding path. The binding store continues to own its values.
#[derive(Clone)]
pub struct BindingReference {
    bindings: Weak<BindingStore>,
    path: Path,
}

impl BindingReference {
    pub(crate) fn expression(&self) -> String {
        format!("ref!({})", self.path)
    }
    pub(crate) fn resolve(&self) -> Result<Value, String> {
        let bindings = self
            .bindings
            .upgrade()
            .ok_or_else(|| "the binding store is gone".to_owned())?;
        Bindings(bindings)
            .read_path(&self.path.name, &self.path.fields)
            .map_err(|failure| failure.message().to_owned())
    }

    /// Watches the shared binding revision and native values along this path only.
    pub(crate) fn changes(&self) -> Vec<Changes> {
        let Some(bindings) = self.bindings.upgrade() else {
            return Vec::new();
        };
        let mut changes = vec![bindings.revision.live().changes()];
        let bindings = Bindings(bindings);
        let Ok(mut value) = bindings.read(&self.path.name) else {
            return changes;
        };
        for field in &self.path.fields {
            if let Value::Native(native) = &value {
                changes.extend(native.watch());
            }
            let Ok(next) = value.field(field) else {
                return changes;
            };
            value = next;
        }
        if let Value::Native(native) = &value {
            changes.extend(native.watch());
        }
        changes
    }
}

impl Bindings {
    fn locked(&self) -> MutexGuard<'_, BTreeMap<String, Slot>> {
        self.0.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn bind(&self, name: &str, value: Value) {
        let retired = self.locked().insert(name.to_owned(), Slot::Value(value));
        let _ = self.0.revision.set(());
        drop(retired);
    }

    fn moved(&self, name: &str, place: String) {
        let retired = self.locked().insert(name.to_owned(), Slot::Moved(place));
        let _ = self.0.revision.set(());
        drop(retired);
    }

    pub(crate) fn get(&self, name: &str) -> Option<Slot> {
        self.locked().get(name).cloned()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.locked().keys().cloned().collect()
    }

    /// A name that is not bound reads as an error, except a command argument the call left out,
    /// which reads as `null`.
    pub(crate) fn read(&self, name: &str) -> Result<Value, Failure> {
        match self.get(name) {
            None if is_positional(name) => Ok(Value::Null),
            None => Err(Failure::repl(format!("`${name}` is not bound"))),
            Some(Slot::Moved(place)) => Err(Failure::repl(format!("${name} was moved on {place}"))),
            Some(Slot::Value(value)) => Ok(value),
        }
    }

    /// Takes every command argument out of the variables, with its state.
    fn take_positionals(&self) -> Vec<(String, Slot)> {
        let mut slots = self.locked();
        let names: Vec<String> = slots
            .keys()
            .filter(|name| is_positional(name))
            .cloned()
            .collect();
        let saved = names
            .into_iter()
            .filter_map(|name| slots.remove(&name).map(|slot| (name, slot)))
            .collect();
        drop(slots);
        let _ = self.0.revision.set(());
        saved
    }

    /// Replaces the command arguments by `saved`.
    fn restore_positionals(&self, saved: Vec<(String, Slot)>) {
        let mut slots = self.locked();
        let retired: Vec<_> = slots
            .keys()
            .filter(|name| is_positional(name))
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|name| slots.remove(&name))
            .collect();
        slots.extend(saved);
        drop(slots);
        let _ = self.0.revision.set(());
        drop(retired);
    }

    /// `$name.field.N` as interpolation resolves it.
    fn read_path(&self, name: &str, fields: &[String]) -> Result<Value, Failure> {
        let mut value = self.read(name)?;
        for field in fields {
            value = value.field(field).map_err(Failure::repl)?;
        }
        Ok(value)
    }

    /// A string's text, its interpolations resolved.
    pub(crate) fn text_of(&self, template: &Template) -> Result<String, Failure> {
        let mut text = String::new();
        for part in &template.0 {
            match part {
                Part::Text(part) => text.push_str(part),
                Part::Reference(path) => {
                    text.push_str(&self.read_path(&path.name, &path.fields)?.interpolated());
                }
            }
        }
        Ok(text)
    }
}

/// The arguments of a command call, bound as `$1`, `$2`, ... while the call runs. The caller's own
/// (a command that called this one) are put back when this guard goes, however the call ends.
struct Positionals {
    bindings: Bindings,
    saved: Vec<(String, Slot)>,
}

impl Positionals {
    fn bind(bindings: &Bindings, arguments: Vec<Value>) -> Self {
        let saved = bindings.take_positionals();
        for (index, argument) in arguments.into_iter().enumerate() {
            bindings.bind(&(index + 1).to_string(), argument);
        }
        Self {
            bindings: bindings.clone(),
            saved,
        }
    }
}

impl Drop for Positionals {
    fn drop(&mut self) {
        self.bindings
            .restore_positionals(std::mem::take(&mut self.saved));
    }
}

/// Runs `work`, one statement, within the command deadline (A16). Human-answer waiting is not
/// statement time: the deadline moves by what this statement waited.
async fn within<T>(
    passwords: Option<Console>,
    last_wait: Arc<Mutex<Option<String>>>,
    work: impl Future<Output = Result<T, CommandError>>,
) -> Result<T, CommandError> {
    let waited = || passwords.as_ref().map_or(Duration::ZERO, Console::waited);
    let baseline = waited();
    let start = Instant::now();
    *last_wait.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let mut work = Box::pin(work);
    let mut deadline = start + DEADLINE;
    loop {
        match tokio::time::timeout_at(deadline, &mut work).await {
            Ok(result) => return result,
            Err(_) => {
                deadline = start + DEADLINE + waited().saturating_sub(baseline);
                if deadline <= Instant::now() {
                    // A `wait!` that ran out of time shows the last value it found.
                    let last = last_wait
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take()
                        .map(|found| format!(": {found}"))
                        .unwrap_or_default();
                    return Err(CommandError::new(format!(
                        "did not finish within the {} s command deadline{last}",
                        DEADLINE.as_secs()
                    )));
                }
            }
        }
    }
}

/// The statement `text` holds, if it holds one.
fn read(text: &str) -> Result<Option<Statement>, CommandError> {
    match syntax::parse(text)? {
        Parsed::Nothing => Ok(None),
        Parsed::Unfinished => Err(CommandError::new(
            "the statement is never closed: it ends inside a string, bracket or parenthesis, or after a trailing `\\`",
        )),
        Parsed::Statement(statement) => Ok(Some(statement)),
    }
}

fn command_error(failure: Failure) -> CommandError {
    CommandError::new(failure.message())
}

/// What evaluating an expression gave, and the variables whose values that is not `Clone`
/// carries: moves pending until the outer consumer (a call or an assignment) takes the value.
/// A bare variable carries itself; an array or object carries its elements'.
struct Evaluated {
    value: Value,
    origins: Vec<String>,
}

impl Evaluated {
    fn of(value: Value) -> Self {
        Self {
            value,
            origins: Vec::new(),
        }
    }

    /// The array or object `value` made of `parts`, which carries their pending moves. A
    /// variable that two parts would move is the line's error, before anything moves.
    fn aggregate(value: Value, parts: Vec<Evaluated>) -> Result<Self, Failure> {
        let origins = pending(parts.iter())?;
        Ok(Self { value, origins })
    }
}

/// The pending moves of `parts`; a variable twice is an error, since Rust moves it once.
fn pending<'a>(parts: impl Iterator<Item = &'a Evaluated>) -> Result<Vec<String>, Failure> {
    let mut origins: Vec<String> = Vec::new();
    for origin in parts.flat_map(|part| &part.origins) {
        if origins.contains(origin) {
            return Err(Failure::repl(format!(
                "${origin} is moved more than once on this line"
            )));
        }
        origins.push(origin.clone());
    }
    Ok(origins)
}

/// Per-statement state.
struct Env<'a> {
    reader: &'a Console,
    /// The line the statement starts on.
    line: usize,
    /// Whether every method along the statement's chain took `self` by value.
    by_value_chain: bool,
    /// Under `wait!`: a cursor for every `Live` the evaluation has read (A71).
    watching: Option<Vec<Changes>>,
}

type Eval<'a> = Pin<Box<dyn Future<Output = Result<Evaluated, Failure>> + Send + 'a>>;

/// A running command: its last statement's value and the caller's variables that value carries.
type CommandRun<'a> =
    Pin<Box<dyn Future<Output = Result<(Value, Vec<String>), CommandError>> + Send + 'a>>;

struct Mode {
    prompt: String,
    handler: ScriptLocation,
    args: Vec<Value>,
    exit: String,
}

#[derive(Clone)]
struct ClientCommand {
    handler: ScriptLocation,
    description: Option<String>,
    named_fields: bool,
}

fn screen_presentation(alias: &str) -> Option<Presentation> {
    match alias {
        "hide" => Some(Presentation::Hidden),
        "collapse" => Some(Presentation::Collapsed),
        "expand" => Some(Presentation::Expanded),
        _ => None,
    }
}

pub(crate) struct Engine {
    registry: Arc<Registry>,
    bindings: Bindings,
    passwords: Option<Console>,
    /// What the running `wait!` last found, which the deadline error shows.
    last_wait: Arc<Mutex<Option<String>>>,
    /// The widget each variable holds the value of, by the number the screen knows it by (A85).
    widgets: BTreeMap<String, u64>,
    /// The widgets shown so far.
    shown: u64,
    /// The user's commands directory; a file in it overrides a bundled command of its name.
    commands: Option<PathBuf>,
    /// The command file being run, as its errors name it; `None` at the prompt and in the init file.
    source: Option<Source>,
    /// Aliases to restore if the startup file being loaded fails.
    aliases_before_startup: Option<BTreeMap<String, ClientCommand>>,
    aliases: BTreeMap<String, ClientCommand>,
    mode: Option<Mode>,
    /// Commands captured for this session's orderly shutdown, in registration order.
    exit_hooks: Vec<(String, Vec<Value>)>,
    /// Interactive side-by-side panes opened from this coordinator session.
    panes: Vec<PaneHandle>,
    next_pane_id: usize,
    is_child_pane: bool,
}

impl Engine {
    /// A session over `bindings`, the variables it starts with.
    pub(crate) fn new(registry: Arc<Registry>, bindings: Bindings) -> Self {
        Self {
            registry,
            bindings,
            passwords: None,
            last_wait: Arc::default(),
            widgets: BTreeMap::new(),
            shown: 0,
            commands: None,
            source: None,
            aliases_before_startup: None,
            aliases: BTreeMap::new(),
            mode: None,
            exit_hooks: Vec::new(),
            panes: Vec::new(),
            next_pane_id: 0,
            is_child_pane: false,
        }
    }

    /// A session for a child pane created by `pane!()`.
    pub(crate) fn new_child(registry: Arc<Registry>, bindings: Bindings) -> Self {
        Self {
            is_child_pane: true,
            ..Self::new(registry, bindings)
        }
    }

    /// The session's user commands directory.
    pub(crate) fn with_commands(mut self, directory: Option<PathBuf>) -> Self {
        self.commands = directory;
        self
    }

    pub(crate) fn begin_file(&mut self, source: Source, startup: bool) {
        self.source = Some(source);
        self.aliases_before_startup = startup.then(|| self.aliases.clone());
    }

    pub(crate) async fn finish_file(&mut self, passed: bool, reader: &Console) {
        self.source = None;
        if !passed {
            self.leave_mode(reader).await;
        }
        if let Some(previous) = self.aliases_before_startup.take() {
            if !passed {
                self.aliases = previous;
            }
            if !self.aliases.is_empty() {
                reader.commands(
                    self.aliases
                        .keys()
                        .map(|alias| format!("/{alias}"))
                        .collect(),
                );
            }
        }
    }

    /// Where a move on `line` happened, as `$x was moved on ..` tells it.
    fn place(&self, line: usize) -> String {
        match &self.source {
            Some(source) => format!("{} line {line}", source.label),
            None => format!("line {line}"),
        }
    }

    /// Marks the variables a value carries as moved, as Rust moves them into its consumer.
    fn consume(&self, evaluated: &Evaluated, line: usize) {
        for origin in &evaluated.origins {
            self.bindings.moved(origin, self.place(line));
        }
    }

    /// Evaluates `expr`; under `wait!` every value it gives that can change is watched (A71).
    fn eval<'a>(&'a self, expr: &'a Expr, env: &'a mut Env<'_>, spine: bool) -> Eval<'a> {
        Box::pin(async move {
            let evaluated = self.eval_node(expr, env, spine).await?;
            if let (Some(watching), Value::Native(native)) = (&mut env.watching, &evaluated.value) {
                watching.extend(native.watch());
            }
            Ok(evaluated)
        })
    }

    fn eval_node<'a>(&'a self, expr: &'a Expr, env: &'a mut Env<'_>, spine: bool) -> Eval<'a> {
        Box::pin(async move {
            match expr {
                Expr::Null => Ok(Evaluated::of(Value::Null)),
                Expr::Bool(value) => Ok(Evaluated::of(Value::Bool(*value))),
                Expr::Number(number) => Ok(Evaluated::of(Value::Number(number.clone()))),
                Expr::String(template) => {
                    Ok(Evaluated::of(Value::Text(self.bindings.text_of(template)?)))
                }
                Expr::Array(items) => {
                    // Rust moves each element into the array when its consumer takes it: the
                    // array carries the moves of its non-`Clone` elements until then.
                    let mut elements = Vec::new();
                    for item in items {
                        elements.push(self.eval(item, env, false).await?);
                    }
                    let values = elements.iter().map(|part| part.value.clone()).collect();
                    Evaluated::aggregate(Value::List(values), elements)
                }
                Expr::Object(members) => {
                    let mut object = BTreeMap::new();
                    let mut parts = Vec::new();
                    for (key, member) in members {
                        let key = self.bindings.text_of(key)?;
                        let part = self.eval(member, env, false).await?;
                        object.insert(key, part.value.clone());
                        parts.push(part);
                    }
                    Evaluated::aggregate(Value::Object(object), parts)
                }
                Expr::Var(name) => self.variable(name),
                Expr::Reference(path) => {
                    if self.bindings.get(&path.name).is_none() {
                        return Err(Failure::repl(format!("`${}` is not bound", path.name)));
                    }
                    self.bindings.read_path(&path.name, &path.fields)?;
                    Ok(Evaluated::of(Value::Reference(BindingReference {
                        bindings: Arc::downgrade(&self.bindings.0),
                        path: path.clone(),
                    })))
                }
                Expr::Default { name, fallback } => {
                    if self.bindings.get(name).is_some() {
                        self.variable(name)
                    } else {
                        self.eval(fallback, env, spine).await
                    }
                }
                Expr::Input { question, options } => {
                    let question = self.eval(question, env, false).await?.value;
                    let options = match options {
                        Some(options) => Some(self.eval(options, env, false).await?.value),
                        None => None,
                    };
                    self.ask_input(question, options, env).await
                }
                Expr::Field { receiver, name } => {
                    let receiver = self.eval(receiver, env, spine).await?;
                    let value = receiver.value.field(name).map_err(Failure::repl)?;
                    // Taking a part that is not `Clone` takes its owner: the owner's variable
                    // moves with it when the line consumes the part.
                    let origins = if value.is_clone() {
                        Vec::new()
                    } else {
                        receiver.origins
                    };
                    Ok(Evaluated { value, origins })
                }
                Expr::Method {
                    receiver,
                    name,
                    args,
                } => {
                    let receiver = self.eval(receiver, env, spine).await?;
                    let Some(type_name) = receiver.value.method_type_name() else {
                        return Err(Failure::repl(format!(
                            "{} has no methods",
                            receiver.value.type_name()
                        )));
                    };
                    let function = self.registry.method(type_name, name).ok_or_else(|| {
                        Failure::repl(format!(
                            "`{type_name}` has no method `{name}`; `help!($x)` lists them"
                        ))
                    })?;
                    if spine && function.receiver != Some(Receiver::Value) {
                        env.by_value_chain = false;
                    }
                    let args = self.eval_args(args, env).await?;
                    self.invoke(function, Some(receiver), args, env).await
                }
                Expr::Path(path) => {
                    let function = self.registry.function(path).map_err(Failure::repl)?;
                    let named = function.named.clone().ok_or_else(|| {
                        Failure::repl(format!(
                            "`{}` is a function, called `{}`; only a function that maps an event to values, or a `By` variant, is named without `(`",
                            path.join("::"),
                            function.signature
                        ))
                    })?;
                    Ok(Evaluated::of(match named {
                        Named::Mapping(mapping) => Value::Native(Native::Mapping(mapping)),
                        Named::Order(by) => Value::Native(Native::Order(by)),
                        Named::Value(value) => value,
                    }))
                }
                Expr::Call { path, args } => {
                    if path.as_slice() == ["drop"] {
                        return self.drop_variable(args, env);
                    }
                    let function = self.registry.function(path).map_err(Failure::repl)?;
                    if function.record {
                        return Err(Failure::repl(format!(
                            "`{}` is a struct, written `{}`",
                            path.join("::"),
                            function.signature
                        )));
                    }
                    let args = self.eval_args(args, env).await?;
                    self.invoke(function, None, args, env).await
                }
                Expr::Struct { path, fields } => {
                    let function = self.registry.function(path).map_err(Failure::repl)?;
                    if !function.record {
                        return Err(Failure::repl(format!(
                            "`{}` is a function, called `{}`",
                            path.join("::"),
                            function.signature
                        )));
                    }
                    let args = self.eval_fields(path, function, fields, env).await?;
                    self.invoke(function, None, args, env).await
                }
            }
        })
    }

    /// Evaluates a struct literal's fields in the order written, then puts them in the struct's
    /// declaration order. An unknown, repeated or missing field is an error naming it.
    async fn eval_fields(
        &self,
        path: &[String],
        record: &Function,
        fields: &[(String, Expr)],
        env: &mut Env<'_>,
    ) -> Result<Vec<Evaluated>, Failure> {
        let name = path.join("::");
        let mut given: Vec<Option<Evaluated>> = record.params.iter().map(|_| None).collect();
        for (field, expr) in fields {
            let Some(index) = record.params.iter().position(|param| param.name == field) else {
                return Err(Failure::repl(format!(
                    "`{name}` has no field `{field}`; it is `{}`",
                    record.signature
                )));
            };
            if given[index].is_some() {
                return Err(Failure::repl(format!(
                    "field `{field}` of `{name}` is given twice"
                )));
            }
            given[index] = Some(self.eval(expr, env, false).await?);
        }
        let missing: Vec<&str> = record
            .params
            .iter()
            .zip(&given)
            .filter(|(_, value)| value.is_none())
            .map(|(param, _)| param.name)
            .collect();
        if !missing.is_empty() {
            return Err(Failure::repl(format!(
                "`{name}` is missing field(s) {}; it is `{}`",
                missing.join(", "),
                record.signature
            )));
        }
        Ok(given.into_iter().flatten().collect())
    }

    fn variable(&self, name: &str) -> Result<Evaluated, Failure> {
        let value = self.bindings.read(name)?;
        let origins = if value.is_clone() {
            Vec::new()
        } else {
            vec![name.to_owned()]
        };
        Ok(Evaluated { value, origins })
    }

    /// `input!(question, options)` (A119): shows the option labels, then asks one line. A number
    /// in the list or a label picks that option's value; anything else is the answer as text.
    async fn ask_input(
        &self,
        question: Value,
        options: Option<Value>,
        env: &Env<'_>,
    ) -> Result<Evaluated, Failure> {
        const SHAPE: &str = "`input!` takes the question as text and options as a list of [label, value] pairs: `input!(\"Relay\", [[\"Damus\", \"wss://relay.damus.io\"]])`";
        let Value::Text(question) = question else {
            return Err(Failure::repl(SHAPE));
        };
        let prompt_only = options.is_none();
        let mut choices: Vec<(String, Value)> = Vec::new();
        match options {
            None => {}
            Some(Value::List(items)) => {
                for item in items {
                    match item {
                        Value::List(mut pair) if pair.len() == 2 => {
                            let value = pair.pop().unwrap_or(Value::Null);
                            let Some(Value::Text(label)) = pair.pop() else {
                                return Err(Failure::repl(SHAPE));
                            };
                            choices.push((label, value));
                        }
                        _ => return Err(Failure::repl(SHAPE)),
                    }
                }
            }
            Some(_) => return Err(Failure::repl(SHAPE)),
        }
        if !env.reader.interactive() {
            return Err(Failure::repl(format!(
                "`input!(\"{question}\")` needs a person to answer: bind the variable first, as `--var name=<text>` does"
            )));
        }
        if !choices.is_empty() {
            let mut text = format!("{question}\n");
            for (index, (label, _)) in choices.iter().enumerate() {
                text.push_str(&format!("  {}) {label}\n", index + 1));
            }
            text.push_str("Type a number from the list, or a value of your own.");
            env.reader.print(Printed::Help(Text::from(text)));
        }
        let cancelled = || Failure::repl(format!("`input!(\"{question}\")` was not answered"));
        let answer = env.reader.answer(&question).await.ok_or_else(cancelled)?;
        let answer = answer.trim();
        if answer.is_empty() && !prompt_only {
            return Err(cancelled());
        }
        let picked = answer
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| choices.get(index))
            .or_else(|| choices.iter().find(|(label, _)| label == answer));
        Ok(Evaluated::of(match picked {
            Some((_, value)) => value.clone(),
            None => Value::Text(answer.to_owned()),
        }))
    }

    async fn eval_args(&self, args: &[Expr], env: &mut Env<'_>) -> Result<Vec<Evaluated>, Failure> {
        let mut values = Vec::new();
        for arg in args {
            values.push(self.eval(arg, env, false).await?);
        }
        Ok(values)
    }

    /// Rust's prelude `drop`: moves a variable and drops it.
    fn drop_variable(&self, args: &[Expr], env: &Env<'_>) -> Result<Evaluated, Failure> {
        let [Expr::Var(name)] = args else {
            return Err(Failure::repl(
                "drop takes one variable, such as `drop($sub)`",
            ));
        };
        self.bindings.read(name)?;
        self.bindings.moved(name, self.place(env.line));
        Ok(Evaluated::of(Value::Null))
    }

    /// Calls a function with its arguments, asking at a terminal for any the line left out
    /// (A13), and moves the variables Rust would move (A69).
    async fn invoke(
        &self,
        function: &Function,
        this: Option<Evaluated>,
        mut args: Vec<Evaluated>,
        env: &mut Env<'_>,
    ) -> Result<Evaluated, Failure> {
        if !function.variadic && args.len() > function.params.len() {
            return Err(Failure::repl(format!(
                "`{}` takes {} argument(s), got {}",
                function.name,
                function.params.len(),
                args.len()
            )));
        }
        let required = function.params.len() - usize::from(function.variadic);
        while args.len() < required {
            let param = function.params[args.len()];
            let missing =
                || Failure::repl(format!("missing argument `{}: {}`", param.name, param.ty));
            if !env.reader.interactive() {
                return Err(missing());
            }
            let answer = env
                .reader
                .answer(&format!("{}: {}", param.name, param.ty))
                .await
                .ok_or_else(missing)?;
            let expr = syntax::parse_expression(&answer)
                .map_err(|error| Failure::repl(error.message()))?;
            args.push(self.eval(&expr, env, false).await?);
        }
        // What the call moves: checked as a whole before the call runs, so a variable given
        // twice moves nothing.
        let moved_this = this
            .as_ref()
            .filter(|_| matches!(function.receiver, Some(Receiver::Value)));
        let parameters = function
            .params
            .iter()
            .chain(function.params.last().into_iter().cycle());
        let moved_args = args
            .iter()
            .zip(parameters.clone())
            .filter(|(_, param)| !param.by_reference())
            .map(|(arg, _)| arg);
        pending(moved_this.into_iter().chain(moved_args))?;
        let call = Call {
            this: this.as_ref().map(|this| this.value.clone()),
            args: args.iter().map(|arg| arg.value.clone()).collect(),
            params: function.params,
            passwords: self.passwords.clone(),
        };
        let outcome = function.invoke(call).await;
        // Rust moves a by-value argument into the call whether it returns `Ok` or `Err`. Only a
        // failure of the REPL's own (an argument that did not convert) means the call never ran.
        if !matches!(outcome, Err(Failure::Repl(_))) {
            if let (Some(this), Some(Receiver::Value)) = (&this, function.receiver) {
                self.consume(this, env.line);
            }
            for (arg, param) in args.iter().zip(parameters) {
                if !param.by_reference() {
                    self.consume(arg, env.line);
                }
            }
        }
        Ok(Evaluated::of(outcome?))
    }

    async fn value_of(
        &self,
        expr: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Value, CommandError> {
        let mut env = Env {
            reader,
            line,
            by_value_chain: false,
            watching: None,
        };
        self.eval(expr, &mut env, false)
            .await
            .map(|evaluated| evaluated.value)
            .map_err(|failure| CommandError::new(failure.message()))
    }

    fn comparison_text(value: &Value) -> String {
        value.to_json().to_string()
    }

    async fn compare(
        &self,
        comparison: &Comparison,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let left = self.value_of(&comparison.left, line, reader).await?;
        let right = self.value_of(&comparison.right, line, reader).await?;
        Self::judge(comparison.equal, &left, &right).map_err(CommandError::new)
    }

    /// Whether `left == right` (or `!=`) holds; the reply shows the left value, and a
    /// failure says what was expected and found.
    fn judge(equal: bool, left: &Value, right: &Value) -> Result<Reply, String> {
        if (left.to_json() == right.to_json()) == equal {
            Ok(Reply::Json {
                shown: left.to_json(),
                note: None,
            })
        } else if equal {
            Err(format!(
                "expected {}, got {}",
                Self::comparison_text(right),
                Self::comparison_text(left)
            ))
        } else {
            Err(format!(
                "expected a value other than {}, got {}",
                Self::comparison_text(right),
                Self::comparison_text(left)
            ))
        }
    }

    /// `wait!(a == b)` (A71): evaluates the comparison, and while it fails waits for a change of
    /// any `Live` the evaluation read and evaluates again.
    async fn wait(
        &self,
        comparison: &Comparison,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        loop {
            let mut env = Env {
                reader,
                line,
                by_value_chain: false,
                watching: Some(Vec::new()),
            };
            let left = self
                .eval(&comparison.left, &mut env, false)
                .await
                .map_err(|failure| CommandError::new(failure.message()))?
                .value;
            let right = self
                .eval(&comparison.right, &mut env, false)
                .await
                .map_err(|failure| CommandError::new(failure.message()))?
                .value;
            let watching = env.watching.take().unwrap_or_default();
            let found = match Self::judge(comparison.equal, &left, &right) {
                Ok(reply) => return Ok(reply),
                Err(found) => found,
            };
            *self
                .last_wait
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(found.clone());
            if watching.is_empty() {
                return Err(CommandError::new(format!(
                    "nothing in this line can change: {found}"
                )));
            }
            if crate::wait::any_changed(watching).await.is_err() {
                return Err(CommandError::new(format!(
                    "every value this line waits on closed: {found}"
                )));
            }
        }
    }

    /// `assert!(expr)` holds when the value is `true`.
    async fn assert_true(
        &self,
        expr: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let value = self.value_of(expr, line, reader).await?;
        if value.to_json() == serde_json::Value::Bool(true) {
            Ok(Reply::Json {
                shown: value.to_json(),
                note: None,
            })
        } else {
            Err(CommandError::new(format!(
                "assertion failed: expected true, got {}",
                Self::comparison_text(&value)
            )))
        }
    }

    async fn macro_call(
        &mut self,
        call: Macro,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        match call {
            Macro::Print(parts) => {
                let mut values = Vec::new();
                for part in parts {
                    values.push(self.value_of(&part, line, reader).await?);
                }
                let text = crate::styled_text::Parts::new(&values, "print!")
                    .and_then(|parts| parts.snapshot())
                    .map_err(CommandError::new)?;
                reader.print(Printed::Text(text));
                Ok(Reply::Silent)
            }
            Macro::Cmd { binding, text } => self.cmd(binding, &text, line, reader).await,
            Macro::Hook { event, name, args } => {
                let event = self.value_of(&event, line, reader).await?;
                if !matches!(&event, Value::Text(name) if name == "on_exit") {
                    return Err(CommandError::new("`hook!` takes the event \"on_exit\""));
                }
                let (name, args) = self
                    .command_arguments(&name, &args, "hook!", line, reader)
                    .await?;
                for arg in &args {
                    self.consume(arg, line);
                }
                self.exit_hooks
                    .push((name, args.into_iter().map(|arg| arg.value).collect()));
                Ok(Reply::Silent)
            }
            Macro::Command {
                alias,
                handler,
                description,
            } => {
                self.register_alias(&alias, &handler, description.as_ref(), line, reader)
                    .await
            }
            Macro::Form {
                binding,
                fields,
                supplied,
            } => self.form(binding, &fields, &supplied, line, reader).await,
            Macro::Mode(options) => self.enter_mode(&options, line, reader).await,
            Macro::Pane {
                binding,
                title,
                options,
            } => {
                self.spawn_pane_macro(binding, &title, options.as_ref(), line, reader)
                    .await
            }
            Macro::Assert(comparison) => self.compare(&comparison, line, reader).await,
            Macro::Wait(comparison) => self.wait(&comparison, line, reader).await,
            Macro::AssertTrue(expr) => self.assert_true(&expr, line, reader).await,
            Macro::Help(target) => self.help(target.as_ref(), line, reader).await,
        }
    }

    async fn help(
        &self,
        target: Option<&HelpTarget>,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let text = match target {
            None => self.general_help(),
            Some(HelpTarget::Value(expr)) => {
                let value = self.value_of(expr, line, reader).await?;
                Text::from(self.value_help(&value))
            }
            Some(HelpTarget::Path(path)) => Text::from(self.path_help(path)?),
        };
        Ok(Reply::Help(text))
    }

    fn general_help(&self) -> Text<'static> {
        let mut text = Text::from(
            "Forms:
  $x = Type::function(args)              calls a function; chains: Type::new().method(args)
  $x = $y.method(args)                   calls a method; `self` methods return a new value
  $x, $x.field.0, $x.list.count          prints a value
  $e = <call>                            binds { error, message } if the call returns Err
  \"hi ${x.field}\"                        a string interpolates `${name.field}`; `\\$` is a literal `$`
  drop($x)                               ends a value
  print!(\"hello \", {text: \"Alice\", color: \"cyan\"})
                                         prints text and colored text, then a newline
  assert_eq!(a, b), assert_ne!(a, b)     fail unless the two values are (not) equal as JSON
  assert!(expr)                          fails unless expr is `true`; `assert!(a == b)` also works
  wait!(a == b)                          waits for the comparison, evaluating it again on each change
                                         of a live value it read; fails at the 30 s deadline
  $x = cmd!(\"nak event ..\")              runs the text with `sh -c`; binds its output, JSON if it
                                         parses as JSON and text otherwise; fails on a non-zero exit
  $x = run!(\"plain-sqlite\", args..)      runs the command `plain-sqlite.fava` (a file in the commands
                                         directory, else a bundled one) on these variables; `$1`,
                                         `${2.name}` are its arguments, null if missing; gives
                                         its last statement's value
  hook!(\"on_exit\", \"name\", args..)      captures a command and argument values to run once when
                                         this session exits; registrations accumulate
  command!(\"name\", \"handler.fava\", \"Description\")
                                         registers /name in the loaded client; description is optional
  command!(\"name\", \"handler.fava\", {description, arguments: \"fields\"})
                                         passes key=value arguments to the handler as one object
  $patch = form!(fields, supplied)       uses a supplied patch or edits fields in the terminal
  /help                                  lists the loaded client's commands and descriptions
  mode!({prompt, on_line, args, view, exit})
                                         takes literal lines in a custom prompt until its exit line
  $p = pane!(\"Alice\" [, startup | {startup, init, vars, color}])
                                         opens an interactive side-by-side REPL pane; drive it with
                                         `$p.run(line)`, `$p.eval(code)`, `$p.set(name, val)`,
                                         `$p.get(name)`, `$p.focus()`, `$p.close()`
  $x ?? expr                             $x when it is bound, else expr
  ref!($x.field)                         follows an existing binding path in a presentation
  input!(\"Question\", [[\"Label\", value]])  asks at a terminal: pick an option by number or label,
                                         or type a value; without options, asks for text
  help!([path | $x])                 lists modules, an item's functions or a value's methods
  Every mounted module's types and functions are in scope by their bare name; a name two modules
  export is written `module::Item`.
  Macros take unevaluated arguments; `input!` and `ref!` can appear inside expressions.
  An open string, bracket or parenthesis, or a trailing `\\`, continues on the next line.",
        );
        if let Some(commands) = self.client_help() {
            text.lines.push(Line::default());
            text.lines.extend(commands.lines);
        }
        text.lines.push(Line::default());
        text.lines.push(Line::raw("Modules:"));
        for module in self.registry.modules() {
            text.lines.push(Line::raw(format!("  {}", module.name)));
        }
        text
    }

    fn client_help(&self) -> Option<Text<'static>> {
        crate::render::command_help(
            self.aliases
                .iter()
                .map(|(alias, command)| (alias.as_str(), command.description.as_deref())),
        )
    }

    fn function_lines(functions: &[Function]) -> String {
        functions
            .iter()
            .map(|function| format!("  {}\n      {}", function.signature, function.doc))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn value_help(&self, value: &Value) -> String {
        let Some(type_name) = value.method_type_name() else {
            return format!(
                "{} has no methods; read its fields with `.name`",
                value.type_name()
            );
        };
        let mut text = format!("{type_name}:\n");
        text.push_str(&Self::function_lines(self.registry.methods_of(type_name)));
        if let serde_json::Value::Object(fields) = native_fields(value) {
            let names: Vec<&str> = fields.keys().map(String::as_str).collect();
            text.push_str(&format!("\nFields: {}", names.join(", ")));
        }
        text
    }

    fn path_help(&self, path: &[String]) -> Result<String, CommandError> {
        let full = self.registry.resolve(path).map_err(CommandError::new)?;
        let path = full.as_slice();
        let Some(module) = self.registry.module(&path[0]) else {
            return Err(CommandError::new(format!(
                "no module is named `{}`",
                path[0]
            )));
        };
        match path {
            [_] => {
                let mut text = format!("{}:", module.name);
                for binding in &module.types {
                    text.push_str(&format!("\n  {}", binding.name));
                }
                if !module.functions.is_empty() {
                    text.push('\n');
                    text.push_str(&Self::function_lines(&module.functions));
                }
                Ok(text)
            }
            [_, name] => {
                if let Some(binding) = module.types.iter().find(|binding| binding.name == name) {
                    Ok(Self::function_lines(&binding.functions))
                } else if let Some(function) = module.functions.iter().find(|f| f.name == name) {
                    Ok(Self::function_lines(std::slice::from_ref(function)))
                } else {
                    Err(CommandError::new(format!(
                        "`{}` has no item `{name}`",
                        module.name
                    )))
                }
            }
            _ => self
                .registry
                .function(path)
                .map(|function| Self::function_lines(std::slice::from_ref(function)))
                .map_err(CommandError::new),
        }
    }

    /// The shortened key `$fava` is logged in as, or `fava` when `$fava` holds no `Fava` or
    /// nobody is logged in.
    pub(crate) fn prompt_text(&self) -> String {
        let key = match self.bindings.get("fava") {
            Some(Slot::Value(Value::Native(Native::Fava(fava)))) => {
                *fava.current_pubkey().snapshot()
            }
            _ => None,
        };
        key.map(|key| key.to_hex()).map_or_else(
            || "fava".to_owned(),
            |public_key| format!("{}…", &public_key[..12]),
        )
    }

    /// `$x.method(..)` chains rooted at a variable, when the chain only took `self` by value and
    /// returned the variable's type: the line shows a new value and leaves the variable.
    fn hint(&self, expr: &Expr, value: &Value, source: &str) -> Option<String> {
        let mut root = expr;
        let mut methods = 0;
        while let Expr::Method { receiver, .. } = root {
            root = receiver;
            methods += 1;
        }
        let Expr::Var(name) = root else {
            return None;
        };
        let (Value::Native(shown), Some(Slot::Value(Value::Native(held)))) =
            (value, self.bindings.get(name))
        else {
            return None;
        };
        (methods > 0 && shown.type_name() == held.type_name())
            .then(|| format!("not bound: ${name} is unchanged; ${name} = {source} keeps it"))
    }

    /// Evaluates a statement's expression, and tells whether every method along its chain took
    /// `self` by value. A value that is an unfinished query runs it (A108).
    async fn evaluate(
        &self,
        expr: &Expr,
        line: usize,
        reader: &Console,
    ) -> (Result<Evaluated, Failure>, bool) {
        let mut env = Env {
            reader,
            line,
            by_value_chain: true,
            watching: None,
        };
        let outcome = self
            .eval(expr, &mut env, true)
            .await
            .map(|evaluated| match evaluated {
                Evaluated {
                    value: Value::Native(Native::QueryBuilder(query)),
                    origins,
                } => Evaluated {
                    value: Value::List(
                        query
                            .get()
                            .iter()
                            .map(|event| {
                                Value::Native(Native::Event(Box::new(event.as_ref().clone())))
                            })
                            .collect(),
                    ),
                    origins,
                },
                done => done,
            });
        (outcome, env.by_value_chain)
    }

    async fn expression(
        &mut self,
        binding: Option<String>,
        expr: Expr,
        source: &str,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let (outcome, by_value_chain) = self.evaluate(&expr, line, reader).await;
        let (value, carried) = match outcome {
            Ok(done) => (done.value, done.origins),
            Err(Failure::Call(message)) if binding.is_some() => (
                Value::from_json(serde_json::json!({ "error": true, "message": message })),
                Vec::new(),
            ),
            Err(failure) => return Err(CommandError::new(failure.message())),
        };
        let note = if binding.is_none() && by_value_chain {
            self.hint(&expr, &value, source)
        } else {
            None
        };
        let named = matches!(expr, Expr::Var(_));
        self.settle(binding, value, carried, note, named, line, reader)
    }

    /// `[ $name = ] cmd!(text)` (A110): runs the text with `sh -c`, and binds or prints its
    /// output, which is JSON when it parses as such and text otherwise.
    async fn cmd(
        &mut self,
        binding: Option<String>,
        text: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let value = self.cmd_value(text, line, reader).await?;
        self.settle(binding, value, Vec::new(), None, false, line, reader)
    }

    /// The output of `cmd!(text)`.
    async fn cmd_value(
        &self,
        text: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Value, CommandError> {
        let Value::Text(command) = self.value_of(text, line, reader).await? else {
            return Err(CommandError::new("`cmd!` takes a string"));
        };
        let output = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&command)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| CommandError::new(format!("`cmd!` cannot start `sh`: {error}")))?;
        if !output.status.success() {
            return Err(CommandError::new(format!(
                "`cmd!` {}: {}",
                match output.status.code() {
                    Some(code) => format!("exited with status {code}"),
                    None => "was ended by a signal".to_owned(),
                },
                String::from_utf8_lossy(&output.stderr).trim_end()
            )));
        }
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| CommandError::new("`cmd!` printed output that is not UTF-8"))?;
        let stdout = stdout.trim_end();
        Ok(match serde_json::from_str(stdout) {
            Ok(json) => Value::from_json(json),
            Err(_) => Value::Text(stdout.to_owned()),
        })
    }

    /// Binds a statement's value, or only prints it, and draws its widget (A89).
    #[allow(clippy::too_many_arguments)]
    fn settle(
        &mut self,
        binding: Option<String>,
        value: Value,
        carried: Vec<String>,
        note: Option<String>,
        named: bool,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let mut note = note;
        if binding.is_none() && reader.output() && self.print_snapshot(&value, reader) {
            return Ok(Reply::Silent);
        }
        let shown = reader.output().then(|| value.to_json());
        if let Some(name) = &binding {
            // The name no longer holds what its widget was shown for.
            if let Some(id) = self.widgets.remove(name) {
                reader.forget(id);
            }
        }
        // A value held by a variable gets a chip on the status bar (A89); a value held by none
        // gets no widget. A bare variable prints its value; `/expand` brings its widget back.
        let interactive = reader.interactive() && reader.output() && !named;
        if interactive
            && binding.is_none()
            && self
                .widget_type(&value)
                .is_some_and(|drawing| drawing.ends_when_dropped())
        {
            let warning = "dropped: assign it to keep it open".to_owned();
            note = Some(match note {
                Some(note) => format!("{note}\n{warning}"),
                None => warning,
            });
        }
        let widget = match &binding {
            Some(_) if interactive => self.widget_of(&value),
            _ => None,
        };
        // A line that binds a value with a widget prints nothing: its chip is the answer.
        let drawn = widget.is_some();
        if let Some((view, drawing)) = widget
            && let Some(name) = &binding
        {
            self.show_widget(name, view, drawing, reader);
        }
        if let Some(name) = binding {
            // `$y = $x` and `$y = [$x]` move what is not `Clone`.
            for origin in carried {
                self.bindings.moved(&origin, self.place(line));
            }
            self.bindings.bind(&name, value);
        }
        match shown {
            Some(shown) if !drawn => Ok(Reply::Json { shown, note }),
            _ => Ok(Reply::Silent),
        }
    }

    fn show_widget(
        &mut self,
        name: &str,
        view: LiveView,
        drawing: Arc<dyn Drawing>,
        reader: &Console,
    ) -> u64 {
        self.shown += 1;
        self.widgets.insert(name.to_owned(), self.shown);
        reader.show(Shown {
            id: self.shown,
            name: format!("${name}"),
            view,
            drawing,
        });
        self.shown
    }

    fn print_snapshot(&self, value: &Value, reader: &Console) -> bool {
        let Some(snapshot) = self
            .widget_type(value)
            .and_then(|drawing| drawing.inline_snapshot(value))
        else {
            return false;
        };
        reader.print(Printed::Card(snapshot));
        true
    }

    /// The widget of the type a value holds: a `Live`'s attached widget or current value, or the
    /// value itself.
    fn widget_type(&self, value: &Value) -> Option<Arc<dyn Drawing>> {
        let Value::Native(native) = value else {
            return None;
        };
        if let Native::Live(view) = native {
            if let Some(widget) = view.widget() {
                return Some(widget);
            }
            let Value::Native(current) = view.read() else {
                return None;
            };
            return self.registry.widget(current.type_name());
        }
        self.registry.widget(native.type_name())
    }

    /// The view of a value whose type has a widget. Static values use the same view without
    /// change cursors; their widget decides when they are done.
    fn widget_of(&self, value: &Value) -> Option<(LiveView, Arc<dyn Drawing>)> {
        let drawing = self.widget_type(value)?;
        let kept = drawing.kept(value).unwrap_or_else(|| value.clone());
        if let Value::Native(Native::Live(view)) = &kept {
            return Some((view.clone(), drawing));
        }
        let watching = Arc::clone(&drawing);
        let watched = kept.clone();
        let view = LiveView::changing(move || kept.clone(), move || watching.changes(&watched));
        Some((view, drawing))
    }

    fn handler_path(&self, name: &str) -> Result<ScriptLocation, CommandError> {
        let name = FilePath::new(name);
        if !name.is_relative() || name.extension().is_none_or(|extension| extension != "fava") {
            return Err(CommandError::new(
                "expected a relative path to a .fava file",
            ));
        }
        let source = self
            .source
            .as_ref()
            .and_then(|source| source.location.as_ref())
            .ok_or_else(|| CommandError::new("a handler path must be declared in a .fava file"))?;
        source.sibling(name).map_err(CommandError::new)
    }

    async fn form(
        &mut self,
        binding: Option<String>,
        fields: &Expr,
        supplied: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let patch = match self.value_of(supplied, line, reader).await? {
            Value::Object(fields)
                if fields
                    .iter()
                    .all(|(key, value)| !key.is_empty() && matches!(value, Value::Text(_))) =>
            {
                fields
            }
            Value::Null => {
                if !reader.interactive() {
                    return Err(CommandError::new(
                        "`form!` needs a terminal or a supplied field patch",
                    ));
                }
                let fields = form_fields(self.value_of(fields, line, reader).await?)?;
                let edited = match reader.form(fields).await {
                    Some(edited) if !edited.is_empty() => edited,
                    answer => {
                        let message = if answer.is_none() {
                            "Canceled."
                        } else {
                            "No changes."
                        };
                        reader
                            .with_output(true)
                            .print(Printed::Text(Text::from(message)));
                        return Ok(Reply::EndCommand);
                    }
                };
                edited
                    .into_iter()
                    .map(|(key, text)| (key, Value::Text(text)))
                    .collect()
            }
            _ => {
                return Err(CommandError::new(
                    "`form!` expects a field patch with text values",
                ));
            }
        };
        if patch.is_empty() {
            return Ok(Reply::EndCommand);
        }
        self.settle(
            binding,
            Value::Object(patch),
            Vec::new(),
            None,
            false,
            line,
            reader,
        )
    }

    async fn register_alias(
        &mut self,
        alias: &Expr,
        handler: &Expr,
        description: Option<&Expr>,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        if !reader.interactive() {
            return Err(CommandError::new("`command!` requires a terminal"));
        }
        if self.aliases_before_startup.is_none() {
            return Err(CommandError::new(
                "`command!` is used when loading a startup client",
            ));
        }
        let (Value::Text(alias), Value::Text(handler)) = (
            self.value_of(alias, line, reader).await?,
            self.value_of(handler, line, reader).await?,
        ) else {
            return Err(CommandError::new(
                "`command!` takes an alias and a script path as text",
            ));
        };
        if alias.is_empty()
            || !alias
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(CommandError::new(
                "a command alias uses letters, digits, `-` and `_`",
            ));
        }
        if alias == HELP_COMMAND || alias == "event" || screen_presentation(&alias).is_some() {
            return Err(CommandError::new(format!(
                "`/{alias}` is a reserved command"
            )));
        }
        if self.aliases.contains_key(&alias) {
            return Err(CommandError::new(format!(
                "`/{alias}` is already registered"
            )));
        }
        let handler = self.handler_path(&handler)?;
        let (description, named_fields) = match description {
            Some(description) => command_options(self.value_of(description, line, reader).await?)?,
            None => (None, false),
        };
        self.aliases.insert(
            alias,
            ClientCommand {
                handler,
                description,
                named_fields,
            },
        );
        Ok(Reply::Silent)
    }

    async fn enter_mode(
        &mut self,
        options: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        if !reader.interactive() {
            return Err(CommandError::new("`mode!` requires a terminal"));
        }
        if self.mode.is_some() {
            return Err(CommandError::new("a terminal mode is already active"));
        }
        let mut env = Env {
            reader,
            line,
            by_value_chain: false,
            watching: None,
        };
        let options = self
            .eval(options, &mut env, false)
            .await
            .map_err(command_error)?;
        let shape = || {
            CommandError::new(
                "`mode!` takes an object with text prompt, on_line and exit, a list of args, and a view",
            )
        };
        let Value::Object(fields) = &options.value else {
            return Err(shape());
        };
        let (
            Some(Value::Text(prompt)),
            Some(Value::Text(handler)),
            Some(Value::List(args)),
            Some(value),
            Some(Value::Text(exit)),
        ) = (
            fields.get("prompt"),
            fields.get("on_line"),
            fields.get("args"),
            fields.get("view"),
            fields.get("exit"),
        )
        else {
            return Err(shape());
        };
        if fields.len() != 5 {
            return Err(shape());
        }
        if !exit.starts_with('/') || exit.len() == 1 || exit.contains(['\r', '\n']) {
            return Err(CommandError::new(
                "a mode's exit must be a slash command on one line",
            ));
        }
        if !args.iter().all(Value::is_clone) {
            return Err(CommandError::new(
                "a mode's line handler arguments must be cloneable",
            ));
        }
        let handler = self.handler_path(handler)?;
        let (view, drawing) = self
            .widget_of(value)
            .ok_or_else(|| CommandError::new("a mode's view must have a terminal widget"))?;
        self.consume(&options, line);
        self.mode = Some(Mode {
            prompt: prompt.clone(),
            handler,
            args: args.clone(),
            exit: exit.clone(),
        });
        self.shown += 1;
        reader.show_mode(Shown {
            id: self.shown,
            name: String::new(),
            view,
            drawing,
        });
        Ok(Reply::Silent)
    }

    pub(crate) fn mode_prompt(&self) -> Option<&str> {
        self.mode.as_ref().map(|mode| mode.prompt.as_str())
    }

    async fn leave_mode(&mut self, reader: &Console) {
        if self.mode.take().is_some() {
            reader.clear_mode().await;
        }
    }

    /// A line from the editor. A mode takes literal text before ordinary slash or language parsing.
    pub(crate) async fn terminal_line(
        &mut self,
        text: &str,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        if let Some(mode) = &self.mode {
            if text == mode.exit {
                self.leave_mode(reader).await;
            } else if !text.is_empty() {
                let command = mode.handler.read().map_err(CommandError::new)?;
                let args = std::iter::once(Value::Text(text.to_owned()))
                    .chain(mode.args.iter().cloned())
                    .collect();
                self.run_command(command, args, reader).await?;
            }
            return Ok(Reply::Silent);
        }

        let Some(words) = text.trim_start().strip_prefix('/') else {
            return self.line(text, line, reader, false).await;
        };
        let (alias, tail) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
        let Some(command) = self.aliases.get(alias) else {
            return self.screen_instruction(text, reader).await;
        };
        let handler = command.handler.read().map_err(CommandError::new)?;
        let args = if command.named_fields {
            let fields = syntax::slash_fields(tail)?;
            if fields.is_empty() {
                Vec::new()
            } else {
                vec![Value::Object(
                    fields
                        .into_iter()
                        .map(|(key, text)| (key, Value::Text(text)))
                        .collect(),
                )]
            }
        } else {
            self.terminal_arguments(tail, line, reader).await?
        };
        self.run_command(handler, args, reader).await?;
        Ok(Reply::Silent)
    }

    async fn terminal_arguments(
        &self,
        tail: &str,
        line: usize,
        reader: &Console,
    ) -> Result<Vec<Value>, CommandError> {
        let args = syntax::slash_arguments(tail)?;
        let mut env = Env {
            reader,
            line,
            by_value_chain: false,
            watching: None,
        };
        let args = self
            .eval_args(&args, &mut env)
            .await
            .map_err(command_error)?;
        pending(args.iter()).map_err(command_error)?;
        for arg in &args {
            self.consume(arg, line);
        }
        Ok(args.into_iter().map(|arg| arg.value).collect())
    }

    /// A shared terminal instruction. `/help` lists the client's commands. The widget instructions
    /// control presentation (A85, A89, A121). Without a terminal, hiding a bound value does nothing.
    pub(crate) async fn screen_instruction(
        &mut self,
        text: &str,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let instruction = words.first().copied().unwrap_or("/");
        let alias = instruction.strip_prefix('/');
        if alias == Some(HELP_COMMAND) {
            if !reader.interactive() {
                return Err(CommandError::new(format!(
                    "`{instruction}` is a terminal instruction, not part of the language: a script cannot use it"
                )));
            }
            if words.len() != 1 {
                return Err(CommandError::new(format!(
                    "`{instruction}` takes no arguments"
                )));
            }
            return Ok(Reply::Help(
                self.client_help()
                    .unwrap_or_else(|| Text::from("No client commands registered.")),
            ));
        }
        let presentation = alias.and_then(screen_presentation)
            .ok_or_else(|| CommandError::new(format!(
                "`{instruction}` is not a terminal instruction; the terminal has `/{HELP_COMMAND}`, `/hide $x`, `/collapse $x` and `/expand $x`"
            )))?;
        if !reader.interactive() && presentation != Presentation::Hidden {
            return Err(CommandError::new(format!(
                "`{instruction}` is a terminal instruction, not part of the language: a script cannot use it"
            )));
        }
        let name = match words.as_slice() {
            [_, variable] => variable.strip_prefix('$').filter(|name| {
                !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
            }),
            _ => None,
        }
        .ok_or_else(|| {
            CommandError::new(format!(
                "`{instruction}` takes one variable, such as `{instruction} $p`"
            ))
        })?;
        let value = self
            .bindings
            .read(name)
            .map_err(|failure| CommandError::new(failure.message()))?;
        if !reader.interactive() {
            return Ok(Reply::Silent);
        }
        let id = match self.widgets.get(name).copied() {
            Some(id) => id,
            None => {
                let Some((view, drawing)) = self.widget_of(&value) else {
                    return Err(CommandError::new(format!(
                        "{instruction}: ${name} never had a widget"
                    )));
                };
                if presentation == Presentation::Hidden {
                    return Ok(Reply::Silent);
                }
                self.show_widget(name, view, drawing, reader)
            }
        };
        reader
            .present(id, presentation)
            .await
            .map_err(|message| CommandError::new(format!("{instruction}: {message}")))?;
        Ok(Reply::Silent)
    }

    /// Runs one statement. Each runs within its own deadline, except `run!`, whose statements
    /// each have theirs: only its name and arguments are evaluated within this one.
    async fn statement(
        &mut self,
        statement: Statement,
        number: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let Statement { kind, source, .. } = statement;
        match kind {
            Kind::Run {
                binding,
                name,
                args,
            } => {
                let (value, carried) = self.call_command(&name, &args, number, reader).await?;
                self.settle(binding, value, carried, None, false, number, reader)
            }
            Kind::Macro(call) => {
                within(
                    self.passwords.clone(),
                    Arc::clone(&self.last_wait),
                    self.macro_call(call, number, reader),
                )
                .await
            }
            Kind::Expr { binding, expr } => {
                within(
                    self.passwords.clone(),
                    Arc::clone(&self.last_wait),
                    self.expression(binding, expr, &source, number, reader),
                )
                .await
            }
        }
    }

    /// A command's name and arguments, evaluated in the caller's statement context. A variable
    /// given twice is the call's error, before anything moves.
    async fn command_arguments(
        &self,
        name: &Expr,
        args: &[Expr],
        macro_name: &str,
        line: usize,
        reader: &Console,
    ) -> Result<(String, Vec<Evaluated>), CommandError> {
        let mut env = Env {
            reader,
            line,
            by_value_chain: false,
            watching: None,
        };
        let name = self
            .eval(name, &mut env, false)
            .await
            .map_err(command_error)?;
        let Value::Text(name) = name.value else {
            return Err(CommandError::new(format!(
                "`{macro_name}` takes the command's name as text"
            )));
        };
        let args = self
            .eval_args(args, &mut env)
            .await
            .map_err(command_error)?;
        pending(args.iter()).map_err(command_error)?;
        Ok((name, args))
    }

    /// `run!(name, args..)`: runs the command `name` against the caller's variables with the
    /// arguments as `$1`, `$2`, ..., and gives the value of its last statement, with the caller's
    /// variables that value carries: they move if the caller binds it.
    ///
    /// The call takes the arguments by value as a Rust call does, once the command is found.
    /// Boxed, since a command can run a command.
    fn call_command<'a>(
        &'a mut self,
        name: &'a Expr,
        args: &'a [Expr],
        line: usize,
        reader: &'a Console,
    ) -> CommandRun<'a> {
        Box::pin(async move {
            let (name, args) = within(
                self.passwords.clone(),
                Arc::clone(&self.last_wait),
                self.command_arguments(name, args, "run!", line, reader),
            )
            .await?;
            let command =
                commands::find(self.commands.as_deref(), &name).map_err(CommandError::new)?;
            for arg in &args {
                self.consume(arg, line);
            }
            self.run_command(
                command,
                args.into_iter().map(|arg| arg.value).collect(),
                reader,
            )
            .await
        })
    }

    /// The common command runner for immediate calls and captured session hooks.
    fn run_command<'a>(
        &'a mut self,
        command: StatementFile,
        args: Vec<Value>,
        reader: &'a Console,
    ) -> CommandRun<'a> {
        Box::pin(async move {
            let _arguments = Positionals::bind(&self.bindings, args);
            let caller = self.source.replace(command.source.clone());
            let result = self
                .command_statements(&command.source.label, &command.text, reader)
                .await;
            self.source = caller;
            result
        })
    }

    /// Attempts every registered cleanup once, keeping the session's original outcome.
    pub(crate) async fn exit(&mut self, reader: &Console) {
        self.source = None;
        self.aliases_before_startup = None;
        self.leave_mode(reader).await;
        for pane in std::mem::take(&mut self.panes).into_iter().rev() {
            let _ = tokio::time::timeout(Duration::from_secs(5), pane.close()).await;
        }
        for (name, args) in std::mem::take(&mut self.exit_hooks) {
            let result = match commands::find(self.commands.as_deref(), &name) {
                Ok(command) => self.run_command(command, args, reader).await.map(|_| ()),
                Err(error) => Err(CommandError::new(error)),
            };
            if let Err(error) = result {
                reader.print(Printed::InitError(format!("on_exit `{name}`: {error}")));
            }
        }
    }

    pub(crate) fn set_binding(&self, name: &str, value: Value) {
        self.bindings.bind(name, value);
    }

    pub(crate) fn get_binding(&self, name: &str) -> Result<Value, CommandError> {
        let value = self
            .bindings
            .read(name)
            .map_err(|failure| CommandError::new(failure.message()))?;
        if !value.is_clone() {
            return Err(CommandError::new(format!(
                "${name} is not cloneable; use `$pane.eval(...)` to read its fields"
            )));
        }
        Ok(value)
    }

    fn resolve_pane_script(&self, path: &str) -> Result<StatementFile, CommandError> {
        let file = FilePath::new(path);
        let resolved = if file.is_absolute() {
            file.to_path_buf()
        } else if let Some(ScriptLocation::File(base)) =
            self.source.as_ref().and_then(|s| s.location.as_ref())
        {
            base.parent()
                .map_or_else(|| file.to_path_buf(), |parent| parent.join(file))
        } else {
            file.to_path_buf()
        };
        StatementFile::read(&resolved)
            .map_err(|error| CommandError::new(format!("{}: {error}", resolved.display())))
    }

    async fn spawn_pane_macro(
        &mut self,
        binding: Option<String>,
        title: &Expr,
        options: Option<&Expr>,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        if self.is_child_pane {
            return Err(CommandError::new(
                "nested `pane!` calls are not supported; create panes from the coordinator",
            ));
        }
        let Value::Text(title) = self.value_of(title, line, reader).await? else {
            return Err(CommandError::new(
                "`pane!` takes a pane title as text: `$alice = pane!(\"Alice\")`",
            ));
        };
        if title.trim().is_empty() {
            return Err(CommandError::new("a pane title cannot be empty"));
        }
        let default_init = || {
            StatementFile::embedded("init.fava (the default)", crate::app::DEFAULT_INIT)
        };
        let mut startup = None;
        let mut init = Some(default_init());
        let mut vars = Vec::new();
        let mut color: Option<Color> = None;
        if let Some(options_expr) = options {
            let mut env = Env {
                reader,
                line,
                by_value_chain: false,
                watching: None,
            };
            let evaluated = self
                .eval(options_expr, &mut env, false)
                .await
                .map_err(command_error)?;
            match &evaluated.value {
                Value::Text(path) => {
                    startup = Some(self.resolve_pane_script(path)?);
                }
                Value::Object(fields) => {
                    for (key, value) in fields {
                        match key.as_str() {
                            "startup" => match value {
                                Value::Null => startup = None,
                                Value::Text(path) => {
                                    startup = Some(self.resolve_pane_script(path)?);
                                }
                                _ => {
                                    return Err(CommandError::new(
                                        "`pane!` option `startup` takes a .fava path as text",
                                    ));
                                }
                            },
                            "init" => match value {
                                Value::Null => init = None,
                                Value::Text(path) => {
                                    init = Some(self.resolve_pane_script(path)?);
                                }
                                _ => {
                                    return Err(CommandError::new(
                                        "`pane!` option `init` takes a .fava path as text or null",
                                    ));
                                }
                            },
                            "color" => match value {
                                Value::Null => color = None,
                                Value::Text(name) => {
                                    color = Some(name.parse::<Color>().map_err(|_| {
                                        CommandError::new(format!(
                                            "`pane!` does not know color `{name}`"
                                        ))
                                    })?);
                                }
                                _ => {
                                    return Err(CommandError::new(
                                        "`pane!` option `color` takes a color name as text",
                                    ));
                                }
                            },
                            "vars" => match value {
                                Value::Object(map) => {
                                    for (var_name, var_value) in map {
                                        if var_name.is_empty()
                                            || !var_name
                                                .chars()
                                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                                        {
                                            return Err(CommandError::new(format!(
                                                "`pane!` var `{var_name}` is not a variable name"
                                            )));
                                        }
                                        vars.push((var_name.clone(), var_value.clone()));
                                    }
                                }
                                _ => {
                                    return Err(CommandError::new(
                                        "`pane!` option `vars` takes an object of variable bindings",
                                    ));
                                }
                            },
                            other => {
                                return Err(CommandError::new(format!(
                                    "`pane!` does not know option `{other}`; valid options are `startup`, `init`, `color`, `vars`"
                                )));
                            }
                        }
                    }
                }
                _ => {
                    return Err(CommandError::new(
                        "`pane!` second argument takes a startup .fava path or {startup, init, color, vars}",
                    ));
                }
            }
            self.consume(&evaluated, line);
        }

        self.next_pane_id += 1;
        let id = self.next_pane_id;
        let coordinator = self
            .passwords
            .clone()
            .unwrap_or_else(|| reader.with_output(true));
        let handle = pane::spawn_pane(
            id,
            title,
            PaneOptions {
                startup,
                init,
                vars,
                color,
            },
            Arc::clone(&self.registry),
            self.commands.clone(),
            coordinator,
        )
        .await?;
        self.panes.push(handle.clone());
        self.settle(
            binding,
            Value::Native(Native::Pane(handle)),
            Vec::new(),
            None,
            false,
            line,
            reader,
        )
    }

    fn echo_pane_prompt(prompt: &str, text: &str, reader: &Console) {
        let indent = " ".repeat(prompt.chars().count());
        let lines: Vec<Line<'static>> = text
            .split('\n')
            .enumerate()
            .map(|(index, line)| {
                let lead = if index == 0 {
                    prompt.to_owned()
                } else {
                    indent.clone()
                };
                Line::from(vec![
                    Span::styled(lead, Style::new().add_modifier(Modifier::BOLD)),
                    Span::raw(line.to_owned()),
                ])
            })
            .collect();
        reader.with_output(true).print(Printed::Text(Text::from(lines)));
    }

    /// Runs a line driven by the coordinator as if typed into this pane, returning its value.
    pub(crate) async fn run_pane_line(
        &mut self,
        text: &str,
        line: usize,
        reader: &Console,
    ) -> Result<Value, CommandError> {
        if let Some(mode) = &self.mode {
            if text == mode.exit {
                let prompt = mode.prompt.clone();
                Self::echo_pane_prompt(&prompt, text, reader);
                self.leave_mode(reader).await;
                return Ok(Value::Null);
            }
            if text.is_empty() {
                return Ok(Value::Null);
            }
            let command = mode.handler.read().map_err(CommandError::new)?;
            let args = std::iter::once(Value::Text(text.to_owned()))
                .chain(mode.args.iter().cloned())
                .collect();
            let (value, _) = self.run_command(command, args, reader).await?;
            return Ok(if value.is_clone() { value } else { Value::Null });
        }

        if let Some(words) = text.trim_start().strip_prefix('/') {
            let prompt = format!("{}> ", self.prompt_text());
            Self::echo_pane_prompt(&prompt, text, reader);
            let (alias, tail) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
            if let Some(command) = self.aliases.get(alias) {
                let handler = command.handler.read().map_err(CommandError::new)?;
                let args = if command.named_fields {
                    let fields = syntax::slash_fields(tail)?;
                    if fields.is_empty() {
                        Vec::new()
                    } else {
                        vec![Value::Object(
                            fields
                                .into_iter()
                                .map(|(key, text)| (key, Value::Text(text)))
                                .collect(),
                        )]
                    }
                } else {
                    self.terminal_arguments(tail, line, reader).await?
                };
                let (value, _) = self.run_command(handler, args, reader).await?;
                return Ok(if value.is_clone() { value } else { Value::Null });
            }
            let reply = self.screen_instruction(text, reader).await?;
            reply.print(reader);
            return Ok(Value::Null);
        }

        let mut last_value = Value::Null;
        for (offset, stmt_text) in statements(text) {
            let stmt_line = line + offset.saturating_sub(1);
            let Some(statement) = read(&stmt_text)? else {
                continue;
            };
            if statement.input.unwrap_or(true) {
                let prompt = format!("{}> ", self.prompt_text());
                Self::echo_pane_prompt(&prompt, &statement.source, reader);
            }
            let stmt_reader = reader.with_output(statement.output.unwrap_or(true));
            let Statement { kind, source, .. } = statement;
            match kind {
                Kind::Expr { binding, expr } => {
                    let (value, reply) = within(
                        self.passwords.clone(),
                        Arc::clone(&self.last_wait),
                        async {
                            let (outcome, by_value_chain) =
                                self.evaluate(&expr, stmt_line, &stmt_reader).await;
                            let (value, carried) = match outcome {
                                Ok(done) => (done.value, done.origins),
                                Err(Failure::Call(message)) if binding.is_some() => (
                                    Value::from_json(
                                        serde_json::json!({ "error": true, "message": message }),
                                    ),
                                    Vec::new(),
                                ),
                                Err(failure) => return Err(CommandError::new(failure.message())),
                            };
                            let note = if binding.is_none() && by_value_chain {
                                self.hint(&expr, &value, &source)
                            } else {
                                None
                            };
                            let returned = if binding.is_none() || value.is_clone() {
                                value.clone()
                            } else {
                                Value::Null
                            };
                            let named = matches!(expr, Expr::Var(_));
                            let reply = self.settle(
                                binding,
                                value,
                                carried,
                                note,
                                named,
                                stmt_line,
                                &stmt_reader,
                            )?;
                            Ok((returned, reply))
                        },
                    )
                    .await?;
                    reply.print(&stmt_reader);
                    last_value = value;
                }
                Kind::Run {
                    binding,
                    name,
                    args,
                } => {
                    let (value, carried) = self
                        .call_command(&name, &args, stmt_line, &stmt_reader)
                        .await?;
                    let returned = if binding.is_none() || value.is_clone() {
                        value.clone()
                    } else {
                        Value::Null
                    };
                    let reply = self.settle(
                        binding,
                        value,
                        carried,
                        None,
                        false,
                        stmt_line,
                        &stmt_reader,
                    )?;
                    reply.print(&stmt_reader);
                    last_value = returned;
                }
                Kind::Macro(Macro::Cmd { binding, text }) => {
                    let value = within(
                        self.passwords.clone(),
                        Arc::clone(&self.last_wait),
                        self.cmd_value(&text, stmt_line, &stmt_reader),
                    )
                    .await?;
                    let returned = value.clone();
                    let reply = self.settle(
                        binding,
                        value,
                        Vec::new(),
                        None,
                        false,
                        stmt_line,
                        &stmt_reader,
                    )?;
                    reply.print(&stmt_reader);
                    last_value = returned;
                }
                Kind::Macro(call) => {
                    let reply = within(
                        self.passwords.clone(),
                        Arc::clone(&self.last_wait),
                        self.macro_call(call, stmt_line, &stmt_reader),
                    )
                    .await?;
                    reply.print(&stmt_reader);
                    last_value = Value::Null;
                }
            }
        }
        Ok(last_value)
    }

    /// Evaluates language statement(s) quietly in this pane (bypassing `mode!`), returning the
    /// final statement's value.
    pub(crate) async fn eval_pane_code(
        &mut self,
        code: &str,
        reader: &Console,
    ) -> Result<Value, CommandError> {
        let body = statements(code);
        let mut last = Value::Null;
        for (index, (start, text)) in body.iter().enumerate() {
            let Some((value, _)) = self
                .command_statement(text, *start, index + 1 == body.len(), reader)
                .await?
            else {
                return Ok(Value::Null);
            };
            last = if value.is_clone() { value } else { Value::Null };
        }
        Ok(last)
    }

    /// The statements of a command file in order; the last one's value is the command's. A
    /// failure names the file and the line the statement starts on.
    async fn command_statements(
        &mut self,
        file: &str,
        text: &str,
        reader: &Console,
    ) -> Result<(Value, Vec<String>), CommandError> {
        let body = statements(text);
        let mut result = (Value::Null, Vec::new());
        for (index, (start, text)) in body.iter().enumerate() {
            let statement = self
                .command_statement(text, *start, index + 1 == body.len(), reader)
                .await
                .map_err(|error| CommandError::new(format!("{file} line {start}: {error}")))?;
            let Some(statement) = statement else {
                return Ok((Value::Null, Vec::new()));
            };
            result = statement;
        }
        Ok(result)
    }

    /// One script statement. Its presentation is independent of its caller, and a final bare
    /// expression, `cmd!` or `run!` also gives the command's native return value.
    async fn command_statement(
        &mut self,
        text: &str,
        start: usize,
        last: bool,
        reader: &Console,
    ) -> Result<Option<(Value, Vec<String>)>, CommandError> {
        let Some(statement) = read(text)? else {
            return Ok(Some((Value::Null, Vec::new())));
        };
        let reader = Self::rendering(&statement, true, reader);
        let result = match statement.kind {
            Kind::Expr {
                binding: None,
                expr,
            } if last => {
                within(
                    self.passwords.clone(),
                    Arc::clone(&self.last_wait),
                    self.final_expression(&expr, start, &reader),
                )
                .await
            }
            Kind::Macro(Macro::Cmd {
                binding: None,
                text: command,
            }) if last => {
                let value = within(
                    self.passwords.clone(),
                    Arc::clone(&self.last_wait),
                    self.cmd_value(&command, start, &reader),
                )
                .await?;
                Ok((value, Vec::new()))
            }
            Kind::Run {
                binding: None,
                name,
                args,
            } if last => self.call_command(&name, &args, start, &reader).await,
            kind => {
                let statement = Statement {
                    kind,
                    source: statement.source,
                    input: statement.input,
                    output: statement.output,
                };
                let reply = self.statement(statement, start, &reader).await?;
                if matches!(reply, Reply::EndCommand) {
                    return Ok(None);
                }
                reply.print(&reader);
                return Ok(Some((Value::Null, Vec::new())));
            }
        }?;
        if reader.output() && !self.print_snapshot(&result.0, &reader) {
            Reply::Json {
                shown: result.0.to_json(),
                note: None,
            }
            .print(&reader);
        }
        Ok(Some(result))
    }

    /// The value of a command's last statement, when that is a bare expression, and the caller's
    /// variables it carries.
    async fn final_expression(
        &self,
        expr: &Expr,
        line: usize,
        reader: &Console,
    ) -> Result<(Value, Vec<String>), CommandError> {
        let (outcome, _) = self.evaluate(expr, line, reader).await;
        let done = outcome.map_err(command_error)?;
        // The command's own arguments go with its frame; the caller's variables stay pending
        // for the caller's `settle`, which moves them only if the result is bound.
        let carried = done
            .origins
            .into_iter()
            .filter(|origin| !is_positional(origin))
            .collect();
        Ok((done.value, carried))
    }
}

fn command_options(value: Value) -> Result<(Option<String>, bool), CommandError> {
    if let Value::Text(description) = value {
        return Ok((Some(description), false));
    }
    let shape = || {
        CommandError::new(
            "`command!` takes description text or {description, arguments: \"fields\"}",
        )
    };
    let Value::Object(mut options) = value else {
        return Err(shape());
    };
    let description = match options.remove("description") {
        None => None,
        Some(Value::Text(text)) => Some(text),
        _ => return Err(shape()),
    };
    let named_fields = match options.remove("arguments") {
        None => false,
        Some(Value::Text(mode)) if mode == "fields" => true,
        _ => return Err(shape()),
    };
    if !options.is_empty() {
        return Err(shape());
    }
    Ok((description, named_fields))
}

fn form_fields(value: Value) -> Result<Vec<FormField>, CommandError> {
    let shape = || {
        CommandError::new(
            "`form!` needs a nonempty list of {key, label, value} fields with text or null values",
        )
    };
    let Value::List(fields) = value else {
        return Err(shape());
    };
    if fields.is_empty() {
        return Err(shape());
    }
    let mut keys = BTreeSet::new();
    fields
        .into_iter()
        .map(|field| {
            let Value::Object(mut field) = field else {
                return Err(shape());
            };
            let (Some(Value::Text(key)), Some(Value::Text(label)), Some(value)) = (
                field.remove("key"),
                field.remove("label"),
                field.remove("value"),
            ) else {
                return Err(shape());
            };
            if !field.is_empty() || key.is_empty() || label.is_empty() {
                return Err(shape());
            }
            if !keys.insert(key.clone()) {
                return Err(CommandError::new(format!(
                    "form field `{key}` is defined more than once"
                )));
            }
            let value = match value {
                Value::Null => String::new(),
                Value::Text(text) => text,
                _ => return Err(shape()),
            };
            Ok(FormField { key, label, value })
        })
        .collect()
}

/// The fields `.name` reads on a native value, for help and completion.
pub(crate) fn native_fields(value: &Value) -> serde_json::Value {
    match value {
        Value::Native(_) => value.to_json(),
        _ => serde_json::Value::Null,
    }
}

impl Engine {
    fn rendering(statement: &Statement, script: bool, reader: &Console) -> Console {
        if script && statement.input.unwrap_or(false) {
            reader
                .with_output(true)
                .print(Printed::Input(statement.source.clone()));
        }
        reader.with_output(statement.output.unwrap_or(!script))
    }

    /// Gives the engine the handle it asks passwords through.
    pub(crate) fn attach(&mut self, console: Console) {
        self.passwords = Some(console);
    }

    /// Runs one statement, which starts on line `number` of the input, within the deadline.
    pub(crate) async fn line(
        &mut self,
        text: &str,
        number: usize,
        reader: &Console,
        script: bool,
    ) -> Result<Reply, CommandError> {
        match read(text)? {
            None => Ok(Reply::Silent),
            Some(statement) => {
                let reader = Self::rendering(&statement, script, reader);
                let reply = self.statement(statement, number, &reader).await?;
                Ok(if reader.output() {
                    reply
                } else {
                    Reply::Silent
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn print_sends_colored_text_through_the_console() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;
        use ratatui::style::Color;
        use ratatui::widgets::{Paragraph, Widget};

        let mut engine = Engine::new(Arc::new(Registry::new(Vec::new())), Bindings::default());
        let (console, mut asks) = Console::new(true);
        let reply = engine
            .line(
                "print!(\"as \", {text: \"Alice\\nBob\", color: \"cyan\"}, \".\")",
                1,
                &console,
                false,
            )
            .await
            .unwrap();
        assert!(matches!(reply, Reply::Silent));
        let Some(crate::console::Ask::Print(Printed::Text(text))) = asks.recv().await else {
            panic!("print! did not send narration to the console");
        };
        assert_eq!(text.to_string(), "as Alice\nBob.");
        let area = Rect::new(0, 0, 10, 2);
        let mut buffer = Buffer::empty(area);
        Paragraph::new(text).render(area, &mut buffer);
        assert_eq!(buffer[(0, 0)].fg, Color::Reset);
        assert_eq!(buffer[(3, 0)].fg, Color::Cyan);
        assert_eq!(buffer[(0, 1)].fg, Color::Cyan);
        assert_eq!(buffer[(3, 1)].fg, Color::Reset);
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    fn reference(bindings: &Bindings, name: &str, fields: &[&str]) -> BindingReference {
        BindingReference {
            bindings: Arc::downgrade(&bindings.0),
            path: Path {
                name: name.to_owned(),
                fields: fields.iter().map(|field| (*field).to_owned()).collect(),
            },
        }
    }

    #[tokio::test]
    async fn references_follow_rebinding_fields_moves_and_store_lifetime() {
        let bindings = Bindings::default();
        bindings.bind("a", Value::from_json(serde_json::json!({"items": [1]})));
        let reference = reference(&bindings, "a", &["items", "0"]);
        assert_eq!(reference.resolve().unwrap().to_json(), serde_json::json!(1));
        let mut changes = reference.changes().pop().unwrap();
        bindings.bind("a", Value::from_json(serde_json::json!({"items": [2]})));
        changes.changed().await.unwrap();
        assert_eq!(reference.resolve().unwrap().to_json(), serde_json::json!(2));
        bindings.bind("a", Value::Null);
        assert!(reference.resolve().err().unwrap().contains("no field"));
        bindings.moved("a", "line 4".to_owned());
        assert_eq!(
            reference.resolve().err().as_deref(),
            Some("$a was moved on line 4")
        );
        // A reference stored by its own owner cannot keep the owner alive.
        bindings.bind("a", Value::Reference(reference.clone()));
        let store = Arc::downgrade(&bindings.0);
        drop(bindings);
        assert!(store.upgrade().is_none());
        assert_eq!(
            reference.resolve().err().as_deref(),
            Some("the binding store is gone")
        );
        assert!(reference.changes().is_empty());
    }

    #[tokio::test]
    async fn references_reuse_native_changes_only_on_the_referenced_path() {
        let bindings = Bindings::default();
        let selected = fava_live::Value::new(1_u64);
        let unrelated = fava_live::Value::new(9_u64);
        let live = |producer: &fava_live::Value<u64>| {
            Value::Native(Native::Live(LiveView::new(producer.live(), |value| {
                Value::Number((*value).into())
            })))
        };
        bindings.bind(
            "a",
            Value::Object(BTreeMap::from([
                ("selected".to_owned(), live(&selected)),
                ("unrelated".to_owned(), live(&unrelated)),
            ])),
        );
        let reference = reference(&bindings, "a", &["selected"]);
        let mut changes = reference.changes();
        assert_eq!(
            changes.len(),
            2,
            "the revision plus the selected live value"
        );
        let mut selected_changes = changes.pop().unwrap();
        unrelated.set(10).unwrap();
        tokio::select! {
            biased;
            _ = selected_changes.changed() => panic!("unrelated native value woke the reference"),
            () = std::future::ready(()) => {}
        }
        selected.set(2).unwrap();
        selected_changes.changed().await.unwrap();
        assert_eq!(reference.resolve().unwrap().to_json(), serde_json::json!(2));

        let replacement = fava_live::Value::new(3_u64);
        let changes = reference.changes();
        bindings.bind(
            "a",
            Value::Object(BTreeMap::from([(
                "selected".to_owned(),
                live(&replacement),
            )])),
        );
        crate::wait::any_changed(changes).await.unwrap();
        assert_eq!(reference.resolve().unwrap().to_json(), serde_json::json!(3));
        let mut rebound_changes = reference.changes().pop().unwrap();
        selected.set(4).unwrap();
        tokio::select! {
            biased;
            _ = rebound_changes.changed() => panic!("the previous native source remains watched"),
            () = std::future::ready(()) => {}
        }
        replacement.set(5).unwrap();
        rebound_changes.changed().await.unwrap();
        assert_eq!(reference.resolve().unwrap().to_json(), serde_json::json!(5));
    }

    fn read_json(bindings: &Bindings, name: &str) -> Result<serde_json::Value, String> {
        bindings
            .read(name)
            .map(|value| value.to_json())
            .map_err(|failure| failure.message().to_owned())
    }

    #[test]
    fn a_missing_argument_reads_null_and_any_other_unbound_name_is_an_error() {
        let bindings = Bindings::default();
        assert_eq!(read_json(&bindings, "1"), Ok(serde_json::Value::Null));
        assert_eq!(read_json(&bindings, "12"), Ok(serde_json::Value::Null));
        assert_eq!(
            read_json(&bindings, "x1"),
            Err("`$x1` is not bound".to_owned())
        );
    }

    #[test]
    fn a_callers_arguments_come_back_with_their_state_when_the_inner_call_ends() {
        let bindings = Bindings::default();
        bindings.bind("keep", text("k"));
        let outer = Positionals::bind(&bindings, vec![text("a"), text("b"), text("c")]);
        bindings.moved("2", "line 7".to_owned());
        {
            let _inner = Positionals::bind(&bindings, vec![text("x")]);
            assert_eq!(read_json(&bindings, "1"), Ok(serde_json::json!("x")));
            // The inner call has no second argument, whatever the outer one had.
            assert_eq!(read_json(&bindings, "2"), Ok(serde_json::Value::Null));
            assert_eq!(read_json(&bindings, "3"), Ok(serde_json::Value::Null));
            assert_eq!(read_json(&bindings, "keep"), Ok(serde_json::json!("k")));
            // Ordinary assignments made inside the call are the caller's.
            bindings.bind("assigned", text("inside"));
        }
        assert_eq!(read_json(&bindings, "1"), Ok(serde_json::json!("a")));
        assert_eq!(
            read_json(&bindings, "2"),
            Err("$2 was moved on line 7".to_owned())
        );
        assert_eq!(read_json(&bindings, "3"), Ok(serde_json::json!("c")));
        assert_eq!(
            read_json(&bindings, "assigned"),
            Ok(serde_json::json!("inside"))
        );
        drop(outer);
        assert_eq!(read_json(&bindings, "1"), Ok(serde_json::Value::Null));
        assert_eq!(read_json(&bindings, "2"), Ok(serde_json::Value::Null));
        assert_eq!(read_json(&bindings, "keep"), Ok(serde_json::json!("k")));
    }

    #[tokio::test]
    async fn a_call_that_is_cancelled_still_puts_the_callers_arguments_back() {
        let bindings = Bindings::default();
        let _outer = Positionals::bind(&bindings, vec![text("a")]);
        let call = async {
            let _inner = Positionals::bind(&bindings, vec![text("x")]);
            std::future::pending::<()>().await;
        };
        let cancelled = tokio::time::timeout(Duration::from_millis(10), call).await;
        assert!(cancelled.is_err());
        assert_eq!(read_json(&bindings, "1"), Ok(serde_json::json!("a")));
    }
}
