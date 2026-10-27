//! One line: words, the binding form, edits and `$` references.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::object::Binding;
use crate::output::{CommandError, Output};

/// One word of a line, and whether it was written in double quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) quoted: bool,
}

/// A line that is not blank and not a comment.
#[derive(Debug, PartialEq)]
pub(crate) struct Line {
    /// The `$name` the result binds to, without the `$`.
    pub(crate) binding: Option<String>,
    pub(crate) statement: Statement,
}

/// What a line does.
#[derive(Debug, PartialEq)]
pub(crate) enum Statement {
    /// `/name arguments`.
    Command { name: String, arguments: Vec<Word> },
    /// One `$` reference, whose value is printed.
    Read(Word),
    /// `$target.field = value` or `$target.field << value`.
    Edit {
        target: String,
        field: String,
        append: bool,
        value: Value,
    },
}

/// The right-hand side of an edit, untouched by word splitting.
#[derive(Debug, PartialEq)]
pub(crate) enum Value {
    /// One JSON value.
    Json(serde_json::Value),
    /// One complete `$` reference.
    Reference(Word),
}

/// Reads one line: `None` for a blank line or a `#` comment.
pub(crate) fn parse(line: &str) -> Result<Option<Line>, CommandError> {
    let text = line.trim();
    if text.is_empty() || text.starts_with('#') {
        return Ok(None);
    }
    let (first, rest) = token(text);
    let (operator, after) = token(rest);
    if let Some(name) = first.strip_prefix('$')
        && !name.contains('.')
        && operator == "="
    {
        if !valid_name(name) {
            return Err(CommandError::new(format!(
                "`{first}` is not a variable name"
            )));
        }
        if name == "env" {
            return Err(CommandError::new("`$env` cannot be bound"));
        }
        if after.is_empty() {
            return Err(CommandError::new("no command after `=`"));
        }
        return Ok(Some(Line {
            binding: Some(name.to_owned()),
            statement: statement(after)?,
        }));
    }
    Ok(Some(Line {
        binding: None,
        statement: statement(text)?,
    }))
}

/// The first whitespace-delimited token and the rest, without its leading whitespace.
fn token(text: &str) -> (&str, &str) {
    match text.split_once([' ', '\t']) {
        Some((first, rest)) => (first, rest.trim_start()),
        None => (text, ""),
    }
}

fn statement(text: &str) -> Result<Statement, CommandError> {
    let (first, rest) = token(text);
    let (operator, value) = token(rest);
    if first.starts_with('$') && matches!(operator, "=" | "<<") {
        return edit(first, operator, value);
    }
    let mut words = split(text)?;
    match words.first() {
        Some(first) if !first.quoted && first.text.starts_with('/') && first.text.len() > 1 => {
            Ok(Statement::Command {
                name: words.remove(0).text[1..].to_owned(),
                arguments: words,
            })
        }
        Some(first) if words.len() == 1 && !first.quoted && first.text.starts_with('$') => {
            Ok(Statement::Read(words.remove(0)))
        }
        Some(first) => Err(CommandError::new(format!(
            "`{}` is not a command: a command starts with `/`",
            first.text
        ))),
        None => Err(CommandError::new("no command after `=`")),
    }
}

fn edit(target: &str, operator: &str, value: &str) -> Result<Statement, CommandError> {
    let reference = target.trim_start_matches('$');
    let Some((name, field)) = reference.split_once('.') else {
        return Err(CommandError::new(
            "an edit names one field: `$name.field = value`",
        ));
    };
    if field.contains('.') {
        return Err(CommandError::new(
            "an edit changes one top-level field, such as `$name.field`",
        ));
    }
    if !valid_name(name) || !valid_segment(field) {
        return Err(CommandError::new(format!(
            "`{target}` is not an object field"
        )));
    }
    if name == "env" {
        return Err(CommandError::new("`$env` cannot be edited"));
    }
    if value.is_empty() {
        return Err(CommandError::new(format!(
            "missing a value after `{operator}`"
        )));
    }
    let not_a_value = || {
        CommandError::new(format!(
            "`{value}` is not one JSON value or one complete reference"
        ))
    };
    let value = if value.starts_with('$') {
        match split(value).ok().as_deref() {
            Some([word]) if reference_path(word).is_some() => Value::Reference(word.clone()),
            _ => return Err(not_a_value()),
        }
    } else {
        Value::Json(serde_json::from_str(value).map_err(|_| not_a_value())?)
    };
    Ok(Statement::Edit {
        target: name.to_owned(),
        field: field.to_owned(),
        append: operator == "<<",
        value,
    })
}

