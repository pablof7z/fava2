use std::any::Any;

use fava_event_builder::{EventBuilder, EventBuilderExt};

use crate::bindings::objects::app;
use crate::bindings::params;
use crate::convert;
use crate::module::{Function, Receiver};
use crate::value::{AppObject, Value};

pub(super) struct Held<T> {
    pub(super) value: T,
    name: &'static str,
}

pub(super) fn held<T>(name: &'static str, value: T) -> Value
where
    T: EventBuilderExt + Clone + Into<EventBuilder> + Send + Sync + 'static,
{
    app(Held { name, value })
}

impl<T> AppObject for Held<T>
where
    T: EventBuilderExt + Clone + Into<EventBuilder> + Send + Sync + 'static,
{
    fn type_name(&self) -> &'static str {
        self.name
    }
    fn render(&self) -> serde_json::Value {
        serde_json::to_value(self.value.event_builder()).expect("a draft serializes")
    }
    fn builder(&self) -> Option<EventBuilder> {
        Some(self.value.clone().into())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(super) fn methods<T>(wrap: fn(T) -> Value) -> Vec<Function>
where
    T: EventBuilderExt + Clone + Into<EventBuilder> + Send + Sync + 'static,
{
    vec![
        Function::sync(
            "created_at",
            Some(Receiver::Value),
            params![("created_at", "Timestamp")],
            "fn created_at(self, created_at: Timestamp) -> Self",
            "Sets the draft's creation time.",
            move |call| {
                let time = call.convert(0, convert::timestamp)?;
                Ok(wrap(call.app::<Held<T>>()?.value.clone().created_at(time)))
            },
        ),
        Function::sync(
            "set_content",
            Some(Receiver::Value),
            params![("content", "impl Into<Content>")],
            "fn set_content(self, content: impl Into<Content>) -> Self",
            "Sets the draft's content.",
            move |call| {
                let content = call.convert(0, convert::content)?;
                Ok(wrap(
                    call.app::<Held<T>>()?.value.clone().set_content(content),
                ))
            },
        ),
        Function::sync(
            "tag",
            Some(Receiver::Value),
            params![("tag", "Tag")],
            "fn tag(self, tag: Tag) -> Self",
            "Appends one tag to the draft.",
            move |call| {
                let tag = call.convert(0, convert::tag)?;
                Ok(wrap(call.app::<Held<T>>()?.value.clone().tag(tag)))
            },
        ),
    ]
}
