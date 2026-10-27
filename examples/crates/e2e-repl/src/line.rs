//! One statement: the input grammar of the REPL (`docs/specs/e2e-apps.md`, A11).
//!
//! A `winnow` parser reads a statement into text, `$` paths and JSON values. Nothing after
//! parsing re-reads text. Input that ends inside a string or container, or after a trailing `\`,
//! is [`Parsed::Unfinished`]: the terminal continues the line and a script joins the next one.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use winnow::combinator::{alt, eof, opt, peek, repeat};
use winnow::error::{ContextError, ErrMode, ModalResult, Needed, StrContext, StrContextValue};
use winnow::prelude::*;
use winnow::token::{one_of, take_while};

use crate::object::Binding;
use crate::output::{CommandError, Output};

/// What reading a statement's text gave.
#[derive(Debug, PartialEq)]
pub(crate) enum Parsed {
    /// A blank line or a comment.
    Nothing,
    /// The text ends inside a string, a container or after a trailing `\`.
    Unfinished,
    Line(Line),
}

/// A statement that is not blank and not a comment.
#[derive(Debug, PartialEq)]
pub(crate) struct Line {
    /// The `$name` the result binds to, without the `$`.
    pub(crate) binding: Option<String>,
    pub(crate) statement: Statement,
}

/// What a statement does.
#[derive(Debug, PartialEq)]
pub(crate) enum Statement {
    /// `/name arguments`.
    Command {
        name: String,
        arguments: Vec<Argument>,
    },
    /// One `$` reference, whose value is printed.
    Read(Path),
    /// `$target.field = value` or `$target.field << value`.
    Edit {
        target: String,
        field: String,
        append: bool,
        value: Value,
    },
}

/// One argument of a command.
#[derive(Debug, PartialEq)]
pub(crate) enum Argument {
    /// A word, verbatim.
    Text(String),
    /// A string: its decoded text and interpolations.
    String(Template),
    /// An object or an array.
    Json(Json),
    /// A whole `$` reference.
    Reference(Path),
}

/// The right-hand side of an edit.
#[derive(Debug, PartialEq)]
pub(crate) enum Value {
    Json(Json),
    Reference(Path),
}

/// A string's decoded text, with its interpolations left to resolve when the statement runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Template(pub(crate) Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    Text(String),
    /// A `${path}`.
    Reference(Path),
}

/// A JSON value whose strings may interpolate.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(Template),
    Array(Vec<Json>),
    Object(Vec<(Template, Json)>),
}

/// Reads one statement.
pub(crate) fn parse(text: &str) -> Result<Parsed, CommandError> {
    let mut rest = text;
    match statement(&mut rest) {
        Ok(None) => Ok(Parsed::Nothing),
        Ok(Some(line)) => Ok(Parsed::Line(line)),
        Err(ErrMode::Incomplete(_)) => Ok(Parsed::Unfinished),
        Err(ErrMode::Backtrack(error) | ErrMode::Cut(error)) => {
            Err(CommandError::new(message(&error, rest)))
        }
    }
}

/// The reference that `text` is, whole; `None` for anything else.
pub(crate) fn reference(text: &str) -> Option<Path> {
    let mut rest = text;
    let path = reference_rule(&mut rest).ok()?;
    rest.is_empty().then_some(path)
}

fn message(error: &ContextError, rest: &str) -> String {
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

type Input<'i> = &'i str;

fn expected<T>(what: &'static str) -> ModalResult<T> {
    let mut error = ContextError::new();
    error.push(StrContext::Expected(StrContextValue::Description(what)));
    Err(ErrMode::Backtrack(error))
}

fn cut<T>(what: &'static str) -> ModalResult<T> {
    expected(what).map_err(ErrMode::cut)
}

/// A failure with its own message.
fn label<T>(what: &'static str) -> ModalResult<T> {
    let mut error = ContextError::new();
    error.push(StrContext::Label(what));
    Err(ErrMode::Cut(error))
}

/// The input ran out where more is needed: unfinished. Anything else is an error.
fn more<T>(input: Input<'_>, what: &'static str) -> ModalResult<T> {
    if input.is_empty() {
        Err(ErrMode::Incomplete(Needed::Unknown))
    } else {
        cut(what)
    }
}

fn describe(what: &'static str) -> StrContext {
    StrContext::Expected(StrContextValue::Description(what))
}

/// `ws`'s start: a space, a tab, or a `\` that ends its line (or the input).
fn at_ws(rest: &str) -> bool {
    match rest.as_bytes().first() {
        Some(b' ' | b'\t') => true,
        Some(b'\\') => rest.len() == 1 || rest[1..].starts_with(['\n', '\r']),
        _ => false,
    }
}

/// `ws`: spaces, tabs and `\` line breaks. A `\` that ends the input is unfinished.
fn ws<'i>(input: &mut Input<'i>) -> ModalResult<()> {
    let start = input.len();
    loop {
        let rest: &'i str = input;
        if let Some(after) = rest.strip_prefix([' ', '\t']) {
            *input = after;
        } else if let Some(after) = rest.strip_prefix('\\') {
            if after.is_empty() {
                return Err(ErrMode::Incomplete(Needed::Unknown));
            }
            match after
                .strip_prefix('\n')
                .or_else(|| after.strip_prefix("\r\n"))
            {
                Some(after) => *input = after,
                None => break,
            }
        } else {
            break;
        }
    }
    if input.len() == start {
        expected("whitespace")
    } else {
        Ok(())
    }
}

