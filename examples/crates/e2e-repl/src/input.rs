//! Where lines and prompt answers come from.
//!
//! Every input reads on one dedicated thread, one request at a time: a line or
//! one prompt's answer. Reading never runs ahead of a request, so an answer
//! never lands in the next command line, and fava2's own tasks keep running
//! while a read blocks.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::terminal;
use reedline::{
    ColumnarMenu, Completer, DefaultPrompt, DefaultPromptSegment, Emacs, KeyCode, KeyModifiers,
    MenuBuilder, Reedline, ReedlineEvent, ReedlineMenu, Signal, ValidationResult, Validator,
    default_emacs_keybindings,
};
use tokio::sync::oneshot;
use tokio::time::Instant;

/// A blocking source of lines and answers.
pub(crate) trait Input: Send + 'static {
    /// Whether a person is typing: prompts are asked, not failed.
    fn interactive(&self) -> bool;
    /// Whether results and errors are coloured and laid out for a terminal.
    fn styled(&self) -> bool {
        false
    }
    /// The next command line, or `None` at the end of input. A terminal shows
    /// `label` as its prompt.
    fn line(&mut self, label: &str) -> Option<String>;
    /// One answer to a prompt for `name`.
    fn answer(&mut self, name: &str) -> Option<String>;
    /// One secret answer, typed without echo; `None` when cancelled or when this input cannot ask.
    fn password(&mut self) -> Option<String> {
        None
    }
}

/// Whether a statement's text ends inside a construct the next line finishes.
pub(crate) type Unfinished = fn(&str) -> bool;

/// A script piped to standard input: never interactive.
pub(crate) struct Script<R> {
    lines: R,
    unfinished: Unfinished,
}

impl<R> Script<R> {
    pub(crate) fn new(lines: R, unfinished: Unfinished) -> Self {
        Self { lines, unfinished }
    }
}

impl<R: BufRead + Send + 'static> Input for Script<R> {
    fn interactive(&self) -> bool {
        false
    }

    fn line(&mut self, _label: &str) -> Option<String> {
        let mut text = String::new();
        loop {
            let mut line = String::new();
            match self.lines.read_line(&mut line) {
                Ok(0) | Err(_) => return (!text.is_empty()).then_some(text),
                Ok(_) => {}
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(line.trim_end_matches(['\n', '\r']));
            // The statement continues while the parser reports unfinished input; input that
            // ends first is handed over as it is, and the engine reports it.
            if !(self.unfinished)(&text) {
                return Some(text);
            }
        }
    }

    fn answer(&mut self, _name: &str) -> Option<String> {
        None
    }
}

/// A person at a terminal: line editing and history for the session only.
pub(crate) struct Terminal {
    editor: Reedline,
}

/// Continues the line while the parser reports unfinished input.
struct Continuation(Unfinished);

impl Validator for Continuation {
    fn validate(&self, line: &str) -> ValidationResult {
        if (self.0)(line) {
            ValidationResult::Incomplete
        } else {
            ValidationResult::Complete
        }
    }
}

impl Terminal {
    pub(crate) fn new(completer: Box<dyn Completer + Send>, unfinished: Unfinished) -> Self {
        let menu = ColumnarMenu::default().with_name("completion_menu");
        let mut keybindings = default_emacs_keybindings();
        keybindings.add_binding(
            KeyModifiers::NONE,
            KeyCode::Tab,
            ReedlineEvent::UntilFound(vec![
                ReedlineEvent::Menu("completion_menu".to_owned()),
                ReedlineEvent::MenuNext,
            ]),
        );
        Self {
            editor: Reedline::create()
                .with_completer(completer)
                .with_validator(Box::new(Continuation(unfinished)))
                .with_menu(ReedlineMenu::EngineCompleter(Box::new(menu)))
                .with_edit_mode(Box::new(Emacs::new(keybindings))),
        }
    }

