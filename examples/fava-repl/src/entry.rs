//! One thing the person is typing: a command line, an answer to a prompt, or a password.
//!
//! An entry owns its text, completion menu, and history navigation. The screen feeds it keys
//! and draws it.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::path::Path;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui_textarea::{CursorMove, TextArea};
use regex::Regex;
use tokio::sync::oneshot;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::complete::LanguageCompleter;
use crate::history::{History, HistoryEntry};
use crate::syntax;

/// Rows of text an entry shows before it scrolls.
const MAX_ROWS: usize = 10;
/// Completions a menu shows before it scrolls.
const MAX_MENU: usize = 8;

/// What is being asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A command line: continues while the parser reports unfinished input, recalls history and
    /// completes.
    Line,
    /// A line for a client mode. It keeps editing keys and submits the text literally.
    Literal,
    /// An answer to a prompt: one line, taken verbatim.
    Answer,
    /// A secret: one line shown as `*`, taken verbatim.
    Password,
}

/// What a key did to an entry.
pub(crate) enum Step {
    /// The entry goes on.
    Stay,
    /// The text is final.
    Submit(String),
    /// Submit these history commands in order at the ordinary prompt.
    Replay(VecDeque<String>),
    /// The person gave up on this question.
    Cancel,
    /// The person ended the input.
    Eof,
}

struct Menu {
    /// Each completion and whether a space follows it.
    items: Vec<(String, bool)>,
    selected: Option<usize>,
    /// Byte offset in the text where the completed word starts.
    start: usize,
}

/// A history entry being edited: where it is, and what was typed before recalling.
struct Recall {
    at: usize,
    draft: String,
}

struct SearchOrigin {
    query: TextArea<'static>,
    at: usize,
}

struct Search {
    query: TextArea<'static>,
    matches: Vec<usize>,
    highlight: usize,
    error: Option<String>,
    origin: Option<SearchOrigin>,
    added: Vec<usize>,
    widths: HistoryWidths,
}

impl Search {
    fn new(history: &[HistoryEntry]) -> Self {
        let mut search = Self {
            query: edit_area(vec![String::new()]),
            matches: Vec::new(),
            highlight: 0,
            error: None,
            origin: None,
            added: Vec::new(),
            widths: HistoryWidths::default(),
        };
        search.refresh(history);
        search
    }

    fn refresh(&mut self, history: &[HistoryEntry]) {
        self.highlight = 0;
        self.matches.clear();
        self.error = None;
        match Regex::new(&self.query.lines()[0]) {
            Ok(pattern) => self.matches.extend(
                history
                    .iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(at, command)| pattern.is_match(&command.command).then_some(at)),
            ),
            Err(error) => {
                let error = error.to_string();
                self.error = Some(format!(
                    "Invalid regex: {}",
                    error
                        .lines()
                        .last()
                        .unwrap_or(&error)
                        .trim_start_matches("error: ")
                ));
            }
        }
        self.widths = HistoryWidths::default();
        for &at in self.matches.iter().chain(&self.added) {
            self.widths.measure(&history[at]);
        }
    }

    fn rows(&self) -> u16 {
        self.matches.len().clamp(1, MAX_MENU) as u16
    }

    fn lines(
        &self,
        history: &[HistoryEntry],
        rows: u16,
        columns: HistoryColumns<'_>,
    ) -> Vec<Line<'static>> {
        if rows == 0 {
            return Vec::new();
        }
        if self.matches.is_empty() {
            let message = self.error.as_deref().unwrap_or("No matches");
            return vec![Line::styled(
                message.to_owned(),
                Style::new().add_modifier(Modifier::DIM),
            )];
        }
        let rows = usize::from(rows);
        let top = (self.highlight + 1).saturating_sub(rows);
        self.matches
            .iter()
            .enumerate()
            .skip(top)
            .take(rows)
            .map(|(index, &at)| {
                let focused = index == self.highlight;
                let (cursor, style) = if focused {
                    ("> ", Style::new().add_modifier(Modifier::REVERSED))
                } else {
                    ("  ", Style::new())
                };
                let checkbox = if self.added.contains(&at) {
                    Span::styled("☑ ", history_action())
                } else if columns.show_jump {
                    Span::raw("  ")
                } else {
                    Span::styled("☐ ", Style::new().add_modifier(Modifier::DIM))
                };
                columns.line(
                    vec![Span::styled(cursor, style), checkbox],
                    &history[at],
                    style,
                    focused,
                )
            })
            .collect()
    }

    fn older(&mut self) {
        self.highlight = (self.highlight + 1).min(self.matches.len().saturating_sub(1));
    }

    fn highlighted(&self) -> Option<usize> {
        self.matches.get(self.highlight).copied()
    }

    fn refresh_at(&mut self, history: &[HistoryEntry], at: usize) {
        self.refresh(history);
        if let Some(highlight) = self.matches.iter().position(|&index| index == at) {
            self.highlight = highlight;
        }
    }

    fn jump(&mut self, history: &[HistoryEntry], at: usize) {
        let query = std::mem::replace(&mut self.query, edit_area(vec![String::new()]));
        self.origin = Some(SearchOrigin { query, at });
        self.refresh_at(history, at);
    }

    fn return_to_match(&mut self, history: &[HistoryEntry]) {
        if let Some(origin) = self.origin.take() {
            self.query = origin.query;
            self.refresh_at(history, origin.at);
        }
    }

    fn toggle(&mut self, at: usize) {
        if let Some(position) = self.added.iter().position(|&index| index == at) {
            self.added.remove(position);
        } else {
            self.added.push(at);
        }
    }

    fn preview_rows(&self) -> u16 {
        if self.added.is_empty() {
            return 0;
        }
        (self.added.len() + 1).min(MAX_ROWS - 1) as u16
    }

    fn preview(
        &self,
        history: &[HistoryEntry],
        rows: u16,
        columns: HistoryColumns<'_>,
    ) -> Vec<Line<'static>> {
        let rows = usize::from(rows);
        let shown = rows.saturating_sub(1);
        let title = if self.added.len() > shown {
            format!("Added commands ({})", self.added.len())
        } else {
            "Added commands".to_owned()
        };
        let rows = self
            .added
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, &at)| {
                columns.line(
                    vec![Span::raw(format!("{}.  ", index + 1))],
                    &history[at],
                    Style::new(),
                    false,
                )
            });
        std::iter::once(Line::styled(
            title,
            Style::new().add_modifier(Modifier::BOLD),
        ))
        .chain(rows)
        .collect()
    }

    fn columns<'a>(&self, width: u16, showcase: Option<&'a Path>) -> HistoryColumns<'a> {
        self.widths
            .fit(width, !self.query.lines()[0].is_empty(), showcase)
    }
}