/// A `ws` or the end of the statement, consuming nothing.
fn boundary(input: &mut Input<'_>) -> ModalResult<()> {
    peek(alt((ws, eof.void()))).parse_next(input)
}

fn name<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    (
        one_of(|c: char| c.is_ascii_alphabetic()),
        take_while(0.., |c: char| c.is_ascii_alphanumeric() || c == '_'),
    )
        .take()
        .context(describe("a variable name"))
        .parse_next(input)
}

fn field<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    take_while(1.., |c: char| c.is_ascii_alphanumeric() || c == '_')
        .context(describe("a field name"))
        .parse_next(input)
}

/// `path = name { "." field }`
fn path(input: &mut Input<'_>) -> ModalResult<Path> {
    let name = name(input)?;
    let fields: Vec<&str> = repeat(0.., ('.', field).map(|(_, field)| field)).parse_next(input)?;
    Ok(Path {
        name: name.to_owned(),
        fields: fields.into_iter().map(str::to_owned).collect(),
    })
}

/// `reference = "$" path`
fn reference_rule(input: &mut Input<'_>) -> ModalResult<Path> {
    ('$', path).map(|(_, path)| path).parse_next(input)
}

/// `statement = comment / [ binding ] ( edit / command / read )`, with the `ws` around it.
fn statement(input: &mut Input<'_>) -> ModalResult<Option<Line>> {
    opt(ws).parse_next(input)?;
    if input.is_empty() || input.starts_with('#') {
        *input = "";
        return Ok(None);
    }
    let binding = opt(binding).parse_next(input)?;
    let statement = require(
        alt((edit, command, reference_rule.map(Statement::Read))).parse_next(input),
        "a `/command`, a `$name.field = value` edit or a `$` reference",
    )?;
    opt(ws).parse_next(input)?;
    require(
        eof.parse_next(input),
        "whitespace or the end of the statement",
    )?;
    Ok(Some(Line { binding, statement }))
}

/// A rule that must match here: a mismatch is an error that names only what was expected.
fn require<T>(result: ModalResult<T>, what: &'static str) -> ModalResult<T> {
    match result {
        Err(ErrMode::Backtrack(_)) => cut(what),
        other => other,
    }
}

/// `binding = "$" name ws "=" ws`
fn binding(input: &mut Input<'_>) -> ModalResult<String> {
    let (_, name, _, _) = ('$', name, ws, '=').parse_next(input)?;
    if name == "env" {
        return label("`$env` cannot be bound");
    }
    require(
        ws.parse_next(input),
        "whitespace and a command, edit or reference",
    )?;
    Ok(name.to_owned())
}

/// `edit = "$" name "." field ws ( "=" / "<<" ) ws ( reference / json )`
fn edit(input: &mut Input<'_>) -> ModalResult<Statement> {
    let (_, target, _, field, _, operator) =
        ('$', name, '.', field, ws, alt(("=", "<<"))).parse_next(input)?;
    if target == "env" {
        return label("`$env` cannot be edited");
    }
    require(ws.parse_next(input), "whitespace and a value")?;
    let value = if input.starts_with('$') {
        reference_rule.map(Value::Reference).parse_next(input)
    } else {
        json(input, false).map(Value::Json)
    }
    .map_err(ErrMode::cut)?;
    Ok(Statement::Edit {
        target: target.to_owned(),
        field: field.to_owned(),
        append: operator == "<<",
        value,
    })
}

