use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{
    BuildError, Encrypted, Encryptor, EventBuilder, EventBuilderExt, Mention, Publishable, content,
};
use fava_nip19::Nip19;
use fava_primitives::{Event, EventId, PublicKey, Signature, Tag, Timestamp, VerifyError};
use std::collections::BTreeMap;
use std::sync::Mutex;

const NAMES: [&str; 5] = ["alice", "bob", "carol", "dave", "erin"];

/// Minimal wrapper verifying that any type implementing [`EventBuilderExt`] inherits builder setters and
/// converts into [`Publishable`].
#[derive(Clone, Debug, Default)]
struct Wrapper(EventBuilder);

impl EventBuilderExt for Wrapper {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        &mut self.0
    }

    fn event_builder(&self) -> &EventBuilder {
        &self.0
    }
}

impl From<Wrapper> for EventBuilder {
    fn from(wrapper: Wrapper) -> Self {
        wrapper.0
    }
}

/// Deterministic test encryptor recording the peers it was asked to encrypt for.
struct TestEncryptor {
    author: PublicKey,
    calls: Mutex<Vec<Option<PublicKey>>>,
}

impl TestEncryptor {
    fn new(author: PublicKey) -> Self {
        Self {
            author,
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl Encryptor for TestEncryptor {
    type Error = &'static str;

    async fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> Result<(PublicKey, String), &'static str> {
        self.calls.lock().unwrap().push(peer);
        let target = peer.as_ref().map_or("self", key_name);
        Ok((self.author, format!("sealed({target}):{plaintext}")))
    }
}

/// The draft under test and the named events it can tag. Named keys in step arguments and table
/// cells (`alice`, `{alice}`) are deterministic public keys; `{note.id}` is the id of the event
/// named `note`.
#[derive(Debug, Default, World)]
struct W {
    draft: EventBuilder,
    wrapper: Option<Wrapper>,
    events: BTreeMap<String, Event>,
    finalized: Option<Event>,
    finalize_result: Option<Result<Event, BuildError>>,
    before_finalize: Option<Timestamp>,
    after_finalize: Option<Timestamp>,
    error: Option<fava_nip19::Error>,
    json_error: Option<serde_json::Error>,
    encryptor_calls: Vec<Option<PublicKey>>,
}

/// A named event or else a named key, as a mention.
fn mention<'a>(w: &'a W, name: &str) -> Mention<'a> {
    match w.events.get(name) {
        Some(event) => Mention::from(event),
        None => Mention::from(key(name)),
    }
}

/// The name a scenario gives `key`.
fn key_name(key: &PublicKey) -> &'static str {
    NAMES
        .into_iter()
        .find(|name| self::key(name) == *key)
        .expect("a named key")
}

/// `relays` as the suffix of a decoded value, empty when there are none.
fn relays_suffix(relays: &[String]) -> String {
    if relays.is_empty() {
        String::new()
    } else {
        format!(", relays {relays:?}")
    }
}

/// Each `nostr:` URI of `text` replaced by its decoded value, written with scenario names:
/// `nprofile(alice)`, `nevent(note by alice, kind 1)`, `naddr(30023:bob:intro)`. Relays are listed
/// only when present, so an expected string without them also shows that there are none.
fn decoded(w: &W, text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("nostr:") {
        out.push_str(&rest[..start]);
        let uri = &rest[start + "nostr:".len()..];
        let end = uri
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(uri.len());
        let value = fava_nip19::decode(&uri[..end]).expect("a NIP-19 value");
        out.push_str(&describe(w, &value));
        rest = &uri[end..];
    }
    out.push_str(rest);
    out
}

/// One decoded NIP-19 value written with scenario names.
fn describe(w: &W, value: &Nip19) -> String {
    match value {
        Nip19::Nprofile { public_key, relays } => {
            format!(
                "nprofile({}{})",
                key_name(public_key),
                relays_suffix(relays)
            )
        }
        Nip19::Nevent {
            id,
            relays,
            author,
            kind,
        } => {
            let name = w
                .events
                .iter()
                .find(|(_, event)| event.id == *id)
                .expect("a named event")
                .0;
            format!(
                "nevent({name} by {}, kind {}{})",
                author.as_ref().map_or("nobody", key_name),
                kind.map_or("none".to_owned(), |kind| kind.to_string()),
                relays_suffix(relays)
            )
        }
        Nip19::Naddr {
            identifier,
            public_key,
            kind,
            relays,
        } => format!(
            "naddr({kind}:{}:{identifier}{})",
            key_name(public_key),
            relays_suffix(relays)
        ),
        other => panic!("unexpected {other:?}"),
    }
}

