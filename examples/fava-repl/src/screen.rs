//! The terminal screen a person types at.
//!
//! ratatui's inline viewport sits under the shell's own scrollback at the bottom of the
//! terminal. It holds, top to bottom, a blank row and the expanded cards of the live widgets
//! (A85), the entry being typed and its completion menu, then the status bar (A89): one chip per
//! widget, side by side and wrapped onto more rows when they do not fit, and a dim hint row.
//! With no widget it holds only the entry and its menu. Everything finished goes into the real
//! scrollback above the viewport: the echoed line, results, help, errors and, when a widget is
//! over, one summary line of its own between blank rows, which then scrolls with the lines
//! after it. A widget that ends while a line runs waits for that line's output to print first.
//!
//! Option+Down (Alt+Down) at the prompt moves into the status bar. Left and Right move between
//! chips, Enter expands or collapses the focused chip's card, `x` takes the chip off the bar and
//! Esc returns to the prompt. Up from a chip selects the rows of the expanded cards; there
//! arrows move between rows, a key listed in the hint runs that action's line as if typed, and
//! Esc returns to the prompt. What was half typed comes back at the next prompt.
//!
//! One task owns the terminal. It waits on keys, on requests from the engine, on a wake from any
//! widget's value, and on a 100 ms tick that exists only while a widget is on the bar and only
//! advances its animation: no value is read on a tick.
//!
//! ratatui fixes an inline viewport's height when its terminal is made, and asks the terminal
//! where the cursor is whenever it makes one or follows a window resize. The answer arrives on
//! standard input, which the key reader would take, so every such query runs inside
//! [`Input::pausing`]. crossterm's `EventStream` cannot be used for the reading: it holds the
//! event reader while it waits, and its wake-up on drop makes the next query fail.
//!
//! The viewport leaves at least two rows of the window above it. ratatui prints above the viewport
//! by scrolling the region above it, or a one-row region when the viewport fills the window;
//! xterm-like terminals ignore a scroll region under two rows, so the printed lines would land
//! inside the viewport and its drawing would go out of step with the screen.

use std::collections::VecDeque;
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
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use ratatui::backend::{Backend, ClearType, CrosstermBackend};
use ratatui::layout::{Constraint, Layout, Position, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};
use ratatui::{Terminal, TerminalOptions, Viewport};
use tokio::sync::mpsc;

use crate::complete::LanguageCompleter;
use crate::console::{Ask, Console, Printed};
use crate::entry::{Entry, Kind, Step};
use crate::form::{Form, FormStep};
use crate::history::History;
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

/// The terminal in raw mode with bracketed paste, until dropped.
struct RawMode;

