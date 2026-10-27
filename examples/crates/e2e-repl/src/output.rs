//! Results: what a command returns and how it renders.

use std::fmt::{self, Write as _};

use fava_nip19::{Nip19, decode};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, Tags};

/// A public key as 64-character hex, or its npub encoding.
pub fn parse_public_key(text: &str) -> Result<PublicKey, CommandError> {
    if text
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("npub1"))
    {
        match decode(text).map_err(|error| CommandError::from_error(&error))? {
            Nip19::Npub(key) => Ok(key),
            _ => Err(CommandError::new("expected an npub encoding")),
        }
    } else {
        PublicKey::from_hex(text).map_err(|error| CommandError::from_error(&error))
    }
}

/// A private key as 64-character hex, or its nsec encoding.
pub fn parse_private_key(text: &str) -> Result<[u8; 32], CommandError> {
    if text
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("nsec1"))
    {
        match decode(text).map_err(|error| CommandError::from_error(&error))? {
            Nip19::Nsec(private_key) => Ok(private_key),
            _ => Err(CommandError::new("expected an nsec encoding")),
        }
    } else {
        if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CommandError::new(
                "expected an nsec or 64-character hexadecimal private key",
            ));
        }
        let mut private_key = [0; 32];
        for (index, byte) in private_key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
                .expect("the input contains exactly 64 ASCII hex digits");
        }
        Ok(private_key)
    }
}

/// A command's whole result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// JSON `null`.
    Null,
    /// JSON `true` or `false`.
    Bool(bool),
    /// A non-negative whole number.
    Number(u64),
    /// Text.
    Text(String),
    /// Items in order.
    List(Vec<Output>),
    /// Named fields in declared order.
    Record(Vec<(String, Output)>),
}

impl Output {
    /// A record of named fields, in the order given.
    pub fn record<const N: usize>(fields: [(&str, Output); N]) -> Self {
        Self::Record(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// The JSON value this output renders as. Record fields come out in the order `serde_json`
    /// keeps them: alphabetical.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => (*value).into(),
            Self::Number(value) => (*value).into(),
            Self::Text(text) => text.as_str().into(),
            Self::List(items) => items.iter().map(Self::to_json).collect(),
            Self::Record(fields) => fields
                .iter()
                .map(|(name, value)| (name.clone(), value.to_json()))
                .collect(),
        }
    }

