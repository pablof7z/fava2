//! One command line: words, the binding form and `$` references.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::output::{CommandError, Output};

/// One word of a line, and whether it was written in double quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) quoted: bool,
}

/// A line that is not blank and not a comment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Command {
    /// The `$name` a result binds to, without the `$`.
    pub(crate) binding: Option<String>,
    /// The command words, the first still carrying its `/`; or the one `$`
    /// reference of a line that only inspects a value.
    pub(crate) words: Vec<Word>,
}

/// Reads one line: `None` for a blank line or a `#` comment.
pub(crate) fn parse(line: &str) -> Result<Option<Command>, CommandError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return Ok(None);
    }
    let mut words = split(trimmed)?;
    let mut binding = None;
    if words.len() >= 2
        && !words[1].quoted
        && words[1].text == "="
        && !words[0].quoted
        && let Some(name) = words[0].text.strip_prefix('$')
    {
        if !valid_name(name) {
            return Err(CommandError::new(format!(
                "`{}` is not a variable name",
                words[0].text
            )));
        }
        if name == "env" {
            return Err(CommandError::new("`$env` cannot be bound"));
        }
        binding = Some(name.to_owned());
        words.drain(..2);
    }
    match words.first() {
        Some(first) if !first.quoted && first.text.starts_with('/') && first.text.len() > 1 => {
            Ok(Some(Command { binding, words }))
        }
        Some(first) if words.len() == 1 && !first.quoted && first.text.starts_with('$') => {
            Ok(Some(Command { binding, words }))
        }
        Some(first) => Err(CommandError::new(format!(
            "`{}` is not a command: a command starts with `/`",
            first.text
        ))),
        None => Err(CommandError::new("no command after `=`")),
    }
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

/// The variables a session has bound. Clones share one set: the engine binds
/// and resolves, the terminal's completer reads.
#[derive(Clone, Default)]
pub(crate) struct Variables(Arc<Mutex<BTreeMap<String, Output>>>);

