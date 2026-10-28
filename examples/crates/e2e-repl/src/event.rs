//! `/event`: events made from JSON, signed by an account and validated. Replaced by the
//! `fava_event_builder` and `fava` bindings once the apps that mount it are converted
//! (`docs/specs/e2e-apps.md`, A77).
//!
//! An event is an object in the session. It starts as a draft, an `EventBuilder`; signing finalizes
//! the draft into an `Event` that stays the object's value. `/event reply` is a call to
//! `EventBuilder::reply` and returns the draft it makes.

use std::collections::BTreeMap;

use clap::Subcommand;
use fava::Scope;
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, PublicKey};

use crate::{
    Binding, CommandError, ObjectId, ObjectRef, Objects, Output, Session, parse_object,
    parse_public_key,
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
    /// Signs an event and returns it. A draft is finalized as the account and keeps the fields it
    /// sets; a finished event becomes a fresh draft (its author, time, id and signature are
    /// replaced). Without an account, the default scope's account signs.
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
                let value: serde_json::Value = serde_json::from_str(&json)
                    .map_err(|error| CommandError::new(format!("not JSON: {error}")))?;
                let draft = EventBuilder::try_from(value)
                    .map_err(|error: serde_json::Error| CommandError::new(error.to_string()))?;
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
/// The object is replaced only by the signed event, so an error or the command deadline leaves it
/// as it was.
async fn sign(
    session: &mut Session,
    id: ObjectId,
    account: Option<PublicKey>,
) -> Result<Binding, CommandError> {
    let scoped = match account {
        Some(account) => {
            let signer = session.signer(account)?;
            session.fava().scoped(Scope::new().with_signer(signer))
        }
        None => session.fava().default(),
    };
    let draft = session.state::<EventObjects>().draft(id)?;
    let signed = scoped
        .sign(draft)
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
    fn to_json(&self) -> Result<serde_json::Value, CommandError> {
        match self {
            Self::Draft(draft) => serde_json::to_value(draft),
            Self::Event(event) => serde_json::to_value(event),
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

    /// The draft to sign: the stored draft, or a fresh draft from a finished event.
    fn draft(&self, id: ObjectId) -> Result<EventBuilder, CommandError> {
        Ok(match self.get(id)? {
            EventObject::Draft(draft) => draft.clone(),
            EventObject::Event(event) => EventBuilder::from(event),
        })
    }
}

impl Objects for EventObjects {
    fn inspect(&self, id: ObjectId) -> Result<Output, CommandError> {
        Output::from_json(self.get(id)?.to_json()?)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava::Signer;
    use fava_primitives::{Kind, Timestamp};
    use fava_signer_local::LocalSigner;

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

    /// A remote signer that never comes online.
    struct OfflineSigner(PublicKey);

    impl Signer for OfflineSigner {
        fn public_key(&self) -> PublicKey {
            self.0
        }

        fn signature(&self, _: &Event) -> fava_signer::SignFuture {
            Box::pin(std::future::pending())
        }
    }

    /// A session holding one signed event, and its object.
    async fn signed_event(session: &mut Session) -> (ObjectId, PublicKey) {
        let author = session.add_signer(std::sync::Arc::new(LocalSigner::generate()));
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

    fn text(objects: &EventObjects, id: ObjectId) -> String {
        objects.inspect(id).unwrap().render()
    }

    #[test]
    fn a_draft_inspects_as_its_seven_fields() {
        let (objects, id) = objects();
        assert_eq!(
            text(&objects, id),
            r#"{"content":"","created_at":null,"id":null,"kind":null,"pubkey":null,"sig":null,"tags":[]}"#
        );
    }

    #[test]
    fn a_finished_event_becomes_a_fresh_draft_and_a_draft_is_kept_as_it_is() {
        let (mut objects, id) = objects();
        let draft = EventBuilder::new()
            .kind(1)
            .created_at(Timestamp::from_secs(7));
        objects.0.insert(id, EventObject::Draft(draft));
        let kept = objects.draft(id).unwrap().finalize(account()).unwrap();
        assert_eq!(kept.kind, Kind::TEXT_NOTE);
        assert_eq!(kept.created_at, Timestamp::from_secs(7));

        let finished = EventBuilder::new()
            .kind(1)
            .content("hi")
            .created_at(Timestamp::from_secs(7))
            .finalize(account())
            .unwrap();
        objects.0.insert(id, EventObject::Event(finished.clone()));
        let fresh = objects.draft(id).unwrap().finalize(account()).unwrap();
        assert_eq!(fresh.content, "hi");
        assert_ne!(fresh.pubkey, finished.pubkey);
        assert_ne!(fresh.created_at, finished.created_at);
    }

    #[tokio::test]
    async fn a_timed_out_signing_leaves_the_draft_as_it_was() {
        let mut session = Session::new::<Mount>().unwrap();
        // An offline remote signer: its sign request stays pending.
        let waiting = session.add_signer(std::sync::Arc::new(OfflineSigner(account())));
        let id = session.new_object::<EventObjects>();
        let draft = EventBuilder::new().kind(1).content("keep me");
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(draft));
        let before = text(session.state::<EventObjects>(), id);

        let attempt = tokio::time::timeout(
            Duration::from_millis(50),
            sign(&mut session, id, Some(waiting)),
        )
        .await;

        assert!(attempt.is_err(), "signing should still be waiting");
        assert!(matches!(
            session.state::<EventObjects>().get(id),
            Ok(EventObject::Draft(_))
        ));
        assert_eq!(text(session.state::<EventObjects>(), id), before);
    }

    #[tokio::test]
    async fn signing_a_finished_event_as_another_account_derives_a_fresh_event() {
        let mut session = Session::new::<Mount>().unwrap();
        let signer = LocalSigner::generate();
        let author = session.add_signer(std::sync::Arc::new(signer));
        let other = session.add_signer(std::sync::Arc::new(LocalSigner::generate()));
        let id = session.new_object::<EventObjects>();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Draft(EventBuilder::new().kind(1)));
        sign(&mut session, id, Some(author)).await.unwrap();
        // `Scoped::sign` wipes the author, time, id and signature of a finished event.
        sign(&mut session, id, Some(other)).await.unwrap();
        let event = current(&mut session, id);
        assert_eq!(event.pubkey, other);
        assert_eq!(event.verify(), Ok(()));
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
    async fn signing_a_finished_event_without_an_account_fails_with_no_signer() {
        let mut session = Session::new::<Mount>().unwrap();
        let id = session.new_object::<EventObjects>();
        let finished = EventBuilder::new().kind(1).finalize(account()).unwrap();
        session
            .state::<EventObjects>()
            .0
            .insert(id, EventObject::Event(finished.clone()));
        let error = sign(&mut session, id, None).await.unwrap_err();
        assert_eq!(error.message(), "NoSigner");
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
        assert_eq!(error.message(), "NoSigner");
        assert!(matches!(
            session.state::<EventObjects>().get(id),
            Ok(EventObject::Draft(_))
        ));
        assert_eq!(text(session.state::<EventObjects>(), id), before);
    }

    /// Attaches a signer and makes it the default scope's account.
    fn default_account(session: &mut Session) -> PublicKey {
        let signer = std::sync::Arc::new(LocalSigner::generate());
        let default = session.add_signer(signer.clone());
        session.fava().apply(Scope::new().with_signer(signer));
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
        let named = session.add_signer(std::sync::Arc::new(LocalSigner::generate()));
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
