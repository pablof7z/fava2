//! `fava_event_store_sqlite`: `SqliteStoreBackend`.

use fava_event_store_sqlite::SqliteStoreBackend;

use super::objects::{app, named_object};
use super::params;
use crate::convert;
use crate::module::{Failure, Function, Module, TypeBinding};
use crate::value::AppObject;

pub(super) struct SqliteBackend(pub(super) SqliteStoreBackend);
named_object!(SqliteBackend, "SqliteStoreBackend");

pub fn fava_event_store_sqlite() -> Module {
    Module::new("fava_event_store_sqlite").with_type(TypeBinding::new(
        "SqliteStoreBackend",
        vec![Function::sync(
            "open",
            None,
            params![("path", "impl AsRef<Path>")],
            "pub fn open(path: impl AsRef<Path>) -> Result<SqliteStoreBackend, SqliteStoreError>",
            "A backend that keeps events in this SQLite file, created if it is not there.",
            |call| {
                let path = call.convert(0, convert::text)?;
                SqliteStoreBackend::open(&path)
                    .map(|backend| app(SqliteBackend(backend)))
                    .map_err(|error| Failure::Call(format!("{path}: {error}")))
            },
        )],
    ))
}
