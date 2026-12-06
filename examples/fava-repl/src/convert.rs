//! Arguments convert to the parameter's Rust type (`docs/specs/e2e-apps.md`, A70). No other
//! conversion exists; a failed one names the parameter and its type and is the REPL's error.

use std::collections::BTreeSet;

use fava::{Filter, LiveQuery};
use fava_event_builder::{Content, EventBuilder};
use fava_live::Live;
use fava_nip19::{Nip19, decode};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, SingleLetterTag, Tag, Timestamp};

use crate::module::{Call, Failure};
use crate::value::{Native, Value};

type Converted<T> = Result<T, String>;

fn expected<T>(what: &str, got: &Value) -> Converted<T> {
    Err(format!("expected {what}, got {}", describe(got)))
}

fn describe(value: &Value) -> String {
    match value {
        Value::Native(native) => native.type_name().to_owned(),
        other => format!("{} {}", other.type_name(), other.to_json()),
    }
}

fn prefixed(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

pub(crate) fn public_key(value: &Value) -> Converted<PublicKey> {
    match value {
        Value::Native(Native::PublicKey(key)) => Ok(*key),
        Value::Text(text) if prefixed(text, "npub1") || prefixed(text, "nprofile1") => {
            match decode(text).map_err(|error| error.to_string())? {
                Nip19::Npub(key) => Ok(key),
                Nip19::Nprofile { public_key, .. } => Ok(public_key),
                _ => Err("expected an npub or nprofile".to_owned()),
            }
        }
        Value::Text(text) => PublicKey::from_hex(text).map_err(|error| error.to_string()),
        other => expected("a public key (hex, npub or nprofile)", other),
    }
}

pub(crate) fn event_id(value: &Value) -> Converted<EventId> {
    match value {
        Value::Text(text) if prefixed(text, "note1") || prefixed(text, "nevent1") => {
            match decode(text).map_err(|error| error.to_string())? {
                Nip19::Note(id) | Nip19::Nevent { id, .. } => Ok(id),
                _ => Err("expected a note or nevent".to_owned()),
            }
        }
        Value::Text(text) => EventId::from_hex(text).map_err(|error| error.to_string()),
        other => expected("an event id (hex, note or nevent)", other),
    }
}

pub(crate) fn nip19(value: &Value) -> Converted<&Nip19> {
    match value {
        Value::Native(Native::Nip19(value)) => Ok(value),
        other => expected("Nip19", other),
    }
}

pub(crate) fn signature(value: &Value) -> Converted<fava_primitives::Signature> {
    match value {
        Value::Text(text) => {
            fava_primitives::Signature::from_hex(text).map_err(|error| error.to_string())
        }
        other => expected("a signature (128 hexadecimal digits)", other),
    }
}

pub(crate) fn unsigned(value: &Value) -> Converted<u64> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .ok_or_else(|| format!("expected a whole non-negative number, got {number}")),
        other => expected("a number", other),
    }
}

pub(crate) fn unsigned_32(value: &Value) -> Converted<u32> {
    let number = unsigned(value)?;
    u32::try_from(number).map_err(|_| format!("{number} does not fit a u32"))
}

pub(crate) fn kind(value: &Value) -> Converted<u16> {
    let number = unsigned(value)?;
    u16::try_from(number).map_err(|_| format!("{number} does not fit a kind"))
}

pub(crate) fn timestamp(value: &Value) -> Converted<Timestamp> {
    unsigned(value).map(Timestamp::from_secs)
}

pub(crate) fn text(value: &Value) -> Converted<String> {
    match value {
        Value::Text(text) => Ok(text.clone()),
        other => expected("text", other),
    }
}

pub(crate) fn boolean(value: &Value) -> Converted<bool> {
    match value {
        Value::Bool(value) => Ok(*value),
        other => expected("true or false", other),
    }
}

pub(crate) fn relay_url(value: &Value) -> Converted<RelayUrl> {
    RelayUrl::parse(&text(value)?).map_err(|error| error.to_string())
}