/// The public key a scenario calls `name`.
fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "dave" => 4,
        "erin" => 0xee,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

/// Replaces each `{alice}` in `text` with that key's hex, `{alice.upper}` with it in uppercase,
/// `{note.id}` with the id of the event named `note` and `{note.ID}` with that id in uppercase.
fn resolve(text: &str, events: &BTreeMap<String, Event>) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        match name.split_once('.') {
            Some((event, "id")) => resolved.push_str(&named_event(events, event).id.to_hex()),
            Some((event, "ID")) => {
                resolved.push_str(&named_event(events, event).id.to_hex().to_uppercase());
            }
            Some((name, "upper")) => resolved.push_str(&key(name).to_hex().to_uppercase()),
            Some(_) => panic!("unknown field in {{{name}}}"),
            None => resolved.push_str(&key(name).to_hex()),
        }
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

fn named_event<'a>(events: &'a BTreeMap<String, Event>, name: &str) -> &'a Event {
    events
        .get(name)
        .unwrap_or_else(|| panic!("no event named {name}"))
}

/// The tags of the step's table, one JSON array per line (Gherkin tables cannot have rows of
/// different widths), with named values resolved.
fn rows(w: &W, step: &Step) -> Vec<Vec<String>> {
    step.table
        .as_ref()
        .expect("the step needs a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("a tag table has one JSON array per row");
            };
            serde_json::from_str(&resolve(cell, &w.events)).expect("a row is a JSON array")
        })
        .collect()
}

#[given("an empty draft")]
fn empty_draft(w: &mut W) {
    w.draft = EventBuilder::new();
}

#[given("a draft loaded from JSON with the tags")]
fn draft_from_json(w: &mut W, step: &Step) {
    w.draft =
        EventBuilder::try_from(serde_json::json!({ "kind": 1, "tags": rows(w, step) })).unwrap();
}

#[given(expr = "the event {word} of kind {int} by {word}( with the tags)")]
fn event(w: &mut W, name: String, kind: u16, author: String, step: &Step) {
    let tags = if step.table.is_some() {
        rows(w, step)
    } else {
        Vec::new()
    };
    let event = EventBuilder::try_from(serde_json::json!({ "kind": kind, "tags": tags }))
        .unwrap()
        .set_content(name.clone())
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.events.insert(name, event);
}

#[given(expr = "the signed event {word} of kind {int} by {word}( with the tags)")]
fn signed_simple_event(w: &mut W, name: String, kind: u16, author: String, step: &Step) {
    let tags = if step.table.is_some() {
        rows(w, step)
    } else {
        Vec::new()
    };
    let event = EventBuilder::try_from(serde_json::json!({ "kind": kind, "tags": tags }))
        .unwrap()
        .set_content(name.clone())
        .created_at(Timestamp::from_secs(1_000))
        .sig(preset_sig())
        .finalize(key(&author))
        .unwrap();
    w.events.insert(name, event);
}

#[given(expr = "the event {word} of kind {int} by {word} with a d tag of {int} bytes")]
fn event_with_long_d(w: &mut W, name: String, kind: u16, author: String, bytes: usize) {
    let event = EventBuilder::new()
        .kind(kind)
        .tag(Tag::identifier("d".repeat(bytes)))
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.events.insert(name, event);
}

#[when(expr = "the draft tags the pubkey {word}")]
fn tag_pubkey(w: &mut W, name: String) {
    w.draft = std::mem::take(&mut w.draft).tag_pubkey(key(&name));
}

#[when(expr = "the draft tags the event {word}")]
fn tag_event(w: &mut W, name: String) {
    w.draft = std::mem::take(&mut w.draft).tag_event(named_event(&w.events, &name));
}

#[when(expr = "the draft replies to the event {word}")]
fn reply(w: &mut W, name: String) {
    w.draft = EventBuilder::reply(named_event(&w.events, &name));
}

#[when(expr = "the draft reposts the event {word}")]
fn repost(w: &mut W, name: String) {
    w.draft = EventBuilder::repost(named_event(&w.events, &name));
}

#[when(expr = "the draft's content is set to {string}")]
fn set_content(w: &mut W, content: String) {
    w.draft = std::mem::take(&mut w.draft).set_content(content);
}

