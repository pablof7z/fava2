//! Where lines and prompt answers come from and where results go.
//!
//! The engine talks to one [`Console`]: a handle on one request channel. The other end is a
//! server, the terminal [`screen`](crate::screen) for a person or [`serve_input`] for an
//! [`Input`] such as a script on standard input. Requests are served in order, one at a time, so
//! an answer never lands in the next command line, and fava2's own tasks keep running while a
//! request waits.

use std::collections::BTreeMap;
use std::future::Future;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ratatui::text::Text;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::widget::{Presentation, Shown};

/// What the engine has to show.
pub(crate) enum Printed {
    /// A script statement explicitly selected for echo.
    Input(String),
    /// Explicit script narration, styled at a terminal and plain in script output.
    Text(Text<'static>),
    /// A detached styled card snapshot; it creates no retained widget.
    Card(crate::render::Card),
    /// Help text, styled at a terminal and plain in script output.
    Help(Text<'static>),
    /// A result, printed as one JSON value, then `note` if any.
    Json {
        shown: serde_json::Value,
        note: Option<String>,
    },
    /// A failure; `line` is the line of the script the failed statement starts on.
    Error { line: usize, message: String },
    /// A failure of a statement of the init file, told as `<file> line N: message`.
    InitError(String),
}

/// Which stream a plain print goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stream {
    Out,
    Err,
}

impl Printed {
    /// The text a server without a screen prints, and where.
    pub(crate) fn plain(&self, interactive: bool) -> (Stream, String) {
        match self {
            Self::Input(source) => (
                Stream::Out,
                source
                    .lines()
                    .map(|line| format!("> {line}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Self::Text(text) => (Stream::Out, text.to_string()),
            Self::Card(card) => (Stream::Out, card.plain()),
            Self::Help(help) => (Stream::Out, help.to_string().trim_end().to_owned()),
            Self::Json { shown, note } => {
                let mut text = shown.to_string();
                if let Some(note) = note {
                    text.push('\n');
                    text.push_str(note);
                }
                (Stream::Out, text)
            }
            Self::Error { message, .. } if interactive => {
                (Stream::Err, format!("error: {message}"))
            }
            Self::Error { line, message } => (Stream::Err, format!("line {line}: {message}")),
            Self::InitError(text) if interactive => (Stream::Err, format!("error: {text}")),
            Self::InitError(text) => (Stream::Err, text.clone()),
        }
    }
}

/// Whether `text` is a statement a script echoes: not blank and not a comment.
pub(crate) fn is_statement(text: &str) -> bool {
    let trimmed = text.trim_start();
    !trimmed.is_empty() && !trimmed.starts_with('#') && !trimmed.starts_with("//")
}

pub(crate) struct FormField {
    pub key: String,
    pub label: String,
    pub value: String,
}

pub(crate) type FormPatch = BTreeMap<String, String>;

/// One request to a console's server. Each question carries its own reply, so a question the
/// engine abandons leaves the server running.
pub(crate) enum Ask {
    /// The next command line; a terminal shows `label` as its prompt.
    Line {
        label: String,
        reply: oneshot::Sender<Option<String>>,
    },
    /// A literal input line with the client's full prompt.
    ModeLine {
        prompt: String,
        reply: oneshot::Sender<Option<String>>,
    },
    /// The view attached for the lifetime of the current prompt mode.
    ShowMode(Shown),
    /// Detaches the current mode's view before the ordinary prompt resumes.
    ClearMode { reply: oneshot::Sender<()> },
    /// Slash commands available at the ordinary prompt, with their leading slash.
    Commands(Vec<String>),
    /// One answer to a prompt for `name`.
    Answer {
        name: String,
        reply: oneshot::Sender<Option<String>>,
    },
    /// Edits several fields together. The answer contains only fields that changed.
    Form {
        fields: Vec<FormField>,
        reply: oneshot::Sender<Option<FormPatch>>,
    },
    /// One secret answer, typed without echo.
    Password {
        reply: oneshot::Sender<Option<String>>,
    },
    /// Output.
    Print(Printed),
    /// A snapshot of the displayed input and output of the current run.
    Transcript { reply: oneshot::Sender<String> },
    /// A live value to draw with its widget, at a terminal (A85).
    Show(Shown),
    /// The variable that held widget `id`'s value holds another: its chip goes, with no summary.
    Forget { id: u64 },
    /// `/hide`, `/collapse` or `/expand` for widget `id`. The reply is why it cannot, if it cannot.
    Present {
        id: u64,
        presentation: Presentation,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// Adds a side-by-side interactive pane; returns `None` if a terminal screen took it, or
    /// returns `asks` back when no terminal screen is attached.
    AddPane {
        id: usize,
        title: String,
        color: Option<ratatui::style::Color>,
        showcase: Option<PathBuf>,
        asks: mpsc::UnboundedReceiver<Ask>,
        completer: crate::complete::LanguageCompleter,
        reply: oneshot::Sender<Option<mpsc::UnboundedReceiver<Ask>>>,
    },
    /// Removes a previously added pane from the screen.
    RemovePane {
        id: usize,
        reply: oneshot::Sender<()>,
    },
    /// Moves focus to a pane (`0` is the coordinator) and holds the focus transition beat on a
    /// terminal screen.
    FocusPane {
        id: usize,
        reply: oneshot::Sender<()>,
    },
    /// Focuses this pane, animates typing `text` into its live prompt box, and optionally echoes
    /// the completed line before replying. Returns `true` when animated on a terminal screen.
    AnimateType {
        kind: crate::entry::Kind,
        prompt: String,
        text: String,
        echo: bool,
        reply: oneshot::Sender<bool>,
    },
    /// Renders any preceding output/widget updates for this pane and holds the post-command settle
    /// beat on a terminal screen before replying.
    Settle { reply: oneshot::Sender<()> },
    /// Everything before this is served; the server ends.
    Finish { reply: oneshot::Sender<()> },
}

/// Time spent waiting for human answers, which no command deadline counts.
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

/// The engine's handle on its server.
#[derive(Clone)]
pub(crate) struct Console {
    interactive: bool,
    output: bool,
    asks: mpsc::UnboundedSender<Ask>,
    waited: Arc<Mutex<Waited>>,
    stopped: watch::Sender<Option<u8>>,
}

impl Console {
    /// A console and the receiver its server serves. `interactive` says a person types: prompts
    /// are asked, not failed.
    pub(crate) fn new(interactive: bool) -> (Self, mpsc::UnboundedReceiver<Ask>) {
        let (asks, requests) = mpsc::unbounded_channel();
        let console = Self {
            interactive,
            output: true,
            asks,
            waited: Arc::default(),
            stopped: watch::channel(None).0,
        };
        (console, requests)
    }

    pub(crate) fn interactive(&self) -> bool {
        self.interactive
    }

    /// A handle for this statement's output; other statements keep their own setting.
    pub(crate) fn with_output(&self, output: bool) -> Self {
        Self {
            output,
            ..self.clone()
        }
    }

    pub(crate) fn output(&self) -> bool {
        self.output
    }

    /// Requests orderly session cancellation while a statement is running.
    pub(crate) fn interrupt(&self) {
        self.stop(130);
    }

    pub(crate) fn stop(&self, status: u8) {
        self.stopped.send_if_modified(|stopped| {
            if stopped.is_some() {
                false
            } else {
                *stopped = Some(status);
                true
            }
        });
    }

    pub(crate) fn exit_status(&self) -> Option<u8> {
        *self.stopped.borrow()
    }

    pub(crate) async fn interrupted(&self) {
        let mut stopped = self.stopped.subscribe();
        let _ = stopped.wait_for(Option::is_some).await;
    }

    async fn request<T>(&self, ask: impl FnOnce(oneshot::Sender<Option<T>>) -> Ask) -> Option<T> {
        let (reply, answer) = oneshot::channel();
        self.asks.send(ask(reply)).ok()?;
        answer.await.ok().flatten()
    }

    /// Runs `work` without charging its elapsed time against the statement deadline.
    pub(crate) async fn pausing_deadline<T>(&self, work: impl Future<Output = T>) -> T {
        self.waited.lock().unwrap().since = Some(Instant::now());
        let _waiting = Waiting(&self.waited);
        work.await
    }

    async fn human_answer<T>(
        &self,
        ask: impl FnOnce(oneshot::Sender<Option<T>>) -> Ask,
    ) -> Option<T> {
        self.pausing_deadline(self.request(ask)).await
    }

    /// The next command line, or `None` at the end of input.
    pub(crate) async fn line(&self, label: &str) -> Option<String> {
        self.request(|reply| Ask::Line {
            label: label.to_owned(),
            reply,
        })
        .await
    }

    pub(crate) async fn mode_line(&self, prompt: &str) -> Option<String> {
        self.request(|reply| Ask::ModeLine {
            prompt: prompt.to_owned(),
            reply,
        })
        .await
    }

    pub(crate) fn show_mode(&self, view: Shown) {
        let _ = self.asks.send(Ask::ShowMode(view));
    }

    pub(crate) async fn clear_mode(&self) {
        let (reply, cleared) = oneshot::channel();
        if self.asks.send(Ask::ClearMode { reply }).is_ok() {
            let _ = cleared.await;
        }
    }

    pub(crate) fn commands(&self, commands: Vec<String>) {
        let _ = self.asks.send(Ask::Commands(commands));
    }

    /// One answer to a prompt for `name`, or `None` when the person gives none.
    pub(crate) async fn answer(&self, name: &str) -> Option<String> {
        self.human_answer(|reply| Ask::Answer {
            name: name.to_owned(),
            reply,
        })
        .await
    }

    /// A form's changed fields, or `None` when cancelled or when input ends.
    pub(crate) async fn form(&self, fields: Vec<FormField>) -> Option<FormPatch> {
        self.human_answer(|reply| Ask::Form { fields, reply }).await
    }

    /// One password, or `None` when the person cancels or the input ends.
    pub(crate) async fn password(&self) -> Option<String> {
        self.human_answer(|reply| Ask::Password { reply }).await
    }

    /// Human-answer waiting so far, finished and in progress.
    pub(crate) fn waited(&self) -> Duration {
        let waited = self.waited.lock().unwrap();
        waited.completed + waited.since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    pub(crate) fn print(&self, printed: Printed) {
        if self.output {
            let _ = self.asks.send(Ask::Print(printed));
        }
    }

    pub(crate) async fn transcript(&self) -> Option<String> {
        let (reply, transcript) = oneshot::channel();
        self.asks.send(Ask::Transcript { reply }).ok()?;
        transcript.await.ok()
    }

    pub(crate) fn show(&self, shown: Shown) {
        if self.output {
            let _ = self.asks.send(Ask::Show(shown));
        }
    }

    /// Takes widget `id` off the screen for good: its variable holds another value now.
    pub(crate) fn forget(&self, id: u64) {
        let _ = self.asks.send(Ask::Forget { id });
    }

    /// Hides widget `id`, collapses it or expands it; the server says why it cannot.
    pub(crate) async fn present(&self, id: u64, presentation: Presentation) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        let gone = || "the terminal is gone".to_owned();
        self.asks
            .send(Ask::Present {
                id,
                presentation,
                reply,
            })
            .map_err(|_| gone())?;
        answer.await.unwrap_or_else(|_| Err(gone()))
    }

    /// Registers a child pane with the terminal screen. Returns `None` if the screen took
    /// ownership of `asks`, or `Some(asks)` when running without a terminal screen.
    pub(crate) async fn add_pane(
        &self,
        id: usize,
        title: String,
        color: Option<ratatui::style::Color>,
        showcase: Option<PathBuf>,
        asks: mpsc::UnboundedReceiver<Ask>,
        completer: crate::complete::LanguageCompleter,
    ) -> Option<mpsc::UnboundedReceiver<Ask>> {
        let (reply, accepted) = oneshot::channel();
        if self
            .asks
            .send(Ask::AddPane {
                id,
                title,
                color,
                showcase,
                asks,
                completer,
                reply,
            })
            .is_err()
        {
            return None;
        }
        accepted.await.ok().flatten()
    }

    /// Removes a child pane from the terminal screen.
    pub(crate) async fn remove_pane(&self, id: usize) {
        let (reply, removed) = oneshot::channel();
        if self.asks.send(Ask::RemovePane { id, reply }).is_ok() {
            let _ = removed.await;
        }
    }

    /// Moves focus to pane `id` (`0` is the coordinator) and waits for the focus transition beat
    /// on a terminal screen. Returns immediately without a screen.
    pub(crate) async fn focus_pane(&self, id: usize) {
        let (reply, done) = oneshot::channel();
        if self.asks.send(Ask::FocusPane { id, reply }).is_ok() {
            let _ = done.await;
        }
    }

    /// Focuses this console's pane on the terminal screen and animates typing `text` into its live
    /// input box. Returns `false` immediately when no terminal screen is attached.
    pub(crate) async fn animate_type(
        &self,
        kind: crate::entry::Kind,
        prompt: String,
        text: String,
        echo: bool,
    ) -> bool {
        let (reply, done) = oneshot::channel();
        if self
            .asks
            .send(Ask::AnimateType {
                kind,
                prompt,
                text,
                echo,
                reply,
            })
            .is_err()
        {
            return false;
        }
        done.await.unwrap_or(false)
    }

    /// Waits for preceding output/widget updates on this pane to render and holds the post-command
    /// settle beat on a terminal screen. Returns immediately without a screen.
    pub(crate) async fn settle(&self) {
        let (reply, done) = oneshot::channel();
        if self.asks.send(Ask::Settle { reply }).is_ok() {
            let _ = done.await;
        }
    }

    /// Returns once the server has served everything sent before.
    pub(crate) async fn finish(&self) {
        let (reply, finished) = oneshot::channel();
        if self.asks.send(Ask::Finish { reply }).is_ok() {
            let _ = finished.await;
        }
    }
}

/// Whether a statement's text ends inside a construct the next line finishes.
pub(crate) type Unfinished = fn(&str) -> bool;

/// A blocking source of lines and answers: a script on standard input, or a test's.
pub(crate) trait Input: Send + 'static {
    /// Whether a person is typing: prompts are asked, not failed.
    fn interactive(&self) -> bool;
    /// The next command line, or `None` at the end of input.
    fn line(&mut self) -> Option<String>;
    /// One answer to a prompt for `name`.
    fn answer(&mut self, name: &str) -> Option<String>;
    /// One secret answer; `None` when cancelled or when this input cannot ask.
    fn password(&mut self) -> Option<String> {
        None
    }
}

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

    fn line(&mut self) -> Option<String> {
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

/// Serves `asks` from `input` until `Finish` or until every sender is gone, writing results to
/// `out` and failures to `err`. Blocks its thread.
pub(crate) fn serve_input<I: Input, O: Write, E: Write>(
    mut input: I,
    mut out: O,
    mut err: E,
    mut asks: mpsc::UnboundedReceiver<Ask>,
) -> (O, E) {
    let interactive = input.interactive();
    // What a person typed for a request the engine had stopped waiting for (the command
    // deadline ended it): it is the next line, so it is not swallowed.
    let mut stranded: Option<String> = None;
    let mut transcript = String::new();
    while let Some(ask) = asks.blocking_recv() {
        match ask {
            Ask::Line { reply, .. } | Ask::ModeLine { reply, .. } => {
                let line = stranded.take().or_else(|| input.line());
                if let Err(Some(line)) = reply.send(line) {
                    stranded = Some(line);
                }
            }
            Ask::Answer { name, reply } => {
                if let Err(Some(answer)) = reply.send(input.answer(&name)) {
                    stranded = Some(answer);
                }
            }
            Ask::Form { reply, .. } => {
                let _ = reply.send(None);
            }
            Ask::Password { reply } => {
                let _ = reply.send(input.password());
            }
            Ask::Print(printed) => {
                let (stream, text) = printed.plain(interactive);
                transcript.push_str(&text);
                transcript.push('\n');
                let _ = match stream {
                    Stream::Out => writeln!(out, "{text}"),
                    Stream::Err => writeln!(err, "{text}"),
                };
                let _ = out.flush();
                let _ = err.flush();
            }
            Ask::Transcript { reply } => {
                let _ = reply.send(transcript.clone());
            }
            // Without a screen nothing is drawn; the engine asks neither here (A85).
            Ask::Show(_) | Ask::ShowMode(_) | Ask::Forget { .. } | Ask::Commands(_) => {}
            Ask::ClearMode { reply } => {
                let _ = reply.send(());
            }
            Ask::Present { reply, .. } => {
                let _ = reply.send(Err("there is no terminal screen".to_owned()));
            }
            Ask::AddPane { asks, reply, .. } => {
                let _ = reply.send(Some(asks));
            }
            Ask::RemovePane { reply, .. } => {
                let _ = reply.send(());
            }
            Ask::FocusPane { reply, .. } | Ask::Settle { reply } => {
                let _ = reply.send(());
            }
            Ask::AnimateType { reply, .. } => {
                let _ = reply.send(false);
            }
            Ask::Finish { reply } => {
                let _ = reply.send(());
                break;
            }
        }
    }
    (out, err)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    #[test]
    fn shutdown_keeps_the_status_that_started_it() {
        let (console, _) = Console::new(true);
        console.interrupt();
        console.stop(1);
        assert_eq!(console.exit_status(), Some(130));
    }

    #[test]
    fn a_script_joins_lines_while_the_statement_is_unfinished() {
        let mut script = Script::new(
            std::io::Cursor::new(
                "# c\n$a = f({\n  \"k\": [\n1]\n})\n\n$b = g(1) \\\n  .h()\n$c = \"open\nstill\"\n$d = f({\n",
            ),
            crate::syntax::unfinished,
        );
        let mut next = || script.line();
        assert_eq!(next().as_deref(), Some("# c"));
        assert_eq!(next().as_deref(), Some("$a = f({\n  \"k\": [\n1]\n})"));
        assert_eq!(next().as_deref(), Some(""));
        assert_eq!(next().as_deref(), Some("$b = g(1) \\\n  .h()"));
        assert_eq!(next().as_deref(), Some("$c = \"open\nstill\""));
        // Input that ends inside a container is handed over as it is.
        assert_eq!(next().as_deref(), Some("$d = f({"));
        assert_eq!(next(), None);
    }

    #[test]
    fn selected_input_echoes_each_source_line() {
        assert_eq!(
            Printed::Input("$a = f({\n  1})".to_owned()).plain(false),
            (Stream::Out, "> $a = f({\n>   1})".to_owned())
        );
    }

    /// An input whose answers come when the test sends them.
    struct Typed {
        answers: std::sync::mpsc::Receiver<String>,
        lines: VecDeque<String>,
    }

    impl Input for Typed {
        fn interactive(&self) -> bool {
            true
        }

        fn line(&mut self) -> Option<String> {
            self.lines.pop_front()
        }

        fn answer(&mut self, _name: &str) -> Option<String> {
            self.answers.recv().ok()
        }
    }

    #[tokio::test]
    async fn text_typed_for_an_abandoned_prompt_is_the_next_line() {
        let (typed, answers) = std::sync::mpsc::channel();
        let (console, asks) = Console::new(true);
        let input = Typed {
            answers,
            lines: ["after".to_owned()].into(),
        };
        std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
        // The command deadline ends the wait for the answer; the server still blocks on it.
        let waited =
            tokio::time::timeout(Duration::from_millis(50), console.answer("kind: u16")).await;
        assert!(waited.is_err());
        typed.send("typed late".to_owned()).unwrap();
        assert_eq!(console.line("> ").await.as_deref(), Some("typed late"));
        assert_eq!(console.line("> ").await.as_deref(), Some("after"));
    }
}