/// A list, converted item by item. An item may borrow from the list.
pub(crate) fn list<'a, T>(
    value: &'a Value,
    item: impl Fn(&'a Value) -> Converted<T>,
) -> Converted<Vec<T>> {
    match value {
        Value::List(items) => items.iter().map(item).collect(),
        other => expected("a list", other),
    }
}

pub(crate) fn tag(value: &Value) -> Converted<Tag> {
    Tag::parse(list(value, text)?).map_err(|error| error.to_string())
}

pub(crate) fn content(value: &Value) -> Converted<Content> {
    text(value).map(Content::from)
}

/// Any value, as the JSON it prints inside another value.
pub(crate) fn json(value: &Value) -> serde_json::Value {
    value.to_json()
}

pub(crate) fn event(value: &Value) -> Converted<&Event> {
    match value {
        Value::Native(Native::Event(event)) => Ok(event),
        other => expected("Event", other),
    }
}

pub(crate) fn fava(value: &Value) -> Converted<&fava::Fava> {
    match value {
        Value::Native(Native::Fava(fava)) => Ok(fava),
        other => expected("Fava", other),
    }
}

/// An `EventBuilder` or a protocol draft (a type implementing `EventBuilderExt` and converting
/// into `EventBuilder`), excluding finalized `Event`s.
pub(crate) fn builder(value: &Value) -> Converted<EventBuilder> {
    match value {
        Value::Native(Native::Builder(builder)) => Ok((**builder).clone()),
        Value::Native(Native::App(object)) => object
            .builder()
            .map_or_else(|| expected("EventBuilder or protocol draft", value), Ok),
        other => expected("EventBuilder or protocol draft", other),
    }
}

/// An `EventBuilder`, a value whose type converts into one (a `FollowList`), or an `Event`, which
/// converts as `&Event` does: a fresh draft with its author, time, id and signature unset.
pub(crate) fn draft(value: &Value) -> Converted<EventBuilder> {
    match value {
        Value::Native(Native::Event(event)) => Ok(EventBuilder::from(&**event)),
        other => builder(other).or_else(|_| expected("EventBuilder or Event", other)),
    }
}

/// What `Fava::publish` takes: an `Event`, published as it is, or anything [`builder`] converts,
/// finalized when it is published.
pub(crate) fn publishable(value: &Value) -> Converted<fava::Publishable> {
    match value {
        Value::Native(Native::Event(event)) => Ok(fava::Publishable::from((**event).clone())),
        other => builder(other)
            .map(fava::Publishable::from)
            .or_else(|_| expected("an EventBuilder, an Event or a protocol draft", other)),
    }
}

/// A signer where an `Arc<dyn Signer>` is expected: a `LocalSigner`.
pub(crate) fn signer(value: &Value) -> Converted<std::sync::Arc<dyn fava::Signer>> {
    match value {
        Value::Native(Native::Signer(signer)) => Ok(std::sync::Arc::new(signer.clone())),
        other => expected("a signer (LocalSigner)", other),
    }
}

/// A session: a signer (it signs), or a public key (read-only).
pub(crate) fn session(value: &Value) -> Converted<fava::Session> {
    match value {
        Value::Native(Native::Signer(_)) => signer(value).map(fava::Session::from),
        other => public_key(other)
            .map(fava::Session::from)
            .or_else(|_| expected("a signer (LocalSigner) or a public key", other)),
    }
}

/// `null` is `None`; anything else is converted.
pub(crate) fn optional<'a, T>(
    value: &'a Value,
    convert: impl FnOnce(&'a Value) -> Converted<T>,
) -> Converted<Option<T>> {
    match value {
        Value::Null => Ok(None),
        other => convert(other).map(Some),
    }
}

pub(crate) fn publication_id(value: &Value) -> Converted<fava_publications::PublicationId> {
    match value {
        Value::Native(Native::PublicationId(id)) => Ok(*id),
        other => expected("PublicationId", other),
    }
}

