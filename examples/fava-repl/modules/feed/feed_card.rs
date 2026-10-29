//! The widget of a `Feed`, in the subscription card's visual language: how many sources and
//! events, the events newest first, and a key to load older ones.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use super::FeedObject;
use crate::bindings::card::{
    BAR, BG, DIM, FG, GREEN, Selection, badge, bold, count, event_rows, row, styled,
};
use crate::value::{Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};
use fava_live::Changes;

/// How many events the card lists; the rest are counted.
const RECENT: usize = 10;

/// How many events one `l` loads per relay.
const PAGE: usize = 20;

/// Draws a feed.
pub(crate) struct FeedCard;

impl FeedCard {
    fn lines(feed: &FeedObject, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let events = feed.events.snapshot();
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge("feed", GREEN),
                Span::raw("  "),
                bold("Feed", FG),
            ],
            vec![styled(count(events.len(), "event"), DIM), Span::raw(" ")],
            width,
            selection.background(0, BAR),
        )];
        lines.push(row(Vec::new(), Vec::new(), width, BG));
        lines.extend(event_rows(&events, RECENT, "newest first", width));
        lines.push(row(Vec::new(), Vec::new(), width, BG));
        lines
    }
}

impl Widget for FeedCard {
    type State = FeedObject;

    fn state(value: &Value) -> Option<&FeedObject> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<FeedObject>(),
            _ => None,
        }
    }

    /// `≡` and the events held as `↓N`.
    fn chip(&self, feed: &FeedObject, _: Pulse) -> Vec<Span<'static>> {
        vec![
            bold("≡", GREEN),
            styled(format!(" ↓{}", feed.events.snapshot().len()), FG),
        ]
    }

    fn height(&self, feed: &FeedObject, width: u16) -> u16 {
        u16::try_from(Self::lines(feed, None, usize::from(width)).len()).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        feed: &FeedObject,
        _: Pulse,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(feed, focus, usize::from(area.width))).render(area, buffer);
    }

    /// The title bar offers `l load older`, which runs `load_older` for a page per relay.
    fn rows(&self, _: &FeedObject, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('l', "load older", format!("{variable}.load_older({PAGE})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, _: &FeedObject) -> bool {
        false
    }

    fn summary(&self, feed: &FeedObject) -> Vec<Span<'static>> {
        vec![Span::raw(count(feed.events.snapshot().len(), "event"))]
    }

    fn changes(&self, feed: &FeedObject) -> Vec<Changes> {
        vec![feed.events.changes()]
    }
}
