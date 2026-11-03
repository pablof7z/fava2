//! What configures a session: the event cache and the routers (`docs/specs/e2e-apps.md`, A98).
//!
//! Four things say it: the flags, the config file, the first statement `setup!({ .. })` and the
//! defaults. All of them become one [`Settings`] through one reading, [`Raw`], which has the
//! fields of the config file and the first statement alike, and one validator,
//! [`Raw::into_settings`].

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::RelayUrl;
use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};

use crate::engine::Bindings;
use crate::module::Failure;
use crate::run::memory_cache;
use crate::syntax::Expr;

/// The routers a session installs, each with the relays it was given. A router that is not named
/// is not installed.
#[derive(Clone, Debug, Default)]
pub struct RouterOptions {
    pub app: Option<Vec<RelayUrl>>,
    pub outbox: Option<Vec<RelayUrl>>,
    pub fallback: Option<Vec<RelayUrl>>,
}

/// Where the session keeps its events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EventCacheChoice {
    #[default]
    Memory,
    Sqlite(PathBuf),
}

/// What a session is built from.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub event_cache: EventCacheChoice,
    pub routers: RouterOptions,
}

impl Settings {
    /// The event cache the settings choose. A SQLite file that cannot be opened is an error.
    pub(crate) fn open_event_cache(&self) -> Result<Arc<dyn EventCache>, String> {
        match &self.event_cache {
            EventCacheChoice::Memory => Ok(memory_cache()),
            EventCacheChoice::Sqlite(path) => SqliteStoreBackend::open(path)
                .map(|backend| Arc::new(EventStore::new(backend)) as Arc<dyn EventCache>)
                .map_err(|error| format!("{}: {error}", path.display())),
        }
    }
}

/// Where a session's settings come from when its first statement is not `setup!`.
#[derive(Clone, Debug)]
pub(crate) enum Origin {
    /// Flags that choose the session gave these settings, and the config file is ignored.
    Flags(Settings),
    /// `-c`: this file, which has to exist.
    Config(PathBuf),
    /// No flag chose the session. The config file is read if `config` names one that exists
    /// (the default location, when no flag at all was given); else the defaults hold. A first
    /// statement `setup!` chooses instead, and then the file is not read.
    Open { config: Option<PathBuf> },
}

impl Origin {
    /// The settings of a session that starts with an ordinary statement.
    pub(crate) fn settings(&self) -> Result<Settings, String> {
        match self {
            Self::Flags(settings) => Ok(settings.clone()),
            Self::Config(path) => read_config(path),
            Self::Open { config: Some(path) } if path.exists() => read_config(path),
            Self::Open { .. } => Ok(Settings::default()),
        }
    }

    /// Why `setup!` may not choose the session, if the command line already did.
    pub(crate) fn refuses_setup(&self) -> Option<&'static str> {
        match self {
            Self::Flags(_) => Some(
                "`setup!` cannot follow --event-cache, --routers or --<router>-router-relay: the session is chosen once",
            ),
            Self::Config(_) => Some("`setup!` cannot follow `-c`: the session is chosen once"),
            Self::Open { .. } => None,
        }
    }
}

