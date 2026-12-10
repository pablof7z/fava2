//! The object-shaped input grammar (`docs/specs/e2e-apps.md`, A11): `name!(..)` macros,
//! calls, struct literals, methods, fields and JSON literals whose members may be expressions.
//!
//! A `winnow` parser reads a statement into an [`Expr`] tree. Nothing after parsing re-reads
//! text. Input that ends inside a string, a bracket or after a trailing `\` is
//! [`Parsed::Unfinished`]: a rule reports it as `ErrMode::Incomplete`, the terminal continues the
//! line and a script joins the next one.

use std::collections::BTreeMap;
use std::fmt;

use winnow::ascii::{digit1, space0};
use winnow::combinator::{
    alt, cut_err, delimited, dispatch, empty, eof, not, opt, peek, preceded, repeat, separated,
    terminated,
};
use winnow::error::{ContextError, ErrMode, ModalResult, Needed, StrContext, StrContextValue};
use winnow::prelude::*;
use winnow::token::{any, one_of, take_while};

use crate::error::CommandError;

/// A string's decoded text, with its interpolations left to resolve when the statement runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Template(pub(crate) Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    Text(String),
    /// A `${path}`.
    Reference(Path),
}

/// The `$name(.field|.N)*` a reference names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Path {
    pub(crate) name: String,
    pub(crate) fields: Vec<String>,
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "${}", self.name)?;
        self.fields
            .iter()
            .try_for_each(|field| write!(f, ".{field}"))
    }
}

pub(crate) fn message(error: &ContextError, rest: &str) -> String {
    let mut expected = Vec::new();
    for context in error.context() {
        match context {
            StrContext::Label(label) => return (*label).to_owned(),
            StrContext::Expected(value) => expected.push(value.to_string()),
            _ => {}
        }
    }
    let near = match rest.chars().next() {
        None => "at the end of the input".to_owned(),
        Some(_) => format!("near `{}`", rest.chars().take(12).collect::<String>()),
    };
    if expected.is_empty() {
        format!("cannot read this {near}")
    } else {
        format!("expected {} {near}", expected.join(" or "))
    }
}

pub(crate) type Input<'i> = &'i str;

pub(crate) fn expected<T>(what: &'static str) -> ModalResult<T> {
    let mut error = ContextError::new();
    error.push(StrContext::Expected(StrContextValue::Description(what)));
    Err(ErrMode::Backtrack(error))
}

pub(crate) fn cut<T>(what: &'static str) -> ModalResult<T> {
    expected(what).map_err(ErrMode::cut)
}

/// A failure with its own message.
pub(crate) fn label<T>(what: &'static str) -> ModalResult<T> {
    let mut error = ContextError::new();
    error.push(StrContext::Label(what));
    Err(ErrMode::Cut(error))
}

/// The input ran out where more is needed: unfinished. Anything else is an error.
pub(crate) fn more<T>(input: Input<'_>, what: &'static str) -> ModalResult<T> {
    if input.is_empty() {
        Err(ErrMode::Incomplete(Needed::Unknown))
    } else {
        cut(what)
    }
}

pub(crate) fn describe(what: &'static str) -> StrContext {
    StrContext::Expected(StrContextValue::Description(what))
}

/// A rule that must match here: a mismatch is an error that names only what was expected.
pub(crate) fn require<T>(result: ModalResult<T>, what: &'static str) -> ModalResult<T> {
    match result {
        Err(ErrMode::Backtrack(_)) => cut(what),
        other => other,
    }
}

/// What reading a statement's text gave.
#[derive(Debug, PartialEq)]
pub(crate) enum Parsed {
    /// A blank line or a comment.
    Nothing,
    /// The text ends inside a string, a bracket or after a trailing `\`.
    Unfinished,
    Statement(Statement),
}

/// One statement, with its source text for messages.
#[derive(Debug, PartialEq)]
pub(crate) struct Statement {
    pub(crate) kind: Kind,
    pub(crate) source: String,
    pub(crate) input: Option<bool>,
    pub(crate) output: Option<bool>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    /// `name!(args)`; `cmd!` and `form!` can take a binding.
    Macro(Macro),
    /// `[ $name = ] run!(name, args..)`: runs the packaged command `name` with `args` as `$1`,
    /// `$2`, ... The command's name is an expression that evaluates to text.
    Run {
        binding: Option<String>,
        name: Expr,
        args: Vec<Expr>,
    },
    /// `[ $name = ] expr`.
    Expr { binding: Option<String>, expr: Expr },
}

/// A macro with its arguments, unevaluated. A macro is a statement of its own: it is not chained
/// or passed.
#[derive(Debug, PartialEq)]
pub(crate) enum Macro {
    /// `print!(parts..)`: prints text with optional foreground colors.
    Print(Vec<Expr>),
    /// `[ $name = ] cmd!(text)`: runs `text` with `sh -c` and gives its output (A110).
    Cmd { binding: Option<String>, text: Expr },
    /// `hook!("on_exit", name, args..)`: captures a command for session shutdown.
    Hook {
        event: Expr,
        name: Expr,
        args: Vec<Expr>,
    },
    /// A slash alias backed by a script beside the declaring file.
    Command {
        alias: Expr,
        handler: Expr,
        description: Option<Expr>,
    },
    /// Either a supplied field patch or a one-shot editable form.
    Form {
        binding: Option<String>,
        fields: Expr,
        supplied: Expr,
    },
    /// Enters a terminal mode with a literal line handler and a live view.
    Mode(Expr),
    /// `[ $name = ] pane!(title [, startup_or_options])`: opens an interactive side-by-side pane.
    Pane {
        binding: Option<String>,
        title: Expr,
        options: Option<Expr>,
    },
    /// `assert_eq!(a, b)`, `assert_ne!(a, b)`, `assert!(a == b)` and `assert!(a != b)`.
    Assert(Comparison),
    /// `assert!(expr)`: the value is `true`.
    AssertTrue(Expr),
    /// `wait!(a == b)` and `wait!(a != b)`: evaluated again on each change of a `Live` it read.
    Wait(Comparison),
    /// `help!()`, `help!(Path)` and `help!($x)`.
    Help(Option<HelpTarget>),
}

/// One argument of a macro, read before the macro's name says which shape it takes.
#[derive(Debug, PartialEq)]
enum MacroArg {
    /// `EventBuilder`, `fava::SubscribeBuilder`: a path with no call.
    Path(Vec<String>),
    Expr(Expr),
    Comparison(Comparison),
}

/// `left == right` or `left != right`.
#[derive(Debug, PartialEq)]
pub(crate) struct Comparison {
    pub(crate) left: Expr,
    pub(crate) equal: bool,
    pub(crate) right: Expr,
}

