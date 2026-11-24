//! Live widgets (`docs/specs/e2e-apps.md`, A85): the drawing of a value that keeps changing.
//!
//! A widget belongs to a value type, not to a call: the binding of a type gives it one with
//! [`TypeBinding::with_widget`](crate::module::TypeBinding::with_widget), and a line at a terminal whose
//! value is a `Live` currently holding that type shows it. The widget decides its own height,
//! draws into the area the screen gives it, lists the rows a person can select and the REPL line
//! each row's keys run, draws a compact chip for the status bar, and says how it reads in one
//! line once it is over. The screen knows nothing about what a widget shows.

use std::sync::Arc;
use std::time::Duration;

use fava_live::Changes;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Span;

use crate::value::{LiveView, Value};

/// How long a widget has been on screen, for the animation it draws.
#[derive(Clone, Copy, Debug)]
pub struct Pulse {
    elapsed: Duration,
}

impl Pulse {
    pub(crate) fn new(elapsed: Duration) -> Self {
        Self { elapsed }
    }

    /// The time since the widget was first shown.
    pub fn elapsed(self) -> Duration {
        self.elapsed
    }
}

/// What a selected row can do: pressing `key` runs `line`, an ordinary REPL line, as if the
/// person had typed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub key: char,
    /// Shown next to the key, such as `retry`.
    pub label: String,
    /// The line, such as `$fava.stop_publication($p.record.id)`.
    pub line: String,
}

impl Action {
    pub fn new(key: char, label: impl Into<String>, line: impl Into<String>) -> Self {
        Self {
            key: key.to_ascii_lowercase(),
            label: label.into(),
            line: line.into(),
        }
    }
}

/// The key that switches a selected card to its next tab.
pub const SWITCH_TAB: crossterm::event::KeyCode = crossterm::event::KeyCode::Tab;

/// One row a person can select, with what it can do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub actions: Vec<Action>,
}

/// The drawing of a value of one bound type.
pub trait Widget: Send + Sync + 'static {
    /// The Rust type the widget draws.
    type State: 'static;

    /// The state a value holds, when it is of the widget's type.
    fn state(value: &Value) -> Option<&Self::State>;

    /// The widget in a few columns, for its chip on the status bar (A89): glyphs and numbers,
    /// not words, such as `◐ ↓37`. Colour is foreground only; the screen adds the chip's
    /// background, and the variable's name when the chip is focused.
    fn chip(&self, state: &Self::State, pulse: Pulse) -> Vec<Span<'static>>;

    /// Whether the value ends when it is held by no variable, as a `Subscription` does: its
    /// relay REQs close when its last holder drops. A line that gives such a value and binds it
    /// to nothing is told so. False by default.
    fn ends_when_dropped(&self) -> bool {
        false
    }

    /// The names of the card's tabs, left to right; the card opens on the first. A card with
    /// fewer than two tabs has none to switch: the default, none. `Tab` on a selected card
    /// switches to the next tab, and the screen gives [`height`](Self::height) and
    /// [`draw`](Self::draw) the index of the one showing. The widget draws its own tab bar.
    fn tabs(&self) -> &'static [&'static str] {
        &[]
    }

    /// The rows the widget takes when drawn `width` columns wide, on tab `tab` (always 0 for a
    /// widget without [`tabs`](Self::tabs)).
    fn height(&self, state: &Self::State, tab: usize, width: u16) -> u16;

    /// Draws the state into `area`, as tall as [`height`](Self::height) unless the screen has
    /// too little room, when the bottom rows are left out. `focus` is the index into
    /// [`rows`](Self::rows) the person has selected, if one of this widget's rows is.
    fn draw(
        &self,
        state: &Self::State,
        pulse: Pulse,
        tab: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    );

    /// The rows a person can select, top to bottom. `variable` names the value in a line, such
    /// as `$p`: an action's line reads the value through it. None by default.
    fn rows(&self, _state: &Self::State, _variable: &str) -> Vec<Row> {
        Vec::new()
    }

    /// Whether the value is over: the widget leaves the screen and its
    /// [`summary`](Self::summary) goes into the scrollback.
    fn done(&self, state: &Self::State) -> bool;

    /// How the state reads in one line, printed after the widget's variable once it is over.
    fn summary(&self, state: &Self::State) -> Vec<Span<'static>>;

    /// For a type whose value owns a resource the card must not keep open, such as a
    /// `Subscription`, whose relay REQs close when its last holder drops: the value the screen
    /// holds in place of the one a line gave. The screen keeps and draws this value, and
    /// [`state`](Self::state) reads it. None by default: the screen holds the line's value.
    /// A returned `Live` uses the normal read-on-wake view path; its current plain value is
    /// what animation frames draw.
    fn kept(&self, _value: &Value) -> Option<Value> {
        None
    }

    /// For a type that is not held in a `Live` but changes through `Live`s of its own, such as
    /// a `Relay`: the cursors that wake when what the widget draws changes. A line whose value
    /// is of such a type shows the widget as it would a `Live`. It can name more than the
    /// value's `wait!` cursors when the widget draws more, as the relay card draws the NIP-11
    /// document. Not asked of a value held in a `Live`, which wakes on the `Live`'s own changes.
    /// A static widget returns none and remains until its own `done` says otherwise.
    fn changes(&self, _state: &Self::State) -> Vec<Changes> {
        Vec::new()
    }

    /// A detached transcript card, with all text and styles already resolved. Returning a
    /// card creates no retained widget or change cursors.
    fn inline_snapshot(&self, _state: &Self::State) -> Option<crate::render::Card> {
        None
    }

    /// Handles a navigation key while this expanded widget is selected. Unhandled keys retain
    /// the screen's ordinary chip/row behavior.
    fn key(&self, _state: &Self::State, _key: crossterm::event::KeyCode) -> bool {
        false
    }

    /// Releases a resource the widget owns when its prompt mode ends.
    fn detach(&self, _state: &Self::State) {}
}