    /// An output from a JSON value. An output holds whole non-negative numbers only, so any other
    /// number fails.
    pub fn from_json(value: serde_json::Value) -> Result<Self, CommandError> {
        Ok(match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(value),
            serde_json::Value::Number(number) => {
                Self::Number(number.as_u64().ok_or_else(|| {
                    CommandError::new(format!("{number} is not a whole non-negative number"))
                })?)
            }
            serde_json::Value::String(text) => Self::Text(text),
            serde_json::Value::Array(items) => Self::List(
                items
                    .into_iter()
                    .map(Self::from_json)
                    .collect::<Result<_, _>>()?,
            ),
            serde_json::Value::Object(fields) => Self::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| Ok((name, Self::from_json(value)?)))
                    .collect::<Result<_, CommandError>>()?,
            ),
        })
    }

    /// Renders one JSON value.
    pub fn render(&self) -> String {
        let mut text = String::new();
        self.write_json(&mut text);
        text
    }

    /// Renders indented, coloured JSON for a terminal.
    pub(crate) fn render_styled(&self) -> String {
        let mut text = String::new();
        self.write_styled(&mut text, 0);
        text
    }

    fn write_styled(&self, out: &mut String, depth: usize) {
        const RESET: &str = "\x1b[0m";
        let paint = |out: &mut String, code: &str, text: &str| {
            let _ = write!(out, "\x1b[{code}m{text}{RESET}");
        };
        let indent = |out: &mut String, depth: usize| out.push_str(&"  ".repeat(depth));
        match self {
            Self::Null => paint(out, "2", "null"),
            Self::Bool(value) => paint(out, "35", if *value { "true" } else { "false" }),
            Self::Number(value) => paint(out, "33", &value.to_string()),
            Self::Text(text) => {
                let mut quoted = String::new();
                write_string(&mut quoted, text);
                paint(out, "32", &quoted);
            }
            Self::List(items) if items.is_empty() => out.push_str("[]"),
            Self::List(items) => {
                out.push_str("[\n");
                for (index, item) in items.iter().enumerate() {
                    indent(out, depth + 1);
                    item.write_styled(out, depth + 1);
                    out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
                }
                indent(out, depth);
                out.push(']');
            }
            Self::Record(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Record(fields) => {
                out.push_str("{\n");
                for (index, (name, value)) in fields.iter().enumerate() {
                    indent(out, depth + 1);
                    let mut quoted = String::new();
                    write_string(&mut quoted, name);
                    paint(out, "36", &quoted);
                    out.push_str(": ");
                    value.write_styled(out, depth + 1);
                    out.push_str(if index + 1 < fields.len() {
                        ",\n"
                    } else {
                        "\n"
                    });
                }
                indent(out, depth);
                out.push('}');
            }
        }
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Number(value) => {
                let _ = write!(out, "{value}");
            }
            Self::Text(text) => write_string(out, text),
            Self::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Self::Record(fields) => {
                out.push('{');
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(out, name);
                    out.push(':');
                    value.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push_str(&serde_json::to_string(text).expect("a string is valid JSON"));
}

impl From<bool> for Output {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<u64> for Output {
    fn from(value: u64) -> Self {
        Self::Number(value)
    }
}

impl From<u16> for Output {
    fn from(value: u16) -> Self {
        Self::Number(value.into())
    }
}

impl From<&str> for Output {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Output {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<PublicKey> for Output {
    fn from(key: PublicKey) -> Self {
        Self::Text(key.to_hex())
    }
}

impl From<EventId> for Output {
    fn from(id: EventId) -> Self {
        Self::Text(id.to_hex())
    }
}

impl From<&RelayUrl> for Output {
    fn from(url: &RelayUrl) -> Self {
        Self::Text(url.to_string())
    }
}

impl<T: Into<Output>> From<Option<T>> for Output {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

impl<T: Into<Output>> From<Vec<T>> for Output {
    fn from(items: Vec<T>) -> Self {
        Self::List(items.into_iter().map(Into::into).collect())
    }
}

/// An event as a command returns it: `{ id, author, kind, created_at, content, tags }`.
pub fn event_output(event: &Event) -> Output {
    Output::record([
        ("id", event.id.into()),
        ("author", event.pubkey.into()),
        ("kind", event.kind.as_u16().into()),
        ("created_at", event.created_at.as_secs().into()),
        ("content", event.content.as_str().into()),
        ("tags", tags_output(&event.tags)),
    ])
}

/// Tags as a list of rows, each a list of text: the tag's name, then its values.
pub fn tags_output(tags: &Tags) -> Output {
    Output::List(
        tags.iter()
            .map(|tag| {
                Output::List(
                    tag.as_slice()
                        .iter()
                        .map(|word| word.as_str().into())
                        .collect(),
                )
            })
            .collect(),
    )
}

/// A command failure: the message names the fava2 error it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError(String);

impl CommandError {
    /// A failure with its own message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// A failure named by a fava2 error's `Debug` form, such as `UnknownAccount(..)`.
    pub fn from_error(error: &impl fmt::Debug) -> Self {
        Self(format!("{error:?}"))
    }

    /// The message.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CommandError {}

#[cfg(test)]
mod tests {
    use fava_nip19::encode;
    use fava_test_support::TestAccount;

    use super::*;

    #[test]
    fn records_keep_declared_order_and_escape_text() {
        let output = Output::record([("b", 1u64.into()), ("a", "x\"y".into())]);
        assert_eq!(output.render(), r#"{"b":1,"a":"x\"y"}"#);
    }

    #[test]
    fn styled_output_is_indented_and_coloured() {
        let output = Output::record([
            ("a", 1u64.into()),
            ("b", Output::List(vec!["x".into()])),
            ("c", Output::Null),
        ]);
        let styled = output.render_styled();
        assert!(styled.contains("\x1b[36m\"a\"\x1b[0m: \x1b[33m1\x1b[0m,\n"));
        assert!(styled.contains("\x1b[36m\"b\"\x1b[0m: [\n"));
        assert!(styled.contains("\x1b[32m\"x\"\x1b[0m"));
        assert!(styled.starts_with("{\n  "));
        assert!(styled.ends_with("\n}"));
        // Without the colour codes it is the same JSON, laid out.
        let plain: String = {
            let mut skip = false;
            styled
                .chars()
                .filter(|c| {
                    if *c == '\x1b' {
                        skip = true;
                    }
                    let keep = !skip;
                    if skip && *c == 'm' {
                        skip = false;
                    }
                    keep
                })
                .collect()
        };
        let compact: String = plain.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(compact, output.render());
    }

    #[test]
    fn a_public_key_given_as_hex_and_npub_is_one_key() {
        let key = TestAccount::new("key").public_key();
        let npub = encode(&Nip19::Npub(key)).unwrap();
        assert_eq!(parse_public_key(&npub).unwrap(), key);
        assert_eq!(parse_public_key(&key.to_hex()).unwrap(), key);
        assert_eq!(Output::from(key), Output::Text(key.to_hex()));
    }

    #[test]
    fn a_private_key_given_as_hex_and_nsec_is_one_key() {
        let private_key = [0xab; 32];
        let nsec = encode(&Nip19::Nsec(private_key)).unwrap();
        assert_eq!(parse_private_key(&nsec).unwrap(), private_key);
        assert_eq!(
            parse_private_key(&nsec.to_uppercase()).unwrap(),
            private_key
        );
        assert_eq!(parse_private_key(&"ab".repeat(32)).unwrap(), private_key);
        assert_eq!(parse_private_key(&"AB".repeat(32)).unwrap(), private_key);
    }

    #[test]
    fn private_key_input_requires_nsec_or_exactly_64_hex_digits() {
        for input in [
            "ab".repeat(31),
            "ab".repeat(33),
            "+1".repeat(32),
            "é".repeat(32),
        ] {
            assert!(parse_private_key(&input).is_err());
        }
        let npub = encode(&Nip19::Npub(
            TestAccount::new("wrong-key-type").public_key(),
        ))
        .unwrap();
        assert!(parse_private_key(&npub).is_err());
    }

    #[test]
    fn json_round_trips_through_an_output() {
        let value = serde_json::json!({ "a": [1, "x", null, true], "b": { "c": 0 } });
        let output = Output::from_json(value.clone()).unwrap();
        assert_eq!(output.to_json(), value);
        assert_eq!(output.render(), r#"{"a":[1,"x",null,true],"b":{"c":0}}"#);
        assert!(Output::from_json(serde_json::json!(-1)).is_err());
        assert!(Output::from_json(serde_json::json!([1.5])).is_err());
    }

    #[test]
    fn an_event_id_renders_as_hex() {
        let id = EventId::from_byte_array([0; 32]);
        assert_eq!(Output::from(id), Output::Text("0".repeat(64)));
    }
}
