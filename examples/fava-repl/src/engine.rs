//! The interpreter of the object-shaped language (`docs/specs/e2e-apps.md`, A67 to A72): it
//! evaluates statements against the session's variables and the mounted modules, with Rust's
//! ownership (A69) and the 30 s command deadline (A16).

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fava_live::Changes;
use tokio::time::Instant;

use crate::console::Console;
use crate::error::CommandError;
use crate::module::{Call, Failure, Function, Named, Receiver, Registry};
use crate::run::Reply;
use crate::syntax::{self, Comparison, Expr, HelpTarget, Kind, Macro, Parsed, Part, Template};
use crate::value::{LiveView, Native, Value};
use crate::widget::{Drawing, Shown};

/// No statement runs longer than this, whatever it does.
const DEADLINE: Duration = Duration::from_secs(30);

/// What a name holds: a value, or the line it was moved on.
#[derive(Clone)]
pub(crate) enum Slot {
    Value(Value),
    Moved(usize),
}

/// The session's variables. Clones share one set: the engine binds and reads, the terminal's
/// completer reads.
#[derive(Clone, Default)]
pub(crate) struct Bindings(Arc<Mutex<BTreeMap<String, Slot>>>);

impl Bindings {
    fn locked(&self) -> MutexGuard<'_, BTreeMap<String, Slot>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn bind(&self, name: &str, value: Value) {
        self.locked().insert(name.to_owned(), Slot::Value(value));
    }

    fn moved(&self, name: &str, line: usize) {
        self.locked().insert(name.to_owned(), Slot::Moved(line));
    }

    pub(crate) fn get(&self, name: &str) -> Option<Slot> {
        self.locked().get(name).cloned()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.locked().keys().cloned().collect()
    }

    pub(crate) fn read(&self, name: &str) -> Result<Value, Failure> {
        match self.get(name) {
            None => Err(Failure::repl(format!("`${name}` is not bound"))),
            Some(Slot::Moved(line)) => {
                Err(Failure::repl(format!("${name} was moved on line {line}")))
            }
            Some(Slot::Value(value)) => Ok(value),
        }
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

type Eval<'a> = Pin<Box<dyn Future<Output = Result<Evaluated, Failure>> + 'a>>;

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
        }
    }

    /// Marks the variables a value carries as moved, as Rust moves them into its consumer.
    fn consume(&self, evaluated: &Evaluated, line: usize) {
        for origin in &evaluated.origins {
            self.bindings.moved(origin, line);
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
                Expr::Var(name) => {
                    let value = self.bindings.read(name)?;
                    let origins = if value.is_clone() {
                        Vec::new()
                    } else {
                        vec![name.clone()]
                    };
                    Ok(Evaluated { value, origins })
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
                    let Value::Native(native) = &receiver.value else {
                        return Err(Failure::repl(format!(
                            "{} has no methods",
                            receiver.value.type_name()
                        )));
                    };
                    let type_name = native.type_name();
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
                    Ok(Evaluated::of(Value::Native(match named {
                        Named::Mapping(mapping) => Native::Mapping(mapping),
                        Named::Order(by) => Native::Order(by),
                    })))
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
        self.bindings.moved(name, env.line);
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
        if args.len() > function.params.len() {
            return Err(Failure::repl(format!(
                "`{}` takes {} argument(s), got {}",
                function.name,
                function.params.len(),
                args.len()
            )));
        }
        while args.len() < function.params.len() {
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
        let moved_args = args
            .iter()
            .zip(function.params)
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
            for (arg, param) in args.iter().zip(function.params) {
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
        value.compared().to_string()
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
        if (left.compared() == right.compared()) == equal {
            Ok(Reply::Json {
                shown: left.to_json(true),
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
        if value.compared() == serde_json::Value::Bool(true) {
            Ok(Reply::Json {
                shown: value.to_json(true),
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
            Macro::Cmd { binding, text } => self.cmd(binding, &text, line, reader).await,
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
                self.value_help(&value)
            }
            Some(HelpTarget::Path(path)) => self.path_help(path)?,
        };
        Ok(Reply::Help(text))
    }

    fn general_help(&self) -> String {
        let mut text = String::from(
            "Forms:
  $x = Type::function(args)              calls a function; chains: Type::new().method(args)
  $x = $y.method(args)                   calls a method; `self` methods return a new value
  $x, $x.field.0, $x.list.count          prints a value
  $e = <call>                            binds { error, message } if the call returns Err
  \"hi ${x.field}\"                        a string interpolates `${name.field}`; `\\$` is a literal `$`
  drop($x)                               ends a value
  assert_eq!(a, b), assert_ne!(a, b)     fail unless the two values are (not) equal as JSON
  assert!(expr)                          fails unless expr is `true`; `assert!(a == b)` also works
  wait!(a == b)                          waits for the comparison, evaluating it again on each change
                                         of a live value it read; fails at the 30 s deadline
  $x = cmd!(\"nak event ..\")              runs the text with `sh -c`; binds its output, JSON if it
                                         parses as JSON and text otherwise; fails on a non-zero exit
  help!([path | $x])                     lists modules, an item's functions or a value's methods
  Every mounted module's types and functions are in scope by their bare name; a name two modules
  export is written `module::Item`.
  A macro takes its arguments unevaluated and is always available; it is a statement of its own.
  An open string, bracket or parenthesis, or a trailing `\\`, continues on the next line.

Modules:",
        );
        for module in self.registry.modules() {
            text.push_str(&format!("\n  {}", module.name));
        }
        text
    }

    fn function_lines(functions: &[Function]) -> String {
        functions
            .iter()
            .map(|function| format!("  {}\n      {}", function.signature, function.doc))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn value_help(&self, value: &Value) -> String {
        let Value::Native(native) = value else {
            return format!(
                "{} has no methods; read its fields with `.name`",
                value.type_name()
            );
        };
        let mut text = format!("{}:\n", native.type_name());
        text.push_str(&Self::function_lines(
            self.registry.methods_of(native.type_name()),
        ));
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

    async fn expression(
        &mut self,
        binding: Option<String>,
        expr: Expr,
        source: &str,
        line: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let mut env = Env {
            reader,
            line,
            by_value_chain: true,
            watching: None,
        };
        let outcome = self.eval(&expr, &mut env, true).await;
        let by_value_chain = env.by_value_chain;
        let (value, carried) = match outcome {
            // A statement whose value is an unfinished query runs it (A108).
            Ok(Evaluated {
                value: Value::Native(Native::QueryBuilder(query)),
                origins,
            }) => (
                Value::List(
                    query
                        .get()
                        .iter()
                        .map(|event| Value::Native(Native::Event(Box::new(event.as_ref().clone()))))
                        .collect(),
                ),
                origins,
            ),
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
        let value = match serde_json::from_str(stdout) {
            Ok(json) => Value::from_json(json),
            Err(_) => Value::Text(stdout.to_owned()),
        };
        self.settle(binding, value, Vec::new(), None, false, line, reader)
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
        let shown = value.to_json(true);
        if let Some(name) = &binding {
            // The name no longer holds what its widget was shown for.
            if let Some(id) = self.widgets.remove(name) {
                reader.forget(id);
            }
        }
        // A value held by a variable gets a chip on the status bar (A89); a value held by none
        // gets no widget. A bare variable prints its value; `/show` brings its widget back.
        let interactive = reader.interactive() && !named;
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
            self.shown += 1;
            self.widgets.insert(name.clone(), self.shown);
            reader.show(Shown {
                id: self.shown,
                name: format!("${name}"),
                view,
                drawing,
            });
        }
        if let Some(name) = binding {
            // `$y = $x` and `$y = [$x]` move what is not `Clone`.
            for origin in carried {
                self.bindings.moved(&origin, line);
            }
            self.bindings.bind(&name, value);
        }
        if drawn {
            return Ok(Reply::Silent);
        }
        Ok(Reply::Json { shown, note })
    }

    /// The widget of the type a value holds: a `Live`'s current value, or the value itself.
    fn widget_type(&self, value: &Value) -> Option<Arc<dyn Drawing>> {
        let Value::Native(native) = value else {
            return None;
        };
        if let Native::Live(view) = native {
            let Value::Native(current) = view.read() else {
                return None;
            };
            return self.registry.widget(current.type_name());
        }
        self.registry.widget(native.type_name())
    }

    /// The `Live` of a value whose current value has a widget, and that widget. A value that is
    /// not a `Live` has one when its type's widget says which changes wake it, as a `Relay`'s
    /// does.
    fn widget_of(&self, value: &Value) -> Option<(LiveView, Arc<dyn Drawing>)> {
        let drawing = self.widget_type(value)?;
        let Value::Native(native) = value else {
            return None;
        };
        if let Native::Live(view) = native {
            return Some((view.clone(), drawing));
        }
        let kept = drawing.kept(value).unwrap_or_else(|| value.clone());
        if drawing.changes(&kept).is_empty() {
            return None;
        }
        let watching = Arc::clone(&drawing);
        let watched = kept.clone();
        let view = LiveView::changing(kept, move || watching.changes(&watched));
        Some((view, drawing))
    }

    /// A screen instruction (A85, A89): `/show $p` puts the widget `$p`'s value had on the status
    /// bar if it is off and expands it, `/hide $p` collapses it to its chip. They are the
    /// terminal's, not the language's: a script cannot use them.
    pub(crate) async fn screen_instruction(
        &self,
        text: &str,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let visible = match words.first().copied() {
            Some("/show") => true,
            Some("/hide") => false,
            _ => {
                return Err(CommandError::new(format!(
                    "`{}` is not a terminal instruction; the terminal has `/show $x` and `/hide $x`",
                    words.first().copied().unwrap_or("/")
                )));
            }
        };
        let instruction = words[0];
        if !reader.interactive() {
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
        self.bindings
            .read(name)
            .map_err(|failure| CommandError::new(failure.message()))?;
        let Some(id) = self.widgets.get(name) else {
            return Err(CommandError::new(format!(
                "{instruction}: ${name} never had a widget"
            )));
        };
        reader
            .set_visible(*id, visible)
            .await
            .map_err(|message| CommandError::new(format!("{instruction}: {message}")))?;
        Ok(Reply::Silent)
    }

    async fn run(
        &mut self,
        text: &str,
        number: usize,
        reader: &Console,
    ) -> Result<Reply, CommandError> {
        let statement = match syntax::parse(text)? {
            Parsed::Nothing => return Ok(Reply::Silent),
            Parsed::Unfinished => {
                return Err(CommandError::new(
                    "the statement is never closed: it ends inside a string, bracket or parenthesis, or after a trailing `\\`",
                ));
            }
            Parsed::Statement(statement) => statement,
        };
        match statement.kind {
            Kind::Macro(call) => self.macro_call(call, number, reader).await,
            Kind::Expr { binding, expr } => {
                self.expression(binding, expr, &statement.source, number, reader)
                    .await
            }
        }
    }
}

/// The JSON fields a native value renders with, for help and completion.
pub(crate) fn native_fields(value: &Value) -> serde_json::Value {
    match value {
        Value::Native(_) => value.to_json(true),
        _ => serde_json::Value::Null,
    }
}

impl Engine {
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
    ) -> Result<Reply, CommandError> {
        // Password waiting is not statement time: the deadline moves by what this one waited.
        let passwords = self.passwords.clone();
        let waited = || passwords.as_ref().map_or(Duration::ZERO, Console::waited);
        let baseline = waited();
        let start = Instant::now();
        let last_wait = Arc::clone(&self.last_wait);
        *last_wait.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let mut work = Box::pin(self.run(text, number, reader));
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
}