/// `command = "/" { not ws }- { ws argument }`
fn command(input: &mut Input<'_>) -> ModalResult<Statement> {
    '/'.parse_next(input)?;
    let rest: &str = input;
    let end = rest
        .char_indices()
        .find(|&(at, _)| at_ws(&rest[at..]))
        .map_or(rest.len(), |(at, _)| at);
    if end == 0 {
        return expected("a command name");
    }
    let (name, tail) = rest.split_at(end);
    *input = tail;
    let arguments = repeat(0.., (ws, argument).map(|(_, argument)| argument)).parse_next(input)?;
    Ok(Statement::Command {
        name: name.to_owned(),
        arguments,
    })
}

/// `argument = string / container / reference &( ws / end ) / word`
fn argument(input: &mut Input<'_>) -> ModalResult<Argument> {
    match input.chars().next() {
        Some('"') => string.map(Argument::String).parse_next(input),
        Some('{' | '[') => container(input).map(Argument::Json),
        Some('$') => alt((
            (reference_rule, boundary)
                .map(|(path, ())| path)
                .map(Argument::Reference),
            word.map(|word| Argument::Text(word.to_owned())),
        ))
        .parse_next(input),
        _ => word
            .map(|word| Argument::Text(word.to_owned()))
            .parse_next(input),
    }
}

/// `word = ( not ws, '"', "{", "[" ) { not ws }`
fn word<'i>(input: &mut Input<'i>) -> ModalResult<&'i str> {
    let rest: &'i str = input;
    if rest.is_empty() || rest.starts_with(['"', '{', '[']) || at_ws(rest) {
        return expected("an argument");
    }
    let end = rest
        .char_indices()
        .find(|&(at, _)| at_ws(&rest[at..]))
        .map_or(rest.len(), |(at, _)| at);
    let (word, tail) = rest.split_at(end);
    *input = tail;
    Ok(word)
}

/// `string`: a JSON string that may break lines and interpolate `${path}`.
fn string(input: &mut Input<'_>) -> ModalResult<Template> {
    '"'.parse_next(input)?;
    let mut parts = Vec::new();
    let mut text = String::new();
    loop {
        let Some(next) = input.chars().next() else {
            return Err(ErrMode::Incomplete(Needed::Unknown));
        };
        *input = &input[next.len_utf8()..];
        match next {
            '"' => break,
            '\\' => text.push(escape(input)?),
            '$' if input.starts_with('{') => {
                *input = &input[1..];
                let path = path(input).map_err(ErrMode::cut)?;
                require('}'.parse_next(input), "`}` closing `${`")?;
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(Part::Reference(path));
            }
            other => text.push(other),
        }
    }
    if !text.is_empty() || parts.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(Template(parts))
}

/// The character after a `\` in a string.
fn escape(input: &mut Input<'_>) -> ModalResult<char> {
    let Some(next) = input.chars().next() else {
        return Err(ErrMode::Incomplete(Needed::Unknown));
    };
    *input = &input[next.len_utf8()..];
    Ok(match next {
        '"' | '\\' | '/' | '$' => next,
        'b' => '\u{8}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'u' => {
            let first = hex4(input)?;
            match first {
                0xD800..=0xDBFF => {
                    for expected in ['\\', 'u'] {
                        match input.chars().next() {
                            Some(next) if next == expected => *input = &input[1..],
                            _ => return more(input, "a low surrogate `\\u` escape"),
                        }
                    }
                    let low = hex4(input)?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return cut("a low surrogate `\\u` escape");
                    }
                    char::from_u32(0x10000 + ((first - 0xD800) << 10) + (low - 0xDC00))
                        .map_or_else(|| cut("a valid `\\u` escape"), Ok)?
                }
                0xDC00..=0xDFFF => return cut("a `\\u` escape that is not a lone surrogate"),
                _ => char::from_u32(first).map_or_else(|| cut("a valid `\\u` escape"), Ok)?,
            }
        }
        _ => return cut("a JSON escape or `\\$`"),
    })
}

fn hex4(input: &mut Input<'_>) -> ModalResult<u32> {
    let mut value = 0;
    for _ in 0..4 {
        let Some(next) = input.chars().next() else {
            return Err(ErrMode::Incomplete(Needed::Unknown));
        };
        let Some(digit) = next.to_digit(16) else {
            return cut("four hexadecimal digits");
        };
        *input = &input[1..];
        value = value * 16 + digit;
    }
    Ok(value)
}

