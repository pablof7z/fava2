use fava_event_builder::EventBuilder;
use fava_primitives::Coordinate;
use fava_simple_groups::{SimpleGroup, SimpleGroupMetadataEdit, SimpleGroupPin};

use crate::bindings::{native, params};
use crate::convert;
use crate::module::{Function, Receiver, TypeBinding};
use crate::value::Value;

use super::drafts::{self, Held};
use super::{Group, Metadata};

pub(super) fn functions() -> Vec<Function> {
    let mut functions = vec![
        Function::sync(
            "put_user",
            Some(Receiver::Ref),
            params![
                ("user", "PublicKey"),
                ("roles", "impl IntoIterator<Item = impl Into<String>>")
            ],
            "pub fn put_user(&self, user: PublicKey, roles: impl IntoIterator<Item = impl Into<String>>) -> EventBuilder",
            "Builds a member/role assignment; relay policy decides whether its author may apply it.",
            |call| {
                let user = call.public_key(0)?;
                let roles = call.convert(1, |value| convert::list(value, convert::text))?;
                Ok(native!(
                    Builder,
                    call.app::<Group>()?.0.put_user(user, roles)
                ))
            },
        ),
        Function::sync(
            "remove_user",
            Some(Receiver::Ref),
            params![("user", "PublicKey")],
            "pub fn remove_user(&self, user: PublicKey) -> EventBuilder",
            "Builds a removal request.",
            |call| {
                Ok(native!(
                    Builder,
                    call.app::<Group>()?.0.remove_user(call.public_key(0)?)
                ))
            },
        ),
        Function::sync(
            "delete_event",
            Some(Receiver::Ref),
            params![("id", "EventId")],
            "pub fn delete_event(&self, id: EventId) -> EventBuilder",
            "Builds a group-event deletion request.",
            |call| {
                Ok(native!(
                    Builder,
                    call.app::<Group>()?.0.delete_event(call.event_id(0)?)
                ))
            },
        ),
        Function::sync(
            "create_invite",
            Some(Receiver::Ref),
            params![("code", "impl Into<String>")],
            "pub fn create_invite(&self, code: impl Into<String>) -> EventBuilder",
            "Builds an invite-code request.",
            |call| {
                Ok(native!(
                    Builder,
                    call.app::<Group>()?
                        .0
                        .create_invite(call.convert(0, convert::text)?)
                ))
            },
        ),
        Function::sync(
            "join_request",
            Some(Receiver::Ref),
            params![("code", "Option<&str>")],
            "pub fn join_request(&self, code: Option<&str>) -> EventBuilder",
            "Builds a join request; null supplies no invite code.",
            |call| {
                let code = call.convert(0, |value| convert::optional(value, convert::text))?;
                Ok(native!(
                    Builder,
                    call.app::<Group>()?.0.join_request(code.as_deref())
                ))
            },
        ),
        Function::sync(
            "update_pin_list",
            Some(Receiver::Ref),
            params![("pins", "impl IntoIterator<Item = SimpleGroupPin>")],
            "pub fn update_pin_list(&self, pins: impl IntoIterator<Item = SimpleGroupPin>) -> EventBuilder",
            "Builds the full ordered pin list from event ids or coordinate strings; [] clears it.",
            |call| {
                let pins = call.convert(0, |value| {
                    convert::list(value, |value| {
                        convert::event_id(value)
                            .map(SimpleGroupPin::from)
                            .or_else(|_| {
                                convert::text(value)?
                                    .parse::<Coordinate>()
                                    .map(SimpleGroupPin::from)
                                    .map_err(|error| error.to_string())
                            })
                    })
                })?;
                Ok(native!(
                    Builder,
                    call.app::<Group>()?.0.update_pin_list(pins)
                ))
            },
        ),
        Function::sync(
            "edit_metadata",
            Some(Receiver::Ref),
            params![("current", "Option<&SimpleGroupMetadata>")],
            "pub fn edit_metadata(&self, current: Option<&SimpleGroupMetadata>) -> SimpleGroupMetadataEdit",
            "Builds a metadata edit from the selected state (or null), retaining other rows.",
            |call| {
                let current = call.convert(0, |value| {
                    convert::optional(value, |value| {
                        convert::app_object::<Metadata>(value, "SimpleGroupMetadata")
                            .map(|value| &value.0)
                    })
                })?;
                Ok(edit(call.app::<Group>()?.0.edit_metadata(current)))
            },
        ),
    ];
    for (name, signature, build) in [
        (
            "create_group",
            "pub fn create_group(&self) -> EventBuilder",
            SimpleGroup::create_group as fn(&SimpleGroup) -> EventBuilder,
        ),
        (
            "delete_group",
            "pub fn delete_group(&self) -> EventBuilder",
            SimpleGroup::delete_group,
        ),
        (
            "leave_request",
            "pub fn leave_request(&self) -> EventBuilder",
            SimpleGroup::leave_request,
        ),
    ] {
        functions.push(Function::sync(
            name,
            Some(Receiver::Ref),
            params![],
            signature,
            "Builds this NIP-29 management request.",
            move |call| Ok(native!(Builder, build(&call.app::<Group>()?.0))),
        ));
    }
    functions
}