/// What `/help` is asked about.
#[derive(Debug, PartialEq)]
pub(crate) enum HelpTarget {
    Path(Vec<String>),
    Value(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(Template),
    Array(Vec<Expr>),
    Object(Vec<(Template, Expr)>),
    /// `$name`.
    Var(String),
    /// `ref!($name.field)`: follows this existing binding path explicitly.
    Reference(Path),
    /// `$name ?? fallback`: `$name` when it is bound, else `fallback` (A119).
    Default {
        name: String,
        fallback: Box<Expr>,
    },
    /// `input!(question [, options])`: asks the person (A119). `options` is a list of
    /// `[label, value]` pairs.
    Input {
        question: Box<Expr>,
        options: Option<Box<Expr>>,
    },
    /// `Path::function`: a function named and not called, passed to `flat_map` (A103).
    Path(Vec<String>),
    /// `Path::function(args)`.
    Call {
        path: Vec<String>,
        args: Vec<Expr>,
    },
    /// `Path { field: expr, .. }`: a struct or a struct-like enum variant (A11).
    Struct {
        path: Vec<String>,
        fields: Vec<(String, Expr)>,
    },
    /// `receiver.name(args)`.
    Method {
        receiver: Box<Expr>,
        name: String,
        args: Vec<Expr>,
    },
    /// `receiver.name` or `receiver.0`.
    Field {
        receiver: Box<Expr>,
        name: String,
    },
}

/// Reads one statement.
pub(crate) fn parse(text: &str) -> Result<Parsed, CommandError> {
    let mut rest = text;
    match statement(&mut rest) {
        Ok(None) => Ok(Parsed::Nothing),
        Ok(Some(statement)) => Ok(Parsed::Statement(statement)),
        Err(ErrMode::Incomplete(_)) => Ok(Parsed::Unfinished),
        Err(ErrMode::Backtrack(error) | ErrMode::Cut(error)) => {
            Err(CommandError::new(message(&error, rest)))
        }
    }
}

/// Reads a prompt's answer as one expression (A13). An answer does not continue.
pub(crate) fn parse_expression(text: &str) -> Result<Expr, CommandError> {
    let mut rest = text;
    let result = (|| {
        gap(&mut rest)?;
        let value = expr(&mut rest, false)?;
        gap(&mut rest)?;
        terminated_by_end(&mut rest, "the end of the answer")?;
        Ok(value)
    })();
    match result {
        Ok(value) => Ok(value),
        Err(ErrMode::Incomplete(_)) => Err(CommandError::new(
            "the answer ends inside a string or bracket",
        )),
        Err(ErrMode::Backtrack(error) | ErrMode::Cut(error)) => {
            Err(CommandError::new(message(&error, rest)))
        }
    }
}

/// Slash command arguments: literal words, literal quoted strings, or whole variable names.
pub(crate) fn slash_arguments(mut text: &str) -> Result<Vec<Expr>, CommandError> {
    let mut args = Vec::new();
    while {
        text = text.trim_start();
        !text.is_empty()
    } {
        let quoted = text.starts_with('"');
        let word = slash_word(&mut text)?;
        let variable = if quoted {
            None
        } else {
            word.strip_prefix('$').filter(|name| {
                let mut input = *name;
                variable_name(&mut input).is_ok() && input.is_empty()
            })
        };
        args.push(match variable {
            Some(variable) => Expr::Var(variable.to_owned()),
            None => Expr::String(Template(vec![Part::Text(word)])),
        });
    }
    Ok(args)
}

/// Named fields selected by one registered command. Values are text, even when they start with '$'.
pub(crate) fn slash_fields(mut text: &str) -> Result<BTreeMap<String, String>, CommandError> {
    let mut fields = BTreeMap::new();
    while {
        text = text.trim_start();
        !text.is_empty()
    } {
        let usage = || CommandError::new("expected key=value arguments; quote values with spaces");
        let end = text
            .find(|c: char| c.is_whitespace() || c == '=')
            .ok_or_else(usage)?;
        let (key, rest) = text.split_at(end);
        if key.is_empty() || key.contains('"') {
            return Err(usage());
        }
        text = rest
            .strip_prefix('=')
            .filter(|value| !value.is_empty() && !value.starts_with(char::is_whitespace))
            .ok_or_else(usage)?;
        let value = slash_word(&mut text)?;
        if fields.insert(key.to_owned(), value).is_some() {
            return Err(CommandError::new(format!(
                "field `{key}` was supplied more than once"
            )));
        }
    }
    Ok(fields)
}

/// An optional file name using the same quoting as the client's commands.
pub(crate) fn dump_path(text: &str) -> Result<Option<String>, CommandError> {
    let mut text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let path = slash_word(&mut text)?;
    if path.is_empty() || !text.trim().is_empty() {
        return Err(CommandError::new("expected /dump [file]"));
    }
    Ok(Some(path))
}

fn slash_word(text: &mut Input<'_>) -> Result<String, CommandError> {
    if let Some(rest) = text.strip_prefix('"') {
        *text = rest;
        let value = slash_quoted(text)?;
        if text.starts_with(|c: char| !c.is_whitespace()) {
            return Err(CommandError::new(
                "a quoted argument must end before the next word",
            ));
        }
        return Ok(value);
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    *text = rest;
    if word.contains('"') {
        return Err(CommandError::new(
            "a quoted argument must start with a double quote",
        ));
    }
    Ok(word.to_owned())
}

fn slash_quoted(input: &mut Input<'_>) -> Result<String, CommandError> {
    let mut result = String::new();
    while let Some(c) = input.chars().next() {
        *input = &input[c.len_utf8()..];
        match c {
            '"' => return Ok(result),
            '\\' => result.push(escape(input).map_err(|error| match error {
                ErrMode::Incomplete(_) => {
                    CommandError::new("an incomplete escape in a quoted argument")
                }
                ErrMode::Backtrack(error) | ErrMode::Cut(error) => {
                    CommandError::new(message(&error, input))
                }
            })?),
            _ => result.push(c),
        }
    }
    Err(CommandError::new(
        "a quoted argument is missing its closing double quote",
    ))
}

/// Whether the text ends inside a construct the next line finishes.
pub(crate) fn unfinished(text: &str) -> bool {
    matches!(parse(text), Ok(Parsed::Unfinished))
}

fn incomplete<T>() -> ModalResult<T> {
    Err(ErrMode::Incomplete(Needed::Unknown))
}

/// The input has to end here.
fn terminated_by_end(input: &mut Input<'_>, what: &'static str) -> ModalResult<()> {
    require(eof.void().parse_next(input), what)
}

/// What follows a `\`: a line break, or the end of the input, which is unfinished.
fn continuation(input: &mut Input<'_>) -> ModalResult<()> {
    preceded(
        '\\',
        alt((alt(("\r\n", "\n")).void(), |input: &mut Input<'_>| {
            if input.is_empty() {
                incomplete()
            } else {
                expected("a line break after `\\`")
            }
        })),
    )
    .parse_next(input)
}

/// Spaces, tabs and `\` line breaks.
fn gap(input: &mut Input<'_>) -> ModalResult<()> {
    repeat(0.., alt((one_of([' ', '\t']).void(), continuation))).parse_next(input)
}

/// `gap` with line breaks, inside a bracket.
fn blank(input: &mut Input<'_>) -> ModalResult<()> {
    repeat(
        0..,
        alt((one_of([' ', '\t', '\n', '\r']).void(), continuation)),
    )
    .parse_next(input)
}

/// `blank`, then more input: inside a bracket, the end of the input is unfinished.
fn inner(input: &mut Input<'_>) -> ModalResult<()> {
    blank(input)?;
    if input.is_empty() {
        incomplete()
    } else {
        Ok(())
    }
}

fn gap_for(input: &mut Input<'_>, nested: bool) -> ModalResult<()> {
    if nested { blank(input) } else { gap(input) }
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `name = ( letter / "_" ) { letter / digit / "_" }`
fn name<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    (one_of(is_name_start), take_while(0.., is_name_char))
        .take()
        .context(describe("a name"))
        .parse_next(input)
}

fn name_after_colons<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    require(name(input), "a name after `::`")
}

