//! A JSON value laid out and coloured for a terminal (A14): keys, text, numbers, null.

use std::fmt::Write as _;

use serde_json::Value;

const RESET: &str = "\x1b[0m";

/// Indented, coloured JSON.
pub(crate) fn styled(value: &Value) -> String {
    let mut text = String::new();
    write(&mut text, value, 0);
    text
}

fn paint(out: &mut String, code: &str, text: &str) {
    let _ = write!(out, "\x1b[{code}m{text}{RESET}");
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string is valid JSON")
}

fn write(out: &mut String, value: &Value, depth: usize) {
    let indent = |out: &mut String, depth: usize| out.push_str(&"  ".repeat(depth));
    match value {
        Value::Null => paint(out, "2", "null"),
        Value::Bool(value) => paint(out, "35", if *value { "true" } else { "false" }),
        Value::Number(number) => paint(out, "33", &number.to_string()),
        Value::String(text) => paint(out, "32", &quoted(text)),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                indent(out, depth + 1);
                write(out, item, depth + 1);
                out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
            }
            indent(out, depth);
            out.push(']');
        }
        Value::Object(members) if members.is_empty() => out.push_str("{}"),
        Value::Object(members) => {
            out.push_str("{\n");
            for (index, (name, value)) in members.iter().enumerate() {
                indent(out, depth + 1);
                paint(out, "36", &quoted(name));
                out.push_str(": ");
                write(out, value, depth + 1);
                out.push_str(if index + 1 < members.len() {
                    ",\n"
                } else {
                    "\n"
                });
            }
            indent(out, depth);
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn styled_json_is_indented_and_coloured() {
        let styled = styled(&json!({ "a": 1, "b": ["x"], "c": null, "d": -2 }));
        assert!(styled.contains("\x1b[36m\"a\"\x1b[0m: \x1b[33m1\x1b[0m,\n"));
        assert!(styled.contains("\x1b[32m\"x\"\x1b[0m"));
        assert!(styled.contains("\x1b[33m-2\x1b[0m"));
        assert!(styled.starts_with("{\n  "));
        assert!(styled.ends_with("\n}"));
    }
}
