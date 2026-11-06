//! `fava_event_builder`: `EventBuilder`.

use fava_event_builder::{Draft, EventBuilder};

use super::{native, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};

pub fn fava_event_builder() -> Module {
    Module {
        name: "fava_event_builder",
        extensions: Vec::new(),
        types: vec![TypeBinding {
            name: "EventBuilder",
            widget: None,
            functions: vec![
                Function::sync(
                    "new",
                    None,
                    params![],
                    "pub fn new() -> Self",
                    "Starts a draft with empty content, no tags, and every other field unset.",
                    |_| Ok(native!(Builder, EventBuilder::new())),
                ),
                Function::sync(
                    "try_from",
                    None,
                    params![("object", "serde_json::Value")],
                    "fn try_from(object: serde_json::Value) -> Result<Self, serde_json::Error>",
                    "A draft from a JSON object: id, pubkey, created_at, kind, tags, content and sig; null leaves a field unset.",
                    |call| {
                        EventBuilder::try_from(convert::json(call.arg(0)))
                            .map(|builder| native!(Builder, builder))
                            .map_err(|error| Failure::call(&error))
                    },
                ),
                Function::sync(
                    "from",
                    None,
                    params![("event", "&Event")],
                    "fn from(event: &Event) -> Self",
                    "A draft with the event's kind, tags and content; its id, author, creation time and signature are unset.",
                    |call| Ok(native!(Builder, EventBuilder::from(call.event(0)?))),
                ),
                Function::sync(
                    "id",
                    Some(Receiver::Value),
                    params![("id", "EventId")],
                    "fn id(self, id: EventId) -> Self",
                    "Sets the id; finalization keeps it instead of computing the hash of the fields.",
                    |call| {
                        let id = call.convert(0, convert::event_id)?;
                        Ok(native!(Builder, this!(call, Builder).clone().id(id)))
                    },
                ),
                Function::sync(
                    "pubkey",
                    Some(Receiver::Value),
                    params![("pubkey", "PublicKey")],
                    "fn pubkey(self, pubkey: PublicKey) -> Self",
                    "Sets the author; finalization keeps it instead of the public key it is given.",
                    |call| {
                        let key = call.public_key(0)?;
                        Ok(native!(Builder, this!(call, Builder).clone().pubkey(key)))
                    },
                ),
                Function::sync(
                    "sig",
                    Some(Receiver::Value),
                    params![("sig", "Signature")],
                    "fn sig(self, sig: Signature) -> Self",
                    "Sets the signature; finalization keeps it as it is and never checks it.",
                    |call| {
                        let sig = call.convert(0, convert::signature)?;
                        Ok(native!(Builder, this!(call, Builder).clone().sig(sig)))
                    },
                ),
                Function::sync(
                    "reply",
                    None,
                    params![("parent", "&Event")],
                    "pub fn reply(parent: &Event) -> Self",
                    "A reply to parent, tagged for its kind: NIP-10 for a kind 1 note, a NIP-22 comment otherwise.",
                    |call| Ok(native!(Builder, EventBuilder::reply(call.event(0)?))),
                ),
                Function::sync(
                    "kind",
                    Some(Receiver::Value),
                    params![("kind", "u16")],
                    "fn kind(self, kind: u16) -> Self",
                    "Sets the event kind.",
                    |call| {
                        let kind = call.convert(0, convert::kind)?;
                        Ok(native!(Builder, this!(call, Builder).clone().kind(kind)))
                    },
                ),
                Function::sync(
                    "set_content",
                    Some(Receiver::Value),
                    params![("content", "impl Into<Content>")],
                    "fn set_content(self, content: impl Into<Content>) -> Self",
                    "Sets the content text.",
                    |call| {
                        let content = call.convert(0, convert::content)?;
                        Ok(native!(
                            Builder,
                            this!(call, Builder).clone().set_content(content)
                        ))
                    },
                ),
                Function::sync(
                    "tag",
                    Some(Receiver::Value),
                    params![("tag", "Tag")],
                    "fn tag(self, tag: Tag) -> Self",
                    "Appends one tag.",
                    |call| {
                        let tag = call.convert(0, convert::tag)?;
                        Ok(native!(Builder, this!(call, Builder).clone().tag(tag)))
                    },
                ),
                Function::sync(
                    "add_tags",
                    Some(Receiver::Value),
                    params![("tags", "impl IntoIterator<Item = Tag>")],
                    "fn add_tags(self, tags: impl IntoIterator<Item = Tag>) -> Self",
                    "Appends tags in order.",
                    |call| {
                        let tags = call.convert(0, |value| convert::list(value, convert::tag))?;
                        Ok(native!(
                            Builder,
                            this!(call, Builder).clone().add_tags(tags)
                        ))
                    },
                ),
                Function::sync(
                    "tag_pubkey",
                    Some(Receiver::Value),
                    params![("pubkey", "PublicKey")],
                    "fn tag_pubkey(self, pubkey: PublicKey) -> Self",
                    "Appends [\"p\", <hex>] unless the draft already has a p row for that key.",
                    |call| {
                        let key = call.public_key(0)?;
                        Ok(native!(
                            Builder,
                            this!(call, Builder).clone().tag_pubkey(key)
                        ))
                    },
                ),
                Function::sync(
                    "tag_event",
                    Some(Receiver::Value),
                    params![("event", "&Event")],
                    "fn tag_event(self, event: &Event) -> Self",
                    "Tags another event: its coordinate when replaceable or addressable, an e row, and a p row for its author.",
                    |call| {
                        let event = call.event(0)?;
                        Ok(native!(
                            Builder,
                            this!(call, Builder).clone().tag_event(event)
                        ))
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
                        Ok(native!(
                            Builder,
                            this!(call, Builder).clone().created_at(created_at)
                        ))
                    },
                ),
                Function::sync(
                    "finalize",
                    Some(Receiver::Ref),
                    params![("pubkey", "PublicKey")],
                    "pub fn finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError>",
                    "Builds an unsigned event for pubkey, leaving the draft available for further edits.",
                    |call| {
                        let key = call.public_key(0)?;
                        this!(call, Builder)
                            .finalize(key)
                            .map(|event| native!(Event, event))
                            .map_err(|error| Failure::call(&error))
                    },
                ),
            ],
        }],
        functions: Vec::new(),
    }
}
