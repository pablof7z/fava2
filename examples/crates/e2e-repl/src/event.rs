//! `/event` and `/sign`: events built by assignment and signed by an account.
//!
//! An event is an object in the session. It starts as a draft, an `EventBuilder`; signing finalizes
//! the draft into an `Event` that stays the object's value. Every edit goes through one mechanism:
//! the object serializes, the edit changes one top-level field of the JSON, and the object is
//! rebuilt from it by its owner's own deserialization. The edit verifies nothing, so an edited
//! signed event keeps its old id and signature and no longer verifies.

use std::collections::BTreeMap;

use clap::Subcommand;
use fava::{Scope, Update};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, PublicKey};

use crate::{
    Binding, CommandError, Edit, ObjectId, ObjectRef, Objects, Operand, Output, Session,
    parse_object, parse_public_key,
};

/// The event commands an app mounts: `/event` and `/sign`.
#[derive(Subcommand)]
pub enum EventCommands {
    /// Makes an event object: `/event new` or `/event from <json>`.
    #[command(subcommand)]
    Event(EventCommand),
    /// Signs an event as an account and returns the event. A draft is finalized for the account
    /// first; a finished event is signed as it stands.
    Sign {
        /// The event, such as `$event1`.
        #[arg(value_parser = parse_object)]
        event: ObjectId,
        /// The account that signs, such as `$alice`.
        #[arg(value_parser = parse_public_key)]
        account: PublicKey,
    },
}

/// `/event`.
#[derive(Subcommand)]
pub enum EventCommand {
    /// Makes an empty draft and returns it.
    New,
    /// Makes a draft from the text of a JSON object and returns it.
    From {
        /// A JSON object with any of `kind`, `content`, `tags` and `created_at`.
        json: String,
    },
}

impl EventCommands {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Event(command) => command.run(session),
            Self::Sign { event, account } => sign(session, event, account).await,
        }
    }
}

impl EventCommand {
    fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let draft = match self {
            Self::New => EventBuilder::new(),
            Self::From { json } => {
                let value = serde_json::from_str(&json)
                    .map_err(|error| CommandError::new(format!("not JSON: {error}")))?;
                EventBuilder::from(value).map_err(|error| CommandError::new(error.to_string()))?
            }
        };
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(draft));
        Ok(ObjectRef::App(id).into())
    }
}

/// Signs through a scope that selects `account` alone.
///
/// The finalized event is stored before the signer is awaited, so an error or the command deadline
/// leaves it as it was: a retry signs the same event again and never finalizes the draft anew.
async fn sign(
    session: &mut Session,
    id: ObjectId,
    account: PublicKey,
) -> Result<Binding, CommandError> {
    let event = session.state::<EventObjects>().prepare(id, account)?;
    let signed = session
        .fava()
        .scoped(Scope {
            account: Update::set(Some(account)),
            ..Default::default()
        })
        .sign(event)
        .await
        .map_err(|error| CommandError::from_error(&error))?;
    session
        .state::<EventObjects>()
        .0
        .insert(id, EventObject::Event(signed));
    Ok(ObjectRef::App(id).into())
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

    /// The event to sign. A draft is finalized for `account` and the result replaces it; a
    /// finished event is returned as stored.
    fn prepare(&mut self, id: ObjectId, account: PublicKey) -> Result<Event, CommandError> {
        let event = match self.get(id)? {
            EventObject::Draft(draft) => draft
                .finalize(account)
                .map_err(|error| CommandError::from_error(&error))?,
            EventObject::Event(event) => event.clone(),
        };
        self.0.insert(id, EventObject::Event(event.clone()));
        Ok(event)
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
        let Operand::Value(operand) = operand else {
            return Err(CommandError::new(
                "assigning or appending an account or an event is not supported yet",
            ));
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
        #[command(flatten)]
        Events(EventCommands),
    }

    impl Commands for Mount {
        async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
            match self {
                Self::Events(command) => command.run(session).await,
            }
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
        assert!(objects.prepare(id, author).is_err(), "no kind yet");
        assert!(matches!(objects.get(id), Ok(EventObject::Draft(_))));
        assign(&mut objects, id, "kind", json!(1));
        let first = objects.prepare(id, author).unwrap();
        assert!(matches!(objects.get(id), Ok(EventObject::Event(stored)) if *stored == first));
        // A retry after an error or a timeout must not finalize again, even for another account.
        let retry = objects.prepare(id, account()).unwrap();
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
        let mut event = objects.prepare(id, signer.public_key()).unwrap();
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

        let attempt =
            tokio::time::timeout(Duration::from_millis(50), sign(&mut session, id, waiting)).await;
        assert!(attempt.is_err(), "signing should still be waiting");
        let stored = session
            .state::<EventObjects>()
            .prepare(id, account())
            .unwrap();
        assert_eq!(stored.pubkey, waiting);
        assert_eq!(stored.sig, None);

        let again =
            tokio::time::timeout(Duration::from_millis(50), sign(&mut session, id, waiting)).await;
        assert!(again.is_err());
        assert_eq!(
            session
                .state::<EventObjects>()
                .prepare(id, account())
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
        sign(&mut session, id, author).await.unwrap();
        // The finished event names `author`; the other account's signer refuses it.
        let error = sign(&mut session, id, other).await.unwrap_err();
        assert!(
            error.message().contains("pubkey mismatch"),
            "mismatch comes from the signer: {error}"
        );
    }
}
