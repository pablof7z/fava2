//! Driving a session: the runtime, the init file and the loop that reads statements.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::text::Text;
use tokio::sync::{mpsc, oneshot};

use crate::app::App;
use crate::console::{Console, Input, Printed, Script, is_statement};
use crate::engine::{Bindings, Engine};
use crate::entry::Kind;
use crate::error::CommandError;
use crate::module::Registry;
use crate::syntax;
use crate::value::Value;

/// What a statement produced.
pub(crate) enum Reply {
    /// No result to print.
    Silent,
    /// An input was cancelled or unchanged. Stop its command without reporting a failure.
    EndCommand,
    /// Help text, or a note about a line whose value a widget draws, printed as it is.
    Help(Text<'static>),
    /// A result, printed as one JSON value, then `note` if any.
    Json {
        shown: serde_json::Value,
        note: Option<String>,
    },
}

impl Reply {
    pub(crate) fn print(self, console: &Console) {
        match self {
            Self::Silent | Self::EndCommand => {}
            Self::Help(help) => console.print(Printed::Help(help)),
            Self::Json { shown, note } => console.print(Printed::Json { shown, note }),
        }
    }
}

/// Where a statement came from, separately from its diagnostic spelling.
#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub(crate) label: String,
    pub(crate) location: Option<ScriptLocation>,
}

/// A script's location in the filesystem or under the embedded commands directory.
#[derive(Clone, Debug)]
pub(crate) enum ScriptLocation {
    File(PathBuf),
    Bundled(String),
}

/// An init file, startup showcase, or command file.
#[derive(Clone, Debug)]
pub(crate) struct StatementFile {
    pub(crate) source: Source,
    pub(crate) text: String,
}

impl StatementFile {
    pub(crate) fn read(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self {
            source: Source {
                label: path.display().to_string(),
                location: Some(ScriptLocation::File(std::path::absolute(path)?)),
            },
            text,
        })
    }

    pub(crate) fn embedded(label: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            source: Source {
                label: label.into(),
                location: None,
            },
            text: text.into(),
        }
    }

    pub(crate) fn bundled(key: &str, text: &str) -> Self {
        Self {
            source: Source {
                label: format!("{key}.fava (bundled)"),
                location: Some(ScriptLocation::Bundled(key.to_owned())),
            },
            text: text.to_owned(),
        }
    }

    pub(crate) fn showcase(&self) -> Option<PathBuf> {
        let Some(ScriptLocation::File(path)) = &self.source.location else {
            return None;
        };
        Some(path.canonicalize().unwrap_or_else(|_| path.clone()))
    }
}

/// The statements of a file, as a script splits them (a statement may span lines), each with the
/// line it starts on. Blank lines and comments are left out.
pub(crate) fn statements(text: &str) -> Vec<(usize, String)> {
    let mut lines = Script::new(std::io::Cursor::new(text.to_owned()), syntax::unfinished);
    let mut number = 0;
    let mut found = Vec::new();
    while let Some(text) = Input::line(&mut lines) {
        let start = number + 1;
        number += text.split('\n').count();
        if is_statement(&text) {
            found.push((start, text));
        }
    }
    found
}

/// Runs `work` on a new Tokio runtime and returns the exit status its result gives.
pub(crate) fn execute(work: impl Future<Output = ExitCode>) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(work)
}

/// Runs one statement of a session.
async fn statement(
    engine: &mut Engine,
    text: &str,
    start: usize,
    console: &Console,
    script: bool,
) -> Result<Reply, CommandError> {
    // A line starting with `/` is an instruction to the terminal, never the language (A85).
    if text.trim_start().starts_with('/') {
        engine.screen_instruction(text, console).await
    } else {
        engine.line(text, start, console, script).await
    }
}

/// Prints what a statement gave. Returns whether it succeeded; `error` shapes a failure.
fn print_reply(
    console: &Console,
    result: Result<Reply, CommandError>,
    error: impl FnOnce(String) -> Printed,
) -> bool {
    match result {
        Ok(reply) => reply.print(console),
        Err(failure) => {
            console.print(error(failure.to_string()));
            return false;
        }
    }
    true
}

