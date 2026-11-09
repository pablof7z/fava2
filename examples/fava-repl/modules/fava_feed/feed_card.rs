//! The widget of a `Feed`, in the subscription card's visual language: how many events, the
//! events newest first, a chip for the arrivals the card holds
//! back, a row per relay with its paging state, and keys to load older events and show new ones.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use fava_feed::{RelayPaging, RelayStatus};

use super::{FeedObject, status_word};
use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, count, event_rows, host,
    pad, row, styled,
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

fn colour(status: &RelayStatus) -> Color {
    match status {
        RelayStatus::Ready => GREEN,
        RelayStatus::Loading => AMBER,
        RelayStatus::NotConnected | RelayStatus::Closed(_) => RED,
        RelayStatus::Ended | RelayStatus::Unpaged => DIM,
    }
}

/// One relay's row: which subscription and relay, its status, and what paging has done.
fn relay_row(paging: &RelayPaging, width: usize) -> Line<'static> {
    let (word, message) = status_word(&paging.status);
    let mut left = vec![
        styled(format!("  #{} ", paging.subscription), DIM),
        styled(pad(&host(&paging.relay), 28), FG),
        styled(pad(&word.replace('_', " "), 14), colour(&paging.status)),
    ];
    if let Some(message) = message {
        left.push(styled(message.to_owned(), RED));
    }
    let head = if paging.head_answered {
        "head ✓"
    } else {
        "head …"
    };
    let cursor = paging
        .cursor
        .map_or_else(String::new, |at| format!("  next ≤ {}", at.as_secs()));
    let right = format!("{head}  {}{cursor}", count(paging.pages, "page"));
    row(left, vec![styled(right, DIM), Span::raw(" ")], width, BG)
}

impl FeedCard {
    fn lines(
        feed: &FeedObject,
        focus: Option<usize>,
        width: usize,
        height: usize,
    ) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let shown = feed.shown();
        let relays = feed.relays.snapshot();
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge("feed", GREEN),
                Span::raw("  "),
                bold("Feed", FG),
            ],
            vec![
                styled(count(feed.events.snapshot().len(), "event"), DIM),
                Span::raw(" "),
            ],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if shown.pending > 0 {
            lines.push(row(
                vec![bold(format!("  ↑{} new", shown.pending), AMBER)],
                vec![styled("n shows them", DIM), Span::raw(" ")],
                width,
                BG,
            ));
        }
        lines.extend(event_rows(&shown.events, RECENT, "newest first", width));
        lines.push(blank(width));
        lines.push(row(
            vec![bold("  Relays", FG), styled("  per subscription", DIM)],
            Vec::new(),
            width,
            BG,
        ));
        if relays.is_empty() {
            lines.push(row(vec![styled("  none yet", DIM)], Vec::new(), width, BG));
        }
        let visible = height.saturating_sub(lines.len());
        lines.extend(
            relays
                .iter()
                .take(visible)
                .map(|paging| relay_row(paging, width)),
        );
        lines.push(blank(width));
        lines.truncate(height);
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

    /// `≡` and the events held as `↓N`, then `↑N new` when the card holds arrivals back.
    fn chip(&self, feed: &FeedObject, _: Pulse) -> Vec<Span<'static>> {
        let mut chip = vec![
            bold("≡", GREEN),
            styled(format!(" ↓{}", feed.events.snapshot().len()), FG),
        ];
        let pending = feed.pending();
        if pending > 0 {
            chip.push(bold(format!(" ↑{pending} new"), AMBER));
        }
        chip
    }

    fn height(&self, feed: &FeedObject, _: usize, _: u16) -> u16 {
        let shown = feed.shown();
        let events =
            shown.events.len().min(RECENT).max(1) + usize::from(shown.events.len() > RECENT);
        let rows =
            6 + events + feed.relays.snapshot().len().max(1) + usize::from(shown.pending > 0);
        u16::try_from(rows).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        feed: &FeedObject,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(
            feed,
            focus,
            usize::from(area.width),
            usize::from(area.height),
        ))
        .render(area, buffer);
    }

    /// The title bar offers `l load older`, which runs `load_older` for a page from the relays at the boundary, and,
    /// while arrivals are held back, `n show new`.
    fn rows(&self, feed: &FeedObject, variable: &str) -> Vec<Row> {
        let mut actions = vec![Action::new(
            'l',
            "load older",
            format!("{variable}.load_older({PAGE})"),
        )];
        if feed.pending() > 0 {
            actions.push(Action::new('n', "show new", format!("{variable}.reveal()")));
        }
        actions.push(Action::new('x', "hide", format!("/hide {variable}")));
        vec![Row { actions }]
    }

    fn done(&self, _: &FeedObject) -> bool {
        false
    }

    fn summary(&self, feed: &FeedObject) -> Vec<Span<'static>> {
        vec![Span::raw(count(feed.events.snapshot().len(), "event"))]
    }

    fn changes(&self, feed: &FeedObject) -> Vec<Changes> {
        vec![feed.events.changes(), feed.relays.changes()]
    }
}
