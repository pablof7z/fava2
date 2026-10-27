//! `/event`: events built by assignment, signed by an account and validated.
//!
//! An event is an object in the session. It starts as a draft, an `EventBuilder`; signing finalizes
//! the draft into an `Event` that stays the object's value. Every edit goes through one mechanism:
//! the object serializes, the edit changes one top-level field of the JSON, and the object is
//! rebuilt from it by its owner's own deserialization. The edit verifies nothing, so an edited
//! signed event keeps its old id and signature and no longer verifies; `/event validate` says so.
//! The one exception is an account or a finished event appended to a draft's `tags`: that is a
//! call to the draft's `tag_pubkey` or `tag_event`, which choose the rows. `/event reply` is a call
//! to `EventBuilder::reply` and returns the draft it makes.

use std::collections::BTreeMap;

use clap::Subcommand;
use fava::{Scope, Update};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, PublicKey};

use crate::{
    Binding, CommandError, Edit, ObjectId, ObjectRef, Objects, Operand, Output, Session,
    parse_object, parse_public_key,
};

/// `/event`, shared event objects: make a draft, sign it, validate it.
#[derive(Subcommand)]
pub enum EventCommand {
    /// Makes an empty draft and returns it.
    New,
    /// Makes a draft from the text of a JSON object and returns it.
    From {
        /// A JSON object with any of `kind`, `content`, `tags` and `created_at`.
        json: String,
    },
    /// Makes a draft that replies to a finished event and returns it. `EventBuilder::reply` chooses
    /// the kind and tags; set the content and sign the draft as usual.
    Reply {
        /// The finished event to reply to, such as `$note`.
        #[arg(value_parser = parse_object)]
        event: ObjectId,
    },
    /// Signs an event and returns it. A draft is finalized for the account first; a finished event
    /// is signed as it stands. Without an account, the default scope's account signs.
    Sign {
        /// The event, such as `$event1`.
        #[arg(value_parser = parse_object)]
        event: ObjectId,
        /// The account that signs, such as `$alice`.
        #[arg(value_parser = parse_public_key)]
        account: Option<PublicKey>,
    },
    /// Checks the event's id and signature and returns it unchanged; fails naming what does not
    /// verify (`Id`, `Unsigned` or `Signature`).
    Validate {
        /// The event, such as `$event1`.
        #[arg(value_parser = parse_object)]
        event: ObjectId,
    },
}

impl EventCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::New => Ok(new_draft(session, EventBuilder::new())),
            Self::From { json } => {
                let value = serde_json::from_str(&json)
                    .map_err(|error| CommandError::new(format!("not JSON: {error}")))?;
                let draft = EventBuilder::from(value)
                    .map_err(|error| CommandError::new(error.to_string()))?;
                Ok(new_draft(session, draft))
            }
            Self::Reply { event } => {
                let parent = stored_event(session, event)?;
                Ok(new_draft(session, EventBuilder::reply(&parent)))
            }
            Self::Sign { event, account } => sign(session, event, account).await,
            Self::Validate { event } => validate(session, event),
        }
    }
}

fn new_draft(session: &mut Session, draft: EventBuilder) -> Binding {
    let id = session.new_object::<EventObjects>();
    session
        .state::<EventObjects>()
        .0
        .insert(id, EventObject::Draft(draft));
    ObjectRef::App(id).into()
}

/// Signs through a scope that selects `account` alone, or through the default scope when there is
/// none.
///
/// The finalized event is stored before the signer is awaited, so an error or the command deadline
/// leaves it as it was: a retry signs the same event again and never finalizes the draft anew.
async fn sign(
    session: &mut Session,
    id: ObjectId,
    account: Option<PublicKey>,
) -> Result<Binding, CommandError> {
    let scoped = match account {
        Some(account) => session.fava().scoped(Scope {
            account: Update::set(Some(account)),
            ..Default::default()
        }),
        None => session.fava().default(),
    };
    let event = session
        .state::<EventObjects>()
        .prepare(id, scoped.account())?;
    let signed = scoped
        .sign(event)
        .await
        .map_err(|error| CommandError::from_error(&error))?;
    session
        .state::<EventObjects>()
        .0
        .insert(id, EventObject::Event(signed));
    Ok(ObjectRef::App(id).into())
}

