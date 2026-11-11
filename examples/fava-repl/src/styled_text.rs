//! Text parts shared by explicit narration and presentation cards.

use fava_live::Changes;
use ratatui::style::{Color, Style};
use ratatui::text::{Span, Text};

use crate::engine::BindingReference;
use crate::value::{Native, Value};

#[derive(Clone)]
enum Content {
    Text(String),
    Reference(BindingReference),
}

#[derive(Clone)]
struct Part {
    content: Content,
    style: Style,
}

/// Ordinary values are captured as text; only explicit references remain live.
pub(crate) struct Parts(Vec<Part>);

impl Parts {
    pub(crate) fn new(values: &[Value], owner: &str) -> Result<Self, String> {
        let shape = || format!("`{owner}` colored text takes {{text: \"Alice\", color: \"cyan\"}}");
        let mut parts = Vec::new();
        for value in values {
            let (value, style) = match value {
                Value::Text(_) | Value::Reference(_) => (value, Style::new()),
                Value::Object(fields) if fields.len() == 2 => {
                    let text = fields.get("text").ok_or_else(shape)?;
                    let Some(Value::Text(color)) = fields.get("color") else {
                        return Err(shape());
                    };
                    let color: Color = color
                        .parse()
                        .map_err(|_| format!("`{owner}` does not know color `{color}`"))?;
                    (text, Style::new().fg(color))
                }
                _ => {
                    return Err(format!(
                        "`{owner}` takes text or {{text: \"Alice\", color: \"cyan\"}}"
                    ));
                }
            };
            let content = match value {
                Value::Reference(reference) => Content::Reference(reference.clone()),
                other => Content::Text(scalar_text(other)?),
            };
            parts.push(Part { content, style });
        }
        Ok(Self(parts))
    }

    pub(crate) fn snapshot(&self) -> Result<Text<'static>, String> {
        let spans = self
            .0
            .iter()
            .map(|part| {
                let text = match &part.content {
                    Content::Text(text) => text.clone(),
                    Content::Reference(reference) => scalar_text(&reference.resolve()?)?,
                };
                Ok(Span::styled(text, part.style))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(crate::render::text(spans))
    }

    pub(crate) fn changes(&self) -> Vec<Changes> {
        self.0
            .iter()
            .filter_map(|part| match &part.content {
                Content::Reference(reference) => Some(reference),
                Content::Text(_) => None,
            })
            .flat_map(BindingReference::changes)
            .collect()
    }
}

/// Text/scalars have the same spelling as ordinary interpolation. A native Live is sampled;
/// arbitrary app objects are not serialized recursively as text.
fn scalar_text(value: &Value) -> Result<String, String> {
    match value {
        Value::Text(_) | Value::Null | Value::Bool(_) | Value::Number(_) => {
            Ok(value.interpolated())
        }
        Value::Native(Native::PublicKey(_)) => Ok(value.interpolated()),
        Value::Native(Native::Live(view)) => scalar_text(&view.read()),
        other => Err(format!(
            "expected text or a scalar, got {}",
            other.type_name()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_scalar_parts_share_normal_text_spelling_without_json_quotes() {
        let parts = Parts::new(
            &[
                Value::Text("Value: ".into()),
                Value::from_json(serde_json::json!({"text": 2, "color": "cyan"})),
            ],
            "text",
        )
        .unwrap();
        let text = parts.snapshot().unwrap();
        assert_eq!(text.to_string(), "Value: 2");
        assert_eq!(text.lines[0].spans[1].style.fg, Some(Color::Cyan));
        assert!(parts.changes().is_empty());
        assert!(Parts::new(&[Value::from_json(serde_json::json!(7))], "text").is_err());
        assert!(
            Parts::new(
                &[Value::from_json(
                    serde_json::json!({"text": [1], "color": "cyan"})
                )],
                "text"
            )
            .is_err()
        );
    }
}