impl Variables {
    fn bound(&self) -> MutexGuard<'_, BTreeMap<String, Output>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn bind(&self, name: String, value: Output) {
        self.bound().insert(name, value);
    }

    /// Replaces a whole unquoted reference by the scalar it names.
    pub(crate) fn resolve(
        &self,
        word: &Word,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<String, CommandError> {
        match self.reference(word, env)? {
            None => Ok(word.text.clone()),
            Some(Output::Null) => Ok("null".to_owned()),
            Some(Output::Bool(value)) => Ok(value.to_string()),
            Some(Output::Number(value)) => Ok(value.to_string()),
            Some(Output::Text(text)) => Ok(text),
            Some(Output::Record(_)) => {
                Err(CommandError::new(format!("`{}` is a record", word.text)))
            }
            Some(Output::List(_)) => Err(CommandError::new(format!("`{}` is a list", word.text))),
        }
    }

    /// The value a whole unquoted `$` reference names, or `None` when the word
    /// is ordinary text.
    pub(crate) fn reference(
        &self,
        word: &Word,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Option<Output>, CommandError> {
        if word.quoted {
            return Ok(None);
        }
        let Some(reference) = word.text.strip_prefix('$') else {
            return Ok(None);
        };
        let mut segments = reference.split('.');
        let name = segments.next().unwrap_or_default();
        let path: Vec<&str> = segments.collect();
        if !valid_name(name) || !path.iter().all(|segment| valid_segment(segment)) {
            return Ok(None);
        }
        if name == "env" {
            let [variable] = path.as_slice() else {
                return Err(CommandError::new(format!(
                    "`{}`: `$env` is read as `$env.NAME`",
                    word.text
                )));
            };
            return env(variable)
                .map(|value| Some(Output::Text(value)))
                .ok_or_else(|| {
                    CommandError::new(format!("environment variable `{variable}` is not set"))
                });
        }
        let bound = self.bound();
        let mut value = bound
            .get(name)
            .ok_or_else(|| CommandError::new(format!("`${name}` is not bound")))?;
        let mut walked = format!("${name}");
        let mut counted;
        for segment in path {
            value = match value {
                Output::Record(fields) => fields
                    .iter()
                    .find(|(field, _)| field == segment)
                    .map(|(_, field)| field)
                    .ok_or_else(|| {
                        CommandError::new(format!("`{walked}` has no field `{segment}`"))
                    })?,
                Output::List(items) if segment == "count" => {
                    counted = Output::Number(items.len() as u64);
                    &counted
                }
                Output::List(items) => {
                    let position: usize = segment.parse().map_err(|_| {
                        CommandError::new(format!(
                            "`{walked}` is a list: `{segment}` is not a position"
                        ))
                    })?;
                    items.get(position).ok_or_else(|| {
                        CommandError::new(format!(
                            "`{walked}.{segment}` is past the end: the list has {} items",
                            items.len()
                        ))
                    })?
                }
                _ => {
                    return Err(CommandError::new(format!(
                        "`{walked}` is not a record or a list, so it has no `{segment}`"
                    )));
                }
            };
            walked = format!("{walked}.{segment}");
        }
        Ok(Some(value.clone()))
    }

    /// The references that extend the partial `$` word: bound names, or the
    /// fields and positions of the record or list the word reaches. A record
    /// or list ends in `.` so the next Tab goes deeper; the flag is true for a
    /// scalar, which is complete.
    pub(crate) fn complete(&self, word: &str) -> Vec<(String, bool)> {
        let Some(reference) = word.strip_prefix('$') else {
            return Vec::new();
        };
        let bound = self.bound();
        let Some((parent, partial)) = reference.rsplit_once('.') else {
            return bound
                .iter()
                .filter(|(name, _)| name.starts_with(reference))
                .map(|(name, value)| completion(format!("${name}"), value))
                .collect();
        };
        let mut segments = parent.split('.');
        let Some(mut value) = segments.next().and_then(|name| bound.get(name)) else {
            return Vec::new();
        };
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

    fn texts(line: &str) -> Vec<(String, bool)> {
        split(line)
            .unwrap()
            .into_iter()
            .map(|word| (word.text, word.quoted))
            .collect()
    }

    fn unset(_: &str) -> Option<String> {
        None
    }

    fn resolve(variables: &Variables, text: &str) -> Result<String, CommandError> {
        variables.resolve(
            &Word {
                text: text.to_owned(),
                quoted: false,
            },
            &unset,
        )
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
            ]),
        );
        variables.bind("Bob_2".into(), "mixed".into());
        variables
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
        let bound = parse("$bob = /key generate").unwrap().unwrap();
        assert_eq!(bound.binding.as_deref(), Some("bob"));
        assert_eq!(bound.words.len(), 2);
        assert_eq!(bound.words[0].text, "/key");
        assert_eq!(parse("/key generate").unwrap().unwrap().binding, None);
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
    fn reading_a_field_and_a_list_item() {
        let variables = variables();
        assert_eq!(
            resolve(&variables, "$l.accounts.0.public_key").unwrap(),
            "ab".repeat(32)
        );
        assert_eq!(resolve(&variables, "$l.count").unwrap(), "3");
        assert_eq!(resolve(&variables, "$l.on").unwrap(), "true");
        assert_eq!(resolve(&variables, "$l.none").unwrap(), "null");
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
    fn a_quoted_reference_is_literal_text() {
        let word = Word {
            text: "$l.note".into(),
            quoted: true,
        };
        assert_eq!(variables().resolve(&word, &unset).unwrap(), "$l.note");
    }

    #[test]
    fn a_reference_line_names_the_value_whole() {
        let variables = variables();
        let reference = |text: &str| {
            let line = parse(text).unwrap().unwrap();
            variables.reference(&line.words[0], &unset).unwrap()
        };
        assert!(matches!(reference("$l.accounts"), Some(Output::List(_))));
        assert!(matches!(reference("$l.count"), Some(Output::Number(3))));
        assert!(parse("$l extra").is_err());
        assert!(parse("\"$l\"").is_err());
    }

    #[test]
    fn a_partial_reference_completes_names_fields_and_positions() {
        let variables = variables();
        let found = |word: &str| -> Vec<(String, bool)> { variables.complete(word) };
        let pair = |text: &str, scalar: bool| (text.to_owned(), scalar);
        assert_eq!(found("$B"), [pair("$Bob_2", true)]);
        assert_eq!(found("$"), [pair("$Bob_2", true), pair("$l.", false)]);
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
        assert!(found("plain").is_empty());
    }

    #[test]
    fn a_mixed_case_name_binds_and_reads() {
        assert_eq!(resolve(&variables(), "$Bob_2").unwrap(), "mixed");
    }

    #[test]
    fn environment_values_are_read_by_name() {
        let env = |name: &str| (name == "FAVA_X").then(|| "ws://relay".to_owned());
        let word = |text: &str| Word {
            text: text.into(),
            quoted: false,
        };
        let variables = variables();
        assert_eq!(
            variables.resolve(&word("$env.FAVA_X"), &env).unwrap(),
            "ws://relay"
        );
        let error = variables.resolve(&word("$env.NOT_SET"), &env).unwrap_err();
        assert!(error.message().contains("NOT_SET"), "{error}");
    }
}
