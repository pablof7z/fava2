//! An event transcript for a terminal mode, backed by its existing subscription collector.

use std::any::Any;
use std::sync::{Arc, Mutex};

use crossterm::event::KeyCode;
use fava_live::{Changes, Live};
use fava_primitives::Event;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::short_id;
use crate::module::{Failure, Function, TypeBinding};
use crate::render;
use crate::value::{AppObject, Collected, Native, Value};
use crate::widget::{Pulse, Widget};

use super::params;

pub(super) fn binding() -> TypeBinding {
    TypeBinding::new(
        "Transcript",
        vec![Function::sync(
            "new",
            None,
            params![("subscription", "Subscription")],
            "REPL only: fn new(subscription: Subscription) -> Transcript",
            "Displays authors and content from the subscription. A prompt mode owning this transcript stops the subscription when it ends.",
            |call| {
                let Value::Native(Native::Subscription(subscription)) = call.arg(0) else {
                    return Err(Failure::repl("argument `subscription: Subscription`: expected a subscription"));
                };
                let transcript = Transcript {
                    events: subscription.events.clone(),
                    subscription: Mutex::new(Some(Arc::clone(subscription))),
                    page: Mutex::default(),
                };
                Ok(Value::Native(Native::App(Arc::new(transcript))))
            },
        )],
    )
    .with_widget(TranscriptWidget)
}

type Events = Arc<[Arc<Event>]>;

struct Transcript {
    events: Live<Events>,
    subscription: Mutex<Option<Arc<Collected>>>,
    page: Mutex<Page>,
}

impl Transcript {
    fn stop(&self) {
        if let Some(subscription) = self.subscription.lock().unwrap().take() {
            subscription.subscription.stop();
        }
    }

    fn page(&self, width: u16) -> std::sync::MutexGuard<'_, Page> {
        let mut page = self.page.lock().unwrap();
        page.update(self.events.snapshot().as_ref().clone(), width);
        page
    }
}

impl Drop for Transcript {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AppObject for Transcript {
    fn type_name(&self) -> &'static str {
        "Transcript"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!("Transcript")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Default)]
struct Page {
    events: Events,
    width: u16,
    rows: Vec<Line<'static>>,
    /// None follows the most recent messages. A page explicitly requested remains in place.
    top: Option<usize>,
    height: usize,
}

impl Page {
    fn update(&mut self, events: Events, width: u16) {
        if self.width == width && Arc::ptr_eq(&self.events, &events) {
            return;
        }

        let mut rows = Vec::new();
        // The collector already orders events newest first.
        for event in events.iter().rev() {
            let author = short_id(&event.pubkey.to_hex());
            rows.extend(
                render::text(vec![
                    Span::styled(
                        format!("{author}: "),
                        Style::new().add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(event.content.clone()),
                ])
                .lines,
            );
        }
        self.rows = render::wrap(rows, width);
        self.events = events;
        self.width = width;
    }

    fn tail(&self) -> usize {
        self.rows.len().saturating_sub(self.height)
    }

    fn top(&self) -> usize {
        self.top.unwrap_or_else(|| self.tail()).min(self.tail())
    }

    fn browse(&mut self, key: KeyCode) -> bool {
        let height = self.height.max(1);
        let top = match key {
            KeyCode::PageUp => self.top().saturating_sub(height),
            KeyCode::PageDown => self.top().saturating_add(height),
            _ => return false,
        };
        self.top = (top < self.tail()).then_some(top);
        true
    }
}

struct TranscriptWidget;

impl Widget for TranscriptWidget {
    type State = Transcript;

    fn state(value: &Value) -> Option<&Self::State> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref(),
            _ => None,
        }
    }

    fn chip(&self, _transcript: &Transcript, _pulse: Pulse) -> Vec<Span<'static>> {
        vec![Span::raw("≡")]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, transcript: &Transcript, _tab: usize, width: u16) -> u16 {
        let page = transcript.page(width);
        u16::try_from(page.rows.len().max(1)).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        transcript: &Transcript,
        _pulse: Pulse,
        _tab: usize,
        _focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let mut page = transcript.page(area.width);
        page.height = usize::from(area.height);
        let start = page.top();
        let end = (start + page.height).min(page.rows.len());
        Paragraph::new(page.rows[start..end].to_vec()).render(area, buffer);
    }

    fn done(&self, transcript: &Transcript) -> bool {
        transcript.subscription.lock().unwrap().is_none()
    }

    fn summary(&self, _transcript: &Transcript) -> Vec<Span<'static>> {
        Vec::new()
    }

    fn changes(&self, transcript: &Transcript) -> Vec<Changes> {
        vec![transcript.events.changes()]
    }

    fn key(&self, transcript: &Transcript, key: KeyCode) -> bool {
        transcript.page.lock().unwrap().browse(key)
    }

    fn detach(&self, transcript: &Transcript) {
        transcript.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_retained_rows_and_follow_the_tail_again() {
        let mut page = Page {
            rows: (0..9).map(|i| Line::from(i.to_string())).collect(),
            height: 3,
            ..Page::default()
        };
        assert_eq!(page.top(), 6);
        assert!(page.browse(KeyCode::PageUp));
        assert_eq!(page.top(), 3);
        page.rows.push(Line::from("9"));
        assert_eq!(page.top(), 3);
        assert!(page.browse(KeyCode::PageUp));
        assert_eq!(page.top(), 0);
        for _ in 0..3 {
            assert!(page.browse(KeyCode::PageDown));
        }
        assert_eq!(page.top(), 7);
        assert!(page.top.is_none());
    }
}