fn edit(value: SimpleGroupMetadataEdit) -> Value {
    drafts::held("SimpleGroupMetadataEdit", value)
}

pub(super) fn metadata_edit_type() -> TypeBinding {
    let mut functions = drafts::methods(edit);
    for (name, signature, set) in [
        (
            "name",
            "pub fn name(self, value: Option<String>) -> Self",
            SimpleGroupMetadataEdit::name
                as fn(SimpleGroupMetadataEdit, Option<String>) -> SimpleGroupMetadataEdit,
        ),
        (
            "picture",
            "pub fn picture(self, value: Option<String>) -> Self",
            SimpleGroupMetadataEdit::picture,
        ),
        (
            "banner",
            "pub fn banner(self, value: Option<String>) -> Self",
            SimpleGroupMetadataEdit::banner,
        ),
        (
            "about",
            "pub fn about(self, value: Option<String>) -> Self",
            SimpleGroupMetadataEdit::about,
        ),
        (
            "parent",
            "pub fn parent(self, value: Option<String>) -> Self",
            SimpleGroupMetadataEdit::parent,
        ),
    ] {
        functions.push(Function::sync(
            name,
            Some(Receiver::Value),
            params![("value", "Option<String>")],
            signature,
            "Sets this metadata field; null removes it.",
            move |call| {
                let value = call.convert(0, |value| convert::optional(value, convert::text))?;
                Ok(edit(set(
                    call.app::<Held<SimpleGroupMetadataEdit>>()?.value.clone(),
                    value,
                )))
            },
        ));
    }
    for (name, signature, set) in [
        (
            "private",
            "pub fn private(self, value: bool) -> Self",
            SimpleGroupMetadataEdit::private
                as fn(SimpleGroupMetadataEdit, bool) -> SimpleGroupMetadataEdit,
        ),
        (
            "restricted",
            "pub fn restricted(self, value: bool) -> Self",
            SimpleGroupMetadataEdit::restricted,
        ),
        (
            "hidden",
            "pub fn hidden(self, value: bool) -> Self",
            SimpleGroupMetadataEdit::hidden,
        ),
        (
            "closed",
            "pub fn closed(self, value: bool) -> Self",
            SimpleGroupMetadataEdit::closed,
        ),
        (
            "livekit",
            "pub fn livekit(self, value: bool) -> Self",
            SimpleGroupMetadataEdit::livekit,
        ),
    ] {
        functions.push(Function::sync(
            name,
            Some(Receiver::Value),
            params![("value", "bool")],
            signature,
            "Sets this metadata flag.",
            move |call| {
                let value = call.convert(0, convert::boolean)?;
                Ok(edit(set(
                    call.app::<Held<SimpleGroupMetadataEdit>>()?.value.clone(),
                    value,
                )))
            },
        ));
    }
    functions.push(Function::sync(
        "supported_kinds",
        Some(Receiver::Value),
        params![("kinds", "Option<Vec<u16>>")],
        "pub fn supported_kinds(self, kinds: Option<Vec<u16>>) -> Self",
        "Sets the supported kinds; null permits all kinds and [] permits none.",
        |call| {
            let kinds = call.convert(0, |value| {
                convert::optional(value, |value| convert::list(value, convert::kind))
            })?;
            Ok(edit(
                call.app::<Held<SimpleGroupMetadataEdit>>()?
                    .value
                    .clone()
                    .supported_kinds(kinds),
            ))
        },
    ));
    TypeBinding::new("SimpleGroupMetadataEdit", functions)
}