/// `path = name { "::" name }`
fn path(input: &mut Input<'_>) -> ModalResult<Vec<String>> {
    let (first, rest): (&str, Vec<&str>) =
        (name, repeat(0.., preceded("::", name_after_colons))).parse_next(input)?;
    Ok(std::iter::once(first)
        .chain(rest)
        .map(str::to_owned)
        .collect())
}

fn statement(input: &mut Input<'_>) -> ModalResult<Option<Statement>> {
    gap(input)?;
    if input.is_empty() || input.starts_with('#') || input.starts_with("//") {
        *input = "";
        return Ok(None);
    }
    let source = *input;
    let kind = alt((bound_macro_call, expression_statement)).parse_next(input)?;
    gap(input)?;
    let source = source[..source.len() - input.len()].trim_end().to_owned();
    let mut echoed = None;
    let mut output = None;
    if let Some(comment) = input.strip_prefix("//") {
        for word in comment.split_whitespace() {
            match word {
                "input=true" => echoed = Some(true),
                "input=false" => echoed = Some(false),
                "output=true" => output = Some(true),
                "output=false" => output = Some(false),
                _ => {}
            }
        }
        *input = "";
    }
    terminated_by_end(input, "the end of the statement")?;
    Ok(Some(Statement {
        kind,
        source,
        input: echoed,
        output,
    }))
}

/// `[ binding ] expr`
fn expression_statement(input: &mut Input<'_>) -> ModalResult<Kind> {
    let binding = opt(binding).parse_next(input)?;
    let expr = require(expr(input, false), "an expression")?;
    Ok(Kind::Expr { binding, expr })
}

/// `binding = "$" name "="` where `=` does not start `==`.
fn binding(input: &mut Input<'_>) -> ModalResult<String> {
    let bound = delimited('$', name, (gap, '=', not('='))).parse_next(input)?;
    gap(input)?;
    Ok(bound.to_owned())
}

/// `macro_statement = [ binding ] macro`. Only `cmd!`, `run!` and `form!` take the binding.
fn bound_macro_call(input: &mut Input<'_>) -> ModalResult<Kind> {
    let binding = opt(binding).parse_next(input)?;
    let macro_name = terminated(name, '!').parse_next(input)?;
    if matches!(macro_name, "input" | "ref") {
        // An expression (A119): the statement reads it as one, bound or not.
        return expected("a macro that is a statement");
    }
    if !matches!(
        macro_name,
        "assert_eq"
            | "assert_ne"
            | "assert"
            | "wait"
            | "help"
            | "cmd"
            | "run"
            | "form"
            | "hook"
            | "print"
            | "command"
            | "mode"
            | "pane"
    ) {
        return label("unknown macro; `help!()` lists them");
    }
    if binding.is_some() && !matches!(macro_name, "cmd" | "run" | "form" | "pane") {
        return label("only `cmd!`, `run!`, `form!` and `pane!` can be bound: `$x = cmd!(\"..\")`");
    }
    gap(input)?;
    alt(('('.void(), |_: &mut Input<'_>| {
        cut("`(` after the macro name")
    }))
    .parse_next(input)?;
    let args = list(input, ')', "`,` or `)`", macro_argument)?;
    if matches!(macro_name, "run" | "hook") {
        return command_call(macro_name, args, binding);
    }
    shape(macro_name, args, binding).map(Kind::Macro)
}

/// Command macros take names as text followed by values, including function paths.
fn command_call(
    macro_name: &str,
    args: Vec<MacroArg>,
    binding: Option<String>,
) -> ModalResult<Kind> {
    let mut exprs = Vec::new();
    for arg in args {
        exprs.push(match arg {
            MacroArg::Expr(expr) => expr,
            MacroArg::Path(path) => Expr::Path(path),
            MacroArg::Comparison(_) => {
                if macro_name == "hook" {
                    return label("`hook!` takes values: `hook!(\"on_exit\", \"pid_cleanup\", $relay.pid)`");
                }
                return label("`run!` takes values, not comparisons: `run!(\"plain-sqlite\", \"/tmp/cache.db\")`");
            }
        });
    }
    if macro_name == "hook" {
        if exprs.len() < 2 || exprs[..2].iter().any(|expr| matches!(expr, Expr::Path(_))) {
            return label(
                "`hook!` takes the event and command name as text first: `hook!(\"on_exit\", \"pid_cleanup\", $relay.pid)`",
            );
        }
        let event = exprs.remove(0);
        let name = exprs.remove(0);
        return Ok(Kind::Macro(Macro::Hook {
            event,
            name,
            args: exprs,
        }));
    }
    if exprs.is_empty() || matches!(exprs[0], Expr::Path(_)) {
        return label(
            "`run!` takes the command's name as text first: `run!(\"plain-sqlite\", \"/tmp/cache.db\")`",
        );
    }
    let name = exprs.remove(0);
    Ok(Kind::Run {
        binding,
        name,
        args: exprs,
    })
}