/// `json`; `nested` is true inside a container, where running out of input is unfinished.
fn json(input: &mut Input<'_>, nested: bool) -> ModalResult<Json> {
    match input.chars().next() {
        Some('"') => string.map(Json::String).parse_next(input),
        Some('{' | '[') => container(input),
        Some('t') => literal(input, "true", Json::Bool(true), nested),
        Some('f') => literal(input, "false", Json::Bool(false), nested),
        Some('n') => literal(input, "null", Json::Null, nested),
        Some('-' | '0'..='9') => number(input, nested),
        _ => expected("a JSON value"),
    }
}

fn literal(
    input: &mut Input<'_>,
    text: &'static str,
    value: Json,
    nested: bool,
) -> ModalResult<Json> {
    if let Some(rest) = input.strip_prefix(text) {
        *input = rest;
        Ok(value)
    } else if nested && text.starts_with(*input) {
        Err(ErrMode::Incomplete(Needed::Unknown))
    } else {
        expected("a JSON value")
    }
}

/// An RFC 8259 number.
fn number(input: &mut Input<'_>, nested: bool) -> ModalResult<Json> {
    let text: &str = input;
    let bytes = text.as_bytes();
    let mut end = 0;
    let digits = |end: &mut usize, one_or_more: bool| -> ModalResult<()> {
        let from = *end;
        while bytes.get(*end).is_some_and(u8::is_ascii_digit) {
            *end += 1;
        }
        if one_or_more && *end == from {
            return if nested && *end == bytes.len() {
                Err(ErrMode::Incomplete(Needed::Unknown))
            } else {
                cut("a digit")
            };
        }
        Ok(())
    };
    if bytes.first() == Some(&b'-') {
        end += 1;
    }
    if bytes.get(end) == Some(&b'0') {
        end += 1;
    } else {
        digits(&mut end, true)?;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        digits(&mut end, true)?;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(bytes.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        digits(&mut end, true)?;
    }
    let number = text[..end]
        .parse::<serde_json::Number>()
        .or_else(|_| cut("a number JSON can hold"))?;
    *input = &text[end..];
    Ok(Json::Number(number))
}

/// JSON's whitespace, inside a container.
fn skip(input: &mut Input<'_>) {
    *input = input.trim_start_matches([' ', '\t', '\n', '\r']);
}

/// `container = object / array`; running out of input anywhere inside is unfinished.
fn container(input: &mut Input<'_>) -> ModalResult<Json> {
    if input.starts_with('[') {
        *input = &input[1..];
        let mut items = Vec::new();
        skip(input);
        if input.starts_with(']') {
            *input = &input[1..];
            return Ok(Json::Array(items));
        }
        loop {
            items.push(member(input)?);
            skip(input);
            match input.chars().next() {
                Some(',') => *input = &input[1..],
                Some(']') => {
                    *input = &input[1..];
                    return Ok(Json::Array(items));
                }
                _ => return more(input, "`,` or `]`"),
            }
        }
    }
    *input = &input[1..];
    let mut members = Vec::new();
    skip(input);
    if input.starts_with('}') {
        *input = &input[1..];
        return Ok(Json::Object(members));
    }
    loop {
        skip(input);
        if !input.starts_with('"') {
            return more(input, "a string key");
        }
        let key = string(input)?;
        skip(input);
        if !input.starts_with(':') {
            return more(input, "`:`");
        }
        *input = &input[1..];
        members.push((key, member(input)?));
        skip(input);
        match input.chars().next() {
            Some(',') => *input = &input[1..],
            Some('}') => {
                *input = &input[1..];
                return Ok(Json::Object(members));
            }
            _ => return more(input, "`,` or `}`"),
        }
    }
}

/// One value of a container, after its whitespace.
fn member(input: &mut Input<'_>) -> ModalResult<Json> {
    skip(input);
    if input.is_empty() {
        return Err(ErrMode::Incomplete(Needed::Unknown));
    }
    json(input, true).map_err(|error| match error {
        ErrMode::Backtrack(error) => ErrMode::Cut(error),
        other => other,
    })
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

/// Follows the path's fields, positions and `.count` from `value`, which is what `$name` holds.
pub(crate) fn walk(value: Output, path: &Path) -> Result<Output, CommandError> {
    let mut value = value;
    let mut walked = format!("${}", path.name);
    for segment in &path.fields {
        value = match value {
            Output::Record(fields) => fields
                .into_iter()
                .find(|(field, _)| field == segment)
                .map(|(_, field)| field)
                .ok_or_else(|| CommandError::new(format!("`{walked}` has no field `{segment}`")))?,
            Output::List(items) if segment == "count" => Output::Number(items.len() as u64),
            Output::List(mut items) => {
                let position: usize = segment.parse().map_err(|_| {
                    CommandError::new(format!(
                        "`{walked}` is a list: `{segment}` is not a position"
                    ))
                })?;
                if position >= items.len() {
                    return Err(CommandError::new(format!(
                        "`{walked}.{segment}` is past the end: the list has {} items",
                        items.len()
                    )));
                }
                items.swap_remove(position)
            }
            _ => {
                return Err(CommandError::new(format!(
                    "`{walked}` is not a record or a list, so it has no `{segment}`"
                )));
            }
        };
        walked = format!("{walked}.{segment}");
    }
    Ok(value)
}

/// The variables a session has bound. Clones share one set: the engine binds
/// and reads, the terminal's completer reads.
#[derive(Clone, Default)]
pub(crate) struct Variables(Arc<Mutex<BTreeMap<String, Binding>>>);

impl Variables {
    fn bound(&self) -> MutexGuard<'_, BTreeMap<String, Binding>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn bind(&self, name: String, value: Binding) {
        self.bound().insert(name, value);
    }

    pub(crate) fn get(&self, name: &str) -> Option<Binding> {
        self.bound().get(name).cloned()
    }

    /// The references that extend the partial `$` word: bound names, or the
    /// fields and positions of the snapshot the word reaches. A record or list
    /// ends in `.` so the next Tab goes deeper; the flag is true for a scalar
    /// or an object, which is complete. Fields of an object are not completed.
    pub(crate) fn complete(&self, word: &str) -> Vec<(String, bool)> {
        let Some(reference) = word.strip_prefix('$') else {
            return Vec::new();
        };
        let bound = self.bound();
        let Some((parent, partial)) = reference.rsplit_once('.') else {
            return bound
                .iter()
                .filter(|(name, _)| name.starts_with(reference))
                .map(|(name, value)| match value {
                    Binding::Output(value) => completion(format!("${name}"), value),
                    Binding::Reference(_) => (format!("${name}"), true),
                })
                .collect();
        };
        let mut segments = parent.split('.');
        let Some(Binding::Output(first)) = segments.next().and_then(|name| bound.get(name)) else {
            return Vec::new();
        };
        let mut value = first;
        for segment in segments {
            let next = match value {
                Output::Record(fields) => fields
                    .iter()
                    .find(|(field, _)| field == segment)
                    .map(|(_, field)| field),
                Output::List(items) => segment.parse::<usize>().ok().and_then(|at| items.get(at)),
                _ => None,
            };
            let Some(next) = next else {
                return Vec::new();
            };
            value = next;
        }
        let children: Vec<(String, &Output)> = match value {
            Output::Record(fields) => fields.iter().map(|(key, v)| (key.clone(), v)).collect(),
            Output::List(items) => items
                .iter()
                .enumerate()
                .map(|(at, item)| (at.to_string(), item))
                .collect(),
            _ => Vec::new(),
        };
        children
            .into_iter()
            .filter(|(key, _)| key.starts_with(partial))
            .map(|(key, child)| completion(format!("${parent}.{key}"), child))
            .collect()
    }
}

fn completion(reference: String, value: &Output) -> (String, bool) {
    if matches!(value, Output::Record(_) | Output::List(_)) {
        (reference + ".", false)
    } else {
        (reference, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::ObjectRef;

    fn text(text: &str) -> Template {
        Template(vec![Part::Text(text.to_owned())])
    }

    fn path(text: &str) -> Path {
        reference(text).unwrap()
    }

    /// What an argument `$` word reads from snapshots, as the engine does for a snapshot.
    fn resolve(variables: &Variables, text: &str) -> Result<String, CommandError> {
        let Some(path) = reference(text) else {
            return Ok(text.to_owned());
        };
        let Some(Binding::Output(value)) = variables.get(&path.name) else {
            return Err(CommandError::new(format!("`${}` is not bound", path.name)));
        };
        match walk(value, &path)? {
            Output::Null => Ok("null".to_owned()),
            Output::Bool(value) => Ok(value.to_string()),
            Output::Number(value) => Ok(value.to_string()),
            Output::Text(text) => Ok(text),
            Output::Record(_) => Err(CommandError::new(format!("`{text}` is a record"))),
            Output::List(_) => Err(CommandError::new(format!("`{text}` is a list"))),
        }
    }

    fn variables() -> Variables {
        let variables = Variables::default();
        variables.bind(
            "l".into(),
            Output::record([
                (
                    "accounts",
                    Output::List(vec![Output::record([(
                        "public_key",
                        "ab".repeat(32).into(),
                    )])]),
                ),
                ("note", "two words".into()),
                ("count", 3u64.into()),
                ("on", true.into()),
                ("none", Output::Null),
            ])
            .into(),
        );
        variables.bind("Bob_2".into(), Output::from("mixed").into());
        variables
    }

    fn line(input: &str) -> Line {
        match parse(input).unwrap() {
            Parsed::Line(line) => line,
            other => panic!("not a statement: {other:?}"),
        }
    }

    fn arguments(input: &str) -> Vec<Argument> {
        match line(input).statement {
            Statement::Command { arguments, .. } => arguments,
            other => panic!("not a command: {other:?}"),
        }
    }

    fn edit_of(input: &str) -> (String, String, bool, Value) {
        match line(input).statement {
            Statement::Edit {
                target,
                field,
                append,
                value,
            } => (target, field, append, value),
            other => panic!("not an edit: {other:?}"),
        }
    }

    fn word(input: &str) -> Argument {
        Argument::Text(input.to_owned())
    }

    fn unfinished(input: &str) -> bool {
        matches!(parse(input), Ok(Parsed::Unfinished))
    }

    #[test]
    fn a_string_argument_keeps_its_spaces_and_decodes_json_escapes() {
        assert_eq!(
            arguments(r#"/a "hello  world" "say \"hi\" \\ \n é 😀 \/ \$" plain"#),
            vec![
                Argument::String(text("hello  world")),
                Argument::String(text("say \"hi\" \\ \n \u{e9} \u{1F600} / $")),
                word("plain"),
            ]
        );
    }

    #[test]
    fn a_string_may_break_lines_and_ends_at_whitespace() {
        assert_eq!(
            arguments("/a \"one\ntwo\""),
            vec![Argument::String(text("one\ntwo"))]
        );
        assert!(parse("/a \"x\"y").is_err());
        assert!(parse("/a {}x").is_err());
        assert!(parse(r#"/a "\q""#).is_err());
        assert!(parse(r#"/a "\ud83d""#).is_err());
    }

    #[test]
    fn a_string_interpolates_a_braced_path() {
        assert_eq!(
            arguments(r#"/a "hi ${alice.npub}!" "$alice" "\${x}" "a$""#),
            vec![
                Argument::String(Template(vec![
                    Part::Text("hi ".into()),
                    Part::Reference(path("$alice.npub")),
                    Part::Text("!".into()),
                ])),
                Argument::String(text("$alice")),
                Argument::String(text("${x}")),
                Argument::String(text("a$")),
            ]
        );
        assert!(parse(r#"/a "${ x}""#).is_err());
        assert!(parse(r#"/a "${x"#).is_err());
    }

    #[test]
    fn a_container_is_an_argument() {
        assert_eq!(
            arguments(
                "/event from {\"kind\": 1,\n \"tags\": [[\"a\", \"${b}\"]], \"n\": -1.5e2, \"t\": true}"
            ),
            vec![
                word("from"),
                Argument::Json(Json::Object(vec![
                    (text("kind"), Json::Number(1.into())),
                    (
                        text("tags"),
                        Json::Array(vec![Json::Array(vec![
                            Json::String(text("a")),
                            Json::String(Template(vec![Part::Reference(path("$b"))])),
                        ])])
                    ),
                    (
                        text("n"),
                        Json::Number(serde_json::Number::from_f64(-150.0).unwrap())
                    ),
                    (text("t"), Json::Bool(true)),
                ]))
            ]
        );
        assert!(parse("/a [1,]").is_err());
        assert!(parse("/a {\"a\" 1}").is_err());
        assert!(parse("/a [01]").is_err());
    }

    #[test]
    fn unfinished_input_is_reported_by_the_parser() {
        for input in [
            "/a \"open",
            "/a {",
            "/a {\"a\":",
            "/a {\"a\": 1",
            "/a [1, 2",
            "/a [tru",
            "/a [-",
            "/a [1.",
            "/a \"x\\",
            "/a \"x\\u00",
            "/a \\",
            "/a b \\",
            "$e.tags = [",
            "$e.tags << [[\"a\"],",
            "$a = /b \"x",
            "\\",
        ] {
            assert!(unfinished(input), "{input}");
        }
        for input in [
            "/a \"closed\"",
            "/a {}",
            "/a \\\nb",
            "/a \\\n",
            "/a \"${x",
            "$e.kind = -",
            "$e.kind = tru",
            "/a {\"a\" 1",
            "/a [1 2",
            "$a =",
        ] {
            assert!(!unfinished(input), "{input}");
        }
        assert!(parse("/a [1 2").is_err());
    }

    #[test]
    fn a_backslash_line_break_continues_the_statement() {
        assert_eq!(
            arguments("/a one \\\n   two\\\nthree"),
            vec![word("one"), word("two"), word("three")]
        );
        assert_eq!(
            line("$x = \\\n/a").statement,
            Statement::Command {
                name: "a".into(),
                arguments: vec![]
            }
        );
        // A backslash inside a word is text.
        assert_eq!(arguments(r"/a a\b c\\d"), vec![word(r"a\b"), word(r"c\\d")]);
    }

    #[test]
    fn a_dollar_inside_another_word_is_ordinary_text() {
        let variables = variables();
        for input in ["a$l", "$", "$5", "$l.", "$l..x", "-$l", "$l.a-b"] {
            assert_eq!(resolve(&variables, input).unwrap(), input);
        }
        assert_eq!(
            arguments("/a a$l $5 $l. $l.x $"),
            vec![
                word("a$l"),
                word("$5"),
                word("$l."),
                Argument::Reference(path("$l.x")),
                word("$"),
            ]
        );
    }

    #[test]
    fn comments_and_blank_lines_do_nothing() {
        assert_eq!(parse("").unwrap(), Parsed::Nothing);
        assert_eq!(parse("   ").unwrap(), Parsed::Nothing);
        assert_eq!(parse("# /key generate").unwrap(), Parsed::Nothing);
        assert_eq!(parse("  # \"unclosed {").unwrap(), Parsed::Nothing);
    }

    #[test]
    fn a_line_binds_or_not() {
        let bound = line("$bob = /key generate");
        assert_eq!(bound.binding.as_deref(), Some("bob"));
        let Statement::Command { name, arguments } = bound.statement else {
            panic!("not a command");
        };
        assert_eq!(name, "key");
        assert_eq!(arguments, vec![word("generate")]);
        assert_eq!(line("/key generate").binding, None);
    }

    #[test]
    fn env_cannot_be_bound_and_names_are_checked() {
        assert!(parse("$env = /key generate").is_err());
        assert!(parse("$1a = /key generate").is_err());
        assert!(parse("$a-b = /key generate").is_err());
        assert!(parse("$a =").is_err());
        assert!(parse("key generate").is_err());
    }

    #[test]
    fn a_reference_line_is_a_read() {
        assert_eq!(
            line("$l.accounts").statement,
            Statement::Read(path("$l.accounts"))
        );
        assert_eq!(line("$copy = $l").statement, Statement::Read(path("$l")));
        assert_eq!(line("$copy = $l").binding.as_deref(), Some("copy"));
        assert!(parse("$l extra").is_err());
        assert!(parse("\"$l\"").is_err());
        assert!(parse("\"$l\" = /key generate").is_err());
    }

    #[test]
    fn an_edit_takes_one_json_value() {
        assert_eq!(
            edit_of(r#"$e.content = "hello  world""#),
            (
                "e".into(),
                "content".into(),
                false,
                Value::Json(Json::String(text("hello  world")))
            )
        );
        let (_, _, append, value) = edit_of(r#"$e.tags << ["client",  "repl"]"#);
        assert!(append);
        assert_eq!(
            value,
            Value::Json(Json::Array(vec![
                Json::String(text("client")),
                Json::String(text("repl"))
            ]))
        );
        assert_eq!(edit_of("$e.kind = null").3, Value::Json(Json::Null));
        assert_eq!(
            edit_of("$e.kind = 1").3,
            Value::Json(Json::Number(1.into()))
        );
        assert_eq!(edit_of("$e.tags = []").3, Value::Json(Json::Array(vec![])));
        assert_eq!(
            edit_of("$e.tags = {\n  \"a\": 1\n}").3,
            Value::Json(Json::Object(vec![(text("a"), Json::Number(1.into()))]))
        );
    }

    #[test]
    fn an_edit_takes_one_complete_reference() {
        assert_eq!(
            edit_of("$e.content = $alice.npub").3,
            Value::Reference(path("$alice.npub"))
        );
        // A string is the JSON string, not a reference.
        assert_eq!(
            edit_of(r#"$e.content = "$alice""#).3,
            Value::Json(Json::String(text("$alice")))
        );
        for input in [
            "$e.content = $alice $bob",
            "$e.content = $alice.",
            "$e.content = $5",
            "$e.content = $alice \"x\"",
            "$e.content = {broken",
            "$e.content = hello",
            "$e.content = 1 2",
        ] {
            assert!(parse(input).is_err() || unfinished(input), "{input}");
        }
        assert!(!unfinished("$e.content = $alice."));
    }

    #[test]
    fn an_edit_may_be_bound_for_error_capture() {
        let bound = line("$f = $e.kind = \"one\"");
        assert_eq!(bound.binding.as_deref(), Some("f"));
        assert!(matches!(bound.statement, Statement::Edit { .. }));
    }

    #[test]
    fn an_edit_names_one_top_level_field_and_needs_a_value() {
        for (input, message) in [
            ("$env.HOME = 1", "`$env` cannot be edited"),
            ("$e.kind =", "expected whitespace and a value at the end"),
        ] {
            let error = parse(input).unwrap_err();
            assert!(error.message().contains(message), "{input}: {error}");
        }
        for input in ["$e << 1", "$x = $e = 1", "$e.a.b = 1", "$1.kind = 1"] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn reading_a_field_and_a_list_item() {
        let variables = variables();
        assert_eq!(
            resolve(&variables, "$l.accounts.0.public_key").unwrap(),
            "ab".repeat(32)
        );
        assert_eq!(resolve(&variables, "$l.count").unwrap(), "3");
        assert_eq!(resolve(&variables, "$l.on").unwrap(), "true");
        assert_eq!(resolve(&variables, "$l.none").unwrap(), "null");
        assert_eq!(resolve(&variables, "$l.accounts.count").unwrap(), "1");
    }

    #[test]
    fn a_value_with_spaces_is_one_argument() {
        assert_eq!(resolve(&variables(), "$l.note").unwrap(), "two words");
    }

    #[test]
    fn a_position_past_the_end_fails() {
        let error = resolve(&variables(), "$l.accounts.1").unwrap_err();
        assert!(error.message().contains("past the end"), "{error}");
    }

    #[test]
    fn a_missing_field_and_an_unbound_variable_fail() {
        assert!(
            resolve(&variables(), "$l.nope")
                .unwrap_err()
                .message()
                .contains("nope")
        );
        assert!(
            resolve(&variables(), "$carol.public_key")
                .unwrap_err()
                .message()
                .contains("$carol")
        );
    }

    #[test]
    fn a_record_or_list_is_not_an_argument() {
        let error = resolve(&variables(), "$l").unwrap_err();
        assert!(error.message().contains("`$l` is a record"), "{error}");
        let error = resolve(&variables(), "$l.accounts").unwrap_err();
        assert!(error.message().contains("is a list"), "{error}");
    }

    #[test]
    fn a_whole_reference_only() {
        assert_eq!(
            reference("$l.note"),
            Some(Path {
                name: "l".into(),
                fields: vec!["note".into()]
            })
        );
        assert_eq!(reference("\"$l\""), None);
        assert_eq!(reference("$l extra"), None);
    }

    #[test]
    fn a_partial_reference_completes_names_fields_and_positions() {
        let variables = variables();
        variables.bind(
            "event1".into(),
            Binding::Reference(ObjectRef::Account(
                fava_primitives::PublicKey::from_hex(&"ab".repeat(32)).unwrap(),
            )),
        );
        let found = |word: &str| -> Vec<(String, bool)> { variables.complete(word) };
        let pair = |text: &str, scalar: bool| (text.to_owned(), scalar);
        assert_eq!(found("$B"), [pair("$Bob_2", true)]);
        assert_eq!(
            found("$"),
            [
                pair("$Bob_2", true),
                pair("$event1", true),
                pair("$l.", false)
            ]
        );
        assert_eq!(
            found("$l.n"),
            [pair("$l.note", true), pair("$l.none", true)]
        );
        assert_eq!(found("$l.acc"), [pair("$l.accounts.", false)]);
        assert_eq!(found("$l.accounts."), [pair("$l.accounts.0.", false)]);
        assert_eq!(
            found("$l.accounts.0."),
            [pair("$l.accounts.0.public_key", true)]
        );
        assert!(found("$l.count.").is_empty());
        assert!(found("$nobody.").is_empty());
        assert!(found("$event1.").is_empty());
        assert!(found("plain").is_empty());
    }

    #[test]
    fn a_mixed_case_name_binds_and_reads() {
        assert_eq!(resolve(&variables(), "$Bob_2").unwrap(), "mixed");
    }
}