/// Splits on spaces. `"…"` is one literal word with `\"` and `\\` escapes.
pub(crate) fn split(line: &str) -> Result<Vec<Word>, CommandError> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&next) = chars.peek() {
        if next == ' ' || next == '\t' {
            chars.next();
            continue;
        }
        let mut text = String::new();
        if next == '"' {
            chars.next();
            loop {
                match chars.next() {
                    None => return Err(CommandError::new("a quoted word is never closed")),
                    Some('"') => break,
                    Some('\\') => match chars.peek() {
                        Some(&escaped @ ('"' | '\\')) => {
                            text.push(escaped);
                            chars.next();
                        }
                        _ => text.push('\\'),
                    },
                    Some(other) => text.push(other),
                }
            }
            if chars.peek().is_some_and(|next| !matches!(next, ' ' | '\t')) {
                return Err(CommandError::new(
                    "a quoted word must be followed by a space",
                ));
            }
            words.push(Word { text, quoted: true });
        } else {
            while let Some(&next) = chars.peek() {
                if next == ' ' || next == '\t' {
                    break;
                }
                text.push(next);
                chars.next();
            }
            words.push(Word {
                text,
                quoted: false,
            });
        }
    }
    Ok(words)
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|next| next.is_ascii_alphanumeric() || next == '_')
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|next| next.is_ascii_alphanumeric() || next == '_')
}

/// The `$name(.field|.N)*` a whole unquoted word names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Path {
    pub(crate) name: String,
    pub(crate) fields: Vec<String>,
}