/// Commands sent from a coordinator session to a child pane's session loop.
pub(crate) enum Control {
    Run {
        line: String,
        animated: oneshot::Sender<()>,
        reply: oneshot::Sender<Result<Value, CommandError>>,
        settled: oneshot::Sender<()>,
    },
    Eval {
        code: String,
        reply: oneshot::Sender<Result<Value, CommandError>>,
    },
    Set {
        name: String,
        value: Value,
        reply: oneshot::Sender<()>,
    },
    Get {
        name: String,
        reply: oneshot::Sender<Result<Value, CommandError>>,
    },
    Close {
        reply: oneshot::Sender<()>,
    },
}

struct PaneDrive {
    title: String,
    attached_to_screen: bool,
    control: mpsc::UnboundedReceiver<Control>,
    ready: oneshot::Sender<Result<(), CommandError>>,
}

/// Runs the init file's statements as if they had been typed: the same statement splitting as a
/// script's, the same evaluation and per-statement presentation. The first failure ends the file,
/// prints `<file> line N: ..` and returns `Err(message)`.
async fn run_init(
    engine: &mut Engine,
    init: &StatementFile,
    console: &Console,
    startup: bool,
) -> Result<(), String> {
    engine.begin_file(init.source.clone(), startup);
    let mut failure = None;
    for (start, text) in statements(&init.text) {
        let reply = statement(engine, &text, start, console, true).await;
        if matches!(reply, Ok(Reply::EndCommand)) {
            break;
        }
        // An error points at the line the statement starts on.
        match reply {
            Ok(reply) => reply.print(console),
            Err(error) => {
                let message = format!("{} line {start}: {error}", init.source.label);
                console.print(Printed::InitError(message.clone()));
                failure = Some(message);
                break;
            }
        }
    }
    engine.finish_file(failure.is_none(), console).await;
    match failure {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// Loads the preset, init, and startup files in order, then reads statements until input ends.
/// A failure stops a script and returns a terminal to its prompt.
pub(crate) async fn drive<A: App>(
    preset: Option<StatementFile>,
    init: Option<StatementFile>,
    file: Option<StatementFile>,
    bindings: Bindings,
    commands: Option<PathBuf>,
    console: Console,
) -> bool {
    let mut engine = Engine::new(Arc::new(Registry::new(A::modules())), bindings)
        .with_commands(commands)
        .with_default_init(init.clone());
    engine.attach(console.clone());
    let passed = tokio::select! {
        (passed, _) = session(&mut engine, preset.as_ref(), init.as_ref(), file.as_ref(), &console, None) => passed,
        () = console.interrupted() => false,
    };
    engine.exit(&console).await;
    console.finish().await;
    passed
}

/// Drives an independent child pane through the same [`session`] loop, multiplexed with
/// coordinator [`Control`] messages.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn drive_pane(
    id: usize,
    title: String,
    init: Option<StatementFile>,
    startup: Option<StatementFile>,
    registry: Arc<Registry>,
    bindings: Bindings,
    commands_dir: Option<PathBuf>,
    console: Console,
    coordinator: Console,
    attached_to_screen: bool,
    control: mpsc::UnboundedReceiver<Control>,
    ready: oneshot::Sender<Result<(), CommandError>>,
    closed: Arc<AtomicBool>,
) {
    let mut engine = Engine::new_child(registry, bindings)
        .with_commands(commands_dir)
        .with_default_init(init.clone());
    engine.attach(console.clone());
    let preset = console
        .interactive()
        .then(|| crate::commands::bundled("showcase").expect("the showcase preset is bundled"));
    let (_, close_reply) = session(
        &mut engine,
        preset.as_ref(),
        init.as_ref(),
        startup.as_ref(),
        &console,
        Some(PaneDrive {
            title,
            attached_to_screen,
            control,
            ready,
        }),
    )
    .await;
    closed.store(true, Ordering::SeqCst);
    engine.exit(&console).await;
    coordinator.remove_pane(id).await;
    console.finish().await;
    if let Some(reply) = close_reply {
        let _ = reply.send(());
    }
}

async fn next_input(engine: &Engine, console: &Console) -> Option<String> {
    match engine.mode_prompt() {
        Some(prompt) => console.mode_line(prompt).await,
        None => console.line(&engine.prompt_text()).await,
    }
}

async fn run_controlled_line(
    engine: &mut Engine,
    line: &str,
    start: usize,
    console: &Console,
) -> Result<Value, CommandError> {
    if engine.mode_prompt().is_some() || line.trim_start().starts_with('/') {
        let reply = engine.terminal_line(line, start, console).await?;
        reply.print(console);
        return Ok(engine.take_last_value());
    }
    let mut last = Value::Null;
    for (offset, stmt) in statements(line) {
        let reply = engine
            .terminal_line(&stmt, start + offset.saturating_sub(1), console)
            .await?;
        reply.print(console);
        last = engine.take_last_value();
    }
    Ok(last)
}

async fn handle_control(
    engine: &mut Engine,
    console: &Console,
    attached_to_screen: bool,
    number: &mut usize,
    command: Control,
) -> Option<oneshot::Sender<()>> {
    match command {
        Control::Run {
            line,
            animated,
            reply,
            settled,
        } => {
            if attached_to_screen {
                let (kind, prompt, echo) = match engine.mode_prompt() {
                    Some(prompt) => (
                        Kind::Literal,
                        prompt.to_owned(),
                        engine.is_mode_exit(&line)
                            || crate::engine::dump_arguments(&line).is_some(),
                    ),
                    None => (
                        Kind::Line,
                        format!("{}> ", engine.prompt_text()),
                        !matches!(
                            syntax::parse(&line),
                            Ok(syntax::Parsed::Statement(statement)) if statement.input == Some(false)
                        ),
                    ),
                };
                if !console.animate_type(kind, prompt, line.clone(), echo).await {
                    let _ = animated.send(());
                    let _ = reply.send(Err(CommandError::new("interrupted")));
                    let _ = settled.send(());
                    return None;
                }
            }
            let _ = animated.send(());
            let start = *number + 1;
            *number += line.split('\n').count();
            let result = run_controlled_line(engine, &line, start, console).await;
            if let Err(error) = &result {
                console.print(Printed::Error {
                    line: start,
                    message: error.to_string(),
                });
            }
            let _ = reply.send(result);
            if attached_to_screen {
                console.settle().await;
            }
            let _ = settled.send(());
            None
        }
        Control::Eval { code, reply } => {
            let _ = reply.send(engine.eval_pane_code(&code, console).await);
            None
        }
        Control::Set { name, value, reply } => {
            engine.set_binding(&name, value);
            let _ = reply.send(());
            None
        }
        Control::Get { name, reply } => {
            let _ = reply.send(engine.get_binding(&name));
            None
        }
        Control::Close { reply } => Some(reply),
    }
}

async fn session(
    engine: &mut Engine,
    preset: Option<&StatementFile>,
    init: Option<&StatementFile>,
    file: Option<&StatementFile>,
    console: &Console,
    pane: Option<PaneDrive>,
) -> (bool, Option<oneshot::Sender<()>>) {
    let interactive = console.interactive();
    let mut initialized = true;
    let mut init_error = None;
    for (file, startup) in [(preset, true), (init, false), (file, true)] {
        if let Some(file) = file
            && let Err(message) = run_init(engine, file, console, startup).await
        {
            initialized = false;
            init_error = Some(message);
            break;
        }
    }
    let (mut passed, mut control, accept_input) = match pane {
        None => (initialized || interactive, None, true),
        Some(pane) => {
            if let Some(message) = init_error {
                let _ = pane.ready.send(Err(CommandError::new(format!(
                    "pane `{}`: {message}",
                    pane.title
                ))));
                return (false, None);
            }
            let _ = pane.ready.send(Ok(()));
            (true, Some(pane.control), pane.attached_to_screen)
        }
    };
    enum Next {
        Control(Box<Control>),
        Input(String),
    }
    let mut number = 0usize;
    let mut close_reply = None;
    while passed {
        let next = tokio::select! {
            biased;
            command = async { control.as_mut().unwrap().recv().await }, if control.is_some() => {
                match command {
                    Some(command) => Next::Control(Box::new(command)),
                    None => break,
                }
            }
            input = next_input(engine, console), if accept_input => {
                match input {
                    Some(text) => Next::Input(text),
                    None => break,
                }
            }
        };
        match next {
            Next::Control(command) => {
                if let Some(reply) =
                    handle_control(engine, console, accept_input, &mut number, *command).await
                {
                    close_reply = Some(reply);
                    break;
                }
            }
            Next::Input(text) => {
                // A statement may span lines; an error points at the line it starts on.
                let start = number + 1;
                number += text.split('\n').count();
                let result = if interactive {
                    engine.terminal_line(&text, start, console).await
                } else {
                    statement(engine, &text, start, console, true).await
                };
                // A script stops at its first failure; a person goes on.
                if !print_reply(console, result, |message| Printed::Error {
                    line: start,
                    message,
                }) {
                    passed = interactive;
                }
            }
        }
    }
    (passed, close_reply)
}
