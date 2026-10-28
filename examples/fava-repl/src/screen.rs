//! The terminal screen a person types at.
//!
//! ratatui's inline viewport sits under the shell's own scrollback at the bottom of the
//! terminal. It holds, top to bottom, a blank row, the live widgets (A85), a dim row for the hint
//! about selecting them, the entry being typed and its completion menu. With no widget it holds
//! only the entry and its menu. A widget stays where it started while later lines print above
//! it. Everything finished goes into the real scrollback above the viewport: the echoed line,
//! results, help, errors and, when a widget is over, one summary line of its own between blank
//! rows, which then scrolls with the lines after it. A widget that ends while a line runs waits
//! for that line's output to print first.
//!
//! Option+Up (Alt+Up) at the prompt selects the last row of the live widgets, the one nearest the
//! prompt. Arrows move between rows (of one widget and of the next), a key listed in the hint runs that action's line as if typed, and Esc
//! returns to the prompt. What was half typed comes back at the next prompt.
//!
//! One task owns the terminal. It waits on keys, on requests from the engine, on a wake from any
//! widget's value, and on a 100 ms tick that exists only while a widget is on screen and only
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
use ratatui::widgets::{Paragraph, Widget};
use ratatui::{Terminal, TerminalOptions, Viewport};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthChar;

use crate::complete::LanguageCompleter;
use crate::console::{Ask, Printed};
use crate::entry::{Entry, Kind, Step};
use crate::render;
use crate::value::{LiveView, Value};
use crate::widget::{Action, Drawing, Pulse, Row, Shown};

type Term = Terminal<CrosstermBackend<Stdout>>;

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