/// The fields of the config file and of `setup!`, as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Raw {
    pub(crate) event_cache: Option<RawEventCache>,
    pub(crate) routers: Option<RawRouters>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawEventCache {
    pub(crate) adapter: Option<String>,
    pub(crate) path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawRouters {
    pub(crate) app: Option<RawRouter>,
    pub(crate) outbox: Option<RawRouter>,
    pub(crate) fallback: Option<RawRouter>,
}

/// A router that is present is installed. It is written as its relays (`["wss://r"]`), or as a
/// table that holds them (`{ relays: ["wss://r"] }`, TOML's `[routers.app]`), whose `relays` may
/// be left out.
#[derive(Debug, Default)]
pub(crate) struct RawRouter {
    pub(crate) relays: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRouterTable {
    #[serde(default)]
    relays: Vec<String>,
}

impl<'de> Deserialize<'de> for RawRouter {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reading;

        impl<'de> Visitor<'de> for Reading {
            type Value = RawRouter;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a list of relays, or a table with `relays`")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<RawRouter, A::Error> {
                Vec::deserialize(de::value::SeqAccessDeserializer::new(seq))
                    .map(|relays| RawRouter { relays })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RawRouter, A::Error> {
                RawRouterTable::deserialize(de::value::MapAccessDeserializer::new(map)).map(
                    |table| RawRouter {
                        relays: table.relays,
                    },
                )
            }
        }

        deserializer.deserialize_any(Reading)
    }
}

impl Raw {
    /// The settings these fields ask for, or what is wrong with them. This is the one check:
    /// relay URLs parse, an adapter is known, and the SQLite adapter has a path.
    pub(crate) fn into_settings(self) -> Result<Settings, String> {
        let event_cache = match self.event_cache {
            None => EventCacheChoice::Memory,
            Some(RawEventCache { adapter, path }) => match (adapter.as_deref(), path) {
                (None | Some("memory"), None) => EventCacheChoice::Memory,
                (Some("memory"), Some(_)) | (None, Some(_)) => {
                    return Err(
                        "event_cache.path is for the sqlite adapter: set `adapter = \"sqlite\"`"
                            .to_owned(),
                    );
                }
                (Some("sqlite"), Some(path)) => EventCacheChoice::Sqlite(expand_home(&path)),
                (Some("sqlite"), None) => {
                    return Err("event_cache.adapter `sqlite` needs a `path`".to_owned());
                }
                (Some(other), _) => {
                    return Err(format!(
                        "event_cache.adapter `{other}` is not memory or sqlite"
                    ));
                }
            },
        };
        let routers = self.routers.unwrap_or_default();
        Ok(Settings {
            event_cache,
            routers: RouterOptions {
                app: relays("app", routers.app)?,
                outbox: relays("outbox", routers.outbox)?,
                fallback: relays("fallback", routers.fallback)?,
            },
        })
    }

    /// Reads the text of a config file.
    pub(crate) fn from_toml(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string().trim_end().to_owned())
    }

    /// Reads the value of `setup!`'s argument.
    pub(crate) fn from_json(value: serde_json::Value) -> Result<Self, String> {
        serde_json::from_value(value).map_err(|error| error.to_string())
    }
}

fn relays(router: &str, raw: Option<RawRouter>) -> Result<Option<Vec<RelayUrl>>, String> {
    raw.map(|raw| {
        raw.relays
            .iter()
            .map(|relay| {
                RelayUrl::parse(relay)
                    .map_err(|error| format!("routers.{router}: {relay}: {error}"))
            })
            .collect()
    })
    .transpose()
}

/// A leading `~` is the home directory.
fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => match std::env::var_os("HOME") {
            Some(home) => Path::new(&home).join(rest),
            None => PathBuf::from(path),
        },
        None => PathBuf::from(path),
    }
}

/// `$XDG_CONFIG_HOME/fava-repl/config.toml`, with `~/.config` for an unset `XDG_CONFIG_HOME`.
pub(crate) fn default_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(base.join("fava-repl").join("config.toml"))
}

/// Reads a config file into settings. `path` names it in errors.
pub(crate) fn read_config(path: &Path) -> Result<Settings, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Raw::from_toml(&text)
        .and_then(Raw::into_settings)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// What `setup!`'s argument says: literals and the `$names` the command line bound, since no
/// `Fava` exists yet to call anything on.
pub(crate) fn from_setup(argument: &Expr, bindings: &Bindings) -> Result<Settings, String> {
    literal(argument, bindings)
        .map_err(|failure| failure.message().to_owned())
        .and_then(Raw::from_json)
        .and_then(Raw::into_settings)
        .map_err(|error| format!("setup!: {error}"))
}