    fn read(&mut self, label: &str) -> Option<String> {
        let prompt = DefaultPrompt::new(
            DefaultPromptSegment::Basic(label.to_owned()),
            DefaultPromptSegment::Empty,
        );
        loop {
            match self.editor.read_line(&prompt) {
                Ok(Signal::Success(line)) => return Some(line),
                Ok(Signal::CtrlC) => {}
                Ok(Signal::CtrlD) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }
}

impl Input for Terminal {
    fn interactive(&self) -> bool {
        true
    }

    fn styled(&self) -> bool {
        true
    }

    fn line(&mut self, label: &str) -> Option<String> {
        self.read(label)
    }

    fn answer(&mut self, name: &str) -> Option<String> {
        self.read(name)
    }

    fn password(&mut self) -> Option<String> {
        let _raw = RawMode::enable().ok()?;
        let mut out = io::stdout();
        let _ = write!(out, "Password: ");
        let _ = out.flush();
        let mut password = String::new();
        let entered = loop {
            match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                    let control = key.modifiers.contains(KeyModifiers::CONTROL);
                    match key.code {
                        KeyCode::Enter => break Some(password),
                        KeyCode::Char('c' | 'd') if control => break None,
                        KeyCode::Backspace => {
                            if password.pop().is_some() {
                                let _ = write!(out, "\x08 \x08");
                                let _ = out.flush();
                            }
                        }
                        KeyCode::Char(character) if !control => {
                            password.push(character);
                            let _ = write!(out, "*");
                            let _ = out.flush();
                        }
                        _ => {}
                    }
                }
                Ok(_) => {}
                Err(_) => break None,
            }
        };
        let _ = write!(out, "\r\n");
        let _ = out.flush();
        entered
    }
}

/// The terminal in raw mode until dropped, on every exit.
struct RawMode;

impl RawMode {
    fn enable() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

/// One request to the input thread, with its own reply: a request abandoned by the engine
/// leaves the thread running.
enum Ask {
    Line {
        label: String,
        reply: oneshot::Sender<Option<String>>,
    },
    Answer {
        name: String,
        reply: oneshot::Sender<Option<String>>,
    },
    Password {
        reply: oneshot::Sender<Option<String>>,
    },
}

async fn request(
    asks: &mpsc::Sender<Ask>,
    ask: impl FnOnce(oneshot::Sender<Option<String>>) -> Ask,
) -> Option<String> {
    let (reply, answer) = oneshot::channel();
    asks.send(ask(reply)).ok()?;
    answer.await.ok().flatten()
}

/// Time spent waiting for passwords, which no command deadline counts.
#[derive(Default)]
struct Waited {
    completed: Duration,
    since: Option<Instant>,
}

struct Waiting<'a>(&'a Mutex<Waited>);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut waited = self.0.lock().unwrap();
        if let Some(since) = waited.since.take() {
            waited.completed += since.elapsed();
        }
    }
}

/// What a command may ask of the input: whether a person is there, and a password.
#[derive(Clone)]
pub(crate) struct Passwords {
    interactive: bool,
    asks: mpsc::Sender<Ask>,
    waited: Arc<Mutex<Waited>>,
}

impl Passwords {
    pub(crate) fn interactive(&self) -> bool {
        self.interactive
    }

    /// One password, or `None` when the person cancels or the input ends.
    pub(crate) async fn password(&self) -> Option<String> {
        self.waited.lock().unwrap().since = Some(Instant::now());
        let _waiting = Waiting(&self.waited);
        request(&self.asks, |reply| Ask::Password { reply }).await
    }

    /// Password waiting so far, finished and in progress.
    pub(crate) fn waited(&self) -> Duration {
        let waited = self.waited.lock().unwrap();
        waited.completed + waited.since.map_or(Duration::ZERO, |since| since.elapsed())
    }
}

/// The engine's end of an input thread.
pub(crate) struct Reader {
    interactive: bool,
    styled: bool,
    asks: mpsc::Sender<Ask>,
    passwords: Passwords,
}

