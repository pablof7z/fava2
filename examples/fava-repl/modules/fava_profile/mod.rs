//! The live kind-0 profile and the draft for editing it.

use std::any::Any;

use fava_event_builder::{Draft, EventBuilder};
use fava_profile::{FavaProfile, Profile};

use super::{native, objects::app, params, this};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Value};

pub fn fava_profile() -> Module {
    Module::new("fava_profile")
        .with_extension(TypeBinding::new(
            "Fava",
            vec![
                Function::sync(
                    "profile",
                    Some(Receiver::Ref),
                    params![("key", "PublicKey")],
                    "fn profile(&self, key: PublicKey) -> Live<Option<Profile>>",
                    "The best known profile for this key. Starts a routed kind-0 read.",
                    |call| {
                        let profile = this!(call, Fava).profile(call.public_key(0)?);
                        Ok(native!(Live, LiveView::new(profile, |profile| {
                            profile.clone().map_or(Value::Null, |profile| app(ProfileDraft(profile)))
                        })))
                    },
                ),
                Function::asynchronous(
                    "profile_for_edit",
                    Some(Receiver::Ref),
                    params![("key", "PublicKey")],
                    "REPL only: async fn profile_for_edit(&self, key: PublicKey) -> Profile",
                    "Load the best known profile, or a blank draft after a routed read confirms no profile.",
                    |call| async move {
                        let fava = this!(call, Fava);
                        let key = call.public_key(0)?;
                        let profile = fava_profile::profile_for_edit(fava, key)
                            .await
                            .map_err(|error| Failure::repl(error.to_string()))?;
                        Ok(app(ProfileDraft(profile)))
                    },
                ),
            ],
        ))
        .with_type(TypeBinding::new(
            "Profile",
            vec![
                Function::sync(
                    "name",
                    Some(Receiver::Ref),
                    params![],
                    "fn name(&self) -> Option<String>",
                    "The name shown in a profile.",
                    |call| Ok(call.app::<ProfileDraft>()?.0.name().map_or(Value::Null, Value::Text)),
                ),
                Function::sync(
                    "about",
                    Some(Receiver::Ref),
                    params![],
                    "fn about(&self) -> Option<String>",
                    "The profile bio.",
                    |call| Ok(call.app::<ProfileDraft>()?.0.about().map_or(Value::Null, Value::Text)),
                ),
                Function::sync(
                    "set_fields",
                    Some(Receiver::Value),
                    params![("fields", "Object")],
                    "REPL only: fn set_fields(self, fields: Object) -> Profile",
                    "Apply each supplied key using the profile setter, leaving omitted fields unchanged.",
                    |call| {
                        let Value::Object(fields) = call.arg(0) else {
                            return Err(Failure::repl("Profile fields must be an object."));
                        };
                        let mut profile = call.app::<ProfileDraft>()?.0.clone();
                        for (key, value) in fields {
                            profile = profile.set(key, value.to_json());
                        }
                        Ok(app(ProfileDraft(profile)))
                    },
                ),
                Function::sync(
                    "pubkey",
                    Some(Receiver::Value),
                    params![("key", "PublicKey")],
                    "fn pubkey(self, key: PublicKey) -> Self",
                    "Set the draft's author. Ordinary publishing requires a signer for the same key.",
                    |call| {
                        let key = call.public_key(0)?;
                        Ok(app(ProfileDraft(call.app::<ProfileDraft>()?.0.clone().pubkey(key))))
                    },
                ),
            ],
        ))
}

struct ProfileDraft(Profile);

impl AppObject for ProfileDraft {
    fn type_name(&self) -> &'static str {
        "Profile"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::to_value(self.0.draft_ref()).expect("a draft serializes")
    }

    fn builder(&self) -> Option<EventBuilder> {
        Some(self.0.clone().into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