fn history_action() -> Style {
    Style::new().fg(SLASH_COMMAND).add_modifier(Modifier::BOLD)
}

#[derive(Default)]
struct HistoryWidths {
    command: usize,
    full_session: usize,
    compact_session: usize,
}

impl HistoryWidths {
    fn measure(&mut self, entry: &HistoryEntry) {
        self.command = self.command.max(history_command(entry).width());
        self.full_session = self
            .full_session
            .max(SessionLabel::Full.text(entry).as_ref().width());
        self.compact_session = self
            .compact_session
            .max(SessionLabel::Compact.text(entry).as_ref().width());
    }

    fn fit<'a>(
        &self,
        width: u16,
        show_jump: bool,
        showcase: Option<&'a Path>,
    ) -> HistoryColumns<'a> {
        let room = usize::from(width).saturating_sub(4 + 2 * usize::from(show_jump));
        let session_room = room.saturating_sub(self.command.min(8) + 2);
        let (session, session_width) = if self.full_session == 0 || session_room == 0 {
            (None, 0)
        } else if session_room >= self.full_session {
            (Some(SessionLabel::Full), self.full_session)
        } else {
            (
                Some(SessionLabel::Compact),
                session_room.min(self.compact_session),
            )
        };
        let reserved = session_width + 2 * usize::from(session.is_some());
        HistoryColumns {
            command: self.command.min(room - reserved),
            session,
            session_width,
            show_jump,
            showcase,
        }
    }
}

#[derive(Clone, Copy)]
enum SessionLabel {
    Full,
    Compact,
}

impl SessionLabel {
    fn text(self, entry: &HistoryEntry) -> Cow<'_, str> {
        let Some(session) = &entry.session else {
            return Cow::Borrowed("");
        };
        let name = session.showcase.as_deref().and_then(Path::file_stem);
        match (self, name) {
            (Self::Full, Some(name)) => {
                Cow::Owned(format!("{}  {}", name.to_string_lossy(), session.label))
            }
            (Self::Full, None) => Cow::Borrowed(&session.label),
            (Self::Compact, Some(name)) => name.to_string_lossy(),
            (Self::Compact, None) => Cow::Borrowed(
                session
                    .label
                    .rsplit_once(" · ")
                    .map_or(&session.label, |(_, id)| id),
            ),
        }
    }
}

#[derive(Clone, Copy)]
struct HistoryColumns<'a> {
    command: usize,
    session: Option<SessionLabel>,
    session_width: usize,
    show_jump: bool,
    showcase: Option<&'a Path>,
}

impl HistoryColumns<'_> {
    fn line(
        self,
        mut prefix: Vec<Span<'static>>,
        entry: &HistoryEntry,
        command_style: Style,
        focused: bool,
    ) -> Line<'static> {
        let command = fit_history_text(&history_command(entry), self.command);
        let padding = self.command.saturating_sub(command.width());
        prefix.push(Span::styled(command, command_style));
        prefix.push(Span::raw(" ".repeat(padding)));
        if self.show_jump {
            prefix.push(if focused {
                Span::styled(" ›", history_action())
            } else {
                Span::raw("  ")
            });
        }
        if let Some(label) = self.session {
            let text = label.text(entry);
            if !text.is_empty() {
                let origin = entry
                    .session
                    .as_ref()
                    .and_then(|session| session.showcase.as_deref());
                let style = if self.showcase.is_some() && self.showcase == origin {
                    history_action()
                } else {
                    Style::new().add_modifier(Modifier::DIM)
                };
                prefix.push(Span::styled(
                    format!("  {}", fit_history_text(&text, self.session_width)),
                    style,
                ));
            }
        }
        Line::from(prefix)
    }
}

fn history_command(entry: &HistoryEntry) -> Cow<'_, str> {
    if entry.command.contains('\n') {
        Cow::Owned(entry.command.replace('\n', " ⏎ "))
    } else {
        Cow::Borrowed(&entry.command)
    }
}