/// Verifies the event through `Event::verify` and changes nothing.
fn validate(session: &mut Session, id: ObjectId) -> Result<Binding, CommandError> {
    stored_event(session, id)?
        .verify()
        .map_err(|error| CommandError::from_error(&error))?;
    Ok(ObjectRef::App(id).into())
}

/// The finished event an event object holds, as stored. A draft is not an event and fails.
pub fn stored_event(session: &mut Session, object: ObjectId) -> Result<Event, CommandError> {
    match session.state::<EventObjects>().get(object)? {
        EventObject::Draft(_) => Err(CommandError::new(
            "a draft is not an event; /event sign finalizes it",
        )),
        EventObject::Event(event) => Ok(event.clone()),
    }
}

enum EventObject {
    Draft(EventBuilder),
    Event(Event),
}

impl EventObject {
    fn noun(&self) -> &'static str {
        match self {
            Self::Draft(_) => "a draft",
            Self::Event(_) => "an event",
        }
    }

    fn to_json(&self) -> Result<serde_json::Value, CommandError> {
        match self {
            Self::Draft(draft) => serde_json::to_value(draft),
            Self::Event(event) => serde_json::to_value(event),
        }
        .map_err(|error| CommandError::new(error.to_string()))
    }

    fn rebuilt(&self, json: serde_json::Value) -> Result<Self, CommandError> {
        match self {
            Self::Draft(_) => EventBuilder::from(json).map(Self::Draft),
            Self::Event(_) => serde_json::from_value(json).map(Self::Event),
        }
        .map_err(|error| CommandError::new(error.to_string()))
    }
}

/// The session's event objects.
#[derive(Default)]
pub(crate) struct EventObjects(BTreeMap<ObjectId, EventObject>);

impl EventObjects {
    fn get(&self, id: ObjectId) -> Result<&EventObject, CommandError> {
        self.0
            .get(&id)
            .ok_or_else(|| CommandError::new("no such event"))
    }

    /// The event to sign. A draft is finalized for `account` and the result replaces it; a draft
    /// with no account is an error and stays as it was; a finished event is returned as stored.
    fn prepare(&mut self, id: ObjectId, account: Option<PublicKey>) -> Result<Event, CommandError> {
        let event = match (self.get(id)?, account) {
            (EventObject::Draft(draft), Some(account)) => draft
                .finalize(account)
                .map_err(|error| CommandError::from_error(&error))?,
            (EventObject::Draft(_), None) => {
                return Err(CommandError::new(
                    "no account to finalize the draft: /event sign <event> <account>",
                ));
            }
            (EventObject::Event(event), _) => event.clone(),
        };
        self.0.insert(id, EventObject::Event(event.clone()));
        Ok(event)
    }

    /// `$draft.tags << $account` and `$draft.tags << $event`: the draft's `tag_pubkey` or
    /// `tag_event` is called with the operand and chooses the rows. Every other use of an account
    /// or an event as an operand is refused, and a refusal changes nothing.
    fn tag(
        &mut self,
        id: ObjectId,
        field: &str,
        append: bool,
        operand: ObjectRef,
    ) -> Result<(), CommandError> {
        if !append || field != "tags" {
            return Err(CommandError::new(
                "an account or an event can only be appended to a draft's `tags`",
            ));
        }
        let EventObject::Draft(draft) = self.get(id)? else {
            return Err(CommandError::new(
                "only a draft takes an account or an event; a finished event's `tags` take rows",
            ));
        };
        let tagged = match operand {
            ObjectRef::Account(account) => draft.clone().tag_pubkey(account),
            ObjectRef::App(other) => match self.get(other)? {
                EventObject::Event(event) => draft.clone().tag_event(event),
                EventObject::Draft(_) => {
                    return Err(CommandError::new(
                        "a draft is not an event; /event sign finalizes it",
                    ));
                }
            },
        };
        self.0.insert(id, EventObject::Draft(tagged));
        Ok(())
    }
}

impl Objects for EventObjects {
    fn inspect(&self, id: ObjectId) -> Result<Output, CommandError> {
        Output::from_json(self.get(id)?.to_json()?)
    }

