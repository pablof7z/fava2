//! Driving a session: the runtime, the init file and the loop that reads statements.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use ratatui::text::Text;

use crate::app::App;
use crate::console::{Console, Input, Printed, Script, is_statement};
use crate::engine::{Bindings, Engine};
use crate::error::CommandError;
use crate::module::Registry;
use crate::syntax;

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

/// Runs the init file's statements as if they had been typed: the same statement splitting as a
/// script's, the same evaluation and per-statement presentation. The first
/// failure ends the file, prints `<file> line N: ..` and returns `false`.
async fn run_init(
    engine: &mut Engine,
    init: &StatementFile,
    console: &Console,
    startup: bool,
) -> bool {
    engine.begin_file(init.source.clone(), startup);
    let mut passed = true;
    for (start, text) in statements(&init.text) {
        let reply = statement(engine, &text, start, console, true).await;
        if matches!(reply, Ok(Reply::EndCommand)) {
            break;
        }
        // An error points at the line the statement starts on.
        if !print_reply(console, reply, |message| {
            Printed::InitError(format!("{} line {start}: {message}", init.source.label))
        }) {
            passed = false;
            break;
        }
    }
    engine.finish_file(passed, console).await;
    passed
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
    let mut engine =
        Engine::new(Arc::new(Registry::new(A::modules())), bindings).with_commands(commands);
    engine.attach(console.clone());
    let passed = tokio::select! {
        passed = session(&mut engine, preset.as_ref(), init.as_ref(), file.as_ref(), &console) => passed,
        () = console.interrupted() => false,
    };
    engine.exit(&console).await;
    console.finish().await;
    passed
}

async fn session(
    engine: &mut Engine,
    preset: Option<&StatementFile>,
    init: Option<&StatementFile>,
    file: Option<&StatementFile>,
    console: &Console,
) -> bool {
    let interactive = console.interactive();
    let mut initialized = true;
    for (file, startup) in [(preset, true), (init, false), (file, true)] {
        if let Some(file) = file
            && !run_init(engine, file, console, startup).await
        {
            initialized = false;
            break;
        }
    }
    let mut passed = initialized || interactive;
    let mut number = 0;
    while passed {
        let input = match engine.mode_prompt() {
            Some(prompt) => console.mode_line(prompt).await,
            None => console.line(&engine.prompt_text()).await,
        };
        let Some(text) = input else {
            break;
        };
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
    passed
}