fn fit_history_text(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut used = 0;
    let mut fitted: String = text
        .chars()
        .take_while(|character| {
            used += character.width().unwrap_or(0);
            used < width
        })
        .collect();
    fitted.push('…');
    fitted
}

/// Soft periwinkle/indigo accent for leading `/command` tokens in live input and echoed history.
pub(crate) const SLASH_COMMAND: Color = Color::Indexed(147);

/// Byte range `(start, end)` of a leading `/command` token on a single line (up to the first
/// whitespace), excluding `//` comments.
pub(crate) fn slash_command_token(line: &str) -> Option<(usize, usize)> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('/') || trimmed.starts_with("//") {
        return None;
    }
    let start = line.len() - trimmed.len();
    let token_len = trimmed
        .find(char::is_whitespace)
        .unwrap_or(trimmed.len());
    Some((start, start + token_len))
}

/// Formats one echoed input line (`prompt` + `line`), highlighting a leading `/command` token and
/// its prompt in `SLASH_COMMAND` when `highlight_slash` is true.
pub(crate) fn style_command_line(prompt: &str, line: &str, highlight_slash: bool) -> Line<'static> {
    let token = highlight_slash
        .then(|| slash_command_token(line))
        .flatten();
    let prompt_style = match token {
        Some(_) => Style::new().fg(SLASH_COMMAND).add_modifier(Modifier::BOLD),
        None => Style::new().add_modifier(Modifier::BOLD),
    };
    let mut spans = vec![Span::styled(prompt.to_owned(), prompt_style)];
    match token {
        Some((start, end)) => {
            if start > 0 {
                spans.push(Span::raw(line[..start].to_owned()));
            }
            spans.push(Span::styled(
                line[start..end].to_owned(),
                Style::new().fg(SLASH_COMMAND),
            ));
            if end < line.len() {
                spans.push(Span::raw(line[end..].to_owned()));
            }
        }
        None => spans.push(Span::raw(line.to_owned())),
    }
    Line::from(spans)
}

pub(crate) struct Entry {
    kind: Kind,
    prompt: String,
    area: TextArea<'static>,
    reply: Option<oneshot::Sender<Option<String>>>,
    menu: Option<Menu>,
    recall: Option<Recall>,
    search: Option<Search>,
}

pub(crate) fn edit_area(lines: Vec<String>) -> TextArea<'static> {
    let mut area = TextArea::new(lines);
    // The terminal's own cursor marks the place; the widget draws none.
    area.set_cursor_style(Style::default());
    area.set_cursor_line_style(Style::default());
    area.move_cursor(CursorMove::Bottom);
    area.move_cursor(CursorMove::End);
    area
}

fn blank(kind: Kind, lines: Vec<String>) -> TextArea<'static> {
    let mut area = edit_area(lines);
    if kind == Kind::Password {
        area.set_mask_char('*');
    }
    area
}

/// Draws the current text using the terminal's cursor rather than a styled cell.
pub(crate) fn render_area(frame: &mut Frame, area: &TextArea<'_>, bounds: Rect) -> Position {
    if bounds.width == 0 || bounds.height == 0 {
        return Position::new(bounds.x, bounds.y);
    }
    frame.render_widget(area, bounds);
    let cursor = area.screen_cursor();
    let (scroll_row, scroll_column) = area.scroll_offset();
    let x = bounds.x + (cursor.col as u16).saturating_sub(scroll_column);
    let y = bounds.y + (cursor.row as u16).saturating_sub(scroll_row);
    Position::new(
        x.min(bounds.x + bounds.width.saturating_sub(1)),
        y.min(bounds.y + bounds.height.saturating_sub(1)),
    )
}

/// Shortens a prompt that would starve the typing area in a narrow pane, keeping its trailing
/// delimiter (`> ` or `: `) when there is room.
fn fit_prompt(prompt: &str, max_width: usize) -> String {
    if prompt.width() <= max_width {
        return prompt.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    for suffix in ["> ", ": "] {
        if let Some(prefix) = prompt.strip_suffix(suffix) {
            let needed = suffix.width() + 1;
            if max_width >= needed {
                let budget = max_width - needed;
                let mut kept = String::new();
                let mut used = 0;
                for ch in prefix.chars() {
                    let w = ch.width().unwrap_or(0);
                    if used + w > budget {
                        break;
                    }
                    kept.push(ch);
                    used += w;
                }
                return format!("{kept}…{suffix}");
            }
            if max_width >= suffix.width() {
                return suffix.to_owned();
            }
        }
    }
    if max_width == 1 {
        return ">".to_owned();
    }
    let budget = max_width - 1;
    let mut kept = String::new();
    let mut used = 0;
    for ch in prompt.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > budget {
            break;
        }
        kept.push(ch);
        used += w;
    }
    format!("{kept}…")
}

impl Entry {
    pub(crate) fn new(kind: Kind, prompt: String, reply: oneshot::Sender<Option<String>>) -> Self {
        Self {
            kind,
            prompt,
            area: blank(kind, vec![String::new()]),
            reply: Some(reply),
            menu: None,
            recall: None,
            search: None,
        }
    }

    /// A display-only entry used while animating programmatic typing into a pane.
    pub(crate) fn animated(kind: Kind, prompt: String) -> Self {
        Self {
            kind,
            prompt,
            area: blank(kind, vec![String::new()]),
            reply: None,
            menu: None,
            recall: None,
            search: None,
        }
    }