    fn edit(&mut self, id: ObjectId, field: &str, edit: Edit) -> Result<(), CommandError> {
        let (append, operand) = match edit {
            Edit::Assign(operand) => (false, operand),
            Edit::Append(operand) => (true, operand),
        };
        let operand = match operand {
            Operand::Value(value) => value,
            Operand::Object(reference) => return self.tag(id, field, append, reference),
        };
        let object = self.get(id)?;
        let mut json = object.to_json()?;
        let slot = json.get_mut(field).ok_or_else(|| {
            CommandError::new(format!("{} has no field `{field}`", object.noun()))
        })?;
        if append {
            slot.as_array_mut()
                .ok_or_else(|| CommandError::new(format!("`{field}` is not a list")))?
                .push(operand);
        } else {
            *slot = operand;
        }
        let rebuilt = object.rebuilt(json)?;
        self.0.insert(id, rebuilt);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava_accounts::Signer;
    use fava_primitives::Kind;
    use fava_signer_local::LocalSigner;
    use serde_json::json;

    use super::*;
    use crate::Commands;
    use crate::object::ObjectTable;

    #[derive(Subcommand)]
    enum Mount {
        #[command(subcommand)]
        Event(EventCommand),
    }

    impl Commands for Mount {
        async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
            match self {
                Self::Event(command) => command.run(session).await,
            }
        }
    }

    /// A session holding one signed event, and its object.
    async fn signed_event(session: &mut Session) -> (ObjectId, PublicKey) {
        let author = session
            .fava()
            .accounts()
            .add_signer(std::sync::Arc::new(LocalSigner::generate()));
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        sign(session, id, Some(author)).await.unwrap();
        (id, author)
    }

    fn current(session: &mut Session, id: ObjectId) -> Event {
        match session.state::<EventObjects>().get(id) {
            Ok(EventObject::Event(event)) => event.clone(),
            _ => panic!("expected a finished event"),
        }
    }

    fn account() -> PublicKey {
        LocalSigner::generate().public_key()
    }

    fn objects() -> (EventObjects, ObjectId) {
        let id = ObjectTable::default().create::<EventObjects>();
        let mut objects = EventObjects::default();
        objects
            .0
            .insert(id, EventObject::Draft(EventBuilder::new()));
        (objects, id)
    }

    fn assign(objects: &mut EventObjects, id: ObjectId, field: &str, value: serde_json::Value) {
        objects
            .edit(id, field, Edit::Assign(Operand::Value(value)))
            .unwrap();
    }

    fn text(objects: &EventObjects, id: ObjectId) -> String {
        objects.inspect(id).unwrap().render()
    }

    #[test]
    fn a_failed_edit_leaves_the_object_as_it_was() {
        let (mut objects, id) = objects();
        assign(&mut objects, id, "content", json!("hello"));
        let before = text(&objects, id);
        for (field, edit) in [
            ("kind", Edit::Assign(Operand::Value(json!("one")))),
            ("tags", Edit::Append(Operand::Value(json!("row")))),
            ("content", Edit::Append(Operand::Value(json!("more")))),
            ("id", Edit::Assign(Operand::Value(json!("00")))),
            ("tags", Edit::Append(Operand::Object(ObjectRef::App(id)))),
        ] {
            assert!(objects.edit(id, field, edit).is_err(), "{field}");
            assert_eq!(text(&objects, id), before, "{field}");
        }
    }