/// `content!` needs a literal template, so each template a scenario uses is written out here.
#[when(expr = "the draft's content is {string} with {string}")]
fn set_mentions(w: &mut W, template: String, names: String) {
    let names: Vec<&str> = names.split(", ").filter(|name| !name.is_empty()).collect();
    let m = |index: usize| mention(w, names[index]);
    let content = match template.as_str() {
        "hello {}, checkout this article! {} and this nice event {}" => content!(
            "hello {}, checkout this article! {} and this nice event {}",
            m(0),
            m(1),
            m(2)
        ),
        "{} and {}" => content!("{} and {}", m(0), m(1)),
        "{1} then {0}" => content!("{1} then {0}", m(0), m(1)),
        "see {}" => content!("see {}", m(0)),
        "{{literal}} {}" => content!("{{literal}} {}", m(0)),
        other => panic!("no step writes the template {other:?}"),
    };
    match content {
        Ok(content) => w.draft = std::mem::take(&mut w.draft).set_content(content),
        Err(error) => w.error = Some(error),
    }
}

#[when(expr = "the draft's creation time is set to {int}")]
fn set_created_at(w: &mut W, seconds: u64) {
    w.draft = std::mem::take(&mut w.draft).created_at(Timestamp::from_secs(seconds));
}

#[when(expr = "the draft's kind is set to {int}")]
fn set_kind(w: &mut W, kind: u16) {
    w.draft = std::mem::take(&mut w.draft).kind(kind);
}

#[when("the draft appends the raw tags")]
fn raw_tags(w: &mut W, step: &Step) {
    let tags = rows(w, step)
        .into_iter()
        .map(|row| Tag::parse(row).unwrap());
    w.draft = std::mem::take(&mut w.draft).add_tags(tags);
}

#[then(expr = "the draft's content, with each nostr: URI decoded, is {string}")]
fn content_decoded(w: &mut W, expected: String) {
    let shown = serde_json::to_value(&w.draft).unwrap();
    assert_eq!(decoded(w, shown["content"].as_str().unwrap()), expected);
}

#[then(expr = "the content fails with {string}")]
fn content_fails(w: &mut W, message: String) {
    assert_eq!(
        w.error.take().expect("content! failed").to_string(),
        message
    );
}

#[then("the draft's tags are")]
fn tags_are(w: &mut W, step: &Step) {
    let shown = serde_json::to_value(&w.draft).unwrap();
    let actual: Vec<Vec<String>> = serde_json::from_value(shown["tags"].clone()).unwrap();
    assert_eq!(actual, rows(w, step));
}

#[then(expr = "the draft finalized for {word} has kind {int} and content {string}")]
fn finalized_has(w: &mut W, author: String, kind: u16, content: String) {
    let event = w.draft.finalize(key(&author)).unwrap();
    assert_eq!((event.kind, &event.content), (kind, &content));
    w.finalized = Some(event);
}

#[then(expr = "the draft finalized for {word} has kind {int} and the JSON of the event {word}")]
fn finalized_has_event_json(w: &mut W, author: String, kind: u16, target: String) {
    let expected = serde_json::to_string(named_event(&w.events, &target)).unwrap();
    let event = w.draft.finalize(key(&author)).unwrap();
    assert_eq!((event.kind, &event.content), (kind, &expected));
    w.finalized = Some(event);
}

#[then(expr = "the finalized event has the creation time {int}")]
fn finalized_created_at(w: &mut W, seconds: u64) {
    let event = w.finalized.as_ref().expect("finalize the draft first");
    assert_eq!(event.created_at, Timestamp::from_secs(seconds));
}

fn preset_sig() -> Signature {
    Signature::from_byte_array([7; 64])
}

fn finalized_event(w: &W) -> &Event {
    w.finalized.as_ref().expect("finalize the draft first")
}

fn record_finalize(w: &mut W, result: Result<Event, BuildError>) {
    w.finalized = result.as_ref().ok().cloned();
    w.finalize_result = Some(result);
}

#[given("a custom EventBuilderExt wrapper")]
fn custom_wrapper(w: &mut W) {
    w.wrapper = Some(Wrapper::default());
}

#[given(
    expr = "the signed event {word} of kind {int} by {word} at creation time {int} with content {string} and the tags"
)]
fn signed_event(
    w: &mut W,
    name: String,
    kind: u16,
    author: String,
    seconds: u64,
    content: String,
    step: &Step,
) {
    let tags = rows(w, step)
        .into_iter()
        .map(|row| Tag::parse(row).unwrap());
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .add_tags(tags)
        .created_at(Timestamp::from_secs(seconds))
        .sig(preset_sig())
        .finalize(key(&author))
        .unwrap();
    w.events.insert(name, event);
}

