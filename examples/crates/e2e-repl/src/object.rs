//! Objects: values a command returns by reference and later lines read and edit.
//!
//! A result is a snapshot ([`Output`]) or a reference to an object that lives on. An account is
//! owned by `fava-accounts`. Any other object lives in a module's state in the [`Session`] and is
//! reached through the module's [`Objects`] implementation, which the engine finds from the
//! object's id; an app that mounts a module defines no routing of its own.

use std::collections::BTreeMap;

use fava_primitives::PublicKey;

use crate::output::{CommandError, Output};
use crate::run::Session;

/// An object made by [`Session::new_object`]; never reused within a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId(u64);

/// An account owned by `fava-accounts`, or an object in a module's state in the [`Session`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectRef {
    /// An account known to `fava-accounts`.
    Account(PublicKey),
    /// An object a module made with [`Session::new_object`].
    App(ObjectId),
}

/// What a command returns and a variable holds: a frozen result or a reference to an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// A snapshot. It never changes after it is made.
    Output(Output),
    /// An object. Reading it shows its current state.
    Reference(ObjectRef),
}

impl From<Output> for Binding {
    fn from(output: Output) -> Self {
        Self::Output(output)
    }
}

impl From<ObjectRef> for Binding {
    fn from(object: ObjectRef) -> Self {
        Self::Reference(object)
    }
}

/// The typed right-hand side of an edit.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    /// A JSON value: written in the line, or read from a snapshot.
    Value(serde_json::Value),
    /// A reference, passed untouched so a module can decide what it means.
    Object(ObjectRef),
}

/// One edit of one top-level field of an object.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// `$object.field = <operand>`: replaces the field's value.
    Assign(Operand),
    /// `$object.field << <operand>`: appends one item to the field's list.
    Append(Operand),
}

/// A module's objects, kept in the module's own state in the [`Session`] (one value per type, made
/// with `Default`). A module makes each object's id with [`Session::new_object`]; the engine then
/// routes `$object` reads and edits here.
pub trait Objects: Default + Send + Sync + 'static {
    /// The current state of the object, as printed, read by `$object.field` and copied by `/inspect`.
    fn inspect(&self, object: ObjectId) -> Result<Output, CommandError>;

    /// Changes one top-level field of the object. A failed edit changes nothing.
    fn edit(&mut self, object: ObjectId, field: &str, edit: Edit) -> Result<(), CommandError>;
}

/// The clap value parser of an object argument. The engine hands a command an object reference
/// in a private encoding that nobody can type, so only a `$` reference to an object parses.
pub fn parse_object(text: &str) -> Result<ObjectId, CommandError> {
    text.strip_prefix(OBJECT)
        .and_then(|id| id.parse().ok())
        .map(ObjectId)
        .ok_or_else(|| CommandError::new("expected an object reference, such as `$event1`"))
}

/// Marks an object id inside a clap argument. A private-use character is not typed or written by
/// accident, and, unlike NUL, clap keeps it in its error messages.
pub(crate) const OBJECT: &str = "\u{E000}object:";

/// An object as a clap argument.
pub(crate) fn encode(object: ObjectId) -> String {
    format!("{OBJECT}{}", object.0)
}

/// The module that owns each object, found by the object's id.
#[derive(Default)]
pub(crate) struct ObjectTable {
    last: u64,
    owners: BTreeMap<ObjectId, Owner>,
}

type Inspect = fn(&mut Session, ObjectId) -> Result<Output, CommandError>;
type EditFn = fn(&mut Session, ObjectId, &str, Edit) -> Result<(), CommandError>;

struct Owner {
    inspect: Inspect,
    edit: EditFn,
}

impl ObjectTable {
    pub(crate) fn create<T: Objects>(&mut self) -> ObjectId {
        self.last += 1;
        let object = ObjectId(self.last);
        self.owners.insert(
            object,
            Owner {
                inspect: |session, object| session.state::<T>().inspect(object),
                edit: |session, object, field, edit| session.state::<T>().edit(object, field, edit),
            },
        );
        object
    }

    pub(crate) fn inspect(&self, object: ObjectId) -> Result<Inspect, CommandError> {
        self.owners
            .get(&object)
            .map(|owner| owner.inspect)
            .ok_or_else(|| unknown(object))
    }

    pub(crate) fn edit(&self, object: ObjectId) -> Result<EditFn, CommandError> {
        self.owners
            .get(&object)
            .map(|owner| owner.edit)
            .ok_or_else(|| unknown(object))
    }
}

fn unknown(object: ObjectId) -> CommandError {
    CommandError::new(format!("object #{} does not exist", object.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_engine_s_encoding_parses_as_an_object() {
        let object = ObjectId(7);
        assert_eq!(parse_object(&encode(object)).unwrap(), object);
        for text in ["7", "$event1", "object:7", "", "\u{E000}object:x"] {
            assert!(parse_object(text).is_err(), "{text:?}");
        }
    }
}
