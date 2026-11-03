//! `fava_follows`: `follows`, the live set of keys an author follows, and `FollowList`, the edits
//! of a NIP-02 follow list.

use std::any::Any;
use std::sync::Arc;

use fava_event_builder::Draft;
use fava_follows::{FollowList, followed_keys, follows};

use super::{native, params};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::{Mapping, Query};
use crate::value::{AppObject, Native, Value};

pub fn fava_follows() -> Module {
    Module::new("fava_follows")
        .function(Function::sync(
            "follows",
            None,
            params![("fava", "&Fava"), ("authors", "impl Values<PublicKey>")],
            "pub fn follows(fava: &Fava, authors: impl Values<PublicKey>) -> LiveQuery<PublicKey>",
            "The keys named by the current kind-3 contact lists of authors, as a query: a key joins when an author follows it and leaves when the author's newest list drops it. Put it in a filter field (`{ kinds: 1, authors: follows($fava, $me) }`) and the subscription that reads the filter runs it under its own session and relay settings; `.start()` it to read the set (`.live`). authors is a key, a list of keys, or a Live of keys (`$fava.current_pubkey()`). Routing decides where the lists are asked; a list published through `$fava` is known at once.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let authors =
                    call.convert(1, |value| convert::values(value, convert::public_key))?;
                Ok(native!(
                    LiveQuery,
                    Query::Keys(
                        authors.apply(|live| follows(fava, live), |query| follows(fava, query))
                    )
                ))
            },
        ))
        .function(Function::mapping(
            "followed_keys",
            params![("event", "&Event")],
            "pub fn followed_keys(event: &Event) -> Vec<PublicKey>",
            "The keys named by the event's readable `p` rows of a kind-3 contact list; nothing for any other kind. Passed by name to `flat_map`.",
            Mapping::Keys(followed_keys),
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
            Function::asynchronous(
                "finalize",
                Some(Receiver::Ref),
                params![("signer", "Option<&Arc<dyn Signer>>")],
                "pub async fn finalize(&self, signer: Option<&Arc<dyn Signer>>) -> Result<Event, fava_nip51::Error>",
                "Builds the unsigned kind-3 event authored by the signer's public key (a LocalSigner here, null for none); publish it to have the scope sign it.",
                |call| async move {
                    let signer =
                        call.convert(0, |value| convert::optional(value, convert::signer))?;
                    call.app::<Listed>()?
                        .0
                        .finalize(signer.as_ref())
                        .await
                        .map(|event| Value::Native(Native::Event(Box::new(event))))
                        .map_err(|error| Failure::call(&error))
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
        let mut list = self.0.clone();
        serde_json::to_value(&*list.draft()).expect("a draft serializes")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