#[given("a draft loaded from the JSON value:")]
fn draft_loaded_from_json_value(w: &mut W, step: &Step) {
    let raw = step.docstring.as_ref().expect("the step needs a docstring");
    let value: serde_json::Value = serde_json::from_str(raw).expect("valid JSON literal");
    w.draft = EventBuilder::try_from(value).expect("valid JSON draft object");
}

#[when("loading a draft from the JSON value:")]
fn loading_draft_from_json_value(w: &mut W, step: &Step) {
    let raw = step.docstring.as_ref().expect("the step needs a docstring");
    let value: serde_json::Value = serde_json::from_str(raw).expect("valid JSON literal");
    match EventBuilder::try_from(value) {
        Ok(draft) => {
            w.draft = draft;
            w.json_error = None;
        }
        Err(error) => w.json_error = Some(error),
    }
}

#[when(expr = "a draft starts from the event {word}")]
fn draft_from_event(w: &mut W, name: String) {
    w.draft = EventBuilder::from(named_event(&w.events, &name));
}

#[when(expr = "the draft removes tags whose first value is {string}")]
fn remove_tags_by_value(w: &mut W, value: String) {
    w.draft = std::mem::take(&mut w.draft).retain_tags(|tag| tag.content() != Some(value.as_str()));
}

#[when(expr = "the wrapper sets kind {int}, content {string}, and tag {string}")]
fn wrapper_sets_fields(w: &mut W, kind: u16, content: String, tag_json: String) {
    let raw: Vec<String> = serde_json::from_str(&resolve(&tag_json, &w.events)).unwrap();
    let tag = Tag::parse(raw).unwrap();
    let wrapper = w
        .wrapper
        .take()
        .expect("create a custom EventBuilderExt wrapper first");
    w.wrapper = Some(wrapper.kind(kind).set_content(content).tag(tag));
}

#[when(expr = "the wrapper converts into Publishable and finalizes for {word}")]
fn wrapper_publishable_finalize(w: &mut W, author: String) {
    let wrapper = w
        .wrapper
        .take()
        .expect("create a custom EventBuilderExt wrapper first");
    let publishable = Publishable::from(wrapper);
    let Publishable::Builder(builder) = publishable else {
        panic!("expected Publishable::Builder");
    };
    let result = builder.finalize(key(&author));
    record_finalize(w, result);
}

#[when("the draft's id is set to all zeros")]
fn set_zero_id(w: &mut W) {
    w.draft = std::mem::take(&mut w.draft).id(EventId::from_byte_array([0; 32]));
}

#[when("the draft's signature is set to a preset signature")]
fn set_preset_sig(w: &mut W) {
    w.draft = std::mem::take(&mut w.draft).sig(preset_sig());
}

#[when(expr = "the draft's pubkey is set to {word}")]
fn set_pubkey(w: &mut W, author: String) {
    w.draft = std::mem::take(&mut w.draft).pubkey(key(&author));
}

#[when(expr = "the draft's content is set to self-encrypted {string}")]
fn set_self_encrypted(w: &mut W, plaintext: String) {
    w.draft = std::mem::take(&mut w.draft).set_content(Encrypted::to_self(plaintext));
}

#[when(expr = "the draft's content is set to encrypted for {word} {string}")]
fn set_peer_encrypted(w: &mut W, peer: String, plaintext: String) {
    w.draft = std::mem::take(&mut w.draft).set_content(Encrypted::to(key(&peer), plaintext));
}

#[when(expr = "the draft is encrypted with {word}'s encryptor")]
async fn encrypt_draft(w: &mut W, author: String) {
    let encryptor = TestEncryptor::new(key(&author));
    w.draft = std::mem::take(&mut w.draft)
        .encrypt(&encryptor)
        .await
        .expect("test encryptor succeeds");
    w.encryptor_calls
        .extend(encryptor.calls.lock().unwrap().iter().copied());
}

#[when(expr = "the draft is finalized for {word}")]
fn finalize_draft(w: &mut W, author: String) {
    let before = Timestamp::now();
    let result = w.draft.finalize(key(&author));
    let after = Timestamp::now();
    w.before_finalize = Some(before);
    w.after_finalize = Some(after);
    record_finalize(w, result);
}