/// Seconds, whole or fractional (`0.005` is 5 ms), as a `Duration`.
pub(crate) fn seconds(value: &Value) -> Converted<std::time::Duration> {
    match value {
        Value::Number(number) => match number.as_u64() {
            Some(whole) => Ok(std::time::Duration::from_secs(whole)),
            None => number
                .as_f64()
                .and_then(|seconds| std::time::Duration::try_from_secs_f64(seconds).ok())
                .ok_or_else(|| format!("expected a non-negative number of seconds, got {number}")),
        },
        other => expected("a number of seconds", other),
    }
}

/// A private key from hex or nsec. An `ncryptsec1…` is the caller's to decrypt.
pub(crate) fn private_key(text: &str) -> Converted<[u8; 32]> {
    if prefixed(text, "nsec1") {
        return match decode(text).map_err(|error| error.to_string())? {
            Nip19::Nsec(private_key) => Ok(private_key),
            _ => Err("expected an nsec".to_owned()),
        };
    }
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("expected an nsec, an ncryptsec or 64 hexadecimal digits".to_owned());
    }
    let mut private_key = [0; 32];
    for (index, byte) in private_key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .expect("the input contains exactly 64 ASCII hex digits");
    }
    Ok(private_key)
}

/// A filter literal (`{ kinds: 1, authors: $alice, "#t": ["nostr"] }`) as the live `Filter` it
/// describes, field by field through `Filter`'s own setters: `ids`, `authors`, `kinds`, `since`,
/// `until`, `limit` and `#<letter>`. A field that takes `Values` takes a value, a list or a
/// `Live` as every `Filter` setter does; a failure names the field.
pub(crate) fn filter(value: &Value) -> Converted<Filter> {
    Ok(filter_configuration(value)?.apply(Filter::new()))
}

type FilterSetter = std::sync::Arc<dyn Fn(Filter) -> Filter + Send + Sync>;

/// Converted field setters: apply a record to a library-provided fresh filter without
/// replacing its fields that the record does not name. Live and nested values stay live.
#[derive(Clone)]
pub(crate) struct FilterConfiguration(Vec<FilterSetter>);

impl FilterConfiguration {
    pub(crate) fn apply(&self, filter: Filter) -> Filter {
        self.0.iter().fold(filter, |filter, set| set(filter))
    }
}