    /// Appends one character during programmatic typing animation.
    pub(crate) fn push_char(&mut self, ch: char) {
        if ch == '\n' {
            self.area.insert_newline();
        } else {
            self.area.insert_char(ch);
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn prompt(&self) -> &str {
        &self.prompt
    }

    /// Whether the engine stopped waiting for the answer.
    pub(crate) fn abandoned(&self) -> bool {
        self.reply.as_ref().is_some_and(oneshot::Sender::is_closed)
    }

    /// The text as it stands, lines joined by `\n`.
    pub(crate) fn text(&self) -> String {
        self.area.lines().join("\n")
    }

    /// The same text under another question.
    pub(crate) fn with_text(mut self, text: &str) -> Self {
        self.set_text(text);
        self
    }

    /// What the screen echoes once the text is final: the prompt and the text, secret text
    /// masked. A later line of the text lines up under the first.
    pub(crate) fn echo(&self, text: &str) -> Vec<Line<'static>> {
        let masked;
        let text = if self.kind == Kind::Password {
            masked = "*".repeat(text.chars().count());
            &masked
        } else {
            text
        };
        let highlight_slash = matches!(self.kind, Kind::Line | Kind::Literal);
        let indent = " ".repeat(self.prompt.width());
        text.split('\n')
            .enumerate()
            .map(|(index, line)| {
                let lead = if index == 0 {
                    self.prompt.as_str()
                } else {
                    indent.as_str()
                };
                style_command_line(lead, line, highlight_slash && index == 0)
            })
            .collect()
    }

    /// Answers the question and drops the entry. An answer the engine no longer waits for comes
    /// back.
    pub(crate) fn finish(self, answer: Option<String>) -> Option<String> {
        self.reply?.send(answer).err().flatten()
    }

    pub(crate) fn paste(&mut self, text: &str, history: &[HistoryEntry]) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if let Some(search) = &mut self.search {
            search.query.insert_str(text.replace('\n', "\\n"));
            search.refresh(history);
            return;
        }
        let text = match self.kind {
            Kind::Line | Kind::Literal => text,
            Kind::Answer | Kind::Password => text.replace('\n', ""),
        };
        self.area.insert_str(text);
        self.menu = None;
    }

    /// Rows the text takes.
    pub(crate) fn rows(&self, available: u16) -> u16 {
        if let Some(search) = &self.search {
            // In a short pane, leave room for the highlighted history row as well as the query.
            return (1 + search.preview_rows()).min(available.saturating_sub(1).max(1));
        }
        u16::try_from(self.area.lines().len().clamp(1, MAX_ROWS)).unwrap_or(1)
    }

    /// Rows the completion or history search menu takes.
    pub(crate) fn menu_rows(&self) -> u16 {
        if let Some(search) = &self.search {
            return search.rows();
        }
        self.menu.as_ref().map_or(0, |menu| {
            u16::try_from(menu.items.len().min(MAX_MENU)).unwrap_or(0)
        })
    }

    fn set_text(&mut self, text: &str) {
        self.area = blank(self.kind, text.split('\n').map(str::to_owned).collect());
    }

    /// Where the cursor is, as a byte offset in [`text`](Self::text).
    fn cursor_byte(&self) -> usize {
        let cursor = self.area.cursor();
        let (row, column) = (cursor.0, cursor.1);
        let lines = self.area.lines();
        let before: usize = lines[..row].iter().map(|line| line.len() + 1).sum();
        let in_line = lines[row]
            .char_indices()
            .nth(column)
            .map_or(lines[row].len(), |(at, _)| at);
        before + in_line
    }

