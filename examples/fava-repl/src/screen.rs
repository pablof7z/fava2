//! The terminal screen a person types at.
//!
//! By default, ratatui's inline viewport sits under the shell's own scrollback at the bottom of
//! the terminal. It holds, top to bottom, a blank row and the expanded cards of the live widgets
//! (A85), the entry being typed and its completion menu, then the status bar (A89): one chip per
//! widget, side by side and wrapped onto more rows when they do not fit, and a dim hint row.
//! With no widget it holds only the entry and its menu. Everything finished goes into the real
//! scrollback above the viewport: the echoed line, results, help, errors and, when a widget is
//! over, one summary line of its own between blank rows, which then scrolls with the lines
//! after it. A widget that ends while a line runs waits for that line's output to print first.
//!
//! When a coordinator script opens one or more interactive panes via `pane!()`, the screen
//! transitions into fullscreen alternate-screen mode: the coordinator sits at the top and its
//! panes sit side by side below, each with its own independent engine, widgets, `mode!`, prompt,
//! and tail-clipped recent output. `Ctrl+O` or `Alt+Left`/`Alt+Right` moves focus among the
//! coordinator and panes without conflicting with `Tab` (completion/forms/widget tabs) or
//! `Alt+Down` (status bar).
//!
//! Option+Down (Alt+Down) at the prompt moves into the status bar. Left and Right move between
//! chips, Enter expands or collapses the focused chip's card, `x` takes the chip off the bar and
//! Esc returns to the prompt. Up from a chip selects the rows of the expanded cards; there
//! arrows move between rows, a key listed in the hint runs that action's line as if typed, and
//! Esc returns to the prompt. What was half typed comes back at the next prompt.
//!
//! One task owns the terminal. It waits on keys, on requests from the engine(s), on a wake from
//! any widget's value, and on a 100 ms tick that exists only while a widget is on the bar and
//! only advances its animation: no value is read on a tick.
//!
//! ratatui fixes an inline viewport's height when its terminal is made, and asks the terminal
//! where the cursor is whenever it makes one or follows a window resize. The answer arrives on
//! standard input, which the key reader would take, so every such query runs inside
//! [`Input::pausing`]. crossterm's `EventStream` cannot be used for the reading: it holds the
//! event reader while it waits, and its wake-up on drop makes the next query fail.
//!
//! The inline viewport leaves at least two rows of the window above it. ratatui prints above the
//! viewport by scrolling the region above it, or a one-row region when the viewport fills the
//! window; xterm-like terminals ignore a scroll region under two rows, so the printed lines would
//! land inside the viewport and its drawing would go out of step with the screen.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{self, Stdout, stdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::{Backend, ClearType, CrosstermBackend};
use ratatui::layout::{Constraint, Layout, Position, Rect, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Widget};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use tokio::sync::{mpsc, oneshot};

use crate::complete::LanguageCompleter;
use crate::console::{Ask, Console, Printed};
use crate::entry::{Entry, Kind, Step, style_command_line};
use crate::form::{Form, FormStep};
use crate::history::{History, HistoryEntry};
use crate::render;
use crate::value::{LiveView, Value};
use crate::widget::{Action, Drawing, Presentation, Pulse, Row, SWITCH_TAB, Shown};

type Term = Terminal<CrosstermBackend<Stdout>>;

// The status bar's own 256-colour palette, the same greys the cards use.
/// The ground of every expanded card, so a card reads apart from the scrollback text.
const CARD: Color = Color::Indexed(236);
const BORDER: Color = Color::Indexed(245);
const BAR: Color = Color::Indexed(238);
const SELECTED: Color = Color::Indexed(240);
const FG: Color = Color::Indexed(253);

/// Bounded tail buffer of printed blocks per pane for fullscreen mode.
const MAX_RECENT_ENTRIES: usize = 200;

/// Visual pacing for `$pane.run(line)` and focus transitions in interactive split-screen mode.
const FOCUS_BEAT: Duration = Duration::from_millis(300);
const SAME_PANE_BEAT: Duration = Duration::from_millis(160);
const SUBMIT_BEAT: Duration = Duration::from_millis(380);
const SETTLE_BEAT: Duration = Duration::from_millis(350);
const CHAR_DELAY_MS: u64 = 60;
const MIN_CHAR_DELAY_MS: u64 = 20;
const MAX_TYPING_MS: u64 = 2400;

fn typing_char_delay(chars: usize) -> Duration {
    if chars == 0 {
        return Duration::ZERO;
    }
    let per_char = (MAX_TYPING_MS / (chars as u64)).clamp(MIN_CHAR_DELAY_MS, CHAR_DELAY_MS);
    Duration::from_millis(per_char)
}

/// The terminal in raw mode with bracketed paste (and alternate screen when entered), until dropped.
struct RawMode {
    alternate: bool,
}

impl RawMode {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        execute!(stdout(), EnableBracketedPaste)?;
        Ok(Self { alternate: false })
    }

    fn enter_alternate(&mut self) -> io::Result<()> {
        if !self.alternate {
            execute!(stdout(), EnterAlternateScreen)?;
            self.alternate = true;
        }
        Ok(())
    }

    fn leave_alternate(&mut self) {
        if self.alternate {
            let _ = execute!(stdout(), LeaveAlternateScreen);
            self.alternate = false;
        }
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        self.leave_alternate();
        let _ = execute!(stdout(), DisableBracketedPaste, Show);
        let _ = disable_raw_mode();
    }
}

