use std::error::Error;

use fava_primitives::Timestamp;
use rusqlite::{Row, types::Type};

pub fn timestamp(value: Timestamp) -> [u8; 8] {
    value.as_secs().to_be_bytes()
}

pub fn read_timestamp(row: &Row<'_>, column: usize) -> rusqlite::Result<Timestamp> {
    blob(row, column, |bytes| {
        Ok(Timestamp::from_secs(u64::from_be_bytes(bytes.try_into()?)))
    })
}

pub fn optional_timestamp(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Timestamp>> {
    if matches!(row.get_ref(column)?, rusqlite::types::ValueRef::Null) {
        Ok(None)
    } else {
        read_timestamp(row, column).map(Some)
    }
}

pub fn blob<T>(
    row: &Row<'_>,
    column: usize,
    decode: impl FnOnce(&[u8]) -> Result<T, Box<dyn Error + Send + Sync>>,
) -> rusqlite::Result<T> {
    decode(row.get_ref(column)?.as_blob()?)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(column, Type::Blob, error))
}