    /// Feeds one key. `history` is the lines already entered, oldest first.
    pub(crate) fn key(
        &mut self,
        key: KeyEvent,
        history: &[HistoryEntry],
        completer: &LanguageCompleter,
    ) -> Step {
        if key.kind == KeyEventKind::Release {
            return Step::Stay;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.search.is_some() {
            return self.search_key(key, history);
        }
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let line = self.kind == Kind::Line;
        let prompt = line || self.kind == Kind::Literal;
        let row = self.area.cursor().0;
        match key.code {
            KeyCode::Char('r') if control && line => {
                self.search = Some(Search::new(history));
                return Step::Stay;
            }
            KeyCode::Char('c') if control => {
                if prompt {
                    self.set_text("");
                    self.menu = None;
                    self.recall = None;
                    return Step::Stay;
                }
                return Step::Cancel;
            }
            KeyCode::Char('d') if control && (!prompt || self.text().is_empty()) => {
                return if prompt { Step::Eof } else { Step::Cancel };
            }
            KeyCode::Enter if alt && line => {
                self.area.insert_newline();
                self.menu = None;
                return Step::Stay;
            }
            KeyCode::Enter => return self.enter(),
            KeyCode::Esc => {
                self.menu = None;
                return Step::Stay;
            }
            KeyCode::Tab if !control => {
                if line {
                    self.complete(completer);
                }
                return Step::Stay;
            }
            KeyCode::Up if line && row == 0 => {
                self.recall_previous(history);
                return Step::Stay;
            }
            KeyCode::Char('p') if control && line && row == 0 => {
                self.recall_previous(history);
                return Step::Stay;
            }
            KeyCode::Down if line && row + 1 == self.area.lines().len() => {
                self.recall_next(history);
                return Step::Stay;
            }
            KeyCode::Char('n') if control && line && row + 1 == self.area.lines().len() => {
                self.recall_next(history);
                return Step::Stay;
            }
            _ => {}
        }
        if self.area.input(key) {
            self.menu = None;
        }
        Step::Stay
    }

    fn search_key(&mut self, key: KeyEvent, history: &[HistoryEntry]) -> Step {
        let search = self.search.as_mut().expect("history picker is open");
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = key.modifiers.is_empty();
        let filtered = !search.query.lines()[0].is_empty();
        match key.code {
            KeyCode::Esc => self.search = None,
            KeyCode::Char('c') if control => self.search = None,
            KeyCode::Up => search.highlight = search.highlight.saturating_sub(1),
            KeyCode::Down => search.older(),
            KeyCode::Char('r') if control => search.older(),
            KeyCode::Right if plain && filtered && let Some(at) = search.highlighted() => {
                search.jump(history, at);
            }
            KeyCode::Left if plain && !filtered => search.return_to_match(history),
            KeyCode::Char(' ') if plain && !filtered => {
                if let Some(at) = search.highlighted() {
                    search.toggle(at);
                }
            }
            KeyCode::Enter if !search.added.is_empty() => {
                let commands = search
                    .added
                    .iter()
                    .map(|&at| history[at].command.clone())
                    .collect();
                self.search = None;
                self.menu = None;
                return Step::Replay(commands);
            }
            KeyCode::Enter => {
                if let Some(at) = search.highlighted() {
                    let draft = self
                        .recall
                        .take()
                        .map_or_else(|| self.text(), |recall| recall.draft);
                    self.recall = Some(Recall { at, draft });
                    self.set_text(&history[at].command);
                    self.search = None;
                    self.menu = None;
                }
            }
            KeyCode::Char('m') if control => {}
            KeyCode::Char('\r' | '\n') => {}
            _ => {
                if search.query.input(key) {
                    search.refresh(history);
                }
            }
        }
        Step::Stay
    }

    fn enter(&mut self) -> Step {
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.selected.is_some())
        {
            self.menu = None;
            return Step::Stay;
        }
        let text = self.text();
        if self.kind == Kind::Line && syntax::unfinished(&text) {
            self.area.insert_newline();
            self.menu = None;
            return Step::Stay;
        }
        Step::Submit(text)
    }

    fn recall_previous(&mut self, history: &[HistoryEntry]) {
        let at = match &self.recall {
            None if history.is_empty() => return,
            None => {
                self.recall = Some(Recall {
                    at: history.len(),
                    draft: self.text(),
                });
                history.len() - 1
            }
            Some(recall) if recall.at == 0 => return,
            Some(recall) => recall.at - 1,
        };
        if let Some(recall) = &mut self.recall {
            recall.at = at;
        }
        self.set_text(&history[at].command);
        self.menu = None;
    }

    fn recall_next(&mut self, history: &[HistoryEntry]) {
        let Some(recall) = &mut self.recall else {
            return;
        };
        let at = recall.at + 1;
        if at < history.len() {
            recall.at = at;
            self.set_text(&history[at].command);
        } else {
            let draft = std::mem::take(&mut recall.draft);
            self.recall = None;
            self.set_text(&draft);
        }
        self.menu = None;
    }

    /// Replaces the word before the cursor, which starts at byte `start`.
    fn replace_word(&mut self, start: usize, value: &str) {
        let text = self.text();
        let words = text[start..self.cursor_byte()].chars().count();
        for _ in 0..words {
            self.area.delete_char();
        }
        self.area.insert_str(value);
    }

    /// Tab: the only completion, else the prefix they share and a menu to cycle through.
    fn complete(&mut self, completer: &LanguageCompleter) {
        if let Some(menu) = &mut self.menu {
            let next = menu.selected.map_or(0, |at| (at + 1) % menu.items.len());
            menu.selected = Some(next);
            let (start, value) = (menu.start, menu.items[next].0.clone());
            self.replace_word(start, &value);
            return;
        }
        let (start, items) = completer.words(&self.text(), self.cursor_byte());
        match items.as_slice() {
            [] => {}
            [(only, whitespace)] => {
                self.replace_word(start, only);
                if *whitespace {
                    self.area.insert_char(' ');
                }
            }
            [(first, _), ..] => {
                let shared = items.iter().fold(first.clone(), |shared, (item, _)| {
                    let common = shared
                        .chars()
                        .zip(item.chars())
                        .take_while(|(a, b)| a == b)
                        .count();
                    shared.chars().take(common).collect()
                });
                self.replace_word(start, &shared);
                self.menu = Some(Menu {
                    items,
                    selected: None,
                    start,
                });
            }
        }
    }

    fn menu_lines(&self) -> Vec<Line<'static>> {
        let Some(menu) = &self.menu else {
            return Vec::new();
        };
        let top = menu
            .selected
            .map_or(0, |at| (at + 1).saturating_sub(MAX_MENU));
        menu.items
            .iter()
            .enumerate()
            .skip(top)
            .take(MAX_MENU)
            .map(|(index, (item, _))| {
                let mut style = Style::new();
                if menu.selected == Some(index) {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                Line::from(Span::styled(item.clone(), style))
            })
            .collect()
    }