#[then("finalizing succeeds")]
fn finalizing_succeeds(w: &mut W) {
    let result = w
        .finalize_result
        .as_ref()
        .expect("finalize the draft first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("finalizing fails with missing kind")]
fn finalizing_fails_missing_kind(w: &mut W) {
    let result = w
        .finalize_result
        .as_ref()
        .expect("finalize the draft first");
    assert_eq!(result, &Err(BuildError::MissingKind));
}

#[then("finalizing fails as unencrypted")]
fn finalizing_fails_unencrypted(w: &mut W) {
    let result = w
        .finalize_result
        .as_ref()
        .expect("finalize the draft first");
    assert_eq!(result, &Err(BuildError::Unencrypted));
}

#[then("loading from JSON fails")]
fn loading_from_json_fails(w: &mut W) {
    assert!(w.json_error.take().is_some(), "expected JSON error");
}

#[then(expr = "the finalized event has kind {int}, author {word}, and content {string}")]
fn finalized_kind_author_content(w: &mut W, kind: u16, author: String, content: String) {
    let event = finalized_event(w);
    assert_eq!(event.kind, kind);
    assert_eq!(event.pubkey, key(&author));
    assert_eq!(event.content, content);
}

#[then("the finalized event has a current creation time")]
fn finalized_current_time(w: &mut W) {
    let event = finalized_event(w);
    let before = w.before_finalize.expect("finalize the draft first");
    let after = w.after_finalize.expect("finalize the draft first");
    assert!(
        event.created_at >= before && event.created_at <= after,
        "created_at {:?} not within [{:?}, {:?}]",
        event.created_at,
        before,
        after
    );
}

#[then("the finalized event has its computed id and no signature")]
fn finalized_computed_id_unsigned(w: &mut W) {
    let event = finalized_event(w);
    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, None);
}

#[then("the finalized event has its computed id and the preset signature")]
fn finalized_computed_id_preset_sig(w: &mut W) {
    let event = finalized_event(w);
    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, Some(preset_sig()));
}

#[then("the finalized event has the all-zero id")]
fn finalized_zero_id(w: &mut W) {
    assert_eq!(finalized_event(w).id, EventId::from_byte_array([0; 32]));
}

#[then("the finalized event's tags are")]
fn finalized_tags_are(w: &mut W, step: &Step) {
    let actual: Vec<Vec<String>> = finalized_event(w)
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, rows(w, step));
}

#[then(expr = "the finalized event has a different id and creation time from the event {word}")]
fn finalized_differs_from_event(w: &mut W, name: String) {
    let original = named_event(&w.events, &name);
    let event = finalized_event(w);
    assert_ne!(event.id, original.id);
    assert_ne!(event.created_at, original.created_at);
}

#[then("verifying the finalized event fails with id mismatch")]
fn verify_fails_id(w: &mut W) {
    assert_eq!(finalized_event(w).verify(), Err(VerifyError::Id));
}

#[then("verifying the finalized event fails with invalid signature")]
fn verify_fails_sig(w: &mut W) {
    assert_eq!(finalized_event(w).verify(), Err(VerifyError::Signature));
}

#[then(expr = "reading the draft's content returns {string}")]
fn draft_reads_content(w: &mut W, expected: String) {
    assert_eq!(w.draft.content(), expected);
}

#[then("reading the draft's tags returns")]
fn draft_reads_tags(w: &mut W, step: &Step) {
    let actual: Vec<Vec<String>> = w
        .draft
        .tags()
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, rows(w, step));
}

#[then("serializing the draft produces the JSON:")]
fn serialize_draft_json(w: &mut W, step: &Step) {
    let raw = step.docstring.as_ref().expect("the step needs a docstring");
    let expected: serde_json::Value = serde_json::from_str(raw).expect("valid JSON literal");
    let actual = serde_json::to_value(&w.draft).unwrap();
    assert_eq!(actual, expected);
}

#[then(
    expr = "reloading the serialized draft and finalizing for {word} matches finalizing the draft for {word}"
)]
fn reload_serialized_matches(w: &mut W, first: String, second: String) {
    let value = serde_json::to_value(&w.draft).unwrap();
    let reloaded = EventBuilder::try_from(value).unwrap();
    assert_eq!(
        reloaded.finalize(key(&first)),
        w.draft.finalize(key(&second))
    );
}

#[then(expr = "the encryptor was called {int} time with peer {word}")]
fn encryptor_called_with_peer(w: &mut W, count: usize, peer: String) {
    let expected_peer = if peer == "self" {
        None
    } else {
        Some(key(&peer))
    };
    assert_eq!(w.encryptor_calls.len(), count);
    assert!(w.encryptor_calls.iter().all(|call| *call == expected_peer));
}

#[then("the encryptor was not called")]
fn encryptor_not_called(w: &mut W) {
    assert!(
        w.encryptor_calls.is_empty(),
        "expected no encryptor calls, got {:?}",
        w.encryptor_calls
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
