//! One thing the person is typing: a command line, an answer to a prompt, or a password.
//!
//! An entry owns its text, its menu of completions and its place in the history; the screen
//! feeds it keys and draws it.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui_textarea::{CursorMove, TextArea};
use tokio::sync::oneshot;
use unicode_width::UnicodeWidthStr;

use crate::complete::LanguageCompleter;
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

pub(crate) struct Entry {
    kind: Kind,
    prompt: String,
    area: TextArea<'static>,
    reply: oneshot::Sender<Option<String>>,
    menu: Option<Menu>,
    recall: Option<Recall>,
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
    frame.render_widget(area, bounds);
    let cursor = area.screen_cursor();
    let (scroll_row, scroll_column) = area.scroll_offset();
    Position::new(
        bounds.x + (cursor.col as u16).saturating_sub(scroll_column),
        bounds.y + (cursor.row as u16).saturating_sub(scroll_row),
    )
}

impl Entry {
    pub(crate) fn new(kind: Kind, prompt: String, reply: oneshot::Sender<Option<String>>) -> Self {
        Self {
            kind,
            prompt,
            area: blank(kind, vec![String::new()]),
            reply,
            menu: None,
            recall: None,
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
        self.reply.is_closed()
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
        let indent = " ".repeat(self.prompt.width());
        text.split('\n')
            .enumerate()
            .map(|(index, line)| {
                let lead = if index == 0 {
                    self.prompt.clone()
                } else {
                    indent.clone()
                };
                Line::from(vec![
                    Span::styled(lead, Style::new().add_modifier(Modifier::BOLD)),
                    Span::raw(line.to_owned()),
                ])
            })
            .collect()
    }

    /// Answers the question and drops the entry. An answer the engine no longer waits for comes
    /// back.
    pub(crate) fn finish(self, answer: Option<String>) -> Option<String> {
        self.reply.send(answer).err().flatten()
    }

    pub(crate) fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = match self.kind {
            Kind::Line | Kind::Literal => text,
            Kind::Answer | Kind::Password => text.replace('\n', ""),
        };
        self.area.insert_str(text);
        self.menu = None;
    }

    /// Rows the text takes.
    pub(crate) fn rows(&self) -> u16 {
        u16::try_from(self.area.lines().len().clamp(1, MAX_ROWS)).unwrap_or(1)
    }

    /// Rows the completion menu takes.
    pub(crate) fn menu_rows(&self) -> u16 {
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
        history: &[String],
        completer: &LanguageCompleter,
    ) -> Step {
        if key.kind == KeyEventKind::Release {
            return Step::Stay;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let line = self.kind == Kind::Line;
        let prompt = line || self.kind == Kind::Literal;
        let row = self.area.cursor().0;
        match key.code {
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

    fn recall_previous(&mut self, history: &[String]) {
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
        self.set_text(&history[at]);
        self.menu = None;
    }

    fn recall_next(&mut self, history: &[String]) {
        let Some(recall) = &mut self.recall else {
            return;
        };
        let at = recall.at + 1;
        if at < history.len() {
            recall.at = at;
            self.set_text(&history[at]);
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

    /// Draws the prompt and text into `editor` and the menu into `menu`; returns where the
    /// terminal's cursor goes.
    pub(crate) fn render(&self, frame: &mut Frame, editor: Rect, menu: Rect) -> Position {
        let prompt = u16::try_from(self.prompt.width()).unwrap_or(u16::MAX);
        let [label, text] =
            Layout::horizontal([Constraint::Length(prompt), Constraint::Min(0)]).areas(editor);
        frame.render_widget(
            Paragraph::new(self.prompt.as_str()).style(Style::new().add_modifier(Modifier::BOLD)),
            label,
        );
        let cursor = render_area(frame, &self.area, text);
        frame.render_widget(Paragraph::new(self.menu_lines()), menu);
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
        history: &[String],
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Step {
        entry.key(KeyEvent::new(code, modifiers), history, &completer())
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
        let history = vec!["$fava = null".to_owned()];
        press(&mut entry, &history, KeyCode::Up, KeyModifiers::NONE);
        press(&mut entry, &history, KeyCode::Tab, KeyModifiers::NONE);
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
        entry.paste("a\r\nb");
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
        let history = vec!["$one".to_owned(), "$two".to_owned()];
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
    fn up_inside_a_multi_line_edit_moves_the_cursor() {
        let history = vec!["$one".to_owned()];
        let (mut entry, _) = entry(Kind::Line);
        entry.paste("$a\n$b");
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
        assert_eq!(entry.text(), "$x = fava::PreparedRouter::");
        press(&mut entry, &[], KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(entry.text(), "$x = fava::SubscribeBuilder::");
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
}
