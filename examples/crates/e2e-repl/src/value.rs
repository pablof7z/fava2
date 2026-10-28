//! Values (`docs/specs/e2e-apps.md`, A68): plain data, or a value of a Rust type the bindings
//! know, rendered as one JSON value.

use std::collections::BTreeMap;
use std::sync::Arc;

use fava::{Fava, Scope, Scoped, Setting};
use fava_accounts::{Account, AccountsSnapshot, FavaAccounts, SignerAvailability};
use fava_event_builder::EventBuilder;
use fava_nip19::{Nip19, encode};
use fava_primitives::{Event, PublicKey};
use fava_signer_local::LocalSigner;
use serde_json::{Map, Number, json};

/// A variable's value.
#[derive(Clone)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    Number(Number),
    Text(String),
    List(Vec<Value>),
    Object(BTreeMap<String, Value>),
    /// A value of a Rust type with bindings.
    Native(Native),
}

/// The Rust types the bindings carry. A type that is `Clone` is cloned where Rust clones it;
/// one that is not is moved (A69).
#[derive(Clone)]
pub(crate) enum Native {
    Fava(Fava),
    Scoped(Scoped),
    Scope(Scope),
    Accounts(FavaAccounts),
    Snapshot(Arc<AccountsSnapshot>),
    Account(Account),
    PublicKey(PublicKey),
    Signer(LocalSigner),
    Builder(EventBuilder),
    Event(Event),
    /// A type that is not `Clone`, to exercise moves.
    #[cfg(test)]
    Once(u8),
}

impl Native {
    /// The Rust type's name, as help and errors name it.
    pub(crate) const fn type_name(&self) -> &'static str {
        match self {
            Self::Fava(_) => "Fava",
            Self::Scoped(_) => "Scoped",
            Self::Scope(_) => "Scope",
            Self::Accounts(_) => "FavaAccounts",
            Self::Snapshot(_) => "AccountsSnapshot",
            Self::Account(_) => "Account",
            Self::PublicKey(_) => "PublicKey",
            Self::Signer(_) => "LocalSigner",
            Self::Builder(_) => "EventBuilder",
            Self::Event(_) => "Event",
            #[cfg(test)]
            Self::Once(_) => "Once",
        }
    }

    /// Whether Rust would copy this value where a call takes it by value.
    pub(crate) const fn is_clone(&self) -> bool {
        match self {
            #[cfg(test)]
            Self::Once(_) => false,
            _ => true,
        }
    }

    /// `.name` (A68): the Rust value of a public field where the type has one and the REPL
    /// binds the field's type (`Event::pubkey` is a `PublicKey`, so `$e.pubkey.to_hex()` calls
    /// a method on it); else the field of the rendering. The other public fields of `Event`
    /// (`id`, `created_at`, `kind`, `tags`, `content`, `sig`) are of types with no binding, so
    /// they read as they print.
    fn field(&self, name: &str) -> Result<Value, String> {
        if let (Self::Event(event), "pubkey") = (self, name) {
            return Ok(Value::Native(Self::PublicKey(event.pubkey)));
        }
        Value::from_json(self.render(true))
            .field(name)
            .map_err(|_| format!("{} has no field `{name}`", self.type_name()))
    }

    /// The value as one JSON value. A `PublicKey` is `{ npub, pubkey }` when it is a line's whole
    /// value (`whole`) and hex inside another value.
    fn render(&self, whole: bool) -> serde_json::Value {
        match self {
            Self::Fava(_) => json!("Fava"),
            Self::Accounts(_) => json!("FavaAccounts"),
            Self::Scoped(scoped) => json!({ "account": scoped.account().map(|key| key.to_hex()) }),
            Self::Scope(scope) => render_scope(scope),
            Self::Snapshot(snapshot) => json!({
                "current": snapshot.current().map(|key| key.to_hex()),
                "accounts": snapshot.accounts().iter().map(render_account).collect::<Vec<_>>(),
            }),
            Self::Account(account) => render_account(account),
            Self::PublicKey(key) if whole => account_record(*key),
            Self::PublicKey(key) => json!(key.to_hex()),
            Self::Signer(signer) => {
                use fava_accounts::Signer;
                let public_key = signer.public_key();
                let private_key = signer.private_key_bytes();
                json!({
                    "private_key": hex(&private_key),
                    "public_key": public_key.to_hex(),
                    "nsec": encode(&Nip19::Nsec(private_key)).expect("a 32-byte private key encodes"),
                    "npub": npub(public_key),
                })
            }
            Self::Builder(builder) => serde_json::to_value(builder).expect("a draft serializes"),
            Self::Event(event) => serde_json::to_value(event).expect("an event serializes"),
            #[cfg(test)]
            Self::Once(number) => json!(number),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn npub(key: PublicKey) -> String {
    encode(&Nip19::Npub(key)).expect("a 32-byte public key encodes")
}

/// `{ npub, pubkey }`, the whole-line form of a public key.
fn account_record(key: PublicKey) -> serde_json::Value {
    json!({ "npub": npub(key), "pubkey": key.to_hex() })
}

fn render_account(account: &Account) -> serde_json::Value {
    json!({
        "public_key": account.public_key().to_hex(),
        "can_sign": account.can_sign(),
        "signer_availability": account.signer_availability().map(|availability| match availability {
            SignerAvailability::Available => "Available",
            SignerAvailability::Unavailable => "Unavailable",
        }),
    })
}

/// A scope prints from its getters (A74): `Setting`s as `"Inherit"`, `{ "Set": .. }` or
/// `"Clear"`, `Option`s as `null` where inherited.
fn render_scope(scope: &Scope) -> serde_json::Value {
    fn setting<T>(
        setting: Setting<T>,
        render: impl Fn(T) -> serde_json::Value,
    ) -> serde_json::Value {
        match setting {
            Setting::Inherit => json!("Inherit"),
            Setting::Set(value) => json!({ "Set": render(value) }),
            Setting::Clear => json!("Clear"),
        }
    }
    let relays = |relays: &std::collections::BTreeSet<fava_primitives::RelayUrl>| {
        relays
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .into()
    };
    json!({
        "account": setting(scope.account(), |key| json!(key.to_hex())),
        "use_relays": scope.use_relays(),
        "on_relays": scope.on_relays().map(relays),
        "exclusive_relays": setting(scope.exclusive_relays(), relays),
    })
}

impl std::fmt::Debug for Value {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.to_json(true))
    }
}

