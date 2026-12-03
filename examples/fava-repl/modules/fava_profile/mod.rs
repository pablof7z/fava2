//! The live kind-0 profile and the draft for editing it.

mod profile_card;

use std::any::Any;
use std::sync::Arc;

use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_profile::{FavaProfile, Profile};

use super::{native, objects::app, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Latest;
use crate::value::{AppObject, LiveView, Value};
use profile_card::{LiveProfileCard, ProfileCard};

pub fn fava_profile() -> Module {
    Module::new("fava_profile")
        .with_extension(TypeBinding::new(
            "Fava",
            vec![
                Function::sync(
                    "profile",
                    Some(Receiver::Ref),
                    params![("key", "PublicKey")],
                    "fn profile(&self, key: PublicKey) -> LatestQuery<Profile>",
                    "A lazy read of this key's newest kind-0 profile. Chain options and call `.start()` (or `.start().live()`).",
                    |call| {
                        let key = call.public_key(0)?;
                        let query = this!(call, Fava).profile(key);
                        Ok(native!(
                            LatestQuery,
                            Latest::new(query, move |live| {
                                let live = Arc::new(live);
                                let card = LiveProfileCard::new(key, Arc::downgrade(&live));
                                let read_live = Arc::clone(&live);
                                let watch_live = live;
                                LiveView::changing(
                                    move || {
                                        read_live
                                            .snapshot()
                                            .as_ref()
                                            .clone()
                                            .map_or(Value::Null, |profile| app(ProfileDraft(profile)))
                                    },
                                    move || vec![watch_live.changes()],
                                )
                                .with_widget(card)
                            })
                        ))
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
        .with_type(
            TypeBinding::new(
                "Profile",
                vec![
                    Function::sync(
                        "new",
                        None,
                        params![],
                        "pub fn new() -> Self",
                        "An empty kind-0 profile draft.",
                        |_| Ok(app(ProfileDraft(Profile::new()))),
                    ),
                    Function::sync(
                        "from",
                        None,
                        params![("event", "&Event")],
                        "fn from(event: &Event) -> Self",
                        "Start a profile draft from an existing event, forcing kind 0 and leaving signing fields unset.",
                        |call| Ok(app(ProfileDraft(Profile::from(call.event(0)?)))),
                    ),
                    Function::sync(
                        "name_to_show",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn name_to_show(&self) -> Option<String>",
                        "The name to display: `display_name`, else `name`, skipping blank values.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .name_to_show()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "name",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn name(&self) -> Option<String>",
                        "The `name` field as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .name()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "display_name",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn display_name(&self) -> Option<String>",
                        "The `display_name` field as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .display_name()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "about",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn about(&self) -> Option<String>",
                        "The profile bio.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .about()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "picture",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn picture(&self) -> Option<String>",
                        "The `picture` URL as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .picture()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "banner",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn banner(&self) -> Option<String>",
                        "The `banner` URL as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .banner()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "website",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn website(&self) -> Option<String>",
                        "The `website` URL as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .website()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "nip05",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn nip05(&self) -> Option<String>",
                        "The `nip05` identifier as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .nip05()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "lud16",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn lud16(&self) -> Option<String>",
                        "The `lud16` Lightning address as text.",
                        |call| {
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .lud16()
                                .map_or(Value::Null, Value::Text))
                        },
                    ),
                    Function::sync(
                        "get",
                        Some(Receiver::Ref),
                        params![("key", "&str")],
                        "pub fn get(&self, key: &str) -> Option<Value>",
                        "Read any profile key, preferring the first matching tag over the JSON content.",
                        |call| {
                            let key = call.convert(0, convert::text)?;
                            Ok(call
                                .app::<ProfileDraft>()?
                                .0
                                .get(&key)
                                .map_or(Value::Null, Value::from_json))
                        },
                    ),
                    Function::sync(
                        "set_name",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_name(self, value: impl Into<String>) -> Self",
                        "Set the `name` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_name(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_display_name",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_display_name(self, value: impl Into<String>) -> Self",
                        "Set the `display_name` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_display_name(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_about",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_about(self, value: impl Into<String>) -> Self",
                        "Set the `about` bio field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_about(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_picture",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_picture(self, value: impl Into<String>) -> Self",
                        "Set the `picture` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_picture(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_banner",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_banner(self, value: impl Into<String>) -> Self",
                        "Set the `banner` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_banner(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_website",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_website(self, value: impl Into<String>) -> Self",
                        "Set the `website` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_website(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_nip05",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_nip05(self, value: impl Into<String>) -> Self",
                        "Set the `nip05` field, completing a bare domain to `_@domain`.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_nip05(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set_lud16",
                        Some(Receiver::Value),
                        params![("value", "impl Into<String>")],
                        "pub fn set_lud16(self, value: impl Into<String>) -> Self",
                        "Set the `lud16` field.",
                        |call| {
                            let value = call.convert(0, convert::text)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set_lud16(value),
                            )))
                        },
                    ),
                    Function::sync(
                        "set",
                        Some(Receiver::Value),
                        params![("key", "impl Into<String>"), ("value", "impl Into<Value>")],
                        "pub fn set(self, key: impl Into<String>, value: impl Into<Value>) -> Self",
                        "Set any profile key in both JSON content and tags.",
                        |call| {
                            let key = call.convert(0, convert::text)?;
                            let value = convert::json(call.arg(1));
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().set(key, value),
                            )))
                        },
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
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().pubkey(key),
                            )))
                        },
                    ),
                    Function::sync(
                        "created_at",
                        Some(Receiver::Value),
                        params![("created_at", "Timestamp")],
                        "fn created_at(self, created_at: Timestamp) -> Self",
                        "Set the creation time; finalization uses the current time otherwise.",
                        |call| {
                            let created_at = call.convert(0, convert::timestamp)?;
                            Ok(app(ProfileDraft(
                                call.app::<ProfileDraft>()?.0.clone().created_at(created_at),
                            )))
                        },
                    ),
                ],
            )
            .with_widget(ProfileCard),
        )
}

pub(crate) struct ProfileDraft(pub(crate) Profile);

impl AppObject for ProfileDraft {
    fn type_name(&self) -> &'static str {
        "Profile"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::to_value(self.0.event_builder()).expect("a draft serializes")
    }

    fn builder(&self) -> Option<EventBuilder> {
        Some(self.0.clone().into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
