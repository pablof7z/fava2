//! Thin NIP-29 handle forwards using the REPL's ordinary native builders and live values.

use std::any::Any;

use fava_simple_groups::{SimpleGroup, SimpleGroupMetadata, SimpleGroupPublish};
use serde_json::json;

use super::objects::app;
use super::{native, params};
use crate::collect::Subscribing;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Latest;
use crate::value::{AppObject, LiveView, Value};

mod drafts;
mod group_list;
mod hosted_groups;
mod lists;
mod management;
mod queries;
#[cfg(test)]
mod replay;

pub fn fava_simple_groups() -> Module {
    queries::register(Module::new("fava_simple_groups"))
        .with_type(group_type())
        .with_type(group_list::binding())
        .function(hosted_groups::function())
        .with_type(lists::binding())
        .with_type(management::metadata_edit_type())
        .with_extension(TypeBinding::new("Vec", vec![Function::sync(
            "publish",
            Some(Receiver::Ref),
            params![
                ("fava", "&Fava"),
                ("draft", "impl EventBuilderExt + Into<EventBuilder>")
            ],
            "fn publish(&self, fava: &Fava, draft: impl EventBuilderExt + Into<EventBuilder>) -> PublishBuilder",
            "Publishes one draft into the simple-group handles in this collection, through their native relay union.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let draft = call.convert(1, convert::builder)?;
                let Some(Value::List(values)) = &call.this else {
                    return Err(Failure::repl("expected a list of SimpleGroup handles"));
                };
                let groups: Vec<_> = values.iter().map(|value| {
                    convert::app_object::<Group>(value, "SimpleGroup").map(|group| &group.0)
                }).collect::<Result<_, _>>().map_err(Failure::repl)?;
                Ok(native!(PublishBuilder, Box::new(groups.publish(fava, draft))))
            },
        )]))
        .with_type(TypeBinding::new(
            "SimpleGroupMetadata",
            vec![Function::sync(
                "from_event",
                None,
                params![("event", "&Event")],
                "pub fn from_event(event: &Event) -> Option<Self>",
                "Decodes a selected metadata event and retains every original row.",
                |call| Ok(metadata(SimpleGroupMetadata::from_event(call.event(0)?))),
            )],
        ))
}

fn group_type() -> TypeBinding {
    let mut functions = vec![
        Function::sync(
            "new",
            None,
            params![
                ("id", "impl Into<String>"),
                ("relays", "impl IntoIterator<Item = impl AsRef<str>>")
            ],
            "pub fn new(id: impl Into<String>, relays: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Self, ParseError>",
            "A nonempty group id and a collection of relay URL strings.",
            |call| {
                let id = call.convert(0, convert::text)?;
                let relays = call.convert(1, |value| convert::list(value, convert::text))?;
                SimpleGroup::new(id, relays)
                    .map(group)
                    .map_err(|error| Failure::call(&error))
            },
        ),
        Function::sync(
            "id",
            Some(Receiver::Ref),
            params![],
            "pub fn id(&self) -> &str",
            "The group's id.",
            |call| Ok(Value::Text(call.app::<Group>()?.0.id().to_owned())),
        ),
        Function::sync(
            "relays",
            Some(Receiver::Ref),
            params![],
            "pub fn relays(&self) -> &[RelayUrl]",
            "The group's selected relays, in supplied order.",
            |call| {
                Ok(Value::List(
                    call.app::<Group>()?
                        .0
                        .relays()
                        .iter()
                        .map(|relay| Value::Text(relay.to_string()))
                        .collect(),
                ))
            },
        ),
        Function::sync(
            "publish",
            Some(Receiver::Ref),
            params![
                ("fava", "&Fava"),
                ("draft", "impl EventBuilderExt + Into<EventBuilder>")
            ],
            "fn publish(&self, fava: &Fava, draft: impl EventBuilderExt + Into<EventBuilder>) -> PublishBuilder",
            "Adds the group's h row to a draft and returns the native publication builder for its relays.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let draft = call.convert(1, convert::builder)?;
                Ok(native!(
                    PublishBuilder,
                    Box::new(call.app::<Group>()?.0.publish(fava, draft))
                ))
            },
        ),
        Function::sync(
            "content_subscribe",
            Some(Receiver::Ref),
            params![
                ("fava", "&Fava"),
                ("configure", "impl FnOnce(Filter) -> Filter")
            ],
            "pub fn content_subscribe(&self, fava: &Fava, configure: impl FnOnce(Filter) -> Filter) -> SubscribeBuilder",
            "A native content subscription description. The REPL supplies configuration as a record, applied to the group's fresh filter: { kinds: 9, limit: 50 }.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let config = call.convert(1, convert::filter_configuration)?;
                let builder = call
                    .app::<Group>()?
                    .0
                    .content_subscribe(fava, |filter| config.apply(filter));
                Ok(native!(
                    SubscribeBuilder,
                    Box::new(Subscribing::from_builder(builder))
                ))
            },
        ),
        Function::sync(
            "metadata",
            Some(Receiver::Ref),
            params![("fava", "&Fava")],
            "pub fn metadata(&self, fava: &Fava) -> LatestQuery<SimpleGroupMetadata>",
            "A lazy read of this group's newest metadata by `(created_at, id)`. Chain options and call `.start()` (or `.start().live()`).",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let query = call.app::<Group>()?.0.metadata(fava);
                Ok(native!(
                    LatestQuery,
                    Latest::new(query, |live| {
                        LiveView::new(live, |value| metadata(value.clone()))
                    })
                ))
            },
        ),
    ];
    functions.extend(management::functions());
    functions.extend(queries::handle_functions());
    TypeBinding::new("SimpleGroup", functions)
}

struct Group(SimpleGroup);

fn group(value: SimpleGroup) -> Value {
    app(Group(value))
}

impl AppObject for Group {
    fn type_name(&self) -> &'static str {
        "SimpleGroup"
    }

    fn render(&self) -> serde_json::Value {
        json!({ "id": self.0.id(), "relays": self.0.relays() })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Metadata(SimpleGroupMetadata);

fn metadata(value: Option<SimpleGroupMetadata>) -> Value {
    value.map_or(Value::Null, |value| app(Metadata(value)))
}

impl AppObject for Metadata {
    fn type_name(&self) -> &'static str {
        "SimpleGroupMetadata"
    }

    fn render(&self) -> serde_json::Value {
        json!({
            "id": self.0.id,
            "name": self.0.name,
            "picture": self.0.picture,
            "banner": self.0.banner,
            "about": self.0.about,
            "private": self.0.private,
            "restricted": self.0.restricted,
            "hidden": self.0.hidden,
            "closed": self.0.closed,
            "livekit": self.0.livekit,
            "supported_kinds": self.0.supported_kinds,
            "parent": self.0.parent,
            "children": self.0.children,
            "tags": self.0.tags,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
