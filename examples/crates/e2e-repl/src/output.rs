//! Results: what a command returns and how it renders.

use std::fmt::{self, Write as _};

use nostr::prelude::{Event, EventId, PublicKey, RelayUrl, ToBech32};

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

    /// Renders one JSON value.
    pub fn render(&self) -> String {
        let mut text = String::new();
        self.write_json(&mut text);
        text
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
        Self::Text(key.to_bech32().expect("a public key encodes as npub"))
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

/// An event as a command returns it: `{ id, author, kind, created_at, content }`.
pub(crate) fn event_output(event: &Event) -> Output {
    Output::record([
        ("id", event.id.into()),
        ("author", event.pubkey.into()),
        ("kind", event.kind.as_u16().into()),
        ("created_at", event.created_at.as_secs().into()),
        ("content", event.content.as_str().into()),
    ])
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
    use nostr::prelude::Keys;

    use super::*;

    #[test]
    fn records_keep_declared_order_and_escape_text() {
        let output = Output::record([("b", 1u64.into()), ("a", "x\"y".into())]);
        assert_eq!(output.render(), r#"{"b":1,"a":"x\"y"}"#);
    }

    #[test]
    fn a_public_key_given_as_hex_and_npub_is_one_key() {
        let key = Keys::generate().public_key();
        let npub = key.to_bech32().unwrap();
        assert_eq!(npub.parse::<PublicKey>().unwrap(), key);
        assert_eq!(key.to_hex().parse::<PublicKey>().unwrap(), key);
        assert_eq!(Output::from(key), Output::Text(npub));
    }

    #[test]
    fn an_event_id_renders_as_hex() {
        let id = EventId::from_byte_array([0; 32]);
        assert_eq!(Output::from(id), Output::Text("0".repeat(64)));
    }
}