    /// Draws the entry and menu in their contiguous area and returns the cursor position.
    pub(crate) fn render(
        &self,
        frame: &mut Frame,
        editor: Rect,
        menu: Rect,
        history: &History,
    ) -> Position {
        if editor.width == 0 || editor.height == 0 {
            return Position::new(editor.x, editor.y);
        }
        let mut editor = editor;
        let mut menu = menu;
        let (prompt, area, lines) = match &self.search {
            Some(search) => {
                let rows = editor.height - 1;
                editor.height = 1;
                menu.y = editor.y + 1;
                let columns = search.columns(editor.width.min(menu.width), history.showcase());
                if rows > 0 {
                    frame.render_widget(
                        Paragraph::new(search.preview(history.entries(), rows, columns)),
                        Rect::new(editor.x, menu.y + menu.height, editor.width, rows),
                    );
                }
                if search.query.lines()[0].is_empty()
                    && let Some(origin) = &search.origin
                    && editor.width >= 6
                {
                    let crumb = fit_history_text(
                        &format!("‹ {}", origin.query.lines()[0]),
                        usize::from(editor.width / 3),
                    );
                    let width = crumb.width() as u16 + 1;
                    frame.render_widget(
                        Paragraph::new(Span::styled(crumb, history_action())),
                        Rect::new(editor.x, editor.y, width, 1),
                    );
                    editor.x += width;
                    editor.width -= width;
                }
                (
                    "History regex: ",
                    &search.query,
                    search.lines(history.entries(), menu.height, columns),
                )
            }
            None => (self.prompt.as_str(), &self.area, self.menu_lines()),
        };
        let min_input = (editor.width / 2)
            .max(12)
            .min(editor.width.saturating_sub(2));
        let max_prompt = usize::from(editor.width.saturating_sub(min_input));
        let short_regex_prompt = "Regex: ";
        let prompt = if self.search.is_some()
            && prompt.width() > max_prompt
            && short_regex_prompt.width() <= max_prompt
        {
            short_regex_prompt
        } else {
            prompt
        };
        let fitted;
        let prompt = if prompt.width() > max_prompt {
            fitted = fit_prompt(prompt, max_prompt);
            fitted.as_str()
        } else {
            prompt
        };
        let width = u16::try_from(prompt.width())
            .unwrap_or(u16::MAX)
            .min(editor.width);
        let [label, text] =
            Layout::horizontal([Constraint::Length(width), Constraint::Min(0)]).areas(editor);
        let slash_token = if self.search.is_none()
            && matches!(self.kind, Kind::Line | Kind::Literal)
        {
            area.lines()
                .first()
                .and_then(|first| slash_command_token(first).map(|(s, e)| (first[..s].width(), first[..e].width())))
        } else {
            None
        };
        let prompt_style = if slash_token.is_some() {
            Style::new().fg(SLASH_COMMAND).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::BOLD)
        };
        frame.render_widget(Paragraph::new(prompt).style(prompt_style), label);
        let cursor = render_area(frame, area, text);
        if let Some((col_start, col_end)) = slash_token {
            let (scroll_row, scroll_col) = area.scroll_offset();
            if scroll_row == 0 && text.height > 0 {
                let scroll_col = usize::from(scroll_col);
                let width = usize::from(text.width);
                let buffer = frame.buffer_mut();
                for col in col_start..col_end {
                    if let Some(rel) = col.checked_sub(scroll_col)
                        && rel < width
                    {
                        buffer[(text.x + rel as u16, text.y)].set_fg(SLASH_COMMAND);
                    }
                }
            }
        }
        frame.render_widget(Paragraph::new(lines), menu);
        cursor
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::bindings;
    use crate::engine::Bindings;
    use crate::module::Registry;

    fn completer() -> LanguageCompleter {
        let registry = Arc::new(Registry::new(vec![
            bindings::fava(),
            bindings::fava_event_builder(),
        ]));
        LanguageCompleter::new(registry, Bindings::default())
    }

    fn entry(kind: Kind) -> (Entry, oneshot::Receiver<Option<String>>) {
        let (reply, answer) = oneshot::channel();
        (Entry::new(kind, "> ".into(), reply), answer)
    }

    fn press(
        entry: &mut Entry,
        history: &[HistoryEntry],
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Step {
        entry.key(KeyEvent::new(code, modifiers), history, &completer())
    }

    fn history(commands: &[&str]) -> Vec<HistoryEntry> {
        commands
            .iter()
            .map(|&command| HistoryEntry {
                command: command.to_owned(),
                session: None,
            })
            .collect()
    }

    fn type_text(entry: &mut Entry, text: &str) {
        for character in text.chars() {
            press(entry, &[], KeyCode::Char(character), KeyModifiers::NONE);
        }
    }

    fn enter(entry: &mut Entry) -> Step {
        press(entry, &[], KeyCode::Enter, KeyModifiers::NONE)
    }

    #[test]
    fn literal_mode_submits_unfinished_syntax_and_ignores_repl_history() {
        let (mut entry, _) = entry(Kind::Literal);
        let message = "  print!(\"# $alice";
        type_text(&mut entry, message);
        let history = history(&["$fava = null"]);
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        press(&mut entry, &history, KeyCode::Tab, KeyModifiers::NONE);
        press(
            &mut entry,
            &history,
            KeyCode::Char('r'),
            KeyModifiers::CONTROL,
        );
        assert!(entry.search.is_none());
        assert!(matches!(enter(&mut entry), Step::Submit(text) if text == message));

        assert!(matches!(
            press(&mut entry, &[], KeyCode::Char('c'), KeyModifiers::CONTROL),
            Step::Stay
        ));
        assert_eq!(entry.text(), "");
        assert!(matches!(
            press(&mut entry, &[], KeyCode::Char('d'), KeyModifiers::CONTROL),
            Step::Eof
        ));
    }

    #[test]
    fn enter_submits_a_finished_line_and_continues_an_unfinished_one() {
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "$a = f({");
        assert!(matches!(enter(&mut entry), Step::Stay));
        type_text(&mut entry, "\"k\": 1})");
        let Step::Submit(text) = enter(&mut entry) else {
            panic!("the statement is finished");
        };
        assert_eq!(text, "$a = f({\n\"k\": 1})");
    }