impl RawMode {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        execute!(stdout(), EnableBracketedPaste)?;
        Ok(Self)
    }

    fn leave() {
        let _ = execute!(stdout(), DisableBracketedPaste, Show);
        let _ = disable_raw_mode();
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        Self::leave();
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

/// Reads the next event. Option+Down arrives as `ESC [ 1;3 B` from iTerm2 with its Option key on
/// Normal, which crossterm reads as Down with Alt. With the Option key sending Esc+ (iTerm2) or
/// "Use Option as Meta key" (Terminal.app) it arrives as `ESC ESC [ B`, which crossterm reads as
/// three events: Esc, `[` and `B`. Those three, when they arrive together, are Down with Alt (and
/// `ESC ESC [ A`, Up with Alt).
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

/// A wake from widget `id`'s value: read it again. `closed` says it can change no more.
struct Wake {
    id: u64,
    closed: bool,
}

/// Follows `view` for widget `id` until it closes or the screen is gone: one wake now, then one
/// per change. Each wait's cursors are taken before the wake that makes the screen read, so no
/// change between a read and the next wait is missed.
fn follow(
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
            if wakes.send(Wake { id, closed: false }).is_err() {
                return;
            }
            if cursors.is_empty() {
                return;
            }
            if crate::wait::any_changed(cursors).await.is_err() {
                let _ = wakes.send(Wake { id, closed: true });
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
    fn new(shown: Shown, wakes: mpsc::UnboundedSender<Wake>) -> Self {
        let follower = follow(shown.id, shown.view.clone(), wakes);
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

/// How the viewport divides its rows, top to bottom: a blank row, the expanded cards, the entry,
/// the menu, the status bar and a row for the hint.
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

/// The dim row under the bar: how to get into it, or what the selection can do.
fn hint(hint: &Hint<'_>) -> Line<'static> {
    let dim = Style::new().add_modifier(Modifier::DIM);
    let key = Style::new().add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    let mut add = |keys: &str, what: &str, last: bool| {
        spans.push(Span::styled(keys.to_owned(), key));
        spans.push(Span::styled(
            format!(" {what}{}", if last { "" } else { "  ·  " }),
            dim,
        ));
    };
    match hint {
        Hint::Enter => add("⌥↓", "status bar", true),
        Hint::Chip { expanded, tabbed } => {
            add("←→", "move", false);
            add("⏎", if *expanded { "collapse" } else { "expand" }, false);
            add("x", "remove", false);
            if *expanded {
                add("↑", "rows", false);
                if *tabbed {
                    add("tab", "next tab", false);
                }
            }
            add("esc", "back to the prompt", true);
        }
        Hint::Row(actions, tabbed) => {
            for action in *actions {
                add(&action.key.to_string(), &action.label, false);
            }
            if *tabbed {
                add("tab", "next tab", false);
            }
            add("↑↓", "move", false);
            add("esc", "back to the prompt", true);
        }
    }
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

    fn rows(&self) -> u16 {
        match self {
            Self::Entry(entry) => entry.rows(),
            Self::Form(form) => form.rows(),
        }
    }

    fn menu_rows(&self) -> u16 {
        match self {
            Self::Entry(entry) => entry.menu_rows(),
            Self::Form(_) => 0,
        }
    }

    fn paste(&mut self, text: &str, history: &[String]) {
        match self {
            Self::Entry(entry) => entry.paste(text, history),
            Self::Form(form) => form.paste(text),
        }
    }
}

struct Screen {
    terminal: Term,
    size: Size,
    completer: LanguageCompleter,
    /// The question being asked, while one is.
    question: Option<Question>,
    /// The lines entered, oldest first.
    history: History,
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
    /// action ran a line in its place: it comes back in the next line.
    draft: Option<String>,
    /// What a person typed for a question the engine had stopped waiting for: it is the next
    /// line.
    stranded: Option<String>,
    /// Blocks of lines waiting to go above the viewport.
    scrollback: Vec<Vec<Line<'static>>>,
    /// Whether the last line put into the scrollback is blank.
    ends_blank: bool,
    /// Summaries of widgets that ended while a line ran: they wait for the line's own output.
    ended: Vec<Line<'static>>,
    /// Keys and pastes that arrived while no question was open.
    typeahead: VecDeque<Event>,
    console: Console,
    _raw: RawMode,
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
        Ok(Self {
            terminal,
            size,
            completer,
            question: None,
            history,
            widgets: Vec::new(),
            kept: Vec::new(),
            mode: None,
            wakes,
            focus: None,
            draft: None,
            stranded: None,
            scrollback: Vec::new(),
            ends_blank: false,
            ended: Vec::new(),
            typeahead: VecDeque::new(),
            console,
            _raw: raw,
        })
    }

    fn viewport_top(&mut self) -> u16 {
        self.terminal.get_frame().area().y
    }

    fn viewport_height(&mut self) -> u16 {
        self.terminal.get_frame().area().height
    }

    /// Clears the viewport and leaves the cursor at its top.
    fn clear_viewport(&mut self) -> io::Result<()> {
        let top = self.viewport_top();
        let backend = self.terminal.backend_mut();
        backend.set_cursor_position(Position::new(0, top))?;
        backend.clear_region(ClearType::AfterCursor)?;
        Backend::flush(backend)
    }

    /// A viewport `height` rows tall, in the place of the current one.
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
        input.pausing(|| self.terminal.autoresize())
    }

    fn render(&mut self, input: &Input) -> io::Result<()> {
        self.resize(input)?;
        let width = self.size.width;
        for block in std::mem::take(&mut self.scrollback) {
            for lines in render::wrap(block, width).chunks(1000) {
                let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
                self.terminal.insert_before(height, |buffer| {
                    Paragraph::new(Text::from(lines.to_vec())).render(buffer.area, buffer);
                })?;
            }
        }
        let mode = self.mode.is_some();
        let frame_size = if mode { 0 } else { 2 };
        let heights: Vec<u16> = self
            .visible_widgets()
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
            .collect();
        let focus = self.focus;
        let chips: Vec<Line<'static>> = self
            .visible_widgets()
            .iter()
            .filter(|_| !mode)
            .map(|widget| widget.chip(focus.is_some_and(|focus| focus.widget() == widget.id)))
            .collect();
        let bar = bar_lines(chips, width);
        // Two rows of the window always stay above the viewport; see the module's notes.
        let rows = self.size.height.saturating_sub(2).max(1);
        let plan = plan(
            &heights,
            u16::try_from(bar.len()).unwrap_or(u16::MAX),
            rows,
            self.question.as_ref().map_or(0, Question::rows),
            self.question.as_ref().map_or(0, Question::menu_rows),
            self.ends_blank,
        );
        let shown: u16 = plan.widgets.iter().map(|(_, height)| height).sum();
        let drawn = plan.lead + shown + plan.editor + plan.menu + plan.bar + plan.hint;
        self.fit(input, drawn.max(1))?;
        let row_actions = match focus {
            Some(Focus::Row { widget, row }) => self
                .widgets
                .iter()
                .find(|w| w.id == widget)
                .and_then(|w| Some(w.rows().get(row)?.actions.clone())),
            _ => None,
        };
        let chip_expanded = match focus {
            Some(Focus::Chip(id)) => self.widgets.iter().any(|w| w.id == id && w.expanded),
            _ => false,
        };
        let tabbed = focus.is_some_and(|focus| {
            self.widgets
                .iter()
                .any(|w| w.id == focus.widget() && w.tabbed())
        });
        let question = self.question.as_ref();
        let history = self.history.entries();
        let widgets = match &self.mode {
            Some(mode) => std::slice::from_ref(&mode.0),
            None => self.widgets.as_slice(),
        };
        self.terminal.draw(|frame| {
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
            for ((index, _), area) in plan.widgets.iter().zip(&areas[1..]) {
                let widget = &widgets[*index];
                let row = match focus {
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
                        focus.is_some_and(|focus| focus.widget() == widget.id),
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
            let at = areas.len() - 4;
            if let Some(question) = question {
                let cursor = match question {
                    Question::Entry(entry) => {
                        entry.render(frame, areas[at], areas[at + 1], history)
                    }
                    Question::Form(form) => form.render(frame, areas[at]),
                };
                if focus.is_none() {
                    frame.set_cursor_position(cursor);
                }
            }
            if plan.bar > 0 {
                let shown = bar.iter().take(usize::from(plan.bar)).cloned();
                frame.render_widget(
                    Paragraph::new(Text::from(shown.collect::<Vec<_>>())),
                    areas[at + 2],
                );
            }
            if plan.hint > 0 {
                let kind = match (&row_actions, focus) {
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
        })?;
        Ok(())
    }

    fn visible_widgets(&self) -> &[Running] {
        match &self.mode {
            Some(mode) => std::slice::from_ref(&mode.0),
            None => &self.widgets,
        }
    }

    /// Takes the viewport away and leaves the cursor where it was, for the shell.
    fn close(&mut self) -> io::Result<()> {
        self.clear_viewport()
    }

    fn ask(&mut self, ask: Ask) {
        // A question the engine gave up on leaves its text for the next line.
        if self.question.as_ref().is_some_and(Question::abandoned)
            && let Some(Question::Entry(entry)) = self.question.take()
            && matches!(entry.kind(), Kind::Line | Kind::Answer)
        {
            let text = entry.text();
            self.draft = (!text.is_empty()).then_some(text);
        }
        match ask {
            Ask::Line { label, reply } => {
                self.flush_ended();
                if let Some(typed) = self.stranded.take() {
                    let _ = reply.send(Some(typed));
                } else {
                    let entry = Entry::new(Kind::Line, format!("{label}> "), reply);
                    let entry = match self.draft.take() {
                        Some(draft) => entry.with_text(&draft),
                        None => entry,
                    };
                    self.question = Some(Question::Entry(Box::new(entry)));
                }
            }
            Ask::ModeLine { prompt, reply } => {
                self.flush_ended();
                self.question = Some(Question::Entry(Box::new(Entry::new(
                    Kind::Literal,
                    prompt,
                    reply,
                ))));
            }
            Ask::ShowMode(view) => {
                self.focus = None;
                self.mode = Some(ModeDisplay(Running::new(view, self.wakes.clone())));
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
            Ask::Print(printed) => self.print(printed),
            Ask::Show(shown) => self.show(shown),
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
            // The loop ends on it before it gets here.
            Ask::Finish { .. } => {}
        }
        self.replay();
    }

    fn print(&mut self, printed: Printed) {
        let lines = match printed {
            Printed::Input(source) => source
                .lines()
                .map(|line| Line::from(format!("> {line}")))
                .collect(),
            Printed::Text(text) | Printed::Help(text) => text.lines,
            Printed::Card(card) => card.lines(self.size.width),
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
                        spans.push(Span::styled("error: ", red.add_modifier(Modifier::BOLD)));
                    }
                    spans.push(Span::styled(line.to_owned(), red));
                    lines.push(Line::from(spans));
                }
                lines
            }
        };
        self.push(lines);
    }

    /// Queues `lines` to go above the viewport.
    fn push(&mut self, lines: Vec<Line<'static>>) {
        if let Some(last) = lines.last() {
            self.ends_blank = last.width() == 0;
        }
        self.scrollback.push(lines);
    }

    /// A variable's value has a widget: its chip goes on the bar until the value is over,
    /// following the value.
    fn show(&mut self, shown: Shown) {
        let mut widget = Running::new(shown, self.wakes.clone());
        if widget.done() {
            widget.stop_following();
            self.end(&widget);
            self.kept.push(widget);
        } else {
            self.widgets.push(widget);
        }
    }

    /// `/hide` takes a widget off the bar and out of the body. `/collapse` and `/expand` put it on
    /// the bar if it is off, as a chip or as a chip with its card; a widget they put back stays on
    /// the bar until a person hides it (even once over). Asking for what a widget already is does
    /// nothing.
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
            widget.follower = follow(widget.id, widget.view.clone(), self.wakes.clone());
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

    /// Takes widget `id` off the bar and out of the body: `/hide`, and `x` on its chip. The value lives
    /// on; `/collapse` and `/expand` bring the widget back.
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

    /// Widget `id`'s value woke: read it, once, and take the widget off the bar when it is over
    /// or can change no more. A widget `/collapse` or `/expand` put back after it was over stays.
    fn woke(&mut self, wake: &Wake) {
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
                self.end(&widget);
                self.kept.push(widget);
            }
        }
        self.reselect();
    }

    /// A widget left the screen: its summary goes into the scrollback, where it scrolls with the
    /// lines around it. While a line runs it waits for that line's output.
    fn end(&mut self, widget: &Running) {
        if self.question.is_none() {
            self.ended.push(widget.summary());
        } else {
            self.print_ended(widget.summary());
        }
    }

    fn print_ended(&mut self, summary: Line<'static>) {
        let block = summary_block(summary, self.ends_blank);
        self.push(block);
    }

    /// Prints the summaries of widgets that ended while a line ran.
    fn flush_ended(&mut self) {
        for summary in std::mem::take(&mut self.ended) {
            self.print_ended(summary);
        }
    }

    /// Every selectable row of every expanded card, top to bottom.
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

    /// Keeps the selection on something that still exists: the same card's last row when its
    /// rows shrank, its chip when its card closed or has no rows, none when the chip is gone.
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

    /// A key while the bar or a card row is selected. On a chip: Left and Right move between
    /// chips, Enter expands or collapses the card, `x` takes the chip off the bar, Up goes to
    /// the cards' rows. On a row: arrows move between rows (Down from the last goes back to its
    /// chip), an action's key runs it. Esc goes back to the prompt from either.
    fn select_key(&mut self, key: KeyEvent) {
        let Some(focus) = self.focus else {
            return;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.code == KeyCode::Char('c') && control {
            self.focus = None;
            return;
        }
        // The expanded card sees the key first, Esc included: a card with something to
        // clear, such as a search, takes it before Esc returns to the prompt.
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
            Focus::Row { .. } => self.row_key(focus, key.code, control),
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

    fn row_key(&mut self, focus: Focus, code: KeyCode, control: bool) {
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
                    self.run(&action.line);
                }
            }
            _ => {}
        }
    }

    /// Runs a line a widget's action gave, as if it were typed: it is echoed, kept in the history
    /// and answered to the engine's question. What was being typed waits for the next line.
    fn run(&mut self, line: &str) {
        if self.mode.is_some() || matches!(self.question, Some(Question::Form(_))) {
            return;
        }
        self.focus = None;
        if let Some(Question::Entry(entry)) = self.question.as_ref() {
            let draft = entry.text();
            self.draft = (!draft.is_empty()).then_some(draft);
        }
        self.submit(line);
    }

    fn event(&mut self, event: Event) {
        if self.question.is_none() {
            // Nothing is asked while a line runs: Ctrl-C ends the program, and anything else
            // typed is kept for the next question.
            match event {
                Event::Key(key) if key.kind == KeyEventKind::Release => {}
                Event::Key(key)
                    if key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    self.interrupt();
                }
                Event::Key(_) | Event::Paste(_) => self.typeahead.push_back(event),
                // A resize shows as a new window size when the next frame is drawn.
                _ => {}
            }
            return;
        }
        match event {
            Event::Key(key) => self.key(key),
            Event::Paste(text) => {
                if let Some(question) = &mut self.question {
                    question.paste(&text, self.history.entries());
                }
            }
            _ => {}
        }
    }

    /// Feeds what was typed ahead to the question just asked, until one is answered.
    fn replay(&mut self) {
        while self.question.is_some() {
            let Some(event) = self.typeahead.pop_front() else {
                break;
            };
            self.event(event);
        }
    }

    fn key(&mut self, key: KeyEvent) {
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
                self.select_key(key);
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
            Step::Submit(text) => self.submit(&text),
            Step::Cancel | Step::Eof => self.abandon(),
        }
    }

    fn submit(&mut self, text: &str) {
        let Some(Question::Entry(entry)) = self.question.take() else {
            return;
        };
        let kind = entry.kind();
        let input = match kind {
            Kind::Literal => false,
            Kind::Line => !matches!(
                crate::syntax::parse(text),
                Ok(crate::syntax::Parsed::Statement(statement)) if statement.input == Some(false)
            ),
            Kind::Answer | Kind::Password => true,
        };
        if input {
            self.push(entry.echo(text));
        }
        if kind == Kind::Line
            && let Err(error) = self.history.push(text, input)
        {
            self.print(Printed::InitError(format!(
                "Could not save command history: {error}"
            )));
        }
        let unread = entry.finish(Some(text.to_owned()));
        if matches!(kind, Kind::Line | Kind::Answer) {
            self.stranded = unread;
        }
    }

    /// The person gave up on the question: it gets no answer.
    fn abandon(&mut self) {
        if let Some(Question::Entry(entry)) = self.question.take() {
            if matches!(entry.kind(), Kind::Answer | Kind::Password) {
                self.push(vec![Line::from(format!("{}^C", entry.prompt()))]);
            }
            entry.finish(None);
        }
    }

    /// Ctrl-C while a line runs ends the program, as in a shell.
    fn interrupt(&mut self) {
        self.console.interrupt();
    }
}