/// The signal the terminal sends when its window changes size.
fn resize_signal() -> libc::sigset_t {
    let mut signals = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigemptyset` initialises the set `sigaddset` then adds to.
    unsafe {
        libc::sigemptyset(signals.as_mut_ptr());
        libc::sigaddset(signals.as_mut_ptr(), libc::SIGWINCH);
        signals.assume_init()
    }
}

/// Keeps window resizes from crossterm, so that a query for the cursor position always gets its
/// answer. Called before any other thread starts, so that every thread blocks the signal; the
/// reader of [`Input`] then takes each resize with `sigwait` and reports it.
///
/// crossterm reads the answer to a query on the terminal's input with the resize signal's pipe
/// in the same poll. When both are ready at once, it returns the resize and drops the readiness
/// of the input, which is edge triggered, so the answer is never read and the query fails after
/// 2 s ("The cursor position could not be read within a normal duration").
pub(crate) fn claim_window_resizes() {
    let signals = resize_signal();
    // SAFETY: `signals` is a set made by `resize_signal`; the old mask is not wanted.
    unsafe {
        libc::pthread_sigmask(libc::SIG_BLOCK, &raw const signals, std::ptr::null_mut());
    }
}

/// Keys and resizes from the terminal. One thread reads the keys, a short poll at a time, and
/// lets go of the terminal's input between polls so [`pausing`](Self::pausing) can take it;
/// another waits for the resize signal ([`claim_window_resizes`]).
struct Input {
    events: mpsc::UnboundedReceiver<io::Result<Event>>,
    paused: Arc<AtomicBool>,
    gate: Arc<Mutex<()>>,
}

impl Input {
    fn spawn() -> Self {
        let (events, received) = mpsc::unbounded_channel();
        let paused = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(Mutex::new(()));
        let (reading_paused, reading_gate) = (Arc::clone(&paused), Arc::clone(&gate));
        let resizes = events.clone();
        std::thread::spawn(move || {
            let signals = resize_signal();
            loop {
                let mut received = 0;
                // SAFETY: `signals` is a set made by `resize_signal`; `received` is written.
                if unsafe { libc::sigwait(&raw const signals, &raw mut received) } != 0 {
                    return;
                }
                let (columns, rows) = crossterm::terminal::size().unwrap_or((0, 0));
                if resizes.send(Ok(Event::Resize(columns, rows))).is_err() {
                    return;
                }
            }
        });
        std::thread::spawn(move || {
            loop {
                while reading_paused.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                let _reading = reading_gate.lock().unwrap_or_else(PoisonError::into_inner);
                let read = match crossterm::event::poll(Duration::from_millis(25)) {
                    Ok(false) => continue,
                    Ok(true) => read_folding_alt_arrows(),
                    Err(error) => Err(error),
                };
                let (read, failed) = match read {
                    Ok(read) => (read.into_iter().map(Ok).collect(), false),
                    Err(error) => (vec![Err(error)], true),
                };
                for event in read {
                    if events.send(event).is_err() {
                        return;
                    }
                }
                if failed {
                    return;
                }
            }
        });
        Self {
            events: received,
            paused,
            gate,
        }
    }

    /// The next event and every one already waiting behind it, so that the screen applies keys
    /// that arrived together before it draws a frame. A frame per key costs a write to the
    /// terminal each; on a busy host the drawing falls behind the typing by seconds.
    async fn next(&mut self) -> Option<io::Result<Vec<Event>>> {
        let first = match self.events.recv().await? {
            Ok(event) => event,
            Err(error) => return Some(Err(error)),
        };
        let mut events = vec![first];
        while let Ok(waiting) = self.events.try_recv() {
            match waiting {
                Ok(event) => events.push(event),
                Err(error) => return Some(Err(error)),
            }
        }
        Some(Ok(events))
    }

    /// Runs `ask`, which queries the terminal, with nothing else reading its input: the answer
    /// arrives there. Keys typed meanwhile wait in the terminal's input buffer.
    fn pausing<T>(&self, ask: impl FnOnce() -> T) -> T {
        self.paused.store(true, Ordering::SeqCst);
        let _held = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        let result = ask();
        self.paused.store(false, Ordering::SeqCst);
        result
    }
}

/// Reads the next event. Option+Arrow arrives as `ESC [ 1;3 A/B/C/D` from iTerm2 with its Option
/// key on Normal, which crossterm reads as Arrow with Alt. With the Option key sending Esc+
/// (iTerm2) or "Use Option as Meta key" (Terminal.app) it arrives as `ESC ESC [ A/B/C/D`, which
/// crossterm reads as three events: Esc, `[` and `A/B/C/D`. Those three, when they arrive
/// together, are folded into Arrow with Alt.
fn read_folding_alt_arrows() -> io::Result<Vec<Event>> {
    let first = crossterm::event::read()?;
    if !matches!(&first, Event::Key(key) if key.code == KeyCode::Esc && key.modifiers.is_empty()) {
        return Ok(vec![first]);
    }
    let mut held = vec![first];
    if !crossterm::event::poll(Duration::from_millis(5))? {
        return Ok(held);
    }
    let bracket = crossterm::event::read()?;
    let is_bracket = matches!(&bracket, Event::Key(key) if key.code == KeyCode::Char('['));
    held.push(bracket);
    if !is_bracket || !crossterm::event::poll(Duration::from_millis(5))? {
        return Ok(held);
    }
    let arrow = crossterm::event::read()?;
    let code = match &arrow {
        Event::Key(key) if key.code == KeyCode::Char('A') => Some(KeyCode::Up),
        Event::Key(key) if key.code == KeyCode::Char('B') => Some(KeyCode::Down),
        Event::Key(key) if key.code == KeyCode::Char('C') => Some(KeyCode::Right),
        Event::Key(key) if key.code == KeyCode::Char('D') => Some(KeyCode::Left),
        _ => None,
    };
    match code {
        Some(code) => Ok(vec![Event::Key(KeyEvent::new(code, KeyModifiers::ALT))]),
        None => {
            held.push(arrow);
            Ok(held)
        }
    }
}

/// A wake from widget `id`'s value in `pane`: read it again. `closed` says it can change no more.
struct Wake {
    pane: usize,
    id: u64,
    closed: bool,
}

/// Follows `view` for widget `id` in `pane` until it closes or the screen is gone: one wake now,
/// then one per change. Each wait's cursors are taken before the wake that makes the screen read,
/// so no change between a read and the next wait is missed.
fn follow(
    pane: usize,
    id: u64,
    view: LiveView,
    wakes: mpsc::UnboundedSender<Wake>,
) -> Option<tokio::task::JoinHandle<()>> {
    let mut cursors = view.changes();
    if cursors.is_empty() {
        return None;
    }
    Some(tokio::spawn(async move {
        loop {
            if wakes
                .send(Wake {
                    pane,
                    id,
                    closed: false,
                })
                .is_err()
            {
                return;
            }
            if cursors.is_empty() {
                return;
            }
            if crate::wait::any_changed(cursors).await.is_err() {
                let _ = wakes.send(Wake {
                    pane,
                    id,
                    closed: true,
                });
                return;
            }
            cursors = view.changes();
        }
    }))
}

/// A widget the screen holds, on screen or off.
struct Running {
    id: u64,
    /// The variable that holds the value, `$` included: what its summary starts with and its
    /// actions name.
    name: String,
    view: LiveView,
    drawing: Arc<dyn Drawing>,
    /// The value at the last wake. Only a wake replaces it.
    value: Value,
    started: Instant,
    /// Whether `/collapse` or `/expand` put it back: it then stays on the bar until a person takes it off, even
    /// once its value is over.
    pinned: bool,
    /// Whether its card is drawn between the output and the entry, not only its chip.
    expanded: bool,
    /// The card's showing tab, an index into the widget's tabs.
    tab: usize,
    /// Follows only while this widget is visible; hiding or dropping cancels its pending wait.
    follower: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop_following();
    }
}

impl Running {
    fn new(pane: usize, shown: Shown, wakes: mpsc::UnboundedSender<Wake>) -> Self {
        let follower = follow(pane, shown.id, shown.view.clone(), wakes);
        Self {
            id: shown.id,
            name: shown.name,
            value: shown.view.read(),
            view: shown.view,
            drawing: shown.drawing,
            started: Instant::now(),
            pinned: false,
            expanded: false,
            tab: 0,
            follower,
        }
    }

    fn stop_following(&mut self) {
        if let Some(task) = self.follower.take() {
            task.abort();
        }
    }

    fn done(&self) -> bool {
        self.drawing.done(&self.value)
    }

    /// The line that goes into the scrollback when the widget leaves the screen: its variable,
    /// then its own summary.
    fn summary(&self) -> Line<'static> {
        let mut spans = vec![Span::styled(
            format!("{}: ", self.name),
            Style::new().add_modifier(Modifier::BOLD),
        )];
        spans.extend(self.drawing.summary(&self.value));
        Line::from(spans)
    }

    /// Whether the card has tabs to switch between.
    fn tabbed(&self) -> bool {
        self.drawing.tabs().len() > 1
    }

    /// Switches the card to its next tab, the first after the last.
    fn next_tab(&mut self) {
        self.tab = (self.tab + 1) % self.drawing.tabs().len().max(1);
    }

    /// The rows a person can select in its card: the widget's own.
    fn rows(&self) -> Vec<Row> {
        self.drawing.rows(&self.value, &self.name)
    }

    /// The chip: the widget's own content, with the variable's name first when `focused`, a
    /// mark when the card is expanded, and a background that shows the focus.
    fn chip(&self, focused: bool) -> Line<'static> {
        let background = if focused { SELECTED } else { BAR };
        let mut spans = vec![Span::raw(if self.expanded { "▾" } else { " " })];
        if focused {
            spans.push(Span::styled(
                format!("{} ", self.name),
                Style::new().add_modifier(Modifier::BOLD),
            ));
        }
        spans.extend(
            self.drawing
                .chip(&self.value, Pulse::new(self.started.elapsed())),
        );
        spans.push(Span::raw(" "));
        Line::from(
            spans
                .into_iter()
                .map(|span| {
                    let style = span.style.bg(background);
                    let style = if style.fg.is_none() {
                        style.fg(FG)
                    } else {
                        style
                    };
                    Span::styled(span.content, style)
                })
                .collect::<Vec<_>>(),
        )
    }
}

/// The mode has one live view, independently of the ordinary widgets.
struct ModeDisplay(Running);

impl Drop for ModeDisplay {
    fn drop(&mut self) {
        self.0.stop_following();
        self.0.drawing.detach(&self.0.value);
    }
}

/// Lays chips side by side, one column apart, onto as many rows as `width` takes.
fn bar_lines(chips: Vec<Line<'static>>, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut used = 0;
    let mut current: Vec<Span<'static>> = Vec::new();
    for chip in chips {
        let chip_width = chip.width();
        if used > 0 && used + 1 + chip_width > width {
            lines.push(Line::from(std::mem::take(&mut current)));
            used = 0;
        }
        if used > 0 {
            current.push(Span::raw(" "));
            used += 1;
        }
        used += chip_width;
        current.extend(chip.spans);
    }
    if !current.is_empty() {
        lines.push(Line::from(current));
    }
    lines
}

/// What is selected: a chip on the bar, or a row of an expanded card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Chip(u64),
    Row { widget: u64, row: usize },
}

impl Focus {
    fn widget(self) -> u64 {
        match self {
            Self::Chip(widget) | Self::Row { widget, .. } => widget,
        }
    }
}

/// How the inline viewport divides its rows, top to bottom: a blank row, the expanded cards, the
/// entry, the menu, the status bar and a row for the hint.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    /// The blank row between the scrollback and the cards; none when the scrollback ends in one.
    lead: u16,
    /// The cards shown, as `(index, rows)`, oldest first; the last rows of a card too tall for
    /// the room are cut.
    widgets: Vec<(usize, u16)>,
    /// Older cards left out for lack of room.
    hidden: usize,
    editor: u16,
    menu: u16,
    /// The rows of the status bar; the last chip rows are cut when the room is short.
    bar: u16,
    /// The row under the bar that carries the hint. Zero with no bar.
    hint: u16,
}

/// Divides `rows` among the cards (given by their heights, zero for a collapsed widget), the
/// entry, the menu and the status bar (`bar_rows` of chips). The entry and menu keep their rows,
/// then the bar and its hint; the newest cards keep theirs before older ones, and when there is
/// room for none the cards are left out.
fn plan(
    heights: &[u16],
    bar_rows: u16,
    rows: u16,
    editor: u16,
    menu: u16,
    scrollback_ends_blank: bool,
) -> Plan {
    let editor = editor.min(rows);
    let menu = menu.min(rows - editor);
    let mut room = rows - editor - menu;
    let (bar, hint) = match room {
        _ if bar_rows == 0 => (0, 0),
        0 => (0, 0),
        room if room > bar_rows => (bar_rows, 1),
        room => (room, 0),
    };
    room -= bar + hint;
    let lead = u16::from(!scrollback_ends_blank);
    let mut plan = Plan {
        lead: 0,
        widgets: Vec::new(),
        hidden: 0,
        editor,
        menu,
        bar,
        hint,
    };
    if heights.iter().all(|height| *height == 0) || room < lead + 1 {
        return plan;
    }
    let mut budget = room - lead;
    for (index, height) in heights.iter().enumerate().rev() {
        if *height == 0 {
            continue;
        }
        if budget == 0 {
            plan.hidden += 1;
            continue;
        }
        let kept = (*height).min(budget);
        budget -= kept;
        plan.widgets.push((index, kept));
    }
    plan.widgets.reverse();
    plan.lead = lead;
    plan
}

/// How a fullscreen pane divides its body rows above the editor/menu/bar.
#[derive(Debug, PartialEq, Eq)]
struct PaneBodyPlan {
    output: u16,
    separator: u16,
    widgets: Vec<(usize, u16)>,
    mode: u16,
    hidden: usize,
}

/// Allocates `body` rows between tail-clipped recent output and either a `mode!` display or
/// expanded widget cards, reserving room for recent output so widgets do not hide `print!`,
/// errors, or echoes.
fn plan_pane_body(body: u16, recent_rows: usize, in_mode: bool, heights: &[u16]) -> PaneBodyPlan {
    let mut planned = PaneBodyPlan {
        output: 0,
        separator: 0,
        widgets: Vec::new(),
        mode: 0,
        hidden: 0,
    };
    if body == 0 {
        return planned;
    }
    if in_mode {
        if recent_rows == 0 || body <= 4 {
            planned.mode = body;
            return planned;
        }
        let max_output = if body >= 10 { 3 } else { 2 };
        let output = u16::try_from(recent_rows)
            .unwrap_or(u16::MAX)
            .min(max_output);
        let separator = u16::from(body > output + 2);
        planned.output = output;
        planned.separator = separator;
        planned.mode = body.saturating_sub(output + separator);
        return planned;
    }
    if heights.iter().all(|height| *height == 0) {
        planned.output = body;
        return planned;
    }
    let min_output = if recent_rows == 0 || body < 4 {
        0
    } else {
        u16::try_from(recent_rows)
            .unwrap_or(u16::MAX)
            .min((body / 3).max(3).min(body.saturating_sub(3)))
    };
    let mut budget = body.saturating_sub(min_output);
    for (index, height) in heights.iter().enumerate().rev() {
        if *height == 0 {
            continue;
        }
        if budget == 0 {
            planned.hidden += 1;
            continue;
        }
        let kept = (*height).min(budget);
        budget -= kept;
        planned.widgets.push((index, kept));
    }
    planned.widgets.reverse();
    let used_widgets: u16 = planned.widgets.iter().map(|(_, height)| *height).sum();
    planned.output = body.saturating_sub(used_widgets);
    planned
}

/// What goes into the scrollback when a widget leaves the screen: its line between blank rows,
/// so it stands apart from the lines around it. A blank row already there is not doubled.
fn summary_block(line: Line<'static>, scrollback_ends_blank: bool) -> Vec<Line<'static>> {
    let mut block = Vec::new();
    if !scrollback_ends_blank {
        block.push(Line::default());
    }
    block.push(line);
    block.push(Line::default());
    block
}

/// What the dim row under the bar says.
enum Hint<'a> {
    /// Nothing is selected: how to get into the bar.
    Enter,
    /// A chip is selected; `expanded` says whether its card is open.
    Chip { expanded: bool, tabbed: bool },
    /// A card row is selected: what its keys do, and whether the card has tabs.
    Row(&'a [Action], bool),
}

fn push_hint(spans: &mut Vec<Span<'static>>, keys: &str, what: &str) {
    let dim = Style::new().add_modifier(Modifier::DIM);
    let key = Style::new().add_modifier(Modifier::BOLD);
    if spans.last().is_some_and(|span| span.content != " ") {
        spans.push(Span::styled("  ·  ", dim));
    }
    spans.push(Span::styled(keys.to_owned(), key));
    spans.push(Span::styled(format!(" {what}"), dim));
}

fn append_hint(spans: &mut Vec<Span<'static>>, hint: &Hint<'_>, esc_label: &str) {
    match hint {
        Hint::Enter => push_hint(spans, "⌥↓", "status bar"),
        Hint::Chip { expanded, tabbed } => {
            push_hint(spans, "←→", "move");
            push_hint(spans, "⏎", if *expanded { "collapse" } else { "expand" });
            push_hint(spans, "x", "remove");
            if *expanded {
                push_hint(spans, "↑", "rows");
                if *tabbed {
                    push_hint(spans, "tab", "next tab");
                }
            }
            push_hint(spans, "esc", esc_label);
        }
        Hint::Row(actions, tabbed) => {
            for action in *actions {
                push_hint(spans, &action.key.to_string(), &action.label);
            }
            if *tabbed {
                push_hint(spans, "tab", "next tab");
            }
            push_hint(spans, "↑↓", "move");
            push_hint(spans, "esc", esc_label);
        }
    }
}

/// The dim row under the bar: how to get into it, or what the selection can do.
fn hint(hint: &Hint<'_>) -> Line<'static> {
    let mut spans = Vec::new();
    append_hint(&mut spans, hint, "back to the prompt");
    Line::from(spans)
}

enum Question {
    Entry(Box<Entry>),
    Form(Form),
}

impl Question {
    fn abandoned(&self) -> bool {
        match self {
            Self::Entry(entry) => entry.abandoned(),
            Self::Form(form) => form.abandoned(),
        }
    }

    fn rows(&self, available: u16) -> u16 {
        match self {
            Self::Entry(entry) => entry.rows(available),
            Self::Form(form) => form.rows(),
        }
    }

    fn menu_rows(&self) -> u16 {
        match self {
            Self::Entry(entry) => entry.menu_rows(),
            Self::Form(_) => 0,
        }
    }

    fn paste(&mut self, text: &str, history: &[HistoryEntry]) {
        match self {
            Self::Entry(entry) => entry.paste(text, history),
            Self::Form(form) => form.paste(text),
        }
    }
}

/// One printed item retained for fullscreen tail-clipped rendering at any pane width.
enum OutputEntry {
    Lines(Vec<Line<'static>>),
    Card(crate::render::Card),
}

/// Per-pane UI state (used for the coordinator and for each side-by-side pane).
struct PaneState {
    id: usize,
    title: String,
    accent: Option<Color>,
    completer: LanguageCompleter,
    /// The question being asked, while one is.
    question: Option<Question>,
    /// The lines entered, oldest first.
    history: History,
    /// History commands committed by the picker, in submission order.
    history_replay: VecDeque<String>,
    /// The widgets on screen, oldest first.
    widgets: Vec<Running>,
    /// Widgets off the screen, for `/collapse` and `/expand` to bring back.
    kept: Vec<Running>,
    mode: Option<ModeDisplay>,
    /// Where widgets' values send their wakes.
    wakes: mpsc::UnboundedSender<Wake>,
    /// The row a person selected, while one is.
    focus: Option<Focus>,
    /// The text of an entry the engine stopped waiting for, or of the line being typed when an
    /// action ran a line in its place: it comes back in the next line of the same kind.
    draft: Option<(Kind, String)>,
    /// What a person typed for a question the engine had stopped waiting for: it is the next
    /// line.
    stranded: Option<String>,
    /// Displayed text in arrival order, shared by every pane on this screen.
    transcript: Arc<Mutex<String>>,
    /// Blocks of lines waiting to go above the inline viewport (coordinator in inline mode only).
    scrollback: Vec<Vec<Line<'static>>>,
    /// Tail-clipped output entries for fullscreen rendering.
    recent: VecDeque<OutputEntry>,
    /// Whether the last line put into the scrollback is blank.
    ends_blank: bool,
    /// Summaries of widgets that ended while a line ran: they wait for the line's own output.
    ended: Vec<Line<'static>>,
    /// Keys and pastes that arrived while no question was open.
    typeahead: VecDeque<Event>,
}

impl PaneState {
    fn new(
        id: usize,
        title: String,
        accent: Option<Color>,
        completer: LanguageCompleter,
        wakes: mpsc::UnboundedSender<Wake>,
        history: History,
    ) -> Self {
        Self {
            id,
            title,
            accent,
            completer,
            question: None,
            history,
            history_replay: VecDeque::new(),
            widgets: Vec::new(),
            kept: Vec::new(),
            mode: None,
            wakes,
            focus: None,
            draft: None,
            stranded: None,
            transcript: Arc::default(),
            scrollback: Vec::new(),
            recent: VecDeque::new(),
            ends_blank: false,
            ended: Vec::new(),
            typeahead: VecDeque::new(),
        }
    }

    fn visible_widgets(&self) -> &[Running] {
        match &self.mode {
            Some(mode) => std::slice::from_ref(&mode.0),
            None => &self.widgets,
        }
    }

    fn reap_abandoned(&mut self) {
        if self.question.as_ref().is_some_and(Question::abandoned)
            && let Some(Question::Entry(entry)) = self.question.take()
            && matches!(entry.kind(), Kind::Line | Kind::Answer | Kind::Literal)
        {
            let kind = entry.kind();
            let text = entry.text();
            if !text.is_empty() {
                self.draft = Some((kind, text));
            }
        }
    }

    fn ask(&mut self, ask: Ask, width: u16, inline: bool, root_console: &Console) {
        self.reap_abandoned();
        match ask {
            Ask::Line { label, reply } => {
                self.flush_ended(inline);
                if let Some(typed) = self.stranded.take() {
                    let _ = reply.send(Some(typed));
                } else {
                    let entry = Entry::new(Kind::Line, format!("{label}> "), reply);
                    let entry = match self.draft.take() {
                        Some((Kind::Line, draft)) => entry.with_text(&draft),
                        other => {
                            self.draft = other;
                            entry
                        }
                    };
                    self.question = Some(Question::Entry(Box::new(entry)));
                    self.submit_next_history_command(inline);
                }
            }
            Ask::ModeLine { prompt, reply } => {
                self.flush_ended(inline);
                let entry = Entry::new(Kind::Literal, prompt, reply);
                let entry = match self.draft.take() {
                    Some((Kind::Literal, draft)) => entry.with_text(&draft),
                    other => {
                        self.draft = other;
                        entry
                    }
                };
                self.question = Some(Question::Entry(Box::new(entry)));
            }
            Ask::ShowMode(view) => {
                self.focus = None;
                self.mode = Some(ModeDisplay(Running::new(self.id, view, self.wakes.clone())));
            }
            Ask::ClearMode { reply } => {
                self.mode = None;
                let _ = reply.send(());
            }
            Ask::Commands(commands) => self.completer.commands(commands),
            Ask::Answer { name, reply } => {
                let entry = Entry::new(Kind::Answer, format!("{name}> "), reply);
                self.question = Some(Question::Entry(Box::new(entry)));
            }
            Ask::Form { fields, reply } => {
                self.focus = None;
                self.question = Some(Question::Form(Form::new(fields, reply)));
            }
            Ask::Password { reply } => {
                let entry = Entry::new(Kind::Password, "Password: ".to_owned(), reply);
                self.question = Some(Question::Entry(Box::new(entry)));
            }
            Ask::Print(printed) => self.print(printed, width, inline),
            Ask::Transcript { reply } => {
                let _ = reply.send(self.transcript.lock().unwrap().clone());
            }
            Ask::Show(shown) => self.show(shown, inline),
            Ask::Forget { id } => {
                self.remove_chip(id);
                self.kept.retain(|widget| widget.id != id);
            }
            Ask::Present {
                id,
                presentation,
                reply,
            } => {
                let _ = reply.send(self.present(id, presentation));
            }
            // Handled at Screen level before reaching PaneState.
            Ask::AddPane { .. }
            | Ask::RemovePane { .. }
            | Ask::FocusPane { .. }
            | Ask::AnimateType { .. }
            | Ask::Settle { .. }
            | Ask::Finish { .. } => {}
        }
        self.replay(inline, root_console);
    }

    fn print(&mut self, printed: Printed, width: u16, inline: bool) {
        match printed {
            Printed::Card(card) => {
                let _ = writeln!(self.transcript.lock().unwrap(), "{}", card.plain());
                if inline {
                    let lines = card.lines(width);
                    if let Some(last) = lines.last() {
                        self.ends_blank = last.width() == 0;
                    }
                    self.scrollback.push(lines);
                } else {
                    self.ends_blank = true;
                    self.push_recent(OutputEntry::Card(card));
                }
            }
            other => {
                let lines = match other {
                    Printed::Input(source) => source
                        .lines()
                        .enumerate()
                        .map(|(index, line)| style_command_line("> ", line, index == 0))
                        .collect(),
                    Printed::Text(text) | Printed::Help(text) => text.lines,
                    Printed::Json { shown, note } => {
                        let mut lines = render::lines(&shown);
                        lines.extend(note.map(Line::from));
                        lines
                    }
                    Printed::Error { message, .. } | Printed::InitError(message) => {
                        let red = Style::new().fg(Color::Red);
                        let mut lines = Vec::new();
                        for (index, line) in message.split('\n').enumerate() {
                            let mut spans = Vec::new();
                            if index == 0 {
                                spans.push(Span::styled(
                                    "error: ",
                                    red.add_modifier(Modifier::BOLD),
                                ));
                            }
                            spans.push(Span::styled(line.to_owned(), red));
                            lines.push(Line::from(spans));
                        }
                        lines
                    }
                    Printed::Card(_) => unreachable!(),
                };
                self.push_lines(lines, inline);
            }
        }
    }

    fn push_recent(&mut self, entry: OutputEntry) {
        if self.recent.len() >= MAX_RECENT_ENTRIES {
            self.recent.pop_front();
        }
        self.recent.push_back(entry);
    }

    /// Queues `lines` for scrollback (inline mode) or tail-clipped output (fullscreen mode)
    /// without cloning between the two.
    fn push_lines(&mut self, lines: Vec<Line<'static>>, inline: bool) {
        {
            let mut transcript = self.transcript.lock().unwrap();
            for line in &lines {
                let _ = writeln!(transcript, "{line}");
            }
        }
        if let Some(last) = lines.last() {
            self.ends_blank = last.width() == 0;
        }
        if inline {
            self.scrollback.push(lines);
        } else {
            self.push_recent(OutputEntry::Lines(lines));
        }
    }

    /// Renders up to `limit` tail wrapped lines from `recent` at `width`.
    fn tail_lines(&self, width: u16, limit: usize) -> Vec<Line<'static>> {
        if limit == 0 || width == 0 {
            return Vec::new();
        }
        let mut chunks: Vec<Vec<Line<'static>>> = Vec::new();
        let mut total = 0usize;
        for entry in self.recent.iter().rev() {
            let wrapped = match entry {
                OutputEntry::Lines(lines) => render::wrap(lines.clone(), width),
                OutputEntry::Card(card) => card.lines(width),
            };
            total += wrapped.len();
            chunks.push(wrapped);
            if total >= limit {
                break;
            }
        }
        let mut all = Vec::with_capacity(total);
        for chunk in chunks.into_iter().rev() {
            all.extend(chunk);
        }
        let skip = all.len().saturating_sub(limit);
        all.split_off(skip)
    }

    fn show(&mut self, shown: Shown, inline: bool) {
        let mut widget = Running::new(self.id, shown, self.wakes.clone());
        if widget.done() {
            widget.stop_following();
            self.end(&widget, inline);
            self.kept.push(widget);
        } else {
            self.widgets.push(widget);
        }
    }

    fn present(&mut self, id: u64, presentation: Presentation) -> Result<(), String> {
        let known = self.widgets.iter().chain(&self.kept).any(|w| w.id == id);
        if !known {
            return Err("the terminal no longer has its widget".to_owned());
        }
        if presentation == Presentation::Hidden {
            self.remove_chip(id);
            return Ok(());
        }
        if let Some(index) = self.kept.iter().position(|widget| widget.id == id) {
            let mut widget = self.kept.remove(index);
            widget.follower = follow(self.id, widget.id, widget.view.clone(), self.wakes.clone());
            widget.value = widget.view.read();
            widget.pinned = true;
            self.widgets.push(widget);
        }
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.expanded = presentation == Presentation::Expanded;
        }
        self.reselect();
        Ok(())
    }

    fn remove_chip(&mut self, id: u64) {
        if let Some(index) = self.widgets.iter().position(|widget| widget.id == id) {
            let mut widget = self.widgets.remove(index);
            widget.stop_following();
            widget.expanded = false;
            widget.pinned = false;
            self.kept.push(widget);
        }
        self.reselect();
    }

    fn woke(&mut self, wake: &Wake, inline: bool) {
        if let Some(ModeDisplay(widget)) = &mut self.mode
            && widget.id == wake.id
        {
            widget.value = widget.view.read();
            return;
        }
        if let Some(index) = self.widgets.iter().position(|widget| widget.id == wake.id) {
            let widget = &mut self.widgets[index];
            widget.value = widget.view.read();
            if !widget.pinned && (wake.closed || widget.done()) {
                let mut widget = self.widgets.remove(index);
                widget.stop_following();
                self.end(&widget, inline);
                self.kept.push(widget);
            }
        }
        self.reselect();
    }

    fn end(&mut self, widget: &Running, inline: bool) {
        if self.question.is_none() {
            self.ended.push(widget.summary());
        } else {
            self.print_ended(widget.summary(), inline);
        }
    }

    fn print_ended(&mut self, summary: Line<'static>, inline: bool) {
        let block = summary_block(summary, self.ends_blank);
        self.push_lines(block, inline);
    }

    fn flush_ended(&mut self, inline: bool) {
        for summary in std::mem::take(&mut self.ended) {
            self.print_ended(summary, inline);
        }
    }

    fn selectable(&self) -> Vec<Focus> {
        self.widgets
            .iter()
            .filter(|widget| widget.expanded)
            .flat_map(|widget| {
                (0..widget.rows().len()).map(|row| Focus::Row {
                    widget: widget.id,
                    row,
                })
            })
            .collect()
    }

    fn reselect(&mut self) {
        let Some(focus) = self.focus else {
            return;
        };
        let Some(widget) = self.widgets.iter().find(|w| w.id == focus.widget()) else {
            self.focus = None;
            return;
        };
        self.focus = match focus {
            Focus::Row { widget: id, row } => match widget.rows().len() {
                rows if widget.expanded && rows > 0 => Some(Focus::Row {
                    widget: id,
                    row: row.min(rows - 1),
                }),
                _ => Some(Focus::Chip(id)),
            },
            chip @ Focus::Chip(_) => Some(chip),
        };
    }

    fn select_key(&mut self, key: KeyEvent, inline: bool) {
        let Some(focus) = self.focus else {
            return;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.code == KeyCode::Char('c') && control {
            self.focus = None;
            return;
        }
        if self
            .widgets
            .iter()
            .find(|widget| widget.id == focus.widget())
            .is_some_and(|widget| widget.expanded && widget.drawing.key(&widget.value, key.code))
        {
            return;
        }
        if key.code == KeyCode::Esc {
            self.focus = None;
            return;
        }
        if key.code == SWITCH_TAB {
            if let Some(widget) = self.widgets.iter_mut().find(|w| w.id == focus.widget())
                && widget.expanded
            {
                widget.next_tab();
            }
            return;
        }
        match focus {
            Focus::Chip(id) => self.chip_key(id, key.code, control),
            Focus::Row { .. } => self.row_key(focus, key.code, control, inline),
        }
    }

    fn chip_key(&mut self, id: u64, code: KeyCode, control: bool) {
        let at = self.widgets.iter().position(|widget| widget.id == id);
        let Some(at) = at else {
            self.focus = None;
            return;
        };
        match code {
            KeyCode::Left => self.focus = Some(Focus::Chip(self.widgets[at.saturating_sub(1)].id)),
            KeyCode::Right => {
                let next = (at + 1).min(self.widgets.len() - 1);
                self.focus = Some(Focus::Chip(self.widgets[next].id));
            }
            KeyCode::Enter => self.widgets[at].expanded = !self.widgets[at].expanded,
            KeyCode::Char('x') if !control => {
                self.remove_chip(id);
                self.focus = self
                    .widgets
                    .get(at.min(self.widgets.len().saturating_sub(1)))
                    .map(|widget| Focus::Chip(widget.id));
            }
            KeyCode::Up => {
                let rows = self.selectable();
                let own = rows
                    .iter()
                    .rev()
                    .find(|row| matches!(row, Focus::Row { widget, .. } if *widget == id));
                self.focus = own.or(rows.last()).copied().or(self.focus);
            }
            _ => {}
        }
    }

    fn row_key(&mut self, focus: Focus, code: KeyCode, control: bool, inline: bool) {
        let Focus::Row { widget: id, row } = focus else {
            return;
        };
        let rows = self.selectable();
        let at = rows.iter().position(|candidate| *candidate == focus);
        match (code, at) {
            (KeyCode::Up, Some(at)) => self.focus = Some(rows[at.saturating_sub(1)]),
            (KeyCode::Down, Some(at)) if at + 1 < rows.len() => self.focus = Some(rows[at + 1]),
            (KeyCode::Down, _) => self.focus = Some(Focus::Chip(id)),
            (KeyCode::Enter | KeyCode::Char(_), _) if !control => {
                let actions = self
                    .widgets
                    .iter()
                    .find(|widget| widget.id == id)
                    .and_then(|widget| widget.rows().into_iter().nth(row))
                    .map(|row| row.actions)
                    .unwrap_or_default();
                let chosen = match code {
                    KeyCode::Char(character) => actions
                        .into_iter()
                        .find(|action| action.key == character.to_ascii_lowercase()),
                    _ => actions.into_iter().next(),
                };
                if let Some(action) = chosen {
                    self.run(&action.line, inline);
                }
            }
            _ => {}
        }
    }

    fn run(&mut self, line: &str, inline: bool) {
        if self.mode.is_some() || matches!(self.question, Some(Question::Form(_))) {
            return;
        }
        self.focus = None;
        if let Some(Question::Entry(entry)) = self.question.as_ref() {
            let draft = entry.text();
            if !draft.is_empty() {
                self.draft = Some((entry.kind(), draft));
            }
        }
        self.submit(line, inline);
    }

    fn event(&mut self, event: Event, inline: bool, root_console: &Console) {
        self.reap_abandoned();
        if self.question.is_none() {
            match event {
                Event::Key(key) if key.kind == KeyEventKind::Release => {}
                Event::Key(key)
                    if key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    root_console.interrupt();
                }
                Event::Key(_) | Event::Paste(_) => self.typeahead.push_back(event),
                _ => {}
            }
            return;
        }
        match event {
            Event::Key(key) => self.key(key, inline),
            Event::Paste(text) => {
                if let Some(question) = &mut self.question {
                    question.paste(&text, self.history.entries());
                }
            }
            _ => {}
        }
    }

    fn replay(&mut self, inline: bool, root_console: &Console) {
        while self.question.is_some() {
            let Some(event) = self.typeahead.pop_front() else {
                break;
            };
            self.event(event, inline, root_console);
        }
    }

    fn key(&mut self, key: KeyEvent, inline: bool) {
        if let Some(Question::Form(form)) = &mut self.question {
            let submitted = match form.key(key) {
                FormStep::Stay => return,
                FormStep::Submit => true,
                FormStep::Cancel => false,
            };
            if let Some(Question::Form(form)) = self.question.take() {
                form.finish(submitted);
            }
            return;
        }
        if self.focus.is_some() {
            if key.kind != KeyEventKind::Release {
                self.select_key(key, inline);
            }
            return;
        }
        let Some(Question::Entry(entry)) = &mut self.question else {
            return;
        };
        if entry.kind() == Kind::Literal
            && key.modifiers.is_empty()
            && key.kind != KeyEventKind::Release
            && let Some(ModeDisplay(widget)) = &self.mode
            && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
            && widget.drawing.key(&widget.value, key.code)
        {
            return;
        }
        // Option+Down at a line's prompt, with no menu open, moves into the status bar.
        if key.code == KeyCode::Down
            && key.modifiers == KeyModifiers::ALT
            && key.kind != KeyEventKind::Release
            && entry.kind() == Kind::Line
            && entry.menu_rows() == 0
        {
            self.focus = self.widgets.first().map(|widget| Focus::Chip(widget.id));
            if self.focus.is_some() {
                return;
            }
        }
        let Some(Question::Entry(entry)) = &mut self.question else {
            return;
        };
        match entry.key(key, self.history.entries(), &self.completer) {
            Step::Stay => {}
            Step::Submit(text) => self.submit(&text, inline),
            Step::Replay(commands) => {
                self.history_replay = commands;
                self.submit_next_history_command(inline);
            }
            Step::Cancel | Step::Eof => self.abandon(inline),
        }
    }

    fn submit_next_history_command(&mut self, inline: bool) {
        if self
            .question
            .as_ref()
            .is_some_and(|question| !question.abandoned())
            && let Some(text) = self.history_replay.pop_front()
        {
            self.submit(&text, inline);
        }
    }

    fn submit(&mut self, text: &str, inline: bool) {
        let Some(Question::Entry(entry)) = self.question.take() else {
            return;
        };
        let kind = entry.kind();
        let input = match kind {
            Kind::Literal => crate::engine::dump_arguments(text).is_some(),
            Kind::Line => !matches!(
                crate::syntax::parse(text),
                Ok(crate::syntax::Parsed::Statement(statement)) if statement.input == Some(false)
            ),
            Kind::Answer => inline || !text.trim().is_empty(),
            Kind::Password => true,
        };
        if input {
            self.push_lines(entry.echo(text), inline);
        }
        if kind == Kind::Line
            && let Err(error) = self.history.push(text, input)
        {
            self.print(
                Printed::InitError(format!("Could not save command history: {error}")),
                80,
                inline,
            );
        }
        let unread = entry.finish(Some(text.to_owned()));
        if matches!(kind, Kind::Line | Kind::Answer) {
            self.stranded = unread;
        }
    }

    fn abandon(&mut self, inline: bool) {
        if let Some(Question::Entry(entry)) = self.question.take() {
            if matches!(entry.kind(), Kind::Answer | Kind::Password) {
                self.push_lines(vec![Line::from(format!("{}^C", entry.prompt()))], inline);
            }
            entry.finish(None);
        }
    }

    fn chips(&self) -> Vec<Line<'static>> {
        let mode = self.mode.is_some();
        let focus = self.focus;
        self.visible_widgets()
            .iter()
            .filter(|_| !mode)
            .map(|widget| widget.chip(focus.is_some_and(|focus| focus.widget() == widget.id)))
            .collect()
    }

    fn widget_heights(&self, width: u16) -> Vec<u16> {
        let mode = self.mode.is_some();
        let frame_size = if mode { 0 } else { 2 };
        self.visible_widgets()
            .iter()
            .map(|widget| {
                if mode || widget.expanded {
                    widget
                        .drawing
                        .height(&widget.value, widget.tab, width.saturating_sub(frame_size))
                        .saturating_add(frame_size)
                } else {
                    0
                }
            })
            .collect()
    }

    fn active_hint_state(&self) -> (Option<Vec<Action>>, bool, bool) {
        let row_actions = match self.focus {
            Some(Focus::Row { widget, row }) => self
                .widgets
                .iter()
                .find(|w| w.id == widget)
                .and_then(|w| Some(w.rows().get(row)?.actions.clone())),
            _ => None,
        };
        let chip_expanded = match self.focus {
            Some(Focus::Chip(id)) => self.widgets.iter().any(|w| w.id == id && w.expanded),
            _ => false,
        };
        let tabbed = self.focus.is_some_and(|focus| {
            self.widgets
                .iter()
                .any(|w| w.id == focus.widget() && w.tabbed())
        });
        (row_actions, chip_expanded, tabbed)
    }

    /// Shared inner renderer for widgets/mode, input question + cursor, and status bar chips.
    #[allow(clippy::too_many_arguments)]
    fn draw_contents(
        &self,
        frame: &mut Frame,
        widget_areas: &[Rect],
        widget_indices: &[usize],
        editor_area: Rect,
        menu_area: Rect,
        bar_area: Rect,
        bar: &[Line<'static>],
        is_active: bool,
    ) {
        let mode = self.mode.is_some();
        let widgets = self.visible_widgets();
        for (&index, area) in widget_indices.iter().zip(widget_areas) {
            if area.height == 0 {
                continue;
            }
            let widget = &widgets[index];
            let row = match self.focus {
                Some(Focus::Row { widget: id, row }) if id == widget.id => Some(row),
                _ => None,
            };
            let inner = if mode {
                *area
            } else {
                paint_card(
                    frame.buffer_mut(),
                    *area,
                    &widget.name,
                    is_active && self.focus.is_some_and(|f| f.widget() == widget.id),
                )
            };
            widget.drawing.draw(
                &widget.value,
                Pulse::new(widget.started.elapsed()),
                widget.tab,
                row,
                inner,
                frame.buffer_mut(),
            );
        }
        if let Some(question) = &self.question {
            let cursor = match question {
                Question::Entry(entry) => {
                    entry.render(frame, editor_area, menu_area, &self.history)
                }
                Question::Form(form) => form.render(frame, editor_area),
            };
            if is_active && self.focus.is_none() {
                frame.set_cursor_position(cursor);
            }
        }
        if bar_area.height > 0 {
            let shown = bar.iter().take(usize::from(bar_area.height)).cloned();
            frame.render_widget(
                Paragraph::new(Text::from(shown.collect::<Vec<_>>())),
                bar_area,
            );
        }
    }

    fn draw_inline(&self, frame: &mut Frame, plan: &Plan, bar: &[Line<'static>]) {
        let mut constraints = vec![Constraint::Length(plan.lead)];
        constraints.extend(
            plan.widgets
                .iter()
                .map(|(_, height)| Constraint::Length(*height)),
        );
        constraints.extend([
            Constraint::Length(plan.editor),
            Constraint::Length(plan.menu),
            Constraint::Length(plan.bar),
            Constraint::Length(plan.hint),
        ]);
        let areas = Layout::vertical(constraints).split(frame.area());
        let widget_indices: Vec<usize> = plan.widgets.iter().map(|(index, _)| *index).collect();
        let at = areas.len() - 4;
        self.draw_contents(
            frame,
            &areas[1..at],
            &widget_indices,
            areas[at],
            areas[at + 1],
            areas[at + 2],
            bar,
            true,
        );
        if plan.hint > 0 {
            let (row_actions, chip_expanded, tabbed) = self.active_hint_state();
            let kind = match (&row_actions, self.focus) {
                (Some(actions), _) => Hint::Row(actions, tabbed),
                (None, Some(_)) => Hint::Chip {
                    expanded: chip_expanded,
                    tabbed,
                },
                (None, None) => Hint::Enter,
            };
            let mut line = hint(&kind);
            if plan.hidden > 0 {
                line.spans.push(Span::styled(
                    format!("  ·  {} older hidden", plan.hidden),
                    Style::new().add_modifier(Modifier::DIM),
                ));
            }
            frame.render_widget(Paragraph::new(line), areas[at + 3]);
        }
    }

    fn draw_fullscreen(&self, frame: &mut Frame, area: Rect, is_active: bool, settling: bool) {
        let accent = self
            .accent
            .unwrap_or(if self.id == 0 { Color::Cyan } else { FG });
        let (border_type, border_style, title_style, title_text) = if is_active {
            (
                BorderType::Thick,
                Style::new().fg(accent),
                Style::new().fg(accent).add_modifier(Modifier::BOLD),
                format!(" ● {} ", self.title),
            )
        } else {
            (
                BorderType::Plain,
                Style::new().fg(BORDER),
                Style::new().fg(self.accent.unwrap_or(BORDER)),
                format!(" {} ", self.title),
            )
        };
        let mut block = Block::default()
            .borders(Borders::ALL)
            .border_type(border_type)
            .border_style(border_style)
            .title(Span::styled(title_text, title_style));
        if self.question.is_none() && !settling {
            block = block.title_bottom(
                Line::from(Span::styled(
                    " running… ",
                    Style::new().add_modifier(Modifier::DIM),
                ))
                .right_aligned(),
            );
        }
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let mode = self.mode.is_some();
        let editor = self
            .question
            .as_ref()
            .map_or(0, |question| question.rows(inner.height))
            .min(inner.height.min(6));
        let menu = self
            .question
            .as_ref()
            .map_or(0, Question::menu_rows)
            .min(inner.height.saturating_sub(editor).min(5));
        let bar = bar_lines(self.chips(), inner.width);
        let bar_rows = u16::try_from(bar.len())
            .unwrap_or(u16::MAX)
            .min(inner.height.saturating_sub(editor + menu).min(2));
        let body = inner.height.saturating_sub(editor + menu + bar_rows);
        let heights = self.widget_heights(inner.width);
        let tail = self.tail_lines(inner.width, usize::from(body));
        let body_plan = plan_pane_body(body, tail.len(), mode, &heights);

        let mut constraints = vec![
            Constraint::Length(body_plan.output),
            Constraint::Length(body_plan.separator),
        ];
        let widget_indices: Vec<usize> = if mode {
            constraints.push(Constraint::Length(body_plan.mode));
            vec![0]
        } else {
            for (_, height) in &body_plan.widgets {
                constraints.push(Constraint::Length(*height));
            }
            body_plan.widgets.iter().map(|(index, _)| *index).collect()
        };
        constraints.extend([
            Constraint::Length(editor),
            Constraint::Length(menu),
            Constraint::Length(bar_rows),
        ]);
        let areas = Layout::vertical(constraints).split(inner);

        if body_plan.output > 0 {
            let take = usize::from(body_plan.output);
            let skip = tail.len().saturating_sub(take);
            frame.render_widget(Paragraph::new(Text::from(tail[skip..].to_vec())), areas[0]);
        }
        if body_plan.separator > 0 {
            let rule = "─".repeat(usize::from(inner.width));
            frame.render_widget(
                Paragraph::new(Line::styled(
                    rule,
                    Style::new().fg(BORDER).add_modifier(Modifier::DIM),
                )),
                areas[1],
            );
        }
        let tail_start = areas.len() - 3;
        self.draw_contents(
            frame,
            &areas[2..tail_start],
            &widget_indices,
            areas[tail_start],
            areas[tail_start + 1],
            areas[tail_start + 2],
            &bar,
            is_active,
        );
    }
}

enum TypingPhase {
    FocusBeat,
    Typing,
    SubmitBeat,
}

struct TypingAnimation {
    pane_id: usize,
    chars: Vec<char>,
    typed: usize,
    echo: bool,
    text: String,
    per_char: Duration,
    phase: TypingPhase,
    delay: Duration,
    deadline: Option<tokio::time::Instant>,
    reply: oneshot::Sender<bool>,
}

impl TypingAnimation {
    fn new(
        pane_id: usize,
        text: String,
        echo: bool,
        focus_delay: Duration,
        reply: oneshot::Sender<bool>,
    ) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let per_char = typing_char_delay(chars.len());
        Self {
            pane_id,
            chars,
            typed: 0,
            echo,
            text,
            per_char,
            phase: TypingPhase::FocusBeat,
            delay: focus_delay,
            deadline: None,
            reply,
        }
    }

    fn arm_deadline(&mut self) -> tokio::time::Instant {
        *self
            .deadline
            .get_or_insert_with(|| tokio::time::Instant::now() + self.delay)
    }

    /// Advances one animation step against `pane`. Returns `Some(self)` if more steps remain, or
    /// `None` once complete (after echoing and replying). Resets `deadline` to `None` so the
    /// screen always flushes the updated frame before the next beat's timer starts.
    fn advance(mut self, pane: &mut PaneState) -> Option<Self> {
        match self.phase {
            TypingPhase::FocusBeat | TypingPhase::Typing => {
                if let Some(&ch) = self.chars.get(self.typed) {
                    if let Some(Question::Entry(entry)) = &mut pane.question {
                        entry.push_char(ch);
                    }
                    self.typed += 1;
                }
                if self.typed >= self.chars.len() {
                    self.phase = TypingPhase::SubmitBeat;
                    self.delay = SUBMIT_BEAT;
                } else {
                    self.phase = TypingPhase::Typing;
                    self.delay = self.per_char;
                }
                self.deadline = None;
                Some(self)
            }
            TypingPhase::SubmitBeat => {
                if let Some(Question::Entry(entry)) = pane.question.take()
                    && self.echo
                {
                    pane.push_lines(entry.echo(&self.text), false);
                }
                let _ = self.reply.send(true);
                None
            }
        }
    }
}

/// Active scripted pacing beat on the terminal screen. Every variant starts with `deadline: None`
/// and arms its timer only *after* `Screen::render` flushes the frame for that beat.
enum Pacing {
    Typing(TypingAnimation),
    Pause {
        pane_id: Option<usize>,
        delay: Duration,
        deadline: Option<tokio::time::Instant>,
        reply: oneshot::Sender<()>,
    },
    ReturnFocus {
        delay: Duration,
        deadline: Option<tokio::time::Instant>,
        ask: Ask,
    },
}

impl Pacing {
    fn arm_deadline(&mut self) -> tokio::time::Instant {
        match self {
            Self::Typing(anim) => anim.arm_deadline(),
            Self::Pause {
                delay, deadline, ..
            }
            | Self::ReturnFocus {
                delay, deadline, ..
            } => *deadline.get_or_insert_with(|| tokio::time::Instant::now() + *delay),
        }
    }

    fn settling_pane(&self) -> Option<usize> {
        match self {
            Self::Pause { pane_id, .. } => *pane_id,
            Self::ReturnFocus { .. } => Some(0),
            Self::Typing(_) => None,
        }
    }

    fn belongs_to_pane(&self, id: usize) -> bool {
        match self {
            Self::Typing(anim) => anim.pane_id == id,
            Self::Pause { pane_id, .. } => *pane_id == Some(id),
            Self::ReturnFocus { .. } => false,
        }
    }
}

struct Screen {
    terminal: Term,
    size: Size,
    fullscreen: bool,
    coordinator: PaneState,
    panes: Vec<PaneState>,
    /// Index of the focused pane: `0` is the coordinator, `1..=panes.len()` are child panes.
    active: usize,
    /// True when `$pane.focus()` explicitly focused a child pane so the next coordinator prompt
    /// does not snap focus back to the coordinator.
    explicit_focus: bool,
    pacing: Option<Pacing>,
    wakes: mpsc::UnboundedSender<Wake>,
    console: Console,
    raw: RawMode,
}

impl Screen {
    fn new(
        completer: LanguageCompleter,
        wakes: mpsc::UnboundedSender<Wake>,
        console: Console,
        history: History,
    ) -> io::Result<Self> {
        let raw = RawMode::enter()?;
        let terminal = make(1)?;
        let size = terminal.size()?;
        let coordinator = PaneState::new(
            0,
            "Coordinator".to_owned(),
            Some(Color::Cyan),
            completer,
            wakes.clone(),
            history,
        );
        Ok(Self {
            terminal,
            size,
            fullscreen: false,
            coordinator,
            panes: Vec::new(),
            active: 0,
            explicit_focus: false,
            pacing: None,
            wakes,
            console,
            raw,
        })
    }

    fn has_widgets(&self) -> bool {
        !self.coordinator.widgets.is_empty()
            || self.panes.iter().any(|pane| !pane.widgets.is_empty())
    }

    fn pane_by_id_mut(&mut self, id: usize) -> Option<&mut PaneState> {
        if id == 0 {
            Some(&mut self.coordinator)
        } else {
            self.panes.iter_mut().find(|pane| pane.id == id)
        }
    }

    fn active_pane(&self) -> &PaneState {
        if self.active == 0 {
            &self.coordinator
        } else {
            self.panes.get(self.active - 1).unwrap_or(&self.coordinator)
        }
    }

    fn active_pane_mut(&mut self) -> &mut PaneState {
        if self.active == 0 {
            &mut self.coordinator
        } else if let Some(pane) = self.panes.get_mut(self.active - 1) {
            pane
        } else {
            self.active = 0;
            &mut self.coordinator
        }
    }

    fn enter_fullscreen(&mut self, input: &Input) -> io::Result<()> {
        if self.fullscreen {
            return Ok(());
        }
        input.pausing(|| -> io::Result<()> {
            self.clear_viewport()?;
            self.raw.enter_alternate()?;
            self.terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
            self.size = self.terminal.size()?;
            self.terminal.clear()?;
            Ok(())
        })?;
        self.fullscreen = true;
        Ok(())
    }

    fn leave_fullscreen(&mut self, input: &Input) -> io::Result<()> {
        if !self.fullscreen {
            return Ok(());
        }
        let deferred = match self.pacing.take() {
            Some(Pacing::ReturnFocus { ask, .. }) => Some(ask),
            other => {
                self.pacing = other;
                self.cancel_pacing();
                None
            }
        };
        input.pausing(|| -> io::Result<()> {
            self.raw.leave_alternate();
            self.terminal = make(1)?;
            self.size = self.terminal.size()?;
            Ok(())
        })?;
        self.fullscreen = false;
        self.coordinator.recent.clear();
        self.active = 0;
        self.explicit_focus = false;
        if let Some(ask) = deferred {
            let width = self.size.width;
            let root = self.console.clone();
            self.coordinator.ask(ask, width, true, &root);
        }
        Ok(())
    }

    fn add_pane(
        &mut self,
        id: usize,
        title: String,
        color: Option<Color>,
        showcase: Option<std::path::PathBuf>,
        completer: LanguageCompleter,
        input: &Input,
    ) -> io::Result<()> {
        self.enter_fullscreen(input)?;
        let pane = PaneState {
            transcript: self.coordinator.transcript.clone(),
            ..PaneState::new(
                id,
                title,
                color,
                completer,
                self.wakes.clone(),
                History::load(None, showcase),
            )
        };
        self.panes.push(pane);
        Ok(())
    }

    fn remove_pane(&mut self, id: usize, input: &Input) -> io::Result<()> {
        if self
            .pacing
            .as_ref()
            .is_some_and(|pacing| pacing.belongs_to_pane(id))
        {
            self.cancel_pacing();
        }
        if let Some(pos) = self.panes.iter().position(|pane| pane.id == id) {
            self.panes.remove(pos);
            let removed_index = pos + 1;
            if self.active == removed_index {
                self.active = 0;
            } else if self.active > removed_index {
                self.active -= 1;
            }
        }
        if self.panes.is_empty() {
            self.leave_fullscreen(input)?;
        }
        Ok(())
    }

    /// Moves focus to `id` (`0` is coordinator) and returns whether the focused pane changed.
    fn focus_pane(&mut self, id: usize, explicit: bool) -> bool {
        let previous = self.active;
        if id == 0 {
            self.active = 0;
            self.explicit_focus = false;
        } else if let Some(pos) = self.panes.iter().position(|pane| pane.id == id) {
            self.active = pos + 1;
            self.explicit_focus = explicit;
        }
        self.active != previous
    }

    fn start_focus_beat(&mut self, id: usize, reply: oneshot::Sender<()>) {
        let changed = self.focus_pane(id, true);
        if self.fullscreen && changed {
            self.cancel_pacing();
            self.pacing = Some(Pacing::Pause {
                pane_id: Some(id),
                delay: FOCUS_BEAT,
                deadline: None,
                reply,
            });
        } else {
            let _ = reply.send(());
        }
    }

    fn start_settle(&mut self, pane_id: usize, reply: oneshot::Sender<()>) {
        if !self.fullscreen || self.pane_by_id_mut(pane_id).is_none() {
            let _ = reply.send(());
            return;
        }
        self.cancel_pacing();
        self.pacing = Some(Pacing::Pause {
            pane_id: Some(pane_id),
            delay: SETTLE_BEAT,
            deadline: None,
            reply,
        });
    }

    fn start_return_focus(&mut self, ask: Ask) {
        self.cancel_pacing();
        self.active = 0;
        self.pacing = Some(Pacing::ReturnFocus {
            delay: FOCUS_BEAT,
            deadline: None,
            ask,
        });
    }

    fn start_animation(
        &mut self,
        pane_id: usize,
        kind: Kind,
        prompt: String,
        text: String,
        echo: bool,
        reply: oneshot::Sender<bool>,
    ) {
        if !self.fullscreen || self.pane_by_id_mut(pane_id).is_none() {
            let _ = reply.send(false);
            return;
        }
        self.cancel_pacing();
        let focus_changed = self.focus_pane(pane_id, false);
        if let Some(pane) = self.pane_by_id_mut(pane_id) {
            pane.reap_abandoned();
            pane.focus = None;
            pane.question = Some(Question::Entry(Box::new(Entry::animated(kind, prompt))));
        }
        let focus_delay = if focus_changed {
            FOCUS_BEAT
        } else {
            SAME_PANE_BEAT
        };
        self.pacing = Some(Pacing::Typing(TypingAnimation::new(
            pane_id,
            text,
            echo,
            focus_delay,
            reply,
        )));
    }

    fn arm_pace_deadline(&mut self) -> Option<tokio::time::Instant> {
        self.pacing.as_mut().map(Pacing::arm_deadline)
    }

    fn advance_pace(&mut self) {
        let Some(pacing) = self.pacing.take() else {
            return;
        };
        match pacing {
            Pacing::Typing(anim) => {
                let Some(pane) = self.pane_by_id_mut(anim.pane_id) else {
                    let _ = anim.reply.send(false);
                    return;
                };
                self.pacing = anim.advance(pane).map(Pacing::Typing);
            }
            Pacing::Pause { reply, .. } => {
                let _ = reply.send(());
            }
            Pacing::ReturnFocus { ask, .. } => {
                let width = self.size.width;
                let inline = !self.fullscreen;
                let root = self.console.clone();
                self.coordinator.ask(ask, width, inline, &root);
            }
        }
    }

    fn cancel_pacing(&mut self) {
        if let Some(pacing) = self.pacing.take() {
            match pacing {
                Pacing::Typing(anim) => {
                    if let Some(pane) = self.pane_by_id_mut(anim.pane_id) {
                        pane.question = None;
                    }
                    let _ = anim.reply.send(false);
                }
                Pacing::Pause { reply, .. } => {
                    let _ = reply.send(());
                }
                Pacing::ReturnFocus { ask, .. } => {
                    drop(ask);
                }
            }
        }
    }

    fn viewport_top(&mut self) -> u16 {
        self.terminal.get_frame().area().y
    }

    fn viewport_height(&mut self) -> u16 {
        self.terminal.get_frame().area().height
    }

    /// Clears the inline viewport and leaves the cursor at its top.
    fn clear_viewport(&mut self) -> io::Result<()> {
        let top = self.viewport_top();
        let backend = self.terminal.backend_mut();
        backend.set_cursor_position(Position::new(0, top))?;
        backend.clear_region(ClearType::AfterCursor)?;
        Backend::flush(backend)
    }

    /// A viewport `height` rows tall, in the place of the current inline one.
    fn fit(&mut self, input: &Input, height: u16) -> io::Result<()> {
        if height == self.viewport_height() {
            return Ok(());
        }
        input.pausing(|| {
            self.clear_viewport()?;
            self.terminal = make(height)?;
            Ok(())
        })
    }

    /// Follows a change of the window's size.
    fn resize(&mut self, input: &Input) -> io::Result<()> {
        let size = self.terminal.size()?;
        if size == self.size {
            return Ok(());
        }
        self.size = size;
        if self.fullscreen {
            self.terminal.autoresize()
        } else {
            input.pausing(|| self.terminal.autoresize())
        }
    }

    fn render(&mut self, input: &Input) -> io::Result<()> {
        if self.fullscreen {
            self.render_fullscreen(input)
        } else {
            self.render_inline(input)
        }
    }

    fn render_inline(&mut self, input: &Input) -> io::Result<()> {
        self.resize(input)?;
        let width = self.size.width;
        for block in std::mem::take(&mut self.coordinator.scrollback) {
            for lines in render::wrap(block, width).chunks(1000) {
                let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
                self.terminal.insert_before(height, |buffer| {
                    Paragraph::new(Text::from(lines.to_vec())).render(buffer.area, buffer);
                })?;
            }
        }
        let heights = self.coordinator.widget_heights(width);
        let bar = bar_lines(self.coordinator.chips(), width);
        // Two rows of the window always stay above the viewport; see the module's notes.
        let rows = self.size.height.saturating_sub(2).max(1);
        let plan = plan(
            &heights,
            u16::try_from(bar.len()).unwrap_or(u16::MAX),
            rows,
            self.coordinator
                .question
                .as_ref()
                .map_or(0, |question| question.rows(rows)),
            self.coordinator
                .question
                .as_ref()
                .map_or(0, Question::menu_rows),
            self.coordinator.ends_blank,
        );
        let shown: u16 = plan.widgets.iter().map(|(_, height)| height).sum();
        let drawn = plan.lead + shown + plan.editor + plan.menu + plan.bar + plan.hint;
        self.fit(input, drawn.max(1))?;
        let coordinator = &self.coordinator;
        self.terminal
            .draw(|frame| coordinator.draw_inline(frame, &plan, &bar))?;
        Ok(())
    }

    fn coordinator_height(&self, total_width: u16, main_height: u16) -> u16 {
        let inner_width = total_width.saturating_sub(2).max(1);
        let editor = self
            .coordinator
            .question
            .as_ref()
            .map_or(0, |question| question.rows(main_height.saturating_sub(2)))
            .min(6);
        let menu = self
            .coordinator
            .question
            .as_ref()
            .map_or(0, Question::menu_rows)
            .min(5);
        let bar = u16::try_from(bar_lines(self.coordinator.chips(), inner_width).len())
            .unwrap_or(u16::MAX)
            .min(2);
        let widget_rows: u16 = self
            .coordinator
            .widget_heights(inner_width)
            .into_iter()
            .sum();
        let recent_rows = match self.coordinator.recent.back() {
            Some(OutputEntry::Card(card)) => {
                u16::try_from(card.lines(inner_width).len()).unwrap_or(10)
            }
            _ => u16::try_from(self.coordinator.tail_lines(inner_width, 10).len()).unwrap_or(10),
        };
        let needed = recent_rows
            .saturating_add(widget_rows)
            .saturating_add(editor)
            .saturating_add(menu)
            .saturating_add(bar)
            .max(3);
        let min_panes = ((main_height * 58) / 100)
            .max(10)
            .min(main_height.saturating_sub(4));
        let max_coord = main_height.saturating_sub(min_panes).max(4);
        needed
            .saturating_add(2)
            .clamp(5.min(main_height), max_coord)
    }

    fn fullscreen_footer(&self) -> Line<'static> {
        fullscreen_footer_for(self.active_pane(), !self.panes.is_empty())
    }

    fn render_fullscreen(&mut self, input: &Input) -> io::Result<()> {
        self.resize(input)?;
        self.coordinator.reap_abandoned();
        for pane in &mut self.panes {
            pane.reap_abandoned();
        }
        let footer = self.fullscreen_footer();
        let main_height = self.size.height.saturating_sub(1);
        let coord_height = self.coordinator_height(self.size.width, main_height);
        let active = self.active;
        let settling_pane = self.pacing.as_ref().and_then(Pacing::settling_pane);
        let coordinator = &self.coordinator;
        let panes = &self.panes;
        self.terminal.draw(|frame| {
            let root = frame.area();
            let [main_area, footer_area] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(root);
            let [coord_area, panes_area] = Layout::vertical([
                Constraint::Length(coord_height.min(main_area.height)),
                Constraint::Min(0),
            ])
            .areas(main_area);
            coordinator.draw_fullscreen(frame, coord_area, active == 0, settling_pane == Some(0));
            let count = u32::try_from(panes.len().max(1)).unwrap_or(1);
            let columns = Layout::horizontal(vec![Constraint::Ratio(1, count); panes.len()])
                .split(panes_area);
            for (index, (pane, area)) in panes.iter().zip(columns.iter()).enumerate() {
                pane.draw_fullscreen(
                    frame,
                    *area,
                    active == index + 1,
                    settling_pane == Some(pane.id),
                );
            }
            frame.render_widget(Paragraph::new(footer), footer_area);
        })?;
        Ok(())
    }

    /// Takes the viewport away and leaves the cursor where it was, for the shell.
    fn close(&mut self) -> io::Result<()> {
        if self.fullscreen {
            self.raw.leave_alternate();
            Ok(())
        } else {
            self.clear_viewport()
        }
    }

    fn event(&mut self, event: Event) {
        if self.pacing.is_some() {
            if let Event::Key(key) = &event
                && key.kind != KeyEventKind::Release
                && key.code == KeyCode::Char('c')
                && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                self.console.interrupt();
                self.cancel_pacing();
                return;
            }
            let user_input = match &event {
                Event::Key(key) => key.kind != KeyEventKind::Release,
                Event::Paste(_) => true,
                _ => false,
            };
            if matches!(self.pacing, Some(Pacing::ReturnFocus { .. })) && user_input {
                // Control is already returning to the user: finish the focus beat immediately so
                // early keystrokes (like ^O or Enter) are never swallowed.
                self.advance_pace();
            } else {
                return;
            }
        }
        if self.fullscreen && !self.panes.is_empty() {
            if let Event::Key(key) = &event
                && key.kind != KeyEventKind::Release
            {
                let count = self.panes.len() + 1;
                if key.code == KeyCode::Char('o') && key.modifiers == KeyModifiers::CONTROL {
                    self.active = (self.active + 1) % count;
                    return;
                }
                if key.code == KeyCode::Right && key.modifiers == KeyModifiers::ALT {
                    self.active = (self.active + 1) % count;
                    return;
                }
                if key.code == KeyCode::Left && key.modifiers == KeyModifiers::ALT {
                    self.active = (self.active + count - 1) % count;
                    return;
                }
            }
        }
        let inline = !self.fullscreen;
        let console = self.console.clone();
        self.active_pane_mut().event(event, inline, &console);
    }

    fn woke(&mut self, wake: &Wake) {
        let inline = !self.fullscreen && wake.pane == 0;
        if let Some(pane) = self.pane_by_id_mut(wake.pane) {
            pane.woke(wake, inline);
        }
    }
}

/// Builds the fullscreen bottom hint line using the same hint vocabulary as inline mode.
fn fullscreen_footer_for(active: &PaneState, has_panes: bool) -> Line<'static> {
    let (row_actions, chip_expanded, tabbed) = active.active_hint_state();
    let mut spans = vec![Span::raw(" ")];
    if has_panes {
        push_hint(&mut spans, "^O / ⌥←→", "switch pane");
    }
    match (&row_actions, active.focus) {
        (Some(actions), _) => append_hint(&mut spans, &Hint::Row(actions, tabbed), "prompt"),
        (None, Some(_)) => append_hint(
            &mut spans,
            &Hint::Chip {
                expanded: chip_expanded,
                tabbed,
            },
            "prompt",
        ),
        (None, None) => {
            if active.mode.is_some() {
                push_hint(&mut spans, "PgUp/PgDn", "scroll");
            } else if !active.widgets.is_empty() {
                append_hint(&mut spans, &Hint::Enter, "prompt");
            }
            push_hint(
                &mut spans,
                "^D",
                if active.id == 0 { "exit" } else { "close pane" },
            );
        }
    }
    Line::from(spans)
}

/// The screen owns each card's frame; the widget draws only inside it.
fn paint_card(buffer: &mut ratatui::buffer::Buffer, area: Rect, name: &str, focused: bool) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {name} "))
        .style(Style::new().fg(FG).bg(CARD))
        .border_style(Style::new().fg(if focused { FG } else { BORDER }));
    let inner = block.inner(area);
    block.render(area, buffer);
    inner
}

/// A terminal with an inline viewport `height` rows tall at the cursor.
fn make(height: u16) -> io::Result<Term> {
    Terminal::with_options(
        CrosstermBackend::new(stdout()),
        TerminalOptions {
            viewport: Viewport::Inline(height),
        },
    )
}

/// Serves `asks` on the terminal until `Finish` or until every sender is gone.
pub(crate) async fn serve(
    mut asks: mpsc::UnboundedReceiver<Ask>,
    completer: LanguageCompleter,
    console: Console,
    history: History,
) -> io::Result<()> {
    let (wakes, mut woken) = mpsc::unbounded_channel();
    let (pane_tx, mut pane_asks) = mpsc::unbounded_channel::<(usize, Ask)>();
    let mut screen = Screen::new(completer, wakes, console, history)?;
    let mut input = Input::spawn();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut finished = None;
    loop {
        screen.render(&input)?;
        let next_pace = screen.arm_pace_deadline();
        tokio::select! {
            ask = asks.recv() => match ask {
                None => break,
                Some(Ask::Finish { reply }) => {
                    finished = Some(reply);
                    break;
                }
                Some(Ask::AddPane { id, title, color, showcase, mut asks, completer, reply }) => {
                    screen.add_pane(id, title, color, showcase, completer, &input)?;
                    let forward = pane_tx.clone();
                    tokio::spawn(async move {
                        while let Some(ask) = asks.recv().await {
                            if forward.send((id, ask)).is_err() {
                                break;
                            }
                        }
                    });
                    let _ = reply.send(None);
                }
                Some(Ask::RemovePane { id, reply }) => {
                    screen.remove_pane(id, &input)?;
                    let _ = reply.send(());
                }
                Some(Ask::FocusPane { id, reply }) => {
                    screen.start_focus_beat(id, reply);
                }
                Some(Ask::AnimateType { reply, .. }) => {
                    let _ = reply.send(false);
                }
                Some(Ask::Settle { reply }) => {
                    let _ = reply.send(());
                }
                Some(ask) => {
                    if screen.fullscreen
                        && matches!(
                            ask,
                            Ask::Answer { .. }
                                | Ask::Line { .. }
                                | Ask::Form { .. }
                                | Ask::Password { .. }
                        )
                    {
                        if screen.explicit_focus {
                            screen.explicit_focus = false;
                        } else if screen.active != 0 {
                            screen.start_return_focus(ask);
                            continue;
                        }
                    }
                    let width = screen.size.width;
                    let inline = !screen.fullscreen;
                    let root = screen.console.clone();
                    screen.coordinator.ask(ask, width, inline, &root);
                }
            },
            Some((pane_id, ask)) = pane_asks.recv() => match ask {
                Ask::Finish { reply } => {
                    let _ = reply.send(());
                }
                Ask::FocusPane { reply, .. } => {
                    let _ = reply.send(());
                }
                Ask::AnimateType {
                    kind,
                    prompt,
                    text,
                    echo,
                    reply,
                } => {
                    screen.start_animation(pane_id, kind, prompt, text, echo, reply);
                }
                Ask::Settle { reply } => {
                    screen.start_settle(pane_id, reply);
                }
                ask => {
                    let width = screen.size.width;
                    let root = screen.console.clone();
                    if let Some(pane) = screen.pane_by_id_mut(pane_id) {
                        pane.ask(ask, width, false, &root);
                    }
                }
            },
            event = input.next() => match event {
                Some(Ok(events)) => {
                    for event in events {
                        screen.event(event);
                    }
                }
                // The terminal is gone: the open question gets no answer.
                _ => {
                    screen.console.stop(1);
                    break;
                },
            },
            () = async {
                if let Some(deadline) = next_pace {
                    tokio::time::sleep_until(deadline).await;
                }
            }, if next_pace.is_some() => screen.advance_pace(),
            Some(wake) = woken.recv() => screen.woke(&wake),
            _ = tick.tick(), if screen.has_widgets() => {}
        }
    }
    screen.cancel_pacing();
    screen.coordinator.mode = None;
    for pane in &mut screen.panes {
        pane.mode = None;
        pane.widgets.clear();
    }
    if !screen.fullscreen {
        // Widgets still on screen go to the scrollback as they stand.
        screen.coordinator.flush_ended(true);
        for widget in std::mem::take(&mut screen.coordinator.widgets) {
            screen.coordinator.end(&widget, true);
        }
        screen.coordinator.flush_ended(true);
        screen.render(&input)?;
    } else {
        screen.coordinator.widgets.clear();
    }
    screen.close()?;
    if let Some(reply) = finished {
        let _ = reply.send(());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn static_views_start_no_follower_and_running_owns_its_task() {
        let (wakes, mut receiver) = mpsc::unbounded_channel();
        let static_view = LiveView::changing(|| Value::Null, Vec::new);
        assert!(follow(0, 1, static_view, wakes).is_none());
        assert!(receiver.recv().await.is_none());

        let native = fava_live::Value::new(1_u64);
        let view = LiveView::new(native.live(), |value| {
            Value::Number(serde_json::Number::from(*value))
        });
        let (wakes, mut receiver) = mpsc::unbounded_channel();
        let follower = follow(0, 2, view.clone(), wakes);
        assert!(!receiver.recv().await.unwrap().closed);
        let registry = crate::module::Registry::new(crate::bindings::all());
        let mut running = Running {
            id: 2,
            name: "$test".into(),
            value: view.read(),
            view,
            drawing: registry.widget("PresentationWidget").unwrap(),
            started: Instant::now(),
            pinned: false,
            expanded: false,
            tab: 0,
            follower,
        };
        running.stop_following();
        assert!(
            tokio::time::timeout(Duration::from_secs(1), receiver.recv())
                .await
                .unwrap()
                .is_none()
        );
        native.set(2).unwrap();
        let (wakes, mut receiver) = mpsc::unbounded_channel();
        running.follower = follow(0, 2, running.view.clone(), wakes);
        running.value = running.view.read();
        assert_eq!(running.value.to_json(), serde_json::json!(2));
        assert!(!receiver.recv().await.unwrap().closed);
        drop(running);
        assert!(
            tokio::time::timeout(Duration::from_secs(1), receiver.recv())
                .await
                .unwrap()
                .is_none()
        );
    }

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(Line::to_string).collect()
    }

    #[test]
    fn stacked_cards_keep_their_frames_and_names_around_their_content() {
        use ratatui::buffer::Buffer;
        let mut buffer = Buffer::empty(Rect::new(0, 0, 16, 7));
        for (y, name, focused) in [(0, "$wireA", false), (3, "$wireB", true)] {
            let inner = paint_card(&mut buffer, Rect::new(0, y, 16, 3), name, focused);
            Paragraph::new("Traffic log that is clipped").render(inner, &mut buffer);
        }
        let rows: Vec<String> = (0..7)
            .map(|y| (0..16).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert_eq!(
            rows,
            [
                "┌ $wireA ──────┐",
                "│Traffic log th│",
                "└──────────────┘",
                "┌ $wireB ──────┐",
                "│Traffic log th│",
                "└──────────────┘",
                "                ",
            ]
        );
        assert_eq!(buffer[(0, 0)].fg, BORDER);
        assert_eq!(buffer[(0, 3)].fg, FG);
        assert_eq!(buffer[(1, 1)].bg, CARD);
        assert_eq!(buffer[(0, 6)].bg, Color::Reset);
    }

    #[test]
    fn the_editor_keeps_its_rows_before_the_menu() {
        let rows = |planned: Plan| (planned.editor, planned.menu);
        assert_eq!(rows(plan(&[], 0, 20, 2, 3, false)), (2, 3));
        assert_eq!(rows(plan(&[], 0, 4, 3, 5, false)), (3, 1));
        assert_eq!(rows(plan(&[], 0, 2, 5, 5, false)), (2, 0));
    }

    #[test]
    fn cards_that_fit_are_all_shown_above_the_entry_and_the_bar_under_it() {
        assert_eq!(
            plan(&[3, 0, 4], 1, 20, 1, 0, false),
            Plan {
                lead: 1,
                widgets: vec![(0, 3), (2, 4)],
                hidden: 0,
                editor: 1,
                menu: 0,
                bar: 1,
                hint: 1,
            }
        );
        assert_eq!(plan(&[3], 1, 20, 1, 0, true).lead, 0);
    }

    #[test]
    fn a_bar_without_expanded_cards_is_the_entry_the_chips_and_the_hint() {
        let planned = plan(&[0, 0], 2, 20, 1, 0, false);
        assert_eq!(
            (
                planned.lead,
                planned.widgets.len(),
                planned.bar,
                planned.hint
            ),
            (0, 0, 2, 1)
        );
    }

    #[test]
    fn no_widgets_leave_only_the_editor() {
        let planned = plan(&[], 0, 20, 2, 1, false);
        assert_eq!(
            (
                planned.lead,
                planned.bar,
                planned.hint,
                planned.widgets.len()
            ),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn the_bar_keeps_its_rows_before_the_cards_and_loses_its_hint_first() {
        assert_eq!(plan(&[0], 3, 5, 1, 0, false).hint, 1);
        let planned = plan(&[0], 3, 3, 1, 0, false);
        assert_eq!((planned.bar, planned.hint), (2, 0));
    }

    #[test]
    fn the_newest_cards_keep_their_rows_and_older_ones_are_left_out() {
        // 10 rows, 1 for the entry, a blank row, the bar and its hint leave 6 for cards.
        let planned = plan(&[4, 4, 4], 1, 10, 1, 0, false);
        assert_eq!(planned.widgets, vec![(1, 2), (2, 4)]);
        assert_eq!(planned.hidden, 1);
        assert_eq!(plan(&[30], 1, 10, 1, 0, false).widgets, vec![(0, 6)]);
        assert!(plan(&[2], 1, 4, 3, 5, false).widgets.is_empty());
    }

    #[test]
    fn fullscreen_pane_reserves_output_height_alongside_tall_widgets_and_modes() {
        // Tall expanded widget does not starve recent output.
        let with_widget = plan_pane_body(15, 10, false, &[20]);
        assert_eq!(with_widget.output, 5);
        assert_eq!(with_widget.widgets, vec![(0, 10)]);

        // Short expanded widget returns unused rows back to output.
        let short_widget = plan_pane_body(15, 10, false, &[4]);
        assert_eq!(short_widget.output, 11);
        assert_eq!(short_widget.widgets, vec![(0, 4)]);

        // Mode display keeps a few lines of recent output plus a separator, giving the rest to mode.
        let in_mode = plan_pane_body(15, 6, true, &[10]);
        assert_eq!(in_mode.output, 3);
        assert_eq!(in_mode.separator, 1);
        assert_eq!(in_mode.mode, 11);

        // No output leaves full room for mode.
        let mode_only = plan_pane_body(15, 0, true, &[10]);
        assert_eq!(mode_only.output, 0);
        assert_eq!(mode_only.separator, 0);
        assert_eq!(mode_only.mode, 15);
    }

    #[test]
    fn chips_sit_side_by_side_and_wrap_when_the_width_is_short() {
        let chip = |text: &str| Line::from(text.to_owned());
        let chips = || vec![chip(" ● a "), chip(" ● b "), chip(" ● c ")];
        assert_eq!(text(&bar_lines(chips(), 20)), [" ● a   ● b   ● c "]);
        assert_eq!(text(&bar_lines(chips(), 12)), [" ● a   ● b ", " ● c "]);
        assert_eq!(text(&bar_lines(chips(), 3)), [" ● a ", " ● b ", " ● c "]);
        assert!(bar_lines(Vec::new(), 10).is_empty());
    }

    #[test]
    fn a_summary_stands_between_blank_rows_without_doubling_one() {
        let line = Line::from("$p: done");
        assert_eq!(
            text(&summary_block(line.clone(), false)),
            ["", "$p: done", ""]
        );
        assert_eq!(text(&summary_block(line, true)), ["$p: done", ""]);
    }

    #[test]
    fn the_hint_names_what_the_selection_can_do() {
        assert_eq!(hint(&Hint::Enter).to_string(), "⌥↓ status bar");
        assert_eq!(
            hint(&Hint::Chip {
                expanded: false,
                tabbed: false
            })
            .to_string(),
            "←→ move  ·  ⏎ expand  ·  x remove  ·  esc back to the prompt"
        );
        assert_eq!(
            hint(&Hint::Chip {
                expanded: true,
                tabbed: true
            })
            .to_string(),
            "←→ move  ·  ⏎ collapse  ·  x remove  ·  ↑ rows  ·  tab next tab  ·  esc back to the prompt"
        );
        assert_eq!(
            hint(&Hint::Chip {
                expanded: true,
                tabbed: false
            })
            .to_string(),
            "←→ move  ·  ⏎ collapse  ·  x remove  ·  ↑ rows  ·  esc back to the prompt"
        );
        let actions = [
            Action::new('r', "retry", "a"),
            Action::new('s', "stop", "b"),
        ];
        assert_eq!(
            hint(&Hint::Row(&actions, false)).to_string(),
            "r retry  ·  s stop  ·  ↑↓ move  ·  esc back to the prompt"
        );
    }

    #[test]
    fn inline_printing_skips_recent_buffer_and_child_ctrl_d_only_abandons_its_own_entry() {
        let registry = Arc::new(crate::module::Registry::new(Vec::new()));
        let (wakes, _rx) = mpsc::unbounded_channel();
        let (root_console, _asks) = Console::new(true);
        let mut child = PaneState::new(
            1,
            "Alice".into(),
            Some(Color::Cyan),
            LanguageCompleter::new(Arc::clone(&registry), crate::engine::Bindings::default()),
            wakes,
            History::default(),
        );
        // Inline print populates scrollback without cloning into `recent`.
        child.print(Printed::Input("/connect ws://r".into()), 80, true);
        assert_eq!(child.scrollback.len(), 1);
        assert!(child.recent.is_empty());
        assert_eq!(
            child.scrollback[0][0].spans[1].style.fg,
            Some(crate::entry::SLASH_COMMAND)
        );
        // Fullscreen print populates `recent` directly without touching `scrollback`.
        child.print(Printed::Input("/join room".into()), 80, false);
        assert_eq!(child.scrollback.len(), 1);
        assert_eq!(child.recent.len(), 1);

        // Child footer advertises `^D close pane`; Ctrl-D closes only the child's entry, not root.
        assert!(
            fullscreen_footer_for(&child, true)
                .to_string()
                .contains("^D close pane")
        );
        let (reply, mut rx) = oneshot::channel();
        child.ask(
            Ask::Line {
                label: "fava".into(),
                reply,
            },
            80,
            false,
            &root_console,
        );
        child.key(
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
            false,
        );
        assert_eq!(rx.try_recv().unwrap(), None);
        assert_eq!(root_console.exit_status(), None);
    }

    #[test]
    fn typing_char_delay_caps_long_lines() {
        assert_eq!(typing_char_delay(0), Duration::ZERO);
        assert_eq!(typing_char_delay(10), Duration::from_millis(CHAR_DELAY_MS));
        assert!(typing_char_delay(120) * 120 <= Duration::from_millis(MAX_TYPING_MS + 250));
    }

    #[test]
    fn unified_pane_renderer_draws_fullscreen_border_output_and_colored_slash_entry() {
        use ratatui::backend::TestBackend;

        let registry = Arc::new(crate::module::Registry::new(Vec::new()));
        let (wakes, _rx) = mpsc::unbounded_channel();
        let mut pane = PaneState::new(
            1,
            "Bob".into(),
            Some(Color::Yellow),
            LanguageCompleter::new(registry, crate::engine::Bindings::default()),
            wakes,
            History::default(),
        );
        pane.print(Printed::Text(Text::from("Connected")), 40, false);
        let mut entry = Entry::animated(Kind::Line, "fava> ".into());
        for ch in "/join room".chars() {
            entry.push_char(ch);
        }
        pane.question = Some(Question::Entry(Box::new(entry)));

        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|frame| pane.draw_fullscreen(frame, Rect::new(0, 0, 40, 6), true, false))
            .unwrap();
        let buf = terminal.backend().buffer();
        let text: String = (0..6)
            .map(|y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("● Bob"), "{text}");
        assert!(text.contains("Connected"), "{text}");
        assert!(text.contains("fava> /join room"), "{text}");
        // Find the row containing `fava> /join room` and verify `/join` has SLASH_COMMAND color.
        let prompt_y = (0..6)
            .find(|&y| {
                (0..40)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
                    .contains("fava> /join")
            })
            .unwrap();
        let slash_x = (0..40)
            .find(|&x| buf[(x, prompt_y)].symbol() == "/")
            .unwrap();
        assert_eq!(buf[(slash_x, prompt_y)].fg, crate::entry::SLASH_COMMAND);
        assert_eq!(buf[(slash_x + 4, prompt_y)].fg, crate::entry::SLASH_COMMAND);
        assert_eq!(buf[(slash_x + 6, prompt_y)].fg, Color::Reset);
    }

    #[test]
    fn short_fullscreen_pane_keeps_history_query_and_highlighted_row_visible() {
        use ratatui::backend::TestBackend;

        let registry = Arc::new(crate::module::Registry::new(Vec::new()));
        let (wakes, _rx) = mpsc::unbounded_channel();
        let mut history = History::default();
        for command in ["first", "second", "third"] {
            history.push(command, false).unwrap();
        }
        let mut pane = PaneState::new(
            1,
            "Bob".into(),
            None,
            LanguageCompleter::new(registry, crate::engine::Bindings::default()),
            wakes,
            history,
        );
        pane.question = Some(Question::Entry(Box::new(Entry::animated(
            Kind::Line,
            "fava> ".into(),
        ))));
        pane.key(
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            false,
        );
        for code in [
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Down,
        ] {
            pane.key(KeyEvent::new(code, KeyModifiers::NONE), false);
        }

        let mut terminal = Terminal::new(TestBackend::new(40, 5)).unwrap();
        terminal
            .draw(|frame| pane.draw_fullscreen(frame, Rect::new(0, 0, 40, 5), true, false))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y| (1..39).map(|x| buffer[(x, y)].symbol()).collect::<String>();
        assert_eq!(row(1).trim_end(), "History regex:");
        assert!(row(2).starts_with("> ☐ first  "));
        assert!(buffer[(13, 2)].modifier.contains(Modifier::DIM));
        assert!(!buffer[(13, 2)].modifier.contains(Modifier::REVERSED));
        assert_eq!(row(3).trim_end(), "Commands (2)");

        pane.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), false);
        pane.key(
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            false,
        );
        for character in "first".chars() {
            pane.key(
                KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
                false,
            );
        }
        pane.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE), false);
        let mut terminal = Terminal::new(TestBackend::new(32, 5)).unwrap();
        terminal
            .draw(|frame| pane.draw_fullscreen(frame, Rect::new(0, 0, 32, 5), true, false))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let prompt: String = (1..31).map(|x| buffer[(x, 1)].symbol()).collect();
        assert_eq!(prompt.trim_end(), "‹ first Regex:");
    }

    #[tokio::test]
    async fn typing_animation_types_character_by_character_then_echoes_and_replies() {
        let registry = Arc::new(crate::module::Registry::new(Vec::new()));
        let (wakes, _rx) = mpsc::unbounded_channel();
        let mut pane = PaneState::new(
            1,
            "Alice".into(),
            Some(Color::Cyan),
            LanguageCompleter::new(registry, crate::engine::Bindings::default()),
            wakes,
            History::default(),
        );
        pane.question = Some(Question::Entry(Box::new(Entry::animated(
            Kind::Line,
            "fava> ".into(),
        ))));
        let (tx, mut rx) = oneshot::channel();
        let mut anim = Some(TypingAnimation::new(
            1,
            "/chat".into(),
            true,
            FOCUS_BEAT,
            tx,
        ));
        let mut snapshots = Vec::new();
        let mut delays = Vec::new();
        while let Some(mut current) = anim {
            // Deadline starts unarmed until after render, and stays fixed across mid-beat redraws.
            assert!(current.deadline.is_none());
            let first = current.arm_deadline();
            assert_eq!(current.arm_deadline(), first);
            delays.push(current.delay);
            if let Some(Question::Entry(entry)) = &pane.question {
                snapshots.push(entry.text());
            }
            anim = current.advance(&mut pane);
        }
        // Starts empty during FocusBeat, reveals `/`, `/c`, `/ch`, `/cha`, `/chat`, then holds SubmitBeat.
        assert_eq!(snapshots, ["", "/", "/c", "/ch", "/cha", "/chat"]);
        let per_char = typing_char_delay(5);
        assert_eq!(
            delays,
            [
                FOCUS_BEAT,
                per_char,
                per_char,
                per_char,
                per_char,
                SUBMIT_BEAT
            ]
        );
        assert!(pane.question.is_none());
        assert_eq!(rx.try_recv().unwrap(), true);
        // Echoed command lands in `recent` with SLASH_COMMAND highlight on `/chat`.
        assert_eq!(pane.recent.len(), 1);
        let OutputEntry::Lines(lines) = &pane.recent[0] else {
            panic!("expected echoed lines");
        };
        assert_eq!(lines[0].to_string(), "fava> /chat");
        assert_eq!(
            lines[0].spans[1].style.fg,
            Some(crate::entry::SLASH_COMMAND)
        );
    }

    #[tokio::test]
    async fn pacing_beats_arm_once_and_track_settling_pane() {
        let (tx, _rx) = oneshot::channel();
        let mut settle = Pacing::Pause {
            pane_id: Some(2),
            delay: SETTLE_BEAT,
            deadline: None,
            reply: tx,
        };
        assert_eq!(settle.settling_pane(), Some(2));
        assert!(settle.belongs_to_pane(2));
        assert!(!settle.belongs_to_pane(1));
        let armed = settle.arm_deadline();
        assert_eq!(settle.arm_deadline(), armed);

        let (ans_tx, _ans_rx) = oneshot::channel();
        let mut ret = Pacing::ReturnFocus {
            delay: FOCUS_BEAT,
            deadline: None,
            ask: Ask::Answer {
                name: "next".into(),
                reply: ans_tx,
            },
        };
        assert_eq!(ret.settling_pane(), Some(0));
        assert!(!ret.belongs_to_pane(1));
        let ret_armed = ret.arm_deadline();
        assert_eq!(ret.arm_deadline(), ret_armed);
    }
}