/// Checks the arguments against the macro's shape.
fn shape(macro_name: &str, mut args: Vec<MacroArg>, binding: Option<String>) -> ModalResult<Macro> {
    match (macro_name, args.len()) {
        ("print", _) => {
            let mut parts = Vec::new();
            for arg in args {
                let MacroArg::Expr(expr) = arg else {
                    return label(
                        "`print!` takes text or colored text: `print!(\"hello \", {text: \"Alice\", color: \"cyan\"})`",
                    );
                };
                parts.push(expr);
            }
            Ok(Macro::Print(parts))
        }
        ("cmd", 1) => match args.pop() {
            Some(MacroArg::Expr(text)) => Ok(Macro::Cmd { binding, text }),
            _ => label("`cmd!` takes a string: `cmd!(\"nak event ..\")`"),
        },
        ("cmd", _) => label("`cmd!` takes one string: `cmd!(\"nak event ..\")`"),
        ("command", _) => {
            let message = "`command!` takes an alias, a script file, and optional description: `command!(\"chat\", \"chat.fava\", \"Open group chat\")`";
            let description = match args.len() {
                2 => None,
                3 => match args.pop() {
                    Some(MacroArg::Expr(description)) => Some(description),
                    _ => return label(message),
                },
                _ => return label(message),
            };
            match (args.pop(), args.pop()) {
                (Some(MacroArg::Expr(handler)), Some(MacroArg::Expr(alias))) => {
                    Ok(Macro::Command {
                        alias,
                        handler,
                        description,
                    })
                }
                _ => label(message),
            }
        }
        ("form", _) => {
            let message = "`form!` takes field descriptors and a supplied patch: `form!([{ key: \"name\", label: \"Name\", value: \"Alice\" }], $1)`";
            if args.len() != 2 {
                return label(message);
            }
            match (args.pop(), args.pop()) {
                (Some(MacroArg::Expr(supplied)), Some(MacroArg::Expr(fields))) => Ok(Macro::Form {
                    binding,
                    fields,
                    supplied,
                }),
                _ => label(message),
            }
        }
        ("mode", 1) => match args.pop() {
            Some(MacroArg::Expr(options)) => Ok(Macro::Mode(options)),
            _ => label("`mode!` takes an object with prompt, on_line, args, view and exit"),
        },
        ("mode", _) => label("`mode!` takes an object with prompt, on_line, args, view and exit"),
        ("pane", _) => {
            let message = "`pane!` takes a title and optional startup script or options: `$alice = pane!(\"Alice\")`";
            let options = match args.len() {
                1 => None,
                2 => match args.pop() {
                    Some(MacroArg::Expr(options)) => Some(options),
                    _ => return label(message),
                },
                _ => return label(message),
            };
            match args.pop() {
                Some(MacroArg::Expr(title)) => Ok(Macro::Pane {
                    binding,
                    title,
                    options,
                }),
                _ => label(message),
            }
        }
        ("assert_eq" | "assert_ne", 2) => {
            let (Some(MacroArg::Expr(right)), Some(MacroArg::Expr(left))) =
                (args.pop(), args.pop())
            else {
                return label("`assert_eq!` and `assert_ne!` compare two expressions");
            };
            Ok(Macro::Assert(Comparison {
                left,
                equal: macro_name == "assert_eq",
                right,
            }))
        }
        ("assert_eq", _) => label("`assert_eq!` takes two expressions: `assert_eq!(left, right)`"),
        ("assert_ne", _) => label("`assert_ne!` takes two expressions: `assert_ne!(left, right)`"),
        ("assert", 1) => match args.pop() {
            Some(MacroArg::Comparison(comparison)) => Ok(Macro::Assert(comparison)),
            Some(MacroArg::Expr(expr)) => Ok(Macro::AssertTrue(expr)),
            _ => label("`assert!` takes an expression or a comparison"),
        },
        ("assert", _) => label("`assert!` takes one expression: `assert!($x == 1)`"),
        ("wait", 1) => match args.pop() {
            Some(MacroArg::Comparison(comparison)) => Ok(Macro::Wait(comparison)),
            _ => label("`wait!` takes a comparison: `wait!($sub.event_count == 1)`"),
        },
        ("wait", _) => label("`wait!` takes one comparison: `wait!(a == b)`"),
        ("help", 0) => Ok(Macro::Help(None)),
        ("help", 1) => match args.pop() {
            Some(MacroArg::Path(path)) => Ok(Macro::Help(Some(HelpTarget::Path(path)))),
            Some(MacroArg::Expr(expr)) => Ok(Macro::Help(Some(HelpTarget::Value(expr)))),
            _ => label("`help!` takes a path or a value: `help!(EventBuilder)`, `help!($x)`"),
        },
        _ => label("`help!` takes at most one argument"),
    }
}

/// `marg = path !"(" / expr [ ( "==" / "!=" ) expr ]`: a path with no call is only for `help!`.
fn macro_argument(input: &mut Input<'_>) -> ModalResult<MacroArg> {
    let start = *input;
    let mut probe = start;
    if keyword(&mut probe).is_err() {
        let mut probe = start;
        if let Ok(found) = path(&mut probe)
            && blank(&mut probe).is_ok()
            && probe.starts_with([',', ')'])
        {
            *input = probe;
            return Ok(MacroArg::Path(found));
        }
    }
    let left = require(expr(input, true), "an argument")?;
    blank(input)?;
    let Some(equal) = opt(alt(("==".value(true), "!=".value(false)))).parse_next(input)? else {
        return Ok(MacroArg::Expr(left));
    };
    blank(input)?;
    let right = require(expr(input, true), "an expression")?;
    Ok(MacroArg::Comparison(Comparison { left, equal, right }))
}

/// `[ item { "," item } [ "," ] ] close`, after the opening bracket. Line breaks are free, and
/// the end of the input is unfinished.
fn list<'i, T>(
    input: &mut Input<'i>,
    close: char,
    what: &'static str,
    item: impl FnMut(&mut Input<'i>) -> ModalResult<T>,
) -> ModalResult<Vec<T>> {
    let items = separated(
        0..,
        delimited(inner, preceded(not(close), item), inner),
        ',',
    )
    .parse_next(input)?;
    opt(',').parse_next(input)?;
    inner(input)?;
    alt((close.void(), |_: &mut Input<'_>| cut(what))).parse_next(input)?;
    Ok(items)
}

fn argument(input: &mut Input<'_>) -> ModalResult<Expr> {
    require(expr(input, true), "an argument")
}

/// `arguments = "(" [ args ] ")"`
fn arguments(input: &mut Input<'_>) -> ModalResult<Vec<Expr>> {
    preceded('(', |input: &mut Input<'_>| {
        list(input, ')', "`,` or `)`", argument)
    })
    .parse_next(input)
}

/// `expr = postfix [ "??" expr ]`: the left of `??` is a variable (A119). `nested` is true
/// inside a bracket.
pub(crate) fn expr<'i>(input: &mut Input<'i>, nested: bool) -> ModalResult<Expr> {
    let left = postfix(input, nested)?;
    let mut probe = *input;
    gap_for(&mut probe, nested)?;
    if !probe.starts_with("??") {
        return Ok(left);
    }
    let Expr::Var(name) = left else {
        return label("`??` takes a variable on its left: `$x ?? input!(\"..\")`");
    };
    *input = &probe[2..];
    gap_for(input, nested)?;
    let fallback = require(expr(input, nested), "an expression after `??`")?;
    Ok(Expr::Default {
        name,
        fallback: Box::new(fallback),
    })
}

