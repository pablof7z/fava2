//! A text presentation uses the ordinary widget lifecycle, or one detached transcript snapshot.

use std::any::Any;
use std::sync::Arc;

use fava_live::Changes;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::module::{Failure, Function, Module, TypeBinding};
use crate::render::Card;
use crate::styled_text::Parts;
use crate::value::{AppObject, LiveView, Native, Value};
use crate::widget::{Pulse, Widget};

use super::{card::BLUE, params};

pub fn presentation() -> Module {
    Module::new("presentation").with_type(
        TypeBinding::new(
            "PresentationWidget",
            vec![Function::sync(
                "new",
                None,
                params![("parts", "&Value")],
                "REPL only: fn new(parts: &Value...) -> PresentationWidget",
                "A styled text card. Its first line is a heading. Assign it for an ordinary retained widget, or leave it unassigned for one transcript snapshot. Only ref! parts follow later binding changes.",
                |call| {
                    let parts = Parts::new(&call.args, "PresentationWidget::new")
                        .map_err(Failure::repl)?;
                    parts.snapshot().map_err(Failure::repl)?;
                    Ok(app(Presentation::Source(Arc::new(parts))))
                },
            )
            .variadic()],
        )
        .with_widget(PresentationCard),
    )
}

fn app(value: Presentation) -> Value {
    Value::Native(Native::App(Arc::new(value)))
}

pub(super) fn snapshot(card: Card) -> Value {
    app(Presentation::Snapshot(card))
}

enum Presentation {
    Source(Arc<Parts>),
    Snapshot(Card),
}

impl Presentation {
    fn snapshot(&self) -> Card {
        match self {
            Self::Source(parts) => match parts.snapshot() {
                Ok(text) => Card::new(text),
                Err(message) => Card::new(Text::from(Line::from(Span::styled(
                    format!("error: {message}"),
                    Style::new().fg(Color::Red),
                )))),
            },
            Self::Snapshot(card) => card.clone(),
        }
    }
}

impl AppObject for Presentation {
    fn type_name(&self) -> &'static str {
        "PresentationWidget"
    }

    fn render(&self) -> serde_json::Value {
        "PresentationWidget".into()
    }

    fn watch(&self) -> Vec<Changes> {
        match self {
            Self::Source(parts) => parts.changes(),
            Self::Snapshot(_) => Vec::new(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct PresentationCard;

impl Widget for PresentationCard {
    type State = Presentation;

    fn state(value: &Value) -> Option<&Self::State> {
        let Value::Native(Native::App(object)) = value else {
            return None;
        };
        object.as_any().downcast_ref()
    }

    fn chip(&self, _state: &Presentation, _pulse: Pulse) -> Vec<Span<'static>> {
        vec![Span::styled("▤", Style::new().fg(BLUE))]
    }

    fn height(&self, state: &Presentation, _tab: usize, width: u16) -> u16 {
        u16::try_from(state.snapshot().lines(width).len()).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        state: &Presentation,
        _pulse: Pulse,
        _tab: usize,
        _focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Text::from(state.snapshot().lines(area.width))).render(area, buffer);
    }

    fn done(&self, _state: &Presentation) -> bool {
        false
    }

    fn summary(&self, _state: &Presentation) -> Vec<Span<'static>> {
        vec![Span::raw("presentation")]
    }

    fn changes(&self, state: &Presentation) -> Vec<Changes> {
        state.watch()
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        let Presentation::Source(parts) = Self::state(value)? else {
            return None;
        };
        let reading = parts.clone();
        let watching = parts.clone();
        Some(Value::Native(Native::Live(LiveView::changing(
            move || {
                let source = Presentation::Source(reading.clone());
                app(Presentation::Snapshot(source.snapshot()))
            },
            move || watching.changes(),
        ))))
    }

    fn inline_snapshot(&self, state: &Presentation) -> Option<Card> {
        Some(state.snapshot())
    }
}