/// How a widget is presented on the screen: `/hide`, `/collapse` and `/expand` name one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presentation {
    /// Not on the status bar and not in the body.
    Hidden,
    /// A chip on the status bar only.
    Collapsed,
    /// A chip on the status bar and its card in the body.
    Expanded,
}

/// A widget the screen is handed: the `Live` a line gave and the widget that draws it.
pub(crate) struct Shown {
    /// The engine's number for it, which `/hide`, `/collapse` and `/expand` name.
    pub(crate) id: u64,
    /// The variable that holds the value, `$` included, such as `$p`.
    pub(crate) name: String,
    pub(crate) view: LiveView,
    pub(crate) drawing: Arc<dyn Drawing>,
}

/// A widget with its state's type erased, for the registry and the screen. A value not of the
/// widget's type draws nothing and is over.
pub(crate) trait Drawing: Send + Sync {
    fn chip(&self, value: &Value, pulse: Pulse) -> Vec<Span<'static>>;
    fn ends_when_dropped(&self) -> bool;
    fn tabs(&self) -> &'static [&'static str];
    fn height(&self, value: &Value, tab: usize, width: u16) -> u16;
    fn draw(
        &self,
        value: &Value,
        pulse: Pulse,
        tab: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    );
    fn rows(&self, value: &Value, variable: &str) -> Vec<Row>;
    fn done(&self, value: &Value) -> bool;
    fn summary(&self, value: &Value) -> Vec<Span<'static>>;
    fn changes(&self, value: &Value) -> Vec<Changes>;
    fn inline_snapshot(&self, value: &Value) -> Option<crate::render::Card>;
    fn kept(&self, value: &Value) -> Option<Value>;
    fn key(&self, value: &Value, key: crossterm::event::KeyCode) -> bool;
    fn detach(&self, value: &Value);
}

impl<W: Widget> Drawing for W {
    fn detach(&self, value: &Value) {
        if let Some(state) = W::state(value) {
            Widget::detach(self, state);
        }
    }

    fn inline_snapshot(&self, value: &Value) -> Option<crate::render::Card> {
        W::state(value).and_then(|state| Widget::inline_snapshot(self, state))
    }
    fn key(&self, value: &Value, key: crossterm::event::KeyCode) -> bool {
        W::state(value).is_some_and(|state| Widget::key(self, state, key))
    }
    fn chip(&self, value: &Value, pulse: Pulse) -> Vec<Span<'static>> {
        W::state(value).map_or_else(Vec::new, |state| Widget::chip(self, state, pulse))
    }

    fn ends_when_dropped(&self) -> bool {
        Widget::ends_when_dropped(self)
    }

    fn tabs(&self) -> &'static [&'static str] {
        Widget::tabs(self)
    }

    fn height(&self, value: &Value, tab: usize, width: u16) -> u16 {
        W::state(value).map_or(0, |state| Widget::height(self, state, tab, width))
    }

    fn draw(
        &self,
        value: &Value,
        pulse: Pulse,
        tab: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        if let Some(state) = W::state(value) {
            Widget::draw(self, state, pulse, tab, focus, area, buffer);
        }
    }

    fn rows(&self, value: &Value, variable: &str) -> Vec<Row> {
        W::state(value).map_or_else(Vec::new, |state| Widget::rows(self, state, variable))
    }

    fn done(&self, value: &Value) -> bool {
        W::state(value).is_none_or(|state| Widget::done(self, state))
    }

    fn summary(&self, value: &Value) -> Vec<Span<'static>> {
        W::state(value).map_or_else(Vec::new, |state| Widget::summary(self, state))
    }

    fn changes(&self, value: &Value) -> Vec<Changes> {
        W::state(value).map_or_else(Vec::new, |state| Widget::changes(self, state))
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        Widget::kept(self, value)
    }
}