    #[test]
    fn appending_an_account_or_an_event_to_tags_calls_the_drafts_tagging() {
        let mut table = ObjectTable::default();
        let (draft, note_id, article_id) = (
            table.create::<EventObjects>(),
            table.create::<EventObjects>(),
            table.create::<EventObjects>(),
        );
        let (alice, bob) = (account(), account());
        let note = EventBuilder::new().kind(1).finalize(alice).unwrap();
        let article = EventBuilder::new()
            .kind(30023)
            .tag(fava_primitives::Tag::identifier("a"))
            .finalize(alice)
            .unwrap();
        let mut objects = EventObjects::default();
        objects
            .0
            .insert(draft, EventObject::Draft(EventBuilder::new()));
        objects.0.insert(note_id, EventObject::Event(note.clone()));
        objects
            .0
            .insert(article_id, EventObject::Event(article.clone()));
        for operand in [
            ObjectRef::Account(bob),
            ObjectRef::Account(bob),
            ObjectRef::App(note_id),
            ObjectRef::App(article_id),
            ObjectRef::Account(alice),
        ] {
            objects
                .edit(draft, "tags", Edit::Append(Operand::Object(operand)))
                .unwrap();
        }
        let expected = EventBuilder::new()
            .tag_pubkey(bob)
            .tag_event(&note)
            .tag_event(&article)
            .tag_pubkey(alice);
        let Ok(EventObject::Draft(tagged)) = objects.get(draft) else {
            panic!("a draft stays one");
        };
        assert_eq!(
            serde_json::to_value(tagged).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    #[test]
    fn an_account_or_an_event_is_taken_only_by_appending_to_a_drafts_tags() {
        let mut table = ObjectTable::default();
        let (draft, finished) = (
            table.create::<EventObjects>(),
            table.create::<EventObjects>(),
        );
        let mut objects = EventObjects::default();
        objects
            .0
            .insert(draft, EventObject::Draft(EventBuilder::new()));
        objects.0.insert(
            finished,
            EventObject::Event(EventBuilder::new().kind(1).finalize(account()).unwrap()),
        );
        let before = (text(&objects, draft), text(&objects, finished));
        for (target, field, edit) in [
            (
                draft,
                "tags",
                Edit::Assign(Operand::Object(ObjectRef::Account(account()))),
            ),
            (
                draft,
                "content",
                Edit::Append(Operand::Object(ObjectRef::Account(account()))),
            ),
            (
                draft,
                "tags",
                Edit::Append(Operand::Object(ObjectRef::App(draft))),
            ),
            (
                finished,
                "tags",
                Edit::Append(Operand::Object(ObjectRef::Account(account()))),
            ),
            (
                finished,
                "tags",
                Edit::Append(Operand::Object(ObjectRef::App(finished))),
            ),
        ] {
            assert!(objects.edit(target, field, edit).is_err(), "{field}");
            assert_eq!(
                (text(&objects, draft), text(&objects, finished)),
                before,
                "{field}"
            );
        }
    }

    #[test]
    fn a_draft_holds_nulls_and_ordered_rows() {
        let (mut objects, id) = objects();
        assert_eq!(
            text(&objects, id),
            r#"{"content":"","created_at":null,"kind":null,"tags":[]}"#
        );
        assign(&mut objects, id, "kind", json!(1));
        assign(&mut objects, id, "kind", json!(null));
        assign(&mut objects, id, "tags", json!([["a"]]));
        objects
            .edit(id, "tags", Edit::Append(Operand::Value(json!(["b", "c"]))))
            .unwrap();
        assert_eq!(
            text(&objects, id),
            r#"{"content":"","created_at":null,"kind":null,"tags":[["a"],["b","c"]]}"#
        );
    }

    #[test]
    fn preparing_a_draft_stores_the_finalized_event_and_a_retry_returns_it_unchanged() {
        let (mut objects, id) = objects();
        let author = account();
        assert!(objects.prepare(id, Some(author)).is_err(), "no kind yet");
        assert!(matches!(objects.get(id), Ok(EventObject::Draft(_))));
        assign(&mut objects, id, "kind", json!(1));
        let first = objects.prepare(id, Some(author)).unwrap();
        assert!(matches!(objects.get(id), Ok(EventObject::Event(stored)) if *stored == first));
        // A retry after an error or a timeout must not finalize again, even for another account.
        let retry = objects.prepare(id, Some(account())).unwrap();
        assert_eq!(retry, first);
        assert_eq!(first.kind, Kind::TEXT_NOTE);
        assert_eq!(first.pubkey, author);
        assert_eq!(first.sig, None);
    }

    #[test]
    fn editing_a_finished_event_keeps_its_id_and_signature_bytes() {
        let (mut objects, id) = objects();
        let signer = LocalSigner::generate();
        assign(&mut objects, id, "kind", json!(1));
        let mut event = objects.prepare(id, Some(signer.public_key())).unwrap();
        event.sig = Some(signer.sign(&event).unwrap());
        objects.0.insert(id, EventObject::Event(event.clone()));
        assign(&mut objects, id, "content", json!("edited"));
        let Ok(EventObject::Event(edited)) = objects.get(id) else {
            panic!("a finished event stays one");
        };
        assert_eq!((edited.id, edited.sig), (event.id, event.sig));
        assert_eq!(edited.content, "edited");
        assert_eq!(edited.verify(), Err(fava_primitives::VerifyError::Id));
        assign(&mut objects, id, "sig", json!(null));
        assert_eq!(text(&objects, id).matches("\"sig\":null").count(), 1);
    }

    #[tokio::test]
    async fn a_timed_out_signing_keeps_the_finalized_event_for_the_retry() {
        let mut session = Session::new::<Mount>().unwrap();
        // Known, but nothing can sign for it: signing waits.
        let waiting = account();
        session.fava().accounts().add_account(waiting);
        let id = session.new_object::<EventObjects>();
        let mut draft = EventBuilder::new().kind(1);
        draft = draft.content("keep me");
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(draft));

        let attempt = tokio::time::timeout(
            Duration::from_millis(50),
            sign(&mut session, id, Some(waiting)),
        )
        .await;
        assert!(attempt.is_err(), "signing should still be waiting");
        let stored = session
            .state::<EventObjects>()
            .prepare(id, Some(account()))
            .unwrap();
        assert_eq!(stored.pubkey, waiting);
        assert_eq!(stored.sig, None);

        let again = tokio::time::timeout(
            Duration::from_millis(50),
            sign(&mut session, id, Some(waiting)),
        )
        .await;
        assert!(again.is_err());
        assert_eq!(
            session
                .state::<EventObjects>()
                .prepare(id, Some(account()))
                .unwrap(),
            stored
        );
    }

    #[tokio::test]
    async fn a_pubkey_mismatch_comes_from_the_signer() {
        let mut session = Session::new::<Mount>().unwrap();
        let signer = LocalSigner::generate();
        let author = session
            .fava()
            .accounts()
            .add_signer(std::sync::Arc::new(signer));
        let other = session
            .fava()
            .accounts()
            .add_signer(std::sync::Arc::new(LocalSigner::generate()));
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        sign(&mut session, id, Some(author)).await.unwrap();
        // The finished event names `author`; the other account's signer refuses it.
        let error = sign(&mut session, id, Some(other)).await.unwrap_err();
        assert!(
            error.message().contains("pubkey mismatch"),
            "mismatch comes from the signer: {error}"
        );
    }

    #[tokio::test]
    async fn signing_with_an_explicit_account_signs_as_that_account() {
        let mut session = Session::new::<Mount>().unwrap();
        let (id, author) = signed_event(&mut session).await;
        let event = current(&mut session, id);
        assert_eq!(event.pubkey, author);
        assert_eq!(event.verify(), Ok(()));
    }

    #[tokio::test]
    async fn signing_a_finished_event_without_an_account_fails_with_no_account() {
        let mut session = Session::new::<Mount>().unwrap();
        let id = session.new_object::<EventObjects>();
        let finished = EventBuilder::new().kind(1).finalize(account()).unwrap();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Event(finished.clone()));
        let error = sign(&mut session, id, None).await.unwrap_err();
        assert_eq!(error.message(), "NoAccount");
        assert_eq!(current(&mut session, id), finished);
    }