pub(crate) fn filter_configuration(value: &Value) -> Converted<FilterConfiguration> {
    let Value::Object(members) = value else {
        return expected("a filter object or a Filter", value);
    };
    members
        .iter()
        .map(|(key, value)| {
            filter_setter(key, value).map_err(|message| format!("filter field `{key}`: {message}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(FilterConfiguration)
}

fn filter_setter(key: &str, value: &Value) -> Converted<FilterSetter> {
    macro_rules! field {
        ($setter:ident, $read:expr) => {{
            let converted = values(value, $read)?;
            std::sync::Arc::new(move |filter: Filter| {
                converted.clone().apply(|parts| filter.$setter(parts))
            }) as FilterSetter
        }};
    }
    Ok(match key {
        "ids" => field!(ids, event_id),
        "authors" => field!(authors, public_key),
        "kinds" => field!(kinds, kind),
        "since" => {
            let time = timestamp(value)?;
            std::sync::Arc::new(move |filter| filter.since(time))
        }
        "until" => {
            let time = timestamp(value)?;
            std::sync::Arc::new(move |filter| filter.until(time))
        }
        "limit" => {
            let limit =
                usize::try_from(unsigned(value)?).map_err(|_| "limit is too large".to_owned())?;
            std::sync::Arc::new(move |filter| filter.limit(limit))
        }
        other => {
            let mut chars = other.strip_prefix('#').unwrap_or("").chars();
            let (Some(letter), None) = (chars.next(), chars.next()) else {
                return Err(
                    "not a filter field (ids, authors, kinds, since, until, limit, #<letter>)"
                        .to_owned(),
                );
            };
            let letter = SingleLetterTag::from_char(letter).map_err(|error| error.to_string())?;
            if letter == SingleLetterTag::LOWERCASE_E {
                field!(events, event_id)
            } else if letter == SingleLetterTag::LOWERCASE_P {
                field!(pubkeys, public_key)
            } else {
                let converted = values(value, text)?;
                std::sync::Arc::new(move |filter| {
                    converted
                        .clone()
                        .apply(|parts| filter.custom_tags(letter, parts))
                })
            }
        }
    })
}

/// The parts of a list a `Filter` field takes (`impl Values<T>`), before the setter runs: the
/// fixed values together, the live sets, and the queries the subscription that reads the filter
/// starts. The field's set is their union, in whatever order the list wrote them.
#[derive(Clone)]
pub(crate) struct Field<T> {
    fixed: BTreeSet<T>,
    lives: Vec<Live<BTreeSet<T>>>,
    queries: Vec<LiveQuery<T>>,
}

impl<T: Ord + Clone + Send + Sync + 'static> Field<T> {
    /// The setter's result, from the setter called with the parts as one `Values` list.
    pub(crate) fn apply<R>(
        self,
        setter: impl FnOnce((Live<BTreeSet<T>>, Vec<Live<BTreeSet<T>>>, Vec<LiveQuery<T>>)) -> R,
    ) -> R {
        setter((Live::fixed(self.fixed), self.lives, self.queries))
    }

    fn part(&mut self, value: &Value, item: &impl Fn(&Value) -> Converted<T>) -> Converted<()> {
        match value {
            Value::Native(Native::Live(view)) => {
                let live = view
                    .live::<BTreeSet<T>>()
                    .or_else(|| {
                        view.live::<Option<T>>()
                            .map(|live| live.map(|key| key.iter().cloned().collect()))
                    })
                    .ok_or_else(|| {
                        "expected a Live of keys, kinds or ids of the field's type".to_owned()
                    })?;
                self.lives.push(live);
            }
            Value::Native(Native::LiveQuery(query)) => {
                self.queries.push(query.get::<T>().ok_or_else(|| {
                    "expected a query of keys, kinds or ids of the field's type".to_owned()
                })?);
            }
            Value::List(items) => {
                for value in items {
                    self.part(value, item)?;
                }
            }
            other => {
                self.fixed.insert(item(other)?);
            }
        }
        Ok(())
    }
}

/// What a `Filter` field takes (`impl Values<T>`): a list of parts, each a value, a `Live` of them
/// (a `Live<Option<T>>` such as `$fava.current_pubkey()`, or a `Live` set), or a `LiveQuery` such
/// as `$fava.follows(..)`, mixed as the list writes them; a single part is a list of one.
pub(crate) fn values<T>(value: &Value, item: impl Fn(&Value) -> Converted<T>) -> Converted<Field<T>>
where
    T: Ord + Clone + Send + Sync + 'static,
{
    let mut field = Field {
        fixed: BTreeSet::new(),
        lives: Vec::new(),
        queries: Vec::new(),
    };
    field.part(value, &item)?;
    Ok(field)
}

/// A Rust function by name, as `flat_map` takes it.
pub(crate) fn mapping(value: &Value) -> Converted<crate::query::Mapping> {
    match value {
        Value::Native(Native::Mapping(mapping)) => Ok(mapping.clone()),
        other => expected(
            "a function named, not called (`public_keys`, `event_ids`, `identifier`, `hashtags`, `ids`, `authors`, `followed_keys`)",
            other,
        ),
    }
}

/// A `By` variant, as `sorted` takes it.
pub(crate) fn order(value: &Value) -> Converted<fava::By> {
    match value {
        Value::Native(Native::Order(by)) => Ok(*by),
        other => expected("`By::Count`, `By::Newest` or `By::Oldest`", other),
    }
}

/// A value of the app type `T`, which the REPL's own modules define; `name` is the Rust type.
pub(crate) fn app_object<'a, T: 'static>(value: &'a Value, name: &str) -> Converted<&'a T> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<T>()
            .map_or_else(|| expected(name, value), Ok),
        other => expected(name, other),
    }
}

/// What `subscribe` and `query` take (`impl Into<Vec<Filter>>`): a `Filter`, a filter literal
/// (which becomes one), or a list of either.
pub(crate) fn filter_list(value: &Value) -> Converted<Vec<Filter>> {
    match value {
        Value::List(items) => items.iter().map(filter_item).collect(),
        other => filter_item(other).map(|filter| vec![filter]),
    }
}

fn filter_item(value: &Value) -> Converted<Filter> {
    match value {
        Value::Native(Native::Filter(filter)) => Ok(filter.clone()),
        other => filter(other),
    }
}

impl Call {
    fn bad(&self, index: usize, message: &str) -> Failure {
        let param = self.params.get(index).map_or_else(
            || format!("#{index}"),
            |param| format!("{}: {}", param.name, param.ty),
        );
        Failure::repl(format!("argument `{param}`: {message}"))
    }

    pub(crate) fn arg(&self, index: usize) -> &Value {
        &self.args[index]
    }

    /// Converts argument `index` with `convert`; a failure names the parameter.
    pub(crate) fn convert<'a, T>(
        &'a self,
        index: usize,
        convert: impl FnOnce(&'a Value) -> Converted<T>,
    ) -> Result<T, Failure> {
        convert(self.arg(index)).map_err(|message| self.bad(index, &message))
    }

    /// Argument `index` as a `PublicKey`.
    pub fn public_key(&self, index: usize) -> Result<PublicKey, Failure> {
        self.convert(index, public_key)
    }

    /// Argument `index` as an `Event`.
    pub fn event(&self, index: usize) -> Result<&Event, Failure> {
        self.convert(index, event)
    }

    /// Argument `index` as an `EventId`.
    pub fn event_id(&self, index: usize) -> Result<EventId, Failure> {
        self.convert(index, event_id)
    }

    /// Argument `index` as a `RelayUrl`.
    pub fn relay_url(&self, index: usize) -> Result<RelayUrl, Failure> {
        self.convert(index, relay_url)
    }

    /// Argument `index` as the app type `T`, the Rust type `name`.
    pub fn app_arg<T: 'static>(&self, index: usize, name: &str) -> Result<&T, Failure> {
        self.convert(index, |value| app_object(value, name))
    }

    /// The receiver, as the app type `T` its module defined.
    pub fn app<T: 'static>(&self) -> Result<&T, Failure> {
        match &self.this {
            Some(Value::Native(Native::App(object))) => object
                .as_any()
                .downcast_ref::<T>()
                .ok_or_else(|| Failure::repl("internal: the receiver is not the bound type")),
            _ => Err(Failure::repl(
                "internal: the receiver is not the bound type",
            )),
        }
    }

    /// Private-key bytes from hex, nsec or `ncryptsec1…`, which asks for its `Password:` (A60).
    /// The error of an unavailable password is the call's own, so a binding captures it.
    pub(crate) async fn private_key(&self, index: usize) -> Result<[u8; 32], Failure> {
        let text = self.convert(index, text)?;
        if !prefixed(&text, "ncryptsec1") {
            return private_key(&text).map_err(|message| self.bad(index, &message));
        }
        let password = match &self.passwords {
            Some(passwords) if passwords.interactive() => passwords
                .password()
                .await
                .ok_or_else(|| Failure::Call("password entry cancelled".to_owned()))?,
            _ => {
                return Err(Failure::Call(
                    "a password is needed but this input cannot ask for one".to_owned(),
                ));
            }
        };
        tokio::task::spawn_blocking(move || fava_nip49::decrypt(&text, &password))
            .await
            .map_err(|error| Failure::repl(error.to_string()))?
            .map_err(|error| Failure::Call(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use fava_primitives::FilterSnapshot;
    use serde_json::json;

    use super::*;

    fn value(json: serde_json::Value) -> Value {
        Value::from_json(json)
    }

    #[test]
    fn text_converts_to_keys_and_ids_by_encoding() {
        let key = PublicKey::from_byte_array([9; 32]);
        let npub = fava_nip19::encode(&Nip19::Npub(key)).unwrap();
        for text in [key.to_hex(), npub] {
            assert_eq!(public_key(&Value::Text(text)).unwrap(), key);
        }
        assert!(public_key(&value(json!(1))).is_err());
        let id = EventId::from_byte_array([3; 32]);
        let note = fava_nip19::encode(&Nip19::Note(id)).unwrap();
        assert_eq!(event_id(&Value::Text(note)).unwrap(), id);
    }

    #[test]
    fn numbers_convert_by_the_parameter_type() {
        assert_eq!(kind(&value(json!(30023))).unwrap(), 30023);
        assert!(kind(&value(json!(70000))).is_err());
        assert!(kind(&value(json!(-1))).is_err());
        assert!(kind(&value(json!("1"))).is_err());
        assert_eq!(timestamp(&value(json!(10))).unwrap().as_secs(), 10);
    }

    #[test]
    fn a_filter_object_goes_key_by_key() {
        let key = PublicKey::from_byte_array([9; 32]);
        let snapshot = |value| {
            let filters = filter_list(&value).unwrap();
            filters.iter().map(fava::snapshot).collect::<Vec<_>>()
        };
        let converted = snapshot(value(json!({
            "authors": key.to_hex(), "kinds": 1, "since": 5, "limit": 3, "#t": "a", "#e": []
        })));
        let expected = FilterSnapshot::new()
            .authors([key])
            .kinds([1])
            .since(Timestamp::from_secs(5))
            .limit(3)
            .custom_tags(SingleLetterTag::from_char('t').unwrap(), ["a"])
            .events([]);
        assert_eq!(converted, vec![expected]);
        let error = filter_list(&value(json!({ "nope": 1 }))).err().unwrap();
        assert!(error.contains("`nope`"), "{error}");
        let error = filter_list(&value(json!({ "kinds": "x" }))).err().unwrap();
        assert!(error.contains("`kinds`"), "{error}");
        assert_eq!(snapshot(value(json!([{}, {}]))).len(), 2);
    }

    #[test]
    fn a_filter_configuration_keeps_the_seed_and_its_live_bindings() {
        let key = PublicKey::from_byte_array([9; 32]);
        let replacement = PublicKey::from_byte_array([8; 32]);
        let authors = fava_live::Value::new(BTreeSet::from([key]));
        let live = Value::Native(Native::Live(crate::value::LiveView::new(
            authors.live(),
            |_| Value::Null,
        )));
        let config = Value::Object(std::collections::BTreeMap::from([
            ("authors".to_owned(), live),
            ("limit".to_owned(), value(json!(1337))),
        ]));
        let seed = Filter::new().custom_tags(SingleLetterTag::from_char('h').unwrap(), "pizza");
        let configured = filter_configuration(&config).unwrap().apply(seed);
        let snapshot = fava::snapshot(&configured);
        assert_eq!(
            snapshot.generic_tags[&SingleLetterTag::from_char('h').unwrap()],
            BTreeSet::from(["pizza".to_owned()])
        );
        assert_eq!(snapshot.authors, Some(BTreeSet::from([key])));
        assert_eq!(snapshot.limit, Some(1337));
        authors.set(BTreeSet::from([replacement])).unwrap();
        assert_eq!(
            fava::snapshot(&configured).authors,
            Some(BTreeSet::from([replacement]))
        );
    }

    #[test]
    fn a_tag_is_an_array_of_strings() {
        assert_eq!(
            tag(&value(json!(["t", "nostr"]))).unwrap(),
            Tag::parse(["t", "nostr"]).unwrap()
        );
        assert!(tag(&value(json!(["t", 1]))).is_err());
    }

    #[test]
    fn a_private_key_is_hex_or_nsec() {
        let bytes = [0xab; 32];
        let nsec = fava_nip19::encode(&Nip19::Nsec(bytes)).unwrap();
        assert_eq!(private_key(&nsec).unwrap(), bytes);
        assert_eq!(private_key(&"AB".repeat(32)).unwrap(), bytes);
        assert!(private_key(&"ab".repeat(31)).is_err());
        assert!(private_key(&"é".repeat(32)).is_err());
    }
}