impl Reader {
    pub(crate) fn spawn(mut input: impl Input) -> Self {
        let interactive = input.interactive();
        let styled = input.styled();
        let (asks, requests) = mpsc::channel::<Ask>();
        std::thread::spawn(move || {
            // What a person typed for a request the engine had stopped waiting for (the command
            // deadline ended it): it is the next line, so it is not swallowed.
            let mut stranded: Option<String> = None;
            // Ends when every sender is gone.
            while let Ok(ask) = requests.recv() {
                match ask {
                    Ask::Line { label, reply } => {
                        let line = stranded.take().or_else(|| input.line(&label));
                        if let Err(Some(line)) = reply.send(line) {
                            stranded = Some(line);
                        }
                    }
                    Ask::Answer { name, reply } => {
                        if let Err(Some(answer)) = reply.send(input.answer(&name)) {
                            stranded = Some(answer);
                        }
                    }
                    Ask::Password { reply } => {
                        let _ = reply.send(input.password());
                    }
                }
            }
        });
        Self {
            interactive,
            styled,
            passwords: Passwords {
                interactive,
                asks: asks.clone(),
                waited: Arc::default(),
            },
            asks,
        }
    }

    pub(crate) fn interactive(&self) -> bool {
        self.interactive
    }

    pub(crate) fn styled(&self) -> bool {
        self.styled
    }

    /// The handle commands ask passwords through.
    pub(crate) fn passwords(&self) -> Passwords {
        self.passwords.clone()
    }

    pub(crate) async fn line(&mut self, label: &str) -> Option<String> {
        request(&self.asks, |reply| Ask::Line {
            label: label.to_owned(),
            reply,
        })
        .await
    }

    pub(crate) async fn answer(&mut self, name: &str) -> Option<String> {
        request(&self.asks, |reply| Ask::Answer {
            name: name.to_owned(),
            reply,
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_joins_lines_while_the_statement_is_unfinished() {
        let mut script = Script::new(
            std::io::Cursor::new(
                "# c\n$a = f({\n  \"k\": [\n1]\n})\n\n$b = g(1) \\\n  .h()\n$c = \"open\nstill\"\n$d = f({\n",
            ),
            crate::syntax::unfinished,
        );
        let mut next = || script.line("");
        assert_eq!(next().as_deref(), Some("# c"));
        assert_eq!(next().as_deref(), Some("$a = f({\n  \"k\": [\n1]\n})"));
        assert_eq!(next().as_deref(), Some(""));
        assert_eq!(next().as_deref(), Some("$b = g(1) \\\n  .h()"));
        assert_eq!(next().as_deref(), Some("$c = \"open\nstill\""));
        // Input that ends inside a container is handed over as it is.
        assert_eq!(next().as_deref(), Some("$d = f({"));
        assert_eq!(next(), None);
    }

    /// An input whose answers come when the test sends them.
    struct Typed {
        answers: mpsc::Receiver<String>,
        lines: std::collections::VecDeque<String>,
    }

    impl Input for Typed {
        fn interactive(&self) -> bool {
            true
        }

        fn line(&mut self, _label: &str) -> Option<String> {
            self.lines.pop_front()
        }

        fn answer(&mut self, _name: &str) -> Option<String> {
            self.answers.recv().ok()
        }
    }

    #[tokio::test]
    async fn text_typed_for_an_abandoned_prompt_is_the_next_line() {
        let (typed, answers) = mpsc::channel();
        let mut reader = Reader::spawn(Typed {
            answers,
            lines: ["after".to_owned()].into(),
        });
        // The command deadline ends the wait for the answer; the input thread still blocks on it.
        let waited =
            tokio::time::timeout(Duration::from_millis(50), reader.answer("kind: Kind")).await;
        assert!(waited.is_err());
        typed.send("typed late".to_owned()).unwrap();
        assert_eq!(reader.line("> ").await.as_deref(), Some("typed late"));
        assert_eq!(reader.line("> ").await.as_deref(), Some("after"));
    }
}