impl Value {
    pub(crate) fn from_json(value: serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(value),
            serde_json::Value::Number(number) => Self::Number(number),
            serde_json::Value::String(text) => Self::Text(text),
            serde_json::Value::Array(items) => {
                Self::List(items.into_iter().map(Self::from_json).collect())
            }
            serde_json::Value::Object(members) => Self::Object(
                members
                    .into_iter()
                    .map(|(key, value)| (key, Self::from_json(value)))
                    .collect(),
            ),
        }
    }

    /// The value as it prints on a line (A14), or inside another value when `whole` is false.
    pub(crate) fn to_json(&self, whole: bool) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => (*value).into(),
            Self::Number(number) => serde_json::Value::Number(number.clone()),
            Self::Text(text) => text.as_str().into(),
            Self::List(items) => items.iter().map(|item| item.to_json(false)).collect(),
            Self::Object(members) => serde_json::Value::Object(
                members
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_json(false)))
                    .collect::<Map<_, _>>(),
            ),
            Self::Native(native) => native.render(whole),
        }
    }

    /// The value as `/expect` compares it: a public key is its hex whatever form it prints in,
    /// so `$event.pubkey == $alice.pubkey` holds.
    pub(crate) fn compared(&self) -> serde_json::Value {
        match self {
            Self::Native(Native::PublicKey(key)) => json!(key.to_hex()),
            other => other.to_json(true),
        }
    }

    /// The text an interpolation inserts: text as it is, a public key as hex, anything else as
    /// one line of JSON.
    pub(crate) fn interpolated(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Native(Native::PublicKey(key)) => key.to_hex(),
            other => other.to_json(true).to_string(),
        }
    }

    /// The Rust type's name, or the JSON kind of plain data.
    pub(crate) const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "a boolean",
            Self::Number(_) => "a number",
            Self::Text(_) => "text",
            Self::List(_) => "a list",
            Self::Object(_) => "an object",
            Self::Native(native) => native.type_name(),
        }
    }

    /// `.name`, `.N` and `.count` (A68, A50).
    pub(crate) fn field(&self, name: &str) -> Result<Self, String> {
        match self {
            Self::Object(members) => members
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{} has no field `{name}`", self.type_name())),
            Self::List(items) if name == "count" => Ok(Self::Number(items.len().into())),
            Self::List(items) => {
                let position: usize = name.parse().map_err(|_| {
                    format!("a list has no field `{name}`; `{name}` is not a position")
                })?;
                items.get(position).cloned().ok_or_else(|| {
                    format!(
                        "`{position}` is past the end: the list has {} items",
                        items.len()
                    )
                })
            }
            Self::Native(native) => native.field(name),
            other => Err(format!("{} has no field `{name}`", other.type_name())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_key_is_a_record_alone_and_hex_inside() {
        let key = {
            use fava_accounts::Signer;
            LocalSigner::generate().public_key()
        };
        let alone = Value::Native(Native::PublicKey(key));
        assert_eq!(alone.to_json(true)["pubkey"], key.to_hex());
        assert!(
            alone.to_json(true)["npub"]
                .as_str()
                .unwrap()
                .starts_with("npub1")
        );
        let inside = Value::List(vec![alone.clone()]);
        assert_eq!(inside.to_json(true), json!([key.to_hex()]));
        assert_eq!(alone.field("pubkey").unwrap().interpolated(), key.to_hex());
    }

    #[test]
    fn fields_index_and_count() {
        let list = Value::from_json(json!({ "a": [1, [2, 3]] }));
        let a = list.field("a").unwrap();
        assert_eq!(a.field("count").unwrap().to_json(true), json!(2));
        assert_eq!(
            a.field("1").unwrap().field("0").unwrap().to_json(true),
            json!(2)
        );
        assert!(a.field("2").unwrap_err().contains("past the end"));
        assert!(list.field("b").is_err());
        assert!(Value::Text("x".into()).field("y").is_err());
    }

    #[test]
    fn an_unsigned_event_prints_a_null_signature() {
        let event = EventBuilder::new()
            .kind(1)
            .finalize(PublicKey::from_byte_array([1; 32]));
        let value = Value::Native(Native::Event(event.unwrap()));
        assert_eq!(value.to_json(true)["sig"], serde_json::Value::Null);
    }
}