fn literal(expr: &Expr, bindings: &Bindings) -> Result<serde_json::Value, Failure> {
    match expr {
        Expr::Null => Ok(serde_json::Value::Null),
        Expr::Bool(value) => Ok((*value).into()),
        Expr::Number(number) => Ok(serde_json::Value::Number(number.clone())),
        Expr::String(template) => Ok(bindings.text_of(template)?.into()),
        Expr::Array(items) => items
            .iter()
            .map(|item| literal(item, bindings))
            .collect::<Result<Vec<_>, _>>()
            .map(serde_json::Value::Array),
        Expr::Object(members) => members
            .iter()
            .map(|(key, member)| Ok((bindings.text_of(key)?, literal(member, bindings)?)))
            .collect::<Result<serde_json::Map<_, _>, Failure>>()
            .map(serde_json::Value::Object),
        Expr::Var(name) => Ok(bindings.read(name)?.to_json(false)),
        _ => Err(Failure::repl(
            "takes literals and the `$names` that `--var` bound: no `Fava` exists yet",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toml(text: &str) -> Result<Settings, String> {
        Raw::from_toml(text).and_then(Raw::into_settings)
    }

    #[test]
    fn a_config_file_has_the_cache_and_the_routers() {
        let settings = toml(
            r#"
            [event_cache]
            adapter = "sqlite"
            path = "/tmp/events.db"
            [routers.app]
            relays = ["wss://r1.example"]
            [routers.outbox]
            relays = ["wss://purplepag.es"]
            [routers.fallback]
            "#,
        )
        .unwrap();
        assert_eq!(
            settings.event_cache,
            EventCacheChoice::Sqlite("/tmp/events.db".into())
        );
        assert_eq!(settings.routers.app.unwrap().len(), 1);
        assert_eq!(settings.routers.outbox.unwrap().len(), 1);
        assert_eq!(settings.routers.fallback, Some(Vec::new()));
    }

    #[test]
    fn an_empty_config_is_the_defaults() {
        let settings = toml("").unwrap();
        assert_eq!(settings.event_cache, EventCacheChoice::Memory);
        assert!(settings.routers.app.is_none() && settings.routers.outbox.is_none());
    }

    #[test]
    fn a_leading_tilde_is_the_home_directory() {
        let home = std::env::var_os("HOME").expect("HOME is set");
        let settings = toml("[event_cache]\nadapter = \"sqlite\"\npath = \"~/e.db\"").unwrap();
        assert_eq!(
            settings.event_cache,
            EventCacheChoice::Sqlite(Path::new(&home).join("e.db"))
        );
    }

    #[test]
    fn unknown_keys_adapters_and_bad_values_are_errors() {
        for (text, expected) in [
            ("nope = 1", "unknown field `nope`"),
            ("[routers.app]\nrelay = []", "unknown field `relay`"),
            ("[routers.other]", "unknown field `other`"),
            (
                "[event_cache]\nadapter = \"redb\"",
                "`redb` is not memory or sqlite",
            ),
            ("[event_cache]\nadapter = \"sqlite\"", "needs a `path`"),
            ("[event_cache]\npath = \"/x\"", "is for the sqlite adapter"),
            (
                "[routers.app]\nrelays = [\"not a url\"]",
                "routers.app: not a url",
            ),
        ] {
            let error = toml(text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn a_router_is_its_relays_or_a_table_that_holds_them() {
        let listed = Raw::from_json(serde_json::json!({
            "routers": { "outbox": ["wss://i.example"], "fallback": [], "app": { "relays": ["wss://a.example"] } }
        }))
        .unwrap()
        .into_settings()
        .unwrap();
        assert_eq!(listed.routers.outbox.unwrap().len(), 1);
        assert_eq!(listed.routers.fallback, Some(Vec::new()));
        assert_eq!(listed.routers.app.unwrap().len(), 1);
    }
}
