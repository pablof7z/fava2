//! The terminal screen a person types at.
//!
//! ratatui's inline viewport sits under the shell's own scrollback at the bottom of the
//! terminal. It holds the entry being typed and its completion menu. Everything finished goes
//! into the real scrollback above the viewport: the echoed command line, results, help and
//! errors.
//!
//! One task owns the terminal. It waits on keys and on requests from the engine.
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
use std::time::Duration;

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
                let event = match crossterm::event::poll(Duration::from_millis(25)) {
                    Ok(false) => continue,
                    Ok(true) => crossterm::event::read(),
                    Err(error) => Err(error),
                };
                let failed = event.is_err();
                if events.send(event).is_err() || failed {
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

/// The rows of the entry and of its menu within `rows`: the entry keeps its rows first.
fn plan(rows: u16, editor: u16, menu: u16) -> (u16, u16) {
    let editor = editor.min(rows);
    (editor, menu.min(rows - editor))
}

struct Screen {
    terminal: Term,
    size: Size,
    completer: LanguageCompleter,
    /// The question being asked, while one is.
    entry: Option<Entry>,
    /// The command lines entered, oldest first.
    history: Vec<String>,
    /// The text of an entry the engine stopped waiting for: it comes back in the next command
    /// line.
    draft: Option<String>,
    /// What a person typed for a question the engine had stopped waiting for: it is the next
    /// command line.
    stranded: Option<String>,
    /// Blocks of lines waiting to go above the viewport.
    scrollback: Vec<Vec<Line<'static>>>,
    /// Keys and pastes that arrived while no question was open.
    typeahead: VecDeque<Event>,
    _raw: RawMode,
}

impl Screen {
    fn new(completer: LanguageCompleter) -> io::Result<Self> {
        let raw = RawMode::enter()?;
        let terminal = make(1)?;
        let size = terminal.size()?;
        Ok(Self {
            terminal,
            size,
            completer,
            entry: None,
            history: Vec::new(),
            draft: None,
            stranded: None,
            scrollback: Vec::new(),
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
        // Two rows of the window always stay above the viewport; see the module's notes.
        let rows = self.size.height.saturating_sub(2).max(1);
        let (editor, menu) = plan(
            rows,
            self.entry.as_ref().map_or(0, Entry::rows),
            self.entry.as_ref().map_or(0, Entry::menu_rows),
        );
        self.fit(input, (editor + menu).max(1))?;
        let entry = self.entry.as_ref();
        self.terminal.draw(|frame| {
            let areas = Layout::vertical([Constraint::Length(editor), Constraint::Length(menu)])
                .split(frame.area());
            if let Some(entry) = entry {
                let cursor = entry.render(frame, areas[0], areas[1]);
                frame.set_cursor_position(cursor);
            }
        })?;
        Ok(())
    }

    /// Takes the viewport away and leaves the cursor where it was, for the shell.
    fn close(&mut self) -> io::Result<()> {
        self.clear_viewport()
    }

    fn ask(&mut self, ask: Ask) {
        // A question the engine gave up on leaves its text for the next command line.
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
        self.scrollback.push(lines);
    }

    fn event(&mut self, event: Event) {
        if self.entry.is_none() {
            // Nothing is asked while a command runs: Ctrl-C ends the program, and anything else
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
        self.scrollback.push(entry.echo(text));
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
                self.scrollback
                    .push(vec![Line::from(format!("{}^C", entry.prompt()))]);
            }
            entry.finish(None);
        }
    }

    /// Ctrl-C while a command runs ends the program, as in a shell.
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
    let mut screen = Screen::new(completer)?;
    let mut input = Input::spawn();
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
        }
    }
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
        assert_eq!(plan(20, 2, 3), (2, 3));
        assert_eq!(plan(4, 3, 5), (3, 1));
        assert_eq!(plan(2, 5, 5), (2, 0));
    }
}
