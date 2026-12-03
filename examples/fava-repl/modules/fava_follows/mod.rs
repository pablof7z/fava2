//! `fava_follows`: `follows`, the live set of keys an author follows, and `FollowList`, the edits
//! of a NIP-02 follow list.

use std::any::Any;
use std::sync::Arc;

use fava_event_builder::EventBuilderExt;
use fava_follows::{FavaFollows, FollowList, followed_keys};

use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::query::{Mapping, Query};
use crate::value::{AppObject, Native, Value};

pub fn fava_follows() -> Module {
    Module::new("fava_follows")
        // `FavaFollows` puts `follows` on `Fava`, as the extension trait does in Rust.
        .with_extension(TypeBinding::new(
            "Fava",
            vec![Function::sync(
                "follows",
                Some(Receiver::Ref),
                params![("authors", "impl Values<PublicKey>")],
                "fn follows(&self, authors: impl Values<PublicKey>) -> LiveQuery<PublicKey>",
                "The keys named by the current kind-3 contact lists of authors, as a query: a key joins when an author follows it and leaves when the author's newest list drops it. Put it in a filter field (`{ kinds: 1, authors: $fava.follows($me) }`) and the subscription that reads the filter runs it under its own session and relay settings; `.start()` it to read the set (`.live`). authors is a key, a list of keys, or a Live of keys (`$fava.current_pubkey()`). Routing decides where the lists are asked; a list published through `$fava` is known at once.",
                |call| {
                    let fava = this!(call, Fava);
                    let authors =
                        call.convert(0, |value| convert::values(value, convert::public_key))?;
                    Ok(native!(
                        LiveQuery,
                        Query::keys(authors.apply(|parts| fava.follows(parts)))
                    ))
                },
            )],
        ))
        .function(Function::mapping(
            "followed_keys",
            params![("event", "&Event")],
            "pub fn followed_keys(event: &Event) -> Vec<PublicKey>",
            "The keys named by the event's readable `p` rows of a kind-3 contact list; nothing for any other kind. Passed by name to `flat_map`.",
            Mapping::keys(followed_keys),
        ))
        .with_type(TypeBinding::new(
        "FollowList",
        vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub fn new() -> Self",
                "An empty kind-3 list: the first contact list when none exists.",
                |_| Ok(list(FollowList::new())),
            ),
            Function::sync(
                "from",
                None,
                params![("event", "&Event")],
                "fn from(event: &Event) -> Self",
                "The list to edit from an existing contact list: its content and every tag, with the author, creation time, id and signature unset.",
                |call| Ok(list(FollowList::from(call.event(0)?))),
            ),
            Function::sync(
                "follow",
                Some(Receiver::Value),
                params![("key", "PublicKey")],
                "pub fn follow(self, key: PublicKey) -> Self",
                "Appends [\"p\", key] at the end unless the list already has a row for the key.",
                |call| {
                    let key = call.public_key(0)?;
                    Ok(list(call.app::<Listed>()?.0.clone().follow(key)))
                },
            ),
            Function::sync(
                "unfollow",
                Some(Receiver::Value),
                params![("key", "PublicKey")],
                "pub fn unfollow(self, key: PublicKey) -> Self",
                "Removes every p row for the key, hinted ones included; every other row and the content stay.",
                |call| {
                    let key = call.public_key(0)?;
                    Ok(list(call.app::<Listed>()?.0.clone().unfollow(key)))
                },
            ),
            Function::sync(
                "created_at",
                Some(Receiver::Value),
                params![("created_at", "Timestamp")],
                "fn created_at(self, created_at: Timestamp) -> Self",
                "Sets the creation time; finalization uses the current time otherwise.",
                |call| {
                    let created_at = call.convert(0, convert::timestamp)?;
                    Ok(list(call.app::<Listed>()?.0.clone().created_at(created_at)))
                },
            ),
        ],
    ))
}

/// A `FollowList` the session holds.
struct Listed(FollowList);

fn list(list: FollowList) -> Value {
    Value::Native(Native::App(Arc::new(Listed(list))))
}

impl AppObject for Listed {
    fn type_name(&self) -> &'static str {
        "FollowList"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::to_value(self.0.event_builder()).expect("a draft serializes")
    }

    fn builder(&self) -> Option<fava_event_builder::EventBuilder> {
        Some(self.0.clone().into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