/// The reference a whole word names; `None` for ordinary text (quoted, no leading `$`, an invalid
/// name or an invalid segment).
pub(crate) fn reference_path(word: &Word) -> Option<Path> {
    if word.quoted {
        return None;
    }
    let mut segments = word.text.strip_prefix('$')?.split('.');
    let name = segments.next().unwrap_or_default();
    let fields: Vec<&str> = segments.collect();
    (valid_name(name) && fields.iter().all(|segment| valid_segment(segment))).then(|| Path {
        name: name.to_owned(),
        fields: fields.into_iter().map(str::to_owned).collect(),
    })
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
    use serde_json::json;

    use super::*;
    use crate::object::ObjectRef;

    fn texts(line: &str) -> Vec<(String, bool)> {
        split(line)
            .unwrap()
            .into_iter()
            .map(|word| (word.text, word.quoted))
            .collect()
    }

    fn word(text: &str) -> Word {
        Word {
            text: text.to_owned(),
            quoted: false,
        }
    }

    /// What an argument `$` word reads from snapshots, as the engine does for a snapshot.
    fn resolve(variables: &Variables, text: &str) -> Result<String, CommandError> {
        let word = word(text);
        let Some(path) = reference_path(&word) else {
            return Ok(word.text);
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

    fn line(text: &str) -> Line {
        parse(text).unwrap().unwrap()
    }

    fn edit_of(text: &str) -> (String, String, bool, Value) {
        match line(text).statement {
            Statement::Edit {
                target,
                field,
                append,
                value,
            } => (target, field, append, value),
            other => panic!("not an edit: {other:?}"),
        }
    }

    #[test]
    fn a_quoted_word_keeps_its_spaces_and_escapes() {
        assert_eq!(
            texts(r#"/a "hello  world" "say \"hi\" \\ \n" plain"#),
            vec![
                ("/a".into(), false),
                ("hello  world".into(), true),
                ("say \"hi\" \\ \\n".into(), true),
                ("plain".into(), false),
            ]
        );
    }

    #[test]
    fn an_unclosed_or_glued_quote_is_an_error() {
        assert!(split("/a \"open").is_err());
        assert!(split("/a \"x\"y").is_err());
    }

    #[test]
    fn a_dollar_inside_another_word_is_ordinary_text() {
        let variables = variables();
        for text in ["a$l", "$", "$5", "$l.", "$l..x", "-$l", "$l.a-b"] {
            assert_eq!(resolve(&variables, text).unwrap(), text);
        }
    }

    #[test]
    fn comments_and_blank_lines_do_nothing() {
        assert_eq!(parse("").unwrap(), None);
        assert_eq!(parse("   ").unwrap(), None);
        assert_eq!(parse("# /key generate").unwrap(), None);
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
            Statement::Read(word("$l.accounts"))
        );
        assert_eq!(line("$copy = $l").statement, Statement::Read(word("$l")));
        assert_eq!(line("$copy = $l").binding.as_deref(), Some("copy"));
        assert!(parse("$l extra").is_err());
        assert!(parse("\"$l\"").is_err());
        assert!(parse("\"$l\" = /key generate").is_err());
    }

    #[test]
    fn an_edit_takes_the_untouched_remainder_as_one_json_value() {
        assert_eq!(
            edit_of(r#"$e.content = "hello  world""#),
            (
                "e".into(),
                "content".into(),
                false,
                Value::Json(json!("hello  world"))
            )
        );
        assert_eq!(
            edit_of(r#"$e.tags << ["client",  "repl"]"#),
            (
                "e".into(),
                "tags".into(),
                true,
                Value::Json(json!(["client", "repl"]))
            )
        );
        assert_eq!(edit_of("$e.kind = null").3, Value::Json(json!(null)));
        assert_eq!(edit_of("$e.kind = 1").3, Value::Json(json!(1)));
        assert_eq!(edit_of("$e.tags = []").3, Value::Json(json!([])));
    }

    #[test]
    fn an_edit_takes_one_complete_reference() {
        assert_eq!(
            edit_of("$e.content = $alice.npub").3,
            Value::Reference(word("$alice.npub"))
        );
        // A quoted reference is the JSON string.
        assert_eq!(
            edit_of(r#"$e.content = "$alice""#).3,
            Value::Json(json!("$alice"))
        );
        for text in [
            "$e.content = $alice $bob",
            "$e.content = $alice.",
            "$e.content = $5",
            "$e.content = $alice \"x\"",
            "$e.content = {broken",
            "$e.content = hello",
            "$e.content = 1 2",
        ] {
            let error = parse(text).unwrap_err();
            assert!(
                error
                    .message()
                    .contains("is not one JSON value or one complete reference"),
                "{text}: {error}"
            );
        }
    }

    #[test]
    fn an_edit_may_be_bound_for_error_capture() {
        let bound = line("$f = $e.kind = \"one\"");
        assert_eq!(bound.binding.as_deref(), Some("f"));
        assert!(matches!(bound.statement, Statement::Edit { .. }));
    }

    #[test]
    fn an_edit_names_one_top_level_field_and_needs_a_value() {
        for (text, message) in [
            ("$e << 1", "an edit names one field"),
            ("$x = $e = 1", "an edit names one field"),
            ("$e.a.b = 1", "one top-level field"),
            ("$env.HOME = 1", "`$env` cannot be edited"),
            ("$e.kind =", "missing a value after `=`"),
            ("$e.tags <<", "missing a value after `<<`"),
            ("$1.kind = 1", "is not an object field"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.message().contains(message), "{text}: {error}");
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
    fn a_quoted_reference_is_not_a_reference() {
        let quoted = Word {
            text: "$l.note".into(),
            quoted: true,
        };
        assert_eq!(reference_path(&quoted), None);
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