/// The screen owns each card's frame; the widget draws only inside it.
fn paint_card(
    buffer: &mut ratatui::buffer::Buffer,
    area: ratatui::layout::Rect,
    name: &str,
    focused: bool,
) -> ratatui::layout::Rect {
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
    let mut screen = Screen::new(completer, wakes, console, history)?;
    let mut input = Input::spawn();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut finished = None;
    loop {
        screen.render(&input)?;
        tokio::select! {
            ask = asks.recv() => match ask {
                None => break,
                Some(Ask::Finish { reply }) => {
                    finished = Some(reply);
                    break;
                }
                Some(ask) => screen.ask(ask),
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
            Some(wake) = woken.recv() => screen.woke(&wake),
            _ = tick.tick(), if !screen.widgets.is_empty() => {}
        }
    }
    screen.mode = None;
    // Widgets still on screen go to the scrollback as they stand.
    screen.flush_ended();
    for widget in std::mem::take(&mut screen.widgets) {
        screen.end(&widget);
    }
    screen.flush_ended();
    screen.render(&input)?;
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
        assert!(follow(1, static_view, wakes).is_none());
        assert!(receiver.recv().await.is_none());

        let native = fava_live::Value::new(1_u64);
        let view = LiveView::new(native.live(), |value| {
            Value::Number(serde_json::Number::from(*value))
        });
        let (wakes, mut receiver) = mpsc::unbounded_channel();
        let follower = follow(2, view.clone(), wakes);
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
        running.follower = follow(2, running.view.clone(), wakes);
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
        use ratatui::layout::Rect;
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
}