    #[test]
    fn alt_enter_always_breaks_the_line() {
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "$a");
        press(&mut entry, &[], KeyCode::Enter, KeyModifiers::ALT);
        type_text(&mut entry, "b");
        assert_eq!(entry.text(), "$a\nb");
    }

    #[test]
    fn an_answer_is_one_verbatim_line() {
        let (mut entry, _) = entry(Kind::Answer);
        type_text(&mut entry, "{ \"open\": ");
        let Step::Submit(text) = enter(&mut entry) else {
            panic!("an answer never continues");
        };
        assert_eq!(text, "{ \"open\": ");
        entry.paste("a\r\nb", &[]);
        assert_eq!(entry.text(), "{ \"open\": ab");
    }

    #[test]
    fn a_password_is_masked_in_the_echo_and_taken_verbatim() {
        let (mut entry, _) = entry(Kind::Password);
        type_text(&mut entry, "  $x \"q\" ");
        let Step::Submit(text) = enter(&mut entry) else {
            panic!("a password submits");
        };
        assert_eq!(text, "  $x \"q\" ");
        let echo: Vec<String> = entry.echo(&text).iter().map(Line::to_string).collect();
        assert_eq!(echo, [format!("> {}", "*".repeat(9))]);
    }

    #[test]
    fn control_c_clears_a_line_and_cancels_a_question() {
        let (mut line, _) = entry(Kind::Line);
        type_text(&mut line, "abc");
        assert!(matches!(
            press(&mut line, &[], KeyCode::Char('c'), KeyModifiers::CONTROL),
            Step::Stay
        ));
        assert_eq!(line.text(), "");
        for kind in [Kind::Answer, Kind::Password] {
            let (mut entry, _) = entry(kind);
            assert!(matches!(
                press(&mut entry, &[], KeyCode::Char('c'), KeyModifiers::CONTROL),
                Step::Cancel
            ));
            assert!(matches!(
                press(&mut entry, &[], KeyCode::Char('d'), KeyModifiers::CONTROL),
                Step::Cancel
            ));
        }
    }

    #[test]
    fn control_d_ends_the_input_only_on_an_empty_line() {
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "ab");
        press(&mut entry, &[], KeyCode::Left, KeyModifiers::NONE);
        assert!(matches!(
            press(&mut entry, &[], KeyCode::Char('d'), KeyModifiers::CONTROL),
            Step::Stay
        ));
        assert_eq!(entry.text(), "a");
        entry.set_text("");
        assert!(matches!(
            press(&mut entry, &[], KeyCode::Char('d'), KeyModifiers::CONTROL),
            Step::Eof
        ));
    }

    #[test]
    fn up_and_down_walk_the_history_and_return_to_the_draft() {
        let history = history(&["$one", "$two"]);
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "$dra");
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$two");
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$one");
        press(&mut entry, &history, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$two");
        press(&mut entry, &history, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$dra");
    }

    #[test]
    fn search_filters_history_and_recalls_the_selected_multiline_command_for_editing() {
        let history = history(&["$a = f({\n\"k\": 1})", "$other", "$a = f({\"k\": 2})"]);
        let (mut entry, mut answer) = entry(Kind::Line);
        type_text(&mut entry, "$draft");
        press(
            &mut entry,
            &history,
            KeyCode::Char('r'),
            KeyModifiers::CONTROL,
        );
        entry.paste(r"^\$a = ", &history);
        let search = entry.search.as_ref().unwrap();
        assert_eq!(search.matches, [2, 0]);
        assert_eq!(
            search
                .lines(&history, 2, search.columns(80, None))
                .iter()
                .map(|line| line.to_string().trim_end().to_owned())
                .collect::<Vec<_>>(),
            [
                ">   $a = f({\"k\": 2})    ›",
                "    $a = f({ ⏎ \"k\": 1})",
            ],
        );
        press(&mut entry, &history, KeyCode::Down, KeyModifiers::NONE);
        let search = entry.search.as_ref().unwrap();
        assert_eq!(
            search.lines(&history, 1, search.columns(80, None))[0].to_string(),
            ">   $a = f({ ⏎ \"k\": 1}) ›",
        );
        assert!(matches!(
            press(&mut entry, &history, KeyCode::Enter, KeyModifiers::NONE),
            Step::Stay
        ));
        assert!(matches!(
            answer.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert_eq!(entry.text(), history[0].command);
        press(&mut entry, &history, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(entry.text(), history[1].command);
    }

    #[test]
    fn search_recovers_from_an_invalid_regex_and_cancel_keeps_the_draft_and_cursor() {
        let history = history(&["$one"]);
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "abc");
        press(&mut entry, &history, KeyCode::Left, KeyModifiers::NONE);
        press(
            &mut entry,
            &history,
            KeyCode::Char('r'),
            KeyModifiers::CONTROL,
        );
        entry.paste("[", &history);
        let search = entry.search.as_ref().unwrap();
        assert!(search.error.as_deref().unwrap().contains("Invalid regex"));
        press(&mut entry, &history, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(entry.search.as_ref().unwrap().matches, [0]);
        entry.paste("^no-match", &history);
        let search = entry.search.as_ref().unwrap();
        assert_eq!(
            search.lines(&history, 1, search.columns(80, None))[0].to_string(),
            "No matches",
        );
        press(
            &mut entry,
            &history,
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
        );
        assert!(entry.search.is_none());
        assert_eq!(entry.text(), "abc");
        type_text(&mut entry, "x");
        assert_eq!(entry.text(), "abxc");
    }

    #[test]
    fn up_inside_a_multi_line_edit_moves_the_cursor() {
        let history = history(&["$one"]);
        let (mut entry, _) = entry(Kind::Line);
        entry.paste("$a\n$b", &[]);
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$a\n$b");
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$one");
    }

    #[test]
    fn tab_completes_the_only_choice_and_then_cycles_the_shared_prefix() {
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "$x = fava_e");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava_event_builder::");
        entry.set_text("$x = fava::");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava::");
        assert_eq!(entry.menu_rows(), 8);
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava::Fava::");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava::FavaBuilder::");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava::PreparedRouter::");
        // Enter accepts the choice; the next Enter submits.
        assert!(matches!(enter(&mut entry), Step::Stay));
        assert_eq!(entry.menu_rows(), 0);
        assert!(matches!(enter(&mut entry), Step::Submit(_)));
    }

    #[test]
    fn typing_closes_the_menu() {
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "$x = fava::");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.menu_rows(), 8);
        type_text(&mut entry, "S");
        assert_eq!(entry.menu_rows(), 0);
    }

    #[test]
    fn narrow_pane_truncates_long_prompt_and_keeps_typing_room() {
        let fitted = fit_prompt("Very long question prompt> ", 14);
        assert!(fitted.width() <= 14, "{fitted}");
        assert!(fitted.ends_with("…> "), "{fitted}");
        assert_eq!(fit_prompt("fava> ", 14), "fava> ");
        assert_eq!(fit_prompt("long> ", 2), "> ");
    }

    #[test]
    fn slash_command_highlighting_colors_prompt_and_command_token_only() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        // Token detection: leading /command highlighted, // comment ignored.
        assert_eq!(slash_command_token("/connect ws://r"), Some((0, 8)));
        assert_eq!(slash_command_token("  /join room"), Some((2, 7)));
        assert_eq!(slash_command_token("/"), Some((0, 1)));
        assert_eq!(slash_command_token("// comment"), None);
        assert_eq!(slash_command_token("$x = 1"), None);

        // Live Entry rendering highlights `> ` and `/connect`, leaving arguments in default color.
        let (mut entry, _) = entry(Kind::Line);
        type_text(&mut entry, "/connect ws://r");
        let mut terminal = Terminal::new(TestBackend::new(30, 2)).unwrap();
        terminal
            .draw(|frame| {
                entry.render(
                    frame,
                    Rect::new(0, 0, 30, 1),
                    Rect::new(0, 1, 30, 0),
                    &History::default(),
                );
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        assert_eq!(buf[(0, 0)].symbol(), ">");
        assert_eq!(buf[(0, 0)].fg, SLASH_COMMAND);
        assert_eq!(buf[(2, 0)].symbol(), "/");
        assert_eq!(buf[(2, 0)].fg, SLASH_COMMAND);
        assert_eq!(buf[(9, 0)].symbol(), "t");
        assert_eq!(buf[(9, 0)].fg, SLASH_COMMAND);
        // Space and arguments keep default fg.
        assert_eq!(buf[(10, 0)].symbol(), " ");
        assert_eq!(buf[(10, 0)].fg, Color::Reset);
        assert_eq!(buf[(11, 0)].symbol(), "w");
        assert_eq!(buf[(11, 0)].fg, Color::Reset);

        // Echo matches live input styling.
        let echoed = entry.echo("/connect ws://r");
        assert_eq!(echoed.len(), 1);
        assert_eq!(echoed[0].spans[0].content, "> ");
        assert_eq!(echoed[0].spans[0].style.fg, Some(SLASH_COMMAND));
        assert_eq!(echoed[0].spans[1].content, "/connect");
        assert_eq!(echoed[0].spans[1].style.fg, Some(SLASH_COMMAND));
        assert_eq!(echoed[0].spans[2].content, " ws://r");
        assert_eq!(echoed[0].spans[2].style.fg, None);

        // Non-slash line stays uncolored.
        let plain = entry.echo("$x = 42");
        assert_eq!(plain[0].spans[0].style.fg, None);
        assert_eq!(plain[0].spans[1].style.fg, None);
    }
}