/// `postfix = primary { "." ( name arguments / field ) }`. A `.` starts a member only after a
/// finished primary, since a number such as `1.5` is read whole. `nested` is true inside a
/// bracket, where the chain may break lines.
fn postfix<'i>(input: &mut Input<'i>, nested: bool) -> ModalResult<Expr> {
    let value = primary(input, nested)?;
    let members: Vec<(&str, Option<Vec<Expr>>)> =
        repeat(0.., |input: &mut Input<'i>| member(input, nested)).parse_next(input)?;
    Ok(members
        .into_iter()
        .fold(value, |receiver, (name, args)| match args {
            Some(args) => Expr::Method {
                receiver: Box::new(receiver),
                name: name.to_owned(),
                args,
            },
            None => Expr::Field {
                receiver: Box::new(receiver),
                name: name.to_owned(),
            },
        }))
}

/// `"." ( name [ arguments ] / digits )`; only a name takes arguments.
fn member<'i>(input: &mut Input<'i>, nested: bool) -> ModalResult<(&'i str, Option<Vec<Expr>>)> {
    (|input: &mut Input<'_>| gap_for(input, nested), '.').parse_next(input)?;
    let member = require(
        alt((digit1, name)).parse_next(input),
        "a method or field name after `.`",
    )?;
    if member.starts_with(|c: char| c.is_ascii_digit()) {
        return Ok((member, None));
    }
    let args = opt(preceded(
        |input: &mut Input<'_>| gap_for(input, nested),
        peek('(').flat_map(|_| arguments),
    ))
    .parse_next(input)?;
    Ok((member, args))
}

/// `true`, `false` and `null`; `true(` would call a function named `true`.
fn keyword(input: &mut Input<'_>) -> ModalResult<Expr> {
    terminated(
        alt((
            "true".value(Expr::Bool(true)),
            "false".value(Expr::Bool(false)),
            "null".value(Expr::Null),
        )),
        not(alt((
            one_of(is_name_char).void(),
            "::".void(),
            (space0, '(').void(),
        ))),
    )
    .parse_next(input)
}

fn primary(input: &mut Input<'_>, nested: bool) -> ModalResult<Expr> {
    if input.is_empty() {
        return if nested {
            incomplete()
        } else {
            cut("an expression")
        };
    }
    dispatch! { peek(any);
        '$' => reference,
        '"' => string.map(Expr::String),
        '[' => array,
        '{' => object,
        '-' | '0'..='9' => (move |input: &mut Input<'_>| number(input, nested)).map(Expr::Number),
        c if is_name_start(c) => (move |input: &mut Input<'_>| word(input, nested)),
        _ => (|_: &mut Input<'_>| cut("an expression")),
    }
    .parse_next(input)
}

fn variable_name<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    require(
        alt((digit1, name)).parse_next(input),
        "a variable name after `$`",
    )
}

/// `reference = "$" ( name / digits )`: `$1` is a command's first argument.
fn reference(input: &mut Input<'_>) -> ModalResult<Expr> {
    preceded('$', variable_name)
        .map(|name: &str| Expr::Var(name.to_owned()))
        .parse_next(input)
}

/// A keyword, the `path(args)` of a call or the `path { field: expr }` of a struct literal. A
/// name alone is an error. A `{` is a struct literal only right after a path, where an object
/// cannot start, so it never reads as a JSON object argument.
fn word(input: &mut Input<'_>, nested: bool) -> ModalResult<Expr> {
    if let Some(literal) = opt(keyword).parse_next(input)? {
        return Ok(literal);
    }
    let path = path(input)?;
    if path.as_slice() == ["ref"] && input.starts_with('!') && !input.starts_with("!=") {
        *input = &input[1..];
        gap_for(input, nested)?;
        let args = arguments(input)?;
        fn binding_path(expr: &Expr) -> Option<Path> {
            match expr {
                Expr::Var(name) => Some(Path {
                    name: name.clone(),
                    fields: Vec::new(),
                }),
                Expr::Field { receiver, name } => {
                    let mut path = binding_path(receiver)?;
                    path.fields.push(name.clone());
                    Some(path)
                }
                _ => None,
            }
        }
        return match args.as_slice() {
            [expr] => binding_path(expr).map(Expr::Reference).map_or_else(
                || label("`ref!` takes one variable or field path: `ref!($x.field)`"),
                Ok,
            ),
            _ => label("`ref!` takes one variable or field path: `ref!($x.field)`"),
        };
    }
    if path.as_slice() == ["input"] && input.starts_with('!') && !input.starts_with("!=") {
        *input = &input[1..];
        gap_for(input, nested)?;
        alt(('('.void(), |_: &mut Input<'_>| {
            cut("`(` after the macro name")
        }))
        .parse_next(input)?;
        let mut args = list(input, ')', "`,` or `)`", argument)?;
        return match (args.pop(), args.pop(), args.pop()) {
            (Some(question), None, None) => Ok(Expr::Input {
                question: Box::new(question),
                options: None,
            }),
            (Some(options), Some(question), None) => Ok(Expr::Input {
                question: Box::new(question),
                options: Some(Box::new(options)),
            }),
            _ => label(
                "`input!` takes a question and optional options: `input!(\"Relay\", [[\"Damus\", \"wss://relay.damus.io\"]])`",
            ),
        };
    }
    gap_for(input, nested)?;
    match input.chars().next() {
        Some('(') => Ok(Expr::Call {
            path,
            args: arguments(input)?,
        }),
        Some('{') => {
            let fields = preceded('{', |input: &mut Input<'_>| {
                list(input, '}', "`,` or `}`", field_init)
            })
            .parse_next(input)?;
            Ok(Expr::Struct { path, fields })
        }
        None if nested => incomplete(),
        _ if nested => Ok(Expr::Path(path)),
        _ => label(
            "a name is called with `(` or given fields with `{`; bare words are written as quoted text",
        ),
    }
}

/// `field_init = name ":" expr`
fn field_init(input: &mut Input<'_>) -> ModalResult<(String, Expr)> {
    let field = require(name(input), "a field name")?;
    inner(input)?;
    alt((':'.void(), |_: &mut Input<'_>| {
        cut("`:` after the field name")
    }))
    .parse_next(input)?;
    inner(input)?;
    let value = require(expr(input, true), "a value")?;
    Ok((field.to_owned(), value))
}

/// `array = "[" [ expr { "," expr } [ "," ] ] "]"`
fn array(input: &mut Input<'_>) -> ModalResult<Expr> {
    preceded('[', |input: &mut Input<'_>| {
        list(input, ']', "`,` or `]`", |input| {
            require(expr(input, true), "a value")
        })
    })
    .map(Expr::Array)
    .parse_next(input)
}

/// `object = "{" [ member { "," member } [ "," ] ] "}"`
fn object(input: &mut Input<'_>) -> ModalResult<Expr> {
    preceded('{', |input: &mut Input<'_>| {
        list(input, '}', "`,` or `}`", entry)
    })
    .map(Expr::Object)
    .parse_next(input)
}