/// Keys and resizes from the terminal. One thread reads them, a short poll at a time, and lets
/// go of the terminal's input between polls so [`pausing`](Self::pausing) can take it.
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
        std::thread::spawn(move || {
            loop {
                while reading_paused.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                let _reading = reading_gate.lock().unwrap_or_else(PoisonError::into_inner);
                let read = match crossterm::event::poll(Duration::from_millis(25)) {
                    Ok(false) => continue,
                    Ok(true) => read_folding_alt_up(),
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

    async fn next(&mut self) -> Option<io::Result<Event>> {
        self.events.recv().await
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

/// Reads the next event. Option+Up arrives as `ESC [ 1;3 A` from iTerm2 with its Option key on
/// Normal, which crossterm reads as Up with Alt. With the Option key sending Esc+ (iTerm2) or "Use
/// Option as Meta key" (Terminal.app) it arrives as `ESC ESC [ A`, which crossterm reads as three
/// events: Esc, `[` and `A`. Those three, when they arrive together, are Up with Alt.
fn read_folding_alt_up() -> io::Result<Vec<Event>> {
    let first = crossterm::event::read()?;
    if !matches!(&first, Event::Key(key) if key.code == KeyCode::Esc && key.modifiers.is_empty()) {
        return Ok(vec![first]);
    }
    let mut held = vec![first];
    for want in ['[', 'A'] {
        if !crossterm::event::poll(Duration::from_millis(5))? {
            return Ok(held);
        }
        let next = crossterm::event::read()?;
        let wanted = matches!(&next, Event::Key(key) if key.code == KeyCode::Char(want));
        held.push(next);
        if !wanted {
            return Ok(held);
        }
    }
    Ok(vec![Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT))])
}

/// A wake from widget `id`'s value: read it again. `closed` says it can change no more.
struct Wake {
    id: u64,
    closed: bool,
}

/// Follows `view` for widget `id` until it closes or the screen is gone: one wake now, then one
/// per change. Each wait's cursors are taken before the wake that makes the screen read, so no
/// change between a read and the next wait is missed.
fn follow(id: u64, view: LiveView, wakes: mpsc::UnboundedSender<Wake>) {
    tokio::spawn(async move {
        loop {
            let cursors = view.changes();
            if wakes.send(Wake { id, closed: false }).is_err() {
                return;
            }
            if crate::wait::any_changed(cursors).await.is_err() {
                let _ = wakes.send(Wake { id, closed: true });
                return;
            }
        }
    });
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
    /// Whether `/show` put it back: it then stays on screen until `/hide`, whatever its value
    /// says.
    pinned: bool,
}

impl Running {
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

    /// The rows a person can select: the widget's own, and `x hide` on each when `/show` put the
    /// widget back.
    fn rows(&self) -> Vec<Row> {
        let mut rows = self.drawing.rows(&self.value, &self.name);
        if self.pinned {
            for row in &mut rows {
                if !row.actions.iter().any(|action| action.key == 'x') {
                    row.actions
                        .push(Action::new('x', "hide", format!("/hide {}", self.name)));
                }
            }
        }
        rows
    }
}

/// The selected row: a widget's, by index into its rows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    widget: u64,
    row: usize,
}

/// Breaks every line at `width` columns, so nothing a result shows is cut off.
fn wrap(lines: Vec<Line<'static>>, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut wrapped = Vec::new();
    for line in lines {
        let mut current: Vec<Span<'static>> = Vec::new();
        let mut used = 0;
        for span in line.spans {
            let mut chunk = String::new();
            for character in span.content.chars() {
                let columns = character.width().unwrap_or(0);
                if used > 0 && used + columns > width {
                    if !chunk.is_empty() {
                        current.push(Span::styled(std::mem::take(&mut chunk), span.style));
                    }
                    wrapped.push(Line::from(std::mem::take(&mut current)));
                    used = 0;
                }
                chunk.push(character);
                used += columns;
            }
            if !chunk.is_empty() {
                current.push(Span::styled(chunk, span.style));
            }
        }
        wrapped.push(Line::from(current));
    }
    wrapped
}

/// How the viewport divides its rows, top to bottom: a blank row, the widgets, a row for the
/// hint, the entry and the menu.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    /// The blank row between the scrollback and the widgets; none when the scrollback ends in one.
    lead: u16,
    /// The widgets shown, as `(index, rows)`, oldest first; the last rows of a widget too tall
    /// for the room are cut.
    widgets: Vec<(usize, u16)>,
    /// Older widgets left out for lack of room.
    hidden: usize,
    /// The row under the widgets that carries the hint. Zero with no widgets.
    hint: u16,
    editor: u16,
    menu: u16,
}

/// Divides `rows` among the widgets (given by their heights), the entry and the menu. The entry
/// and menu keep their rows; the newest widgets keep theirs before older ones, and when there is
/// room for none the widgets are left out.
fn plan(heights: &[u16], rows: u16, editor: u16, menu: u16, scrollback_ends_blank: bool) -> Plan {
    let editor = editor.min(rows);
    let menu = menu.min(rows - editor);
    let room = rows - editor - menu;
    let lead = u16::from(!scrollback_ends_blank);
    let mut plan = Plan {
        lead: 0,
        widgets: Vec::new(),
        hidden: 0,
        hint: 0,
        editor,
        menu,
    };
    if heights.iter().all(|height| *height == 0) || room < lead + 2 {
        return plan;
    }
    let mut budget = room - lead - 1;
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
    plan.hint = 1;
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

/// The dim row under the widgets: how to select one, or what the selected row can do.
fn hint(actions: Option<&[Action]>) -> Line<'static> {
    let dim = Style::new().add_modifier(Modifier::DIM);
    let key = Style::new().add_modifier(Modifier::BOLD);
    let Some(actions) = actions else {
        return Line::from(vec![
            Span::styled("⌥↑", key),
            Span::styled(" select a widget", dim),
        ]);
    };
    let mut spans = Vec::new();
    for action in actions {
        spans.push(Span::styled(action.key.to_string(), key));
        spans.push(Span::styled(format!(" {}  ·  ", action.label), dim));
    }
    spans.push(Span::styled("↑↓", key));
    spans.push(Span::styled(" move  ·  ", dim));
    spans.push(Span::styled("esc", key));
    spans.push(Span::styled(" back to the prompt", dim));
    Line::from(spans)
}

struct Screen {
    terminal: Term,
    size: Size,
    completer: LanguageCompleter,
    /// The question being asked, while one is.
    entry: Option<Entry>,
    /// The lines entered, oldest first.
    history: Vec<String>,
    /// The widgets on screen, oldest first.
    widgets: Vec<Running>,
    /// Widgets off the screen, for `/show` to bring back.
    kept: Vec<Running>,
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
    _raw: RawMode,
}

impl Screen {
    fn new(completer: LanguageCompleter, wakes: mpsc::UnboundedSender<Wake>) -> io::Result<Self> {
        let raw = RawMode::enter()?;
        let terminal = make(1)?;
        let size = terminal.size()?;
        Ok(Self {
            terminal,
            size,
            completer,
            entry: None,
            history: Vec::new(),
            widgets: Vec::new(),
            kept: Vec::new(),
            wakes,
            focus: None,
            draft: None,
            stranded: None,
            scrollback: Vec::new(),
            ends_blank: false,
            ended: Vec::new(),
            typeahead: VecDeque::new(),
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
            for lines in wrap(block, width).chunks(1000) {
                let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
                self.terminal.insert_before(height, |buffer| {
                    Paragraph::new(Text::from(lines.to_vec())).render(buffer.area, buffer);
                })?;
            }
        }
        let heights: Vec<u16> = self
            .widgets
            .iter()
            .map(|widget| widget.drawing.height(&widget.value, width))
            .collect();
        // Two rows of the window always stay above the viewport; see the module's notes.
        let rows = self.size.height.saturating_sub(2).max(1);
        let plan = plan(
            &heights,
            rows,
            self.entry.as_ref().map_or(0, Entry::rows),
            self.entry.as_ref().map_or(0, Entry::menu_rows),
            self.ends_blank,
        );
        let shown: u16 = plan.widgets.iter().map(|(_, height)| height).sum();
        let drawn = plan.lead + shown + plan.hint + plan.editor + plan.menu;
        self.fit(input, drawn.max(1))?;
        let focused = self.focus.and_then(|focus| {
            let widget = self.widgets.iter().find(|w| w.id == focus.widget)?;
            Some((focus, widget.rows().get(focus.row)?.actions.clone()))
        });
        let entry = self.entry.as_ref();
        let widgets = &self.widgets;
        self.terminal.draw(|frame| {
            let mut constraints = vec![Constraint::Length(plan.lead)];
            constraints.extend(
                plan.widgets
                    .iter()
                    .map(|(_, height)| Constraint::Length(*height)),
            );
            constraints.extend([
                Constraint::Length(plan.hint),
                Constraint::Length(plan.editor),
                Constraint::Length(plan.menu),
            ]);
            let areas = Layout::vertical(constraints).split(frame.area());
            for ((index, _), area) in plan.widgets.iter().zip(&areas[1..]) {
                let widget = &widgets[*index];
                let row = focused
                    .as_ref()
                    .filter(|(focus, _)| focus.widget == widget.id)
                    .map(|(focus, _)| focus.row);
                widget.drawing.draw(
                    &widget.value,
                    Pulse::new(widget.started.elapsed()),
                    row,
                    *area,
                    frame.buffer_mut(),
                );
            }
            let at = areas.len() - 3;
            if plan.hint > 0 {
                let mut line = hint(focused.as_ref().map(|(_, actions)| actions.as_slice()));
                if plan.hidden > 0 {
                    line.spans.push(Span::styled(
                        format!("  ·  {} older hidden", plan.hidden),
                        Style::new().add_modifier(Modifier::DIM),
                    ));
                }
                frame.render_widget(Paragraph::new(line), areas[at]);
            }
            if let Some(entry) = entry {
                let cursor = entry.render(frame, areas[at + 1], areas[at + 2]);
                if focused.is_none() {
                    frame.set_cursor_position(cursor);
                }
            }
        })?;
        Ok(())
    }

    /// Takes the viewport away and leaves the cursor where it was, for the shell.
    fn close(&mut self) -> io::Result<()> {
        self.clear_viewport()
    }

    fn ask(&mut self, ask: Ask) {
        // A question the engine gave up on leaves its text for the next line.
        if self.entry.as_ref().is_some_and(Entry::abandoned)
            && let Some(entry) = self
                .entry
                .take()
                .filter(|entry| entry.kind() != Kind::Password)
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
                    self.entry = Some(match self.draft.take() {
                        Some(draft) => entry.with_text(&draft),
                        None => entry,
                    });
                }
            }
            Ask::Answer { name, reply } => {
                self.entry = Some(Entry::new(Kind::Answer, format!("{name}> "), reply));
            }
            Ask::Password { reply } => {
                self.entry = Some(Entry::new(Kind::Password, "Password: ".to_owned(), reply));
            }
            Ask::Print(printed) => self.print(printed),
            Ask::Show(shown) => self.show(shown),
            Ask::Visibility { id, visible, reply } => {
                let _ = reply.send(self.set_visible(id, visible));
            }
            // The loop ends on it before it gets here.
            Ask::Finish { .. } => {}
        }
        self.replay();
    }

    fn print(&mut self, printed: Printed) {
        let lines = match printed {
            Printed::Json { shown, note } => {
                let mut lines = render::lines(&shown);
                lines.extend(note.map(Line::from));
                lines
            }
            Printed::Help(help) => help
                .trim_end()
                .split('\n')
                .map(|line| Line::from(line.to_owned()))
                .collect(),
            Printed::Error { message, .. } => {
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

    /// A line's value has a widget: it goes on screen until it is over, following its value.
    fn show(&mut self, shown: Shown) {
        follow(shown.id, shown.view.clone(), self.wakes.clone());
        let widget = Running {
            id: shown.id,
            name: shown.name,
            value: shown.view.read(),
            view: shown.view,
            drawing: shown.drawing,
            started: Instant::now(),
            pinned: false,
        };
        if widget.done() {
            self.end(&widget);
            self.kept.push(widget);
        } else {
            self.widgets.push(widget);
        }
    }

    /// `/show` puts a widget back on screen, where it stays until `/hide`; `/hide` takes it off
    /// and prints its summary line. Either on a widget already as asked does nothing.
    fn set_visible(&mut self, id: u64, visible: bool) -> Result<(), String> {
        let shown = self.widgets.iter().position(|widget| widget.id == id);
        let kept = self.kept.iter().position(|widget| widget.id == id);
        match (visible, shown, kept) {
            (true, Some(_), _) | (false, None, Some(_)) => {}
            (_, None, None) => return Err("the terminal no longer has its widget".to_owned()),
            (true, None, Some(index)) => {
                let mut widget = self.kept.remove(index);
                widget.value = widget.view.read();
                widget.pinned = true;
                self.widgets.push(widget);
            }
            (false, Some(index), _) => {
                let mut widget = self.widgets.remove(index);
                widget.pinned = false;
                self.end(&widget);
                self.kept.push(widget);
                self.reselect();
            }
        }
        Ok(())
    }

    /// Widget `id`'s value woke: read it, once, and take the widget off the screen when it is
    /// over or can change no more. A widget `/show` put back stays.
    fn woke(&mut self, wake: &Wake) {
        if let Some(index) = self.widgets.iter().position(|widget| widget.id == wake.id) {
            let widget = &mut self.widgets[index];
            widget.value = widget.view.read();
            if !widget.pinned && (wake.closed || widget.done()) {
                let widget = self.widgets.remove(index);
                self.end(&widget);
                self.kept.push(widget);
            }
        } else if let Some(widget) = self.kept.iter_mut().find(|widget| widget.id == wake.id) {
            widget.value = widget.view.read();
        }
        self.reselect();
    }

    /// A widget left the screen: its summary goes into the scrollback, where it scrolls with the
    /// lines around it. While a line runs it waits for that line's output.
    fn end(&mut self, widget: &Running) {
        if self.entry.is_none() {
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

    /// Every selectable row of every widget on screen, top to bottom.
    fn selectable(&self) -> Vec<Focus> {
        self.widgets
            .iter()
            .flat_map(|widget| {
                (0..widget.rows().len()).map(|row| Focus {
                    widget: widget.id,
                    row,
                })
            })
            .collect()
    }

    /// Keeps the selection on a row that still exists: the same widget's last row when its rows
    /// shrank, none when the widget or every row is gone.
    fn reselect(&mut self) {
        let Some(focus) = self.focus else {
            return;
        };
        let rows = self
            .widgets
            .iter()
            .find(|widget| widget.id == focus.widget)
            .map_or(0, |widget| widget.rows().len());
        self.focus = match rows {
            0 => None,
            rows => Some(Focus {
                row: focus.row.min(rows - 1),
                ..focus
            }),
        };
    }

    /// A key while a row is selected: arrows move, an action's key runs it, Esc goes back to the
    /// prompt.
    fn select_key(&mut self, key: KeyEvent) {
        let Some(focus) = self.focus else {
            return;
        };
        let rows = self.selectable();
        if rows.is_empty() {
            self.focus = None;
            return;
        }
        let at = rows.iter().position(|row| *row == focus).unwrap_or(0);
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.focus = None,
            KeyCode::Char('c') if control => self.focus = None,
            KeyCode::Up => self.focus = Some(rows[at.saturating_sub(1)]),
            KeyCode::Down => self.focus = Some(rows[(at + 1).min(rows.len() - 1)]),
            KeyCode::Enter | KeyCode::Char(_) if !control => {
                let actions = self
                    .widgets
                    .iter()
                    .find(|widget| widget.id == focus.widget)
                    .and_then(|widget| widget.rows().into_iter().nth(focus.row))
                    .map(|row| row.actions)
                    .unwrap_or_default();
                let chosen = match key.code {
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
        self.focus = None;
        if let Some(entry) = self.entry.as_ref() {
            let draft = entry.text();
            self.draft = (!draft.is_empty()).then_some(draft);
        }
        self.submit(line);
    }

    fn event(&mut self, event: Event) {
        if self.entry.is_none() {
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
                if let Some(entry) = &mut self.entry {
                    entry.paste(&text);
                }
            }
            _ => {}
        }
    }

    /// Feeds what was typed ahead to the question just asked, until one is answered.
    fn replay(&mut self) {
        while self.entry.is_some() {
            let Some(event) = self.typeahead.pop_front() else {
                break;
            };
            self.event(event);
        }
    }

    fn key(&mut self, key: KeyEvent) {
        if self.focus.is_some() {
            if key.kind != KeyEventKind::Release {
                self.select_key(key);
            }
            return;
        }
        let Some(entry) = &mut self.entry else {
            return;
        };
        // Option+Up at a line's prompt, with no menu open, selects the last widget row.
        if key.code == KeyCode::Up
            && key.modifiers == KeyModifiers::ALT
            && key.kind != KeyEventKind::Release
            && entry.kind() == Kind::Line
            && entry.menu_rows() == 0
        {
            self.focus = self.selectable().last().copied();
            if self.focus.is_some() {
                return;
            }
        }
        let Some(entry) = &mut self.entry else {
            return;
        };
        match entry.key(key, &self.history, &self.completer) {
            Step::Stay => {}
            Step::Submit(text) => self.submit(&text),
            Step::Cancel | Step::Eof => self.abandon(),
        }
    }

    fn submit(&mut self, text: &str) {
        let Some(entry) = self.entry.take() else {
            return;
        };
        self.push(entry.echo(text));
        let kind = entry.kind();
        if kind == Kind::Line
            && !text.trim().is_empty()
            && self.history.last().map(String::as_str) != Some(text)
        {
            self.history.push(text.to_owned());
        }
        let unread = entry.finish(Some(text.to_owned()));
        if kind != Kind::Password {
            self.stranded = unread;
        }
    }

    /// The person gave up on the question: it gets no answer.
    fn abandon(&mut self) {
        if let Some(entry) = self.entry.take() {
            if entry.kind() != Kind::Line {
                self.push(vec![Line::from(format!("{}^C", entry.prompt()))]);
            }
            entry.finish(None);
        }
    }

    /// Ctrl-C while a line runs ends the program, as in a shell.
    fn interrupt(&mut self) -> ! {
        let _ = self.clear_viewport();
        RawMode::leave();
        std::process::exit(130);
    }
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
) -> io::Result<()> {
    let (wakes, mut woken) = mpsc::unbounded_channel();
    let mut screen = Screen::new(completer, wakes)?;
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
                Some(Ok(event)) => screen.event(event),
                // The terminal is gone: the open question gets no answer.
                _ => break,
            },
            Some(wake) = woken.recv() => screen.woke(&wake),
            _ = tick.tick(), if !screen.widgets.is_empty() => {}
        }
    }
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

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(Line::to_string).collect()
    }

    #[test]
    fn a_long_line_wraps_at_the_width_without_losing_text() {
        let lines = vec![Line::from(vec![
            Span::styled("abcd", Style::new().fg(Color::Red)),
            Span::raw("efghij"),
        ])];
        let wrapped = wrap(lines, 4);
        assert_eq!(text(&wrapped), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped[0].spans[0].style, Style::new().fg(Color::Red));
    }

    #[test]
    fn the_editor_keeps_its_rows_before_the_menu() {
        let rows = |planned: Plan| (planned.editor, planned.menu);
        assert_eq!(rows(plan(&[], 20, 2, 3, false)), (2, 3));
        assert_eq!(rows(plan(&[], 4, 3, 5, false)), (3, 1));
        assert_eq!(rows(plan(&[], 2, 5, 5, false)), (2, 0));
    }

    #[test]
    fn widgets_that_fit_are_all_shown_between_a_blank_row_and_the_hint() {
        assert_eq!(
            plan(&[3, 4], 20, 1, 0, false),
            Plan {
                lead: 1,
                widgets: vec![(0, 3), (1, 4)],
                hidden: 0,
                hint: 1,
                editor: 1,
                menu: 0,
            }
        );
        assert_eq!(plan(&[3], 20, 1, 0, true).lead, 0);
    }

    #[test]
    fn no_widgets_leave_only_the_editor() {
        let planned = plan(&[], 20, 2, 1, false);
        assert_eq!(
            (planned.lead, planned.hint, planned.widgets.len()),
            (0, 0, 0)
        );
    }

    #[test]
    fn the_newest_widgets_keep_their_rows_and_older_ones_are_left_out() {
        // 10 rows, 1 for the entry, a blank row and the hint leave 7 for widgets.
        let planned = plan(&[4, 4, 4], 10, 1, 0, false);
        assert_eq!(planned.widgets, vec![(1, 3), (2, 4)]);
        assert_eq!(planned.hidden, 1);
        assert_eq!(plan(&[30], 10, 1, 0, false).widgets, vec![(0, 7)]);
        assert!(plan(&[2], 4, 3, 5, false).widgets.is_empty());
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
    fn the_hint_names_the_actions_of_the_selected_row() {
        assert_eq!(hint(None).to_string(), "⌥↑ select a widget");
        let actions = [
            Action::new('r', "retry", "a"),
            Action::new('s', "stop", "b"),
        ];
        assert_eq!(
            hint(Some(&actions)).to_string(),
            "r retry  ·  s stop  ·  ↑↓ move  ·  esc back to the prompt"
        );
    }
}
