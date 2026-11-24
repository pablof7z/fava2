//! User-facing checks for script-defined commands.

use super::params;
use crate::convert;
use crate::module::{Failure, Function, Module};
use crate::value::Value;

pub(super) fn command() -> Module {
    Module::new("command")
        .function(Function::sync(
            "required",
            None,
            params![("value", "&Value"), ("message", "&str")],
            "REPL only: fn required(value: &Value, message: &str)",
            "Reports the supplied message when the required value is null or blank text.",
            |call| {
                if missing(call.arg(0)) {
                    return Err(Failure::repl(call.convert(1, convert::text)?));
                }
                Ok(Value::Null)
            },
        ))
        .function(Function::sync(
            "usage",
            None,
            params![("syntax", "&str"), ("required", "&[Value]"), ("extra", "&Value")],
            "REPL only: fn usage(syntax: &str, required: &[Value], extra: &Value)",
            "Shows the command syntax if any required argument is missing or the first extra argument is present.",
            |call| {
                let Value::List(required) = call.arg(1) else {
                    return Err(Failure::repl("usage expects a list of required arguments"));
                };
                if required.iter().any(missing) || !matches!(call.arg(2), Value::Null) {
                    let syntax = call.convert(0, convert::text)?;
                    return Err(Failure::repl(format!("Usage: {syntax}")));
                }
                Ok(Value::Null)
            },
        ))
}

fn missing(value: &Value) -> bool {
    matches!(value, Value::Null) || matches!(value, Value::Text(text) if text.trim().is_empty())
}