/// `member = ( string / bare_key ) ":" expr`
fn entry(input: &mut Input<'_>) -> ModalResult<(Template, Expr)> {
    let key = alt((string, bare_key, |_: &mut Input<'_>| {
        cut("a key: a name, `#` and a letter, or a string")
    }))
    .parse_next(input)?;
    inner(input)?;
    alt((':'.void(), |_: &mut Input<'_>| cut("`:`"))).parse_next(input)?;
    inner(input)?;
    let value = require(expr(input, true), "a value")?;
    Ok((key, value))
}

/// `bare_key = [ "#" ] name`: an object key written without quotes (`kinds`, `#e`).
fn bare_key(input: &mut Input<'_>) -> ModalResult<Template> {
    (opt('#'), name)
        .take()
        .map(|key: &str| Template(vec![Part::Text(key.to_owned())]))
        .parse_next(input)
}

/// An RFC 8259 number. Inside a bracket (`nested`) a number that stops short of its digits is
/// unfinished.
fn number(input: &mut Input<'_>, nested: bool) -> ModalResult<serde_json::Number> {
    let digits = |input: &mut Input<'_>| -> ModalResult<()> {
        alt((digit1.void(), |input: &mut Input<'_>| {
            if nested {
                more(input, "a digit")
            } else {
                cut("a digit")
            }
        }))
        .parse_next(input)
    };
    let text = (
        opt('-'),
        alt(('0'.void(), digits)),
        opt(('.', digits)),
        opt((one_of(['e', 'E']), opt(one_of(['+', '-'])), digits)),
    )
        .take()
        .parse_next(input)?;
    text.parse().or_else(|_| cut("a number JSON can hold"))
}