    #[tokio::test]
    async fn signing_a_draft_without_an_account_fails_and_leaves_the_draft() {
        let mut session = Session::new::<Mount>().unwrap();
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        let before = text(session.state::<EventObjects>(), id);
        let error = sign(&mut session, id, None).await.unwrap_err();
        assert_eq!(
            error.message(),
            "no account to finalize the draft: /event sign <event> <account>"
        );
        assert!(matches!(
            session.state::<EventObjects>().get(id),
            Ok(EventObject::Draft(_))
        ));
        assert_eq!(text(session.state::<EventObjects>(), id), before);
    }

    /// Attaches a signer and makes it the default scope's account.
    fn default_account(session: &mut Session) -> PublicKey {
        let default = session
            .fava()
            .accounts()
            .add_signer(std::sync::Arc::new(LocalSigner::generate()));
        session.fava().apply(Scope {
            account: Update::set(Some(default)),
            ..Default::default()
        });
        default
    }

    fn new_draft_object(session: &mut Session) -> ObjectId {
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        id
    }

    #[tokio::test]
    async fn signing_a_draft_without_an_account_finalizes_for_the_default_scope_account() {
        let mut session = Session::new::<Mount>().unwrap();
        let default = default_account(&mut session);
        let id = new_draft_object(&mut session);
        sign(&mut session, id, None).await.unwrap();
        let event = current(&mut session, id);
        assert_eq!(event.pubkey, default);
        assert_eq!(event.verify(), Ok(()));
    }