/// `string`, as a template: JSON escapes, `\$`, and `${path}` interpolations; line breaks are
/// text. The end of the input inside a string is unfinished.
fn string(input: &mut Input<'_>) -> ModalResult<Template> {
    let pieces: Vec<Part> = preceded('"', repeat(0.., piece)).parse_next(input)?;
    alt(('"'.void(), |_: &mut Input<'_>| incomplete())).parse_next(input)?;
    let mut parts: Vec<Part> = Vec::new();
    for piece in pieces {
        match (piece, parts.last_mut()) {
            (Part::Text(text), Some(Part::Text(last))) => last.push_str(&text),
            (piece, _) => parts.push(piece),
        }
    }
    if parts.is_empty() {
        parts.push(Part::Text(String::new()));
    }
    Ok(Template(parts))
}

fn piece(input: &mut Input<'_>) -> ModalResult<Part> {
    alt((
        take_while(1.., |c| !matches!(c, '"' | '\\' | '$'))
            .map(|text: &str| Part::Text(text.to_owned())),
        preceded('\\', escape).map(|escaped| Part::Text(escaped.to_string())),
        interpolation.map(Part::Reference),
        '$'.value(Part::Text("$".to_owned())),
    ))
    .parse_next(input)
}

/// `interp = "${" ( name / digits ) { "." field } "}"`
fn interpolation(input: &mut Input<'_>) -> ModalResult<Path> {
    preceded(
        "${",
        cut_err(terminated(
            (
                alt((digit1, name)),
                repeat(0.., preceded('.', alt((digit1, name)))),
            ),
            '}'.context(describe("`}` closing `${`")),
        )),
    )
    .map(|(name, fields): (&str, Vec<&str>)| Path {
        name: name.to_owned(),
        fields: fields.into_iter().map(str::to_owned).collect(),
    })
    .parse_next(input)
}

/// The character after a `\` in a string.
fn escape(input: &mut Input<'_>) -> ModalResult<char> {
    dispatch! { alt((any, |_: &mut Input<'_>| incomplete()));
        '"' => empty.value('"'),
        '\\' => empty.value('\\'),
        '/' => empty.value('/'),
        '$' => empty.value('$'),
        'b' => empty.value('\u{8}'),
        'f' => empty.value('\u{c}'),
        'n' => empty.value('\n'),
        'r' => empty.value('\r'),
        't' => empty.value('\t'),
        'u' => unicode,
        _ => (|_: &mut Input<'_>| cut("a JSON escape or `\\$`")),
    }
    .parse_next(input)
}

/// The four hexadecimal digits of `\u`, and for a high surrogate the `\u` pair that completes it.
fn unicode(input: &mut Input<'_>) -> ModalResult<char> {
    let first = hex4(input)?;
    let scalar = match first {
        0xD800..=0xDBFF => {
            alt(("\\u".void(), |input: &mut Input<'_>| {
                if "\\u".starts_with(*input) {
                    incomplete()
                } else {
                    cut("a low surrogate `\\u` escape")
                }
            }))
            .parse_next(input)?;
            let low = hex4(input)?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return cut("a low surrogate `\\u` escape");
            }
            0x10000 + ((first - 0xD800) << 10) + (low - 0xDC00)
        }
        0xDC00..=0xDFFF => return cut("a `\\u` escape that is not a lone surrogate"),
        _ => first,
    };
    char::from_u32(scalar).map_or_else(|| cut("a valid `\\u` escape"), Ok)
}

fn hex4(input: &mut Input<'_>) -> ModalResult<u32> {
    let digits = take_while(0..=4, |c: char| c.is_ascii_hexdigit()).parse_next(input)?;
    if digits.len() < 4 {
        return more(input, "four hexadecimal digits");
    }
    Ok(u32::from_str_radix(digits, 16).expect("four hexadecimal digits"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(text: &str) -> Kind {
        match parse(text).unwrap() {
            Parsed::Statement(statement) => statement.kind,
            other => panic!("not a statement: {other:?}"),
        }
    }

    fn expression(text: &str) -> Expr {
        match kind(text) {
            Kind::Expr { expr, .. } => expr,
            other => panic!("not an expression: {other:?}"),
        }
    }

    #[test]
    fn explicit_references_capture_only_variable_field_paths() {
        assert_eq!(
            expression("ref!($a.items.0)"),
            Expr::Reference(Path {
                name: "a".to_owned(),
                fields: vec!["items".to_owned(), "0".to_owned()],
            })
        );
        assert!(matches!(expression("$x = ref!($a)"), Expr::Reference(_)));
        assert!(matches!(
            expression("[{text: ref!($a), color: \"cyan\"}]"),
            Expr::Array(_)
        ));
        for text in [
            "ref!(1)",
            "ref!($a.bump())",
            "ref!(counter())",
            "ref!($a ?? 0)",
            "ref!($a, $b)",
            "ref!()",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    fn text(value: &str) -> Template {
        Template(vec![Part::Text(value.to_owned())])
    }

    #[test]
    fn a_path_call_chains_methods_and_fields() {
        assert_eq!(
            expression("EventBuilder::new().kind(1).set_content(\"hi\")"),
            Expr::Method {
                receiver: Box::new(Expr::Method {
                    receiver: Box::new(Expr::Call {
                        path: vec!["EventBuilder".into(), "new".into()],
                        args: vec![]
                    }),
                    name: "kind".into(),
                    args: vec![Expr::Number(1.into())]
                }),
                name: "set_content".into(),
                args: vec![Expr::String(text("hi"))]
            }
        );
        assert_eq!(
            expression("$e.tags.0.1"),
            Expr::Field {
                receiver: Box::new(Expr::Field {
                    receiver: Box::new(Expr::Field {
                        receiver: Box::new(Expr::Var("e".into())),
                        name: "tags".into()
                    }),
                    name: "0".into()
                }),
                name: "1".into()
            }
        );
    }

    #[test]
    fn a_binding_names_any_variable_and_not_a_comparison() {
        let Kind::Expr { binding, .. } = kind("$a = $b") else {
            panic!()
        };
        assert_eq!(binding.as_deref(), Some("a"));
        let Kind::Expr { binding, .. } = kind("$fava = $a") else {
            panic!()
        };
        assert_eq!(binding.as_deref(), Some("fava"));
        assert!(parse("$a == $b").is_err());
    }

    #[test]
    fn an_object_key_may_be_bare() {
        assert_eq!(
            expression("{ kinds: 1, \"authors\": $a, #e: [], _x1: null }"),
            expression("{\"kinds\": 1, \"authors\": $a, \"#e\": [], \"_x1\": null}")
        );
        assert!(parse("{ 1: 2 }").is_err());
        assert!(parse("{ kinds 1 }").is_err());
    }

    #[test]
    fn literals_may_hold_expressions() {
        let Expr::Array(items) = expression("[$a, 1, \"x\", null, true, {\"k\": $b}]") else {
            panic!()
        };
        assert_eq!(items.len(), 6);
        assert_eq!(items[3], Expr::Null);
        assert_eq!(items[4], Expr::Bool(true));
        assert!(matches!(items[5], Expr::Object(_)));
        assert_eq!(expression("[1, 2,]"), expression("[1,2]"));
        assert_eq!(expression("[ ]"), Expr::Array(vec![]));
        assert_eq!(
            expression("[-1.5e3, 0, 12]"),
            Expr::Array(vec![
                Expr::Number(serde_json::Number::from_f64(-1500.0).unwrap()),
                Expr::Number(0.into()),
                Expr::Number(12.into()),
            ])
        );
    }

    #[test]
    fn a_path_without_a_call_is_a_function_named_inside_a_call() {
        let Expr::Method { name, args, .. } = expression("$q.flat_map(identifier)") else {
            panic!()
        };
        assert_eq!(name, "flat_map");
        assert_eq!(args, [Expr::Path(vec!["identifier".into()])]);
        assert!(unfinished("$q.flat_map(identifier"));
        assert!(parse("identifier").is_err());
    }

    #[test]
    fn a_unit_variant_path_is_named_inside_a_call_too() {
        let Expr::Method { name, args, .. } = expression("$q.sorted(By::Count)") else {
            panic!()
        };
        assert_eq!(name, "sorted");
        assert_eq!(args, [Expr::Path(vec!["By".into(), "Count".into()])]);
        assert!(parse("By::Count").is_err());
    }

    #[test]
    fn a_struct_literal_names_fields_and_is_no_object() {
        let Expr::Struct { path, fields } =
            expression("Nip19::Nprofile { public_key: $bob, relays: [\"wss://a\"], }")
        else {
            panic!()
        };
        assert_eq!(path, ["Nip19", "Nprofile"]);
        assert_eq!(fields.len(), 2);
        assert_eq!(
            fields[0],
            ("public_key".to_owned(), Expr::Var("bob".into()))
        );
        // Nested in a call, with an object argument beside it.
        assert!(matches!(
            expression("f(A::B { x: 1 }, {\"k\": A::B { x: 2 }})"),
            Expr::Call { .. }
        ));
        assert!(matches!(
            expression("A { }"),
            Expr::Struct { fields, .. } if fields.is_empty()
        ));
        assert!(matches!(
            expression("A {\n x: 1 }.m()"),
            Expr::Method { .. }
        ));
        assert!(unfinished("A { x:"));
        assert!(unfinished("f(A {"));
        for input in [
            "A { \"x\": 1 }",
            "A { x 1 }",
            "A { x: 1 y: 2 }",
            "A { 1: 1 }",
            "A",
            "A::",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn macros_take_their_arguments_unevaluated() {
        let Kind::Macro(Macro::Assert(comparison)) = kind("assert_ne!($a.b, \"x\")") else {
            panic!()
        };
        assert!(!comparison.equal);
        let Kind::Macro(Macro::Assert(equal)) = kind("assert_eq!($a, 1,)") else {
            panic!()
        };
        assert!(equal.equal);
        assert_eq!(kind("assert!($a == null)"), kind("assert_eq!($a, null)"),);
        assert_eq!(kind("assert!($a != 1)"), kind("assert_ne!($a, 1)"));
        assert!(matches!(
            kind("assert!($a.is_ok())"),
            Kind::Macro(Macro::AssertTrue(_))
        ));
        assert!(matches!(
            kind("help!(fava::SubscribeBuilder)"),
            Kind::Macro(Macro::Help(Some(HelpTarget::Path(_))))
        ));
        assert!(matches!(
            kind("help!( EventBuilder )"),
            Kind::Macro(Macro::Help(Some(HelpTarget::Path(_))))
        ));
        assert!(matches!(
            kind("help!($a)"),
            Kind::Macro(Macro::Help(Some(HelpTarget::Value(_))))
        ));
        assert!(matches!(kind("help!()"), Kind::Macro(Macro::Help(None))));
        assert!(parse("unknown!({})").is_err());
        assert!(matches!(
            kind("cmd!(\"echo hi\")"),
            Kind::Macro(Macro::Cmd { binding: None, .. })
        ));
        let Kind::Macro(Macro::Cmd { binding, .. }) = kind("$x = cmd!(\"echo ${a.id}\")") else {
            panic!()
        };
        assert_eq!(binding.as_deref(), Some("x"));
        // Only `cmd!` is bound, and it takes exactly one argument.
        assert!(parse("$x = assert_eq!(1, 1)").is_err());
        assert!(parse("$x = help!()").is_err());
        assert!(parse("cmd!()").is_err());
        assert!(parse("cmd!(\"a\", \"b\")").is_err());
        let Kind::Macro(Macro::Wait(wait)) = kind("wait!($sub.event_count == 1)") else {
            panic!()
        };
        assert!(wait.equal);
        assert!(matches!(
            kind("wait!($doc != null)"),
            Kind::Macro(Macro::Wait(_))
        ));
        assert!(parse("wait!($a)").is_err());
        assert!(parse("wait!($a == 1, $b == 2)").is_err());
        assert!(parse("wait!()").is_err());
        assert!(matches!(kind("assert_eq! (1, 1)"), Kind::Macro(_)));
    }

    #[test]
    fn run_is_a_statement_that_takes_the_command_name_first_and_may_be_bound() {
        let Kind::Run {
            binding,
            name,
            args,
        } = kind("$x = run!(\"greet\", \"bob\", $1,)")
        else {
            panic!()
        };
        assert_eq!(binding.as_deref(), Some("x"));
        assert_eq!(name, Expr::String(text("greet")));
        assert_eq!(args, [Expr::String(text("bob")), Expr::Var("1".into())]);
        assert!(matches!(
            kind("run!(\"profiles/alice\")"),
            Kind::Run {
                binding: None,
                args,
                ..
            } if args.is_empty()
        ));
        // The name is any expression; a function named without a call is an argument.
        assert!(matches!(
            kind("run!($name, {\"a\": 1})"),
            Kind::Run {
                name: Expr::Var(_),
                ..
            }
        ));
        let Kind::Run { args, .. } = kind("run!(\"f\", identifier)") else {
            panic!()
        };
        assert_eq!(args, [Expr::Path(vec!["identifier".into()])]);
        assert!(matches!(
            kind("run!(\n  \"greet\",\n  \"bob\"\n)"),
            Kind::Run { .. }
        ));
        assert!(unfinished("run!(\"greet\","));
        for input in [
            "run!()",
            "run!(greet)",
            "run!(\"a\" == \"b\")",
            "run!(\"a\", \"b\" == 1)",
            "run!(\"a\").x()",
            "$a.run!(\"b\")",
            "$x = $y = run!(\"a\")",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn hook_takes_an_event_command_and_value_arguments_without_a_binding() {
        let Kind::Macro(Macro::Hook { event, name, args }) =
            kind("hook!(\"on_exit\", $cleanup, $relay.pid, identifier,)")
        else {
            panic!()
        };
        assert_eq!(event, Expr::String(text("on_exit")));
        assert_eq!(name, Expr::Var("cleanup".into()));
        assert_eq!(args.len(), 2);
        assert_eq!(args[1], Expr::Path(vec!["identifier".into()]));
        assert!(unfinished("hook!(\"on_exit\","));
        for input in [
            "hook!()",
            "hook!(\"on_exit\")",
            "hook!(on_exit, \"clean\")",
            "hook!(\"on_exit\", clean)",
            "hook!(\"on_exit\", \"clean\", 1 == 2)",
            "$x = hook!(\"on_exit\", \"clean\")",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn a_positional_is_read_and_interpolated_but_never_assigned() {
        assert_eq!(expression("$1"), Expr::Var("1".into()));
        assert_eq!(
            expression("$1.name"),
            Expr::Field {
                receiver: Box::new(Expr::Var("1".into())),
                name: "name".into()
            }
        );
        let Expr::String(template) = expression("\"${1} ${2.name} $3\"") else {
            panic!()
        };
        assert_eq!(
            template.0,
            [
                Part::Reference(Path {
                    name: "1".into(),
                    fields: vec![]
                }),
                Part::Text(" ".into()),
                Part::Reference(Path {
                    name: "2".into(),
                    fields: vec!["name".into()]
                }),
                // A bare `$3` is text, as every bare `$` in a string is.
                Part::Text(" $3".into()),
            ]
        );
        assert!(parse("$1 = 2").is_err());
        assert!(parse("$x = $1").is_ok());
    }

    #[test]
    fn a_macro_with_the_wrong_name_or_shape_is_an_error() {
        for input in [
            "nope!($a)",
            "assert_eq!($a)",
            "assert_eq!($a, 1, 2)",
            "assert_eq!($a == 1, 2)",
            "assert_eq!(EventBuilder, 1)",
            "assert!(EventBuilder)",
            "assert!()",
            "assert!($a, $b)",
            "help!($a, $b)",
            "help!(a == b)",
            "print!(a == b)",
            "$x = print!(\"hi\")",
            "assert_eq",
            "assert_eq!",
            "$x = assert!($a == 1)",
            "assert!($a == 1).x()",
            "$a.assert!($b)",
            "$a.assert_eq($b)!",
            "/expect $a == 1",
            "/help",
        ] {
            assert!(
                parse(input).is_err() || unfinished(input),
                "{input}: {:?}",
                parse(input)
            );
        }
        // A `!` call is never a method, whichever way it is read.
        assert!(!unfinished("$a.assert!($b)"));
    }

    #[test]
    fn an_unclosed_macro_is_unfinished() {
        for input in [
            "assert_eq!(",
            "assert_eq!($a,",
            "assert!($a ==",
            "assert!($a == \"x",
            "help!(EventBuilder",
            "assert_eq!($a, [1,",
        ] {
            assert!(unfinished(input), "{input}");
        }
    }

    #[test]
    fn a_macro_may_break_lines_inside_its_parentheses() {
        assert!(matches!(
            kind("assert_eq!(\n  $a.b,\n  {\"k\": 1}\n)"),
            Kind::Macro(Macro::Assert(_))
        ));
        assert!(matches!(
            kind("assert!(\n  $a\n    .b() == 1\n)"),
            Kind::Macro(Macro::Assert(_))
        ));
    }

    #[test]
    fn bare_words_are_errors() {
        assert!(parse("hello").is_err());
        assert!(parse("$a = hello").is_err());
        assert!(parse("EventBuilder::new").is_err());
    }

    #[test]
    fn unclosed_constructs_are_unfinished() {
        for input in [
            "$a = EventBuilder::from({",
            "$a = [1,",
            "$a = f(1,",
            "$a = \"open",
            "$a = $b.c(\n",
            "$a = $b \\",
            "$a = {\"k\":",
            "$a = [1, -",
            "$a = \"\\u12",
            "$a = f(g",
        ] {
            assert!(unfinished(input), "{input}");
        }
        for input in [
            "$a = $b.",
            "$a = 1 2",
            "$a = )",
            "$a = \"${a\"",
            "$a = [1 2]",
        ] {
            assert!(!unfinished(input) && parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn a_chain_breaks_lines_only_inside_brackets_or_after_a_backslash() {
        assert!(parse("$a = $b\n.c()").is_err());
        assert!(parse("$a = $b \\\n  .c()").is_ok());
        assert!(parse("$a = f(\n  $b\n    .c()\n)").is_ok());
    }

    #[test]
    fn comments_and_blank_lines_do_nothing() {
        for input in ["", "   ", "# a comment \"{", "  # x"] {
            assert_eq!(parse(input).unwrap(), Parsed::Nothing);
        }
    }

    #[test]
    fn a_multi_line_call_is_one_statement() {
        let input = "$draft = EventBuilder::from({\n  \"content\": \"hello world\",\n  \"created_at\": 10000\n})";
        assert!(matches!(
            kind(input),
            Kind::Expr {
                binding: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn strings_interpolate_references() {
        let Expr::String(template) = expression("\"hi ${a.npub}\\n\"") else {
            panic!()
        };
        assert_eq!(template.0.len(), 3);
        assert_eq!(expression("\"a\\u00e9\\ud83d\\ude00 \\$ $\""), {
            Expr::String(text("a\u{e9}\u{1f600} $ $"))
        });
        assert_eq!(expression("\"\""), Expr::String(text("")));
        assert!(parse("\"\\q\"").is_err());
        assert!(parse("\"\\ud83d\"").is_err());
    }

    #[test]
    fn a_prompt_answer_is_one_expression_that_does_not_continue() {
        assert_eq!(parse_expression(" 1 ").unwrap(), Expr::Number(1.into()));
        assert!(parse_expression("1 2").is_err());
        assert!(parse_expression("[1,").is_err());
    }
}