    #[tokio::test]
    async fn signing_a_finished_event_without_an_account_signs_with_the_default_scope_account() {
        let mut session = Session::new::<Mount>().unwrap();
        let default = default_account(&mut session);
        let id = session.new_object::<EventObjects>();
        let finished = EventBuilder::new().kind(1).finalize(default).unwrap();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Event(finished));
        sign(&mut session, id, None).await.unwrap();
        let event = current(&mut session, id);
        assert_eq!(event.pubkey, default);
        assert_eq!(event.verify(), Ok(()));
    }

    #[tokio::test]
    async fn a_named_account_overrides_the_default_scope_account() {
        let mut session = Session::new::<Mount>().unwrap();
        let default = default_account(&mut session);
        let named = session
            .fava()
            .accounts()
            .add_signer(std::sync::Arc::new(LocalSigner::generate()));
        let id = new_draft_object(&mut session);
        sign(&mut session, id, Some(named)).await.unwrap();
        let event = current(&mut session, id);
        assert_eq!(event.pubkey, named);
        assert_ne!(event.pubkey, default);
        assert_eq!(event.verify(), Ok(()));
    }

    #[tokio::test]
    async fn the_stored_event_is_the_finished_event_and_a_draft_has_none() {
        let mut session = Session::new::<Mount>().unwrap();
        let draft = new_draft_object(&mut session);
        let error = stored_event(&mut session, draft).unwrap_err();
        assert_eq!(
            error.message(),
            "a draft is not an event; /event sign finalizes it"
        );
        let (id, _) = signed_event(&mut session).await;
        assert_eq!(
            stored_event(&mut session, id).unwrap(),
            current(&mut session, id)
        );
    }

    #[tokio::test]
    async fn validating_a_signed_event_succeeds_and_changes_nothing() {
        let mut session = Session::new::<Mount>().unwrap();
        let (id, _) = signed_event(&mut session).await;
        let before = current(&mut session, id);
        let binding = validate(&mut session, id).unwrap();
        assert!(matches!(
            binding,
            Binding::Reference(ObjectRef::App(returned)) if returned == id
        ));
        assert_eq!(current(&mut session, id), before);
    }

    #[tokio::test]
    async fn validating_names_what_does_not_verify_and_changes_nothing() {
        let mut session = Session::new::<Mount>().unwrap();
        let (id, _) = signed_event(&mut session).await;
        let signed = current(&mut session, id);
        let other = {
            let (other_id, _) = signed_event(&mut session).await;
            current(&mut session, other_id)
        };
        for (name, broken) in [
            (
                "Id",
                Event {
                    content: "edited".into(),
                    ..signed.clone()
                },
            ),
            (
                "Unsigned",
                Event {
                    sig: None,
                    ..signed.clone()
                },
            ),
            (
                "Signature",
                Event {
                    sig: other.sig,
                    ..signed.clone()
                },
            ),
        ] {
            session
                .state::<EventObjects>()
                .0
                .insert(id, EventObject::Event(broken.clone()));
            let error = validate(&mut session, id).unwrap_err();
            assert_eq!(error.message(), name);
            assert_eq!(current(&mut session, id), broken, "{name}");
        }
    }

    #[tokio::test]
    async fn validating_a_draft_fails_and_leaves_the_draft() {
        let mut session = Session::new::<Mount>().unwrap();
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        let before = text(session.state::<EventObjects>(), id);
        let error = validate(&mut session, id).unwrap_err();
        assert_eq!(
            error.message(),
            "a draft is not an event; /event sign finalizes it"
        );
        assert_eq!(text(session.state::<EventObjects>(), id), before);
    }
}
