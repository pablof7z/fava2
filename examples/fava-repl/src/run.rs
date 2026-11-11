//! Driving a session: the runtime, the init file and the loop that reads statements.

use std::future::Future;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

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
    /// Help text, or a note about a line whose value a widget draws, printed as it is.
    Help(String),
    /// A result, printed as one JSON value, then `note` if any.
    Json {
        shown: serde_json::Value,
        note: Option<String>,
    },
}

impl Reply {
    pub(crate) fn print(self, console: &Console) {
        match self {
            Self::Silent => {}
            Self::Help(help) => console.print(Printed::Help(help)),
            Self::Json { shown, note } => console.print(Printed::Json { shown, note }),
        }
    }
}

/// A file of statements: the init file a session runs before its first input (A98), or a command
/// `run!` runs (A118). Its name, as errors give it, and its text.
#[derive(Clone, Debug)]
pub(crate) struct StatementFile {
    pub(crate) file: String,
    pub(crate) text: String,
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
async fn run_init(engine: &mut Engine, init: &StatementFile, console: &Console) -> bool {
    for (start, text) in statements(&init.text) {
        // An error points at the line the statement starts on.
        if !print_reply(
            console,
            statement(engine, &text, start, console, true).await,
            |message| Printed::InitError(format!("{} line {start}: {message}", init.file)),
        ) {
            return false;
        }
    }
    true
}

/// Runs the init file, then reads statements until the input ends or, in a script, a statement
/// fails. An init file that fails ends a script and leaves a terminal at its prompt.
pub(crate) async fn drive<A: App>(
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
        passed = session(&mut engine, init.as_ref(), file.as_ref(), &console) => passed,
        () = console.interrupted() => false,
    };
    engine.exit(&console).await;
    console.finish().await;
    passed
}

async fn session(
    engine: &mut Engine,
    init: Option<&StatementFile>,
    file: Option<&StatementFile>,
    console: &Console,
) -> bool {
    let interactive = console.interactive();
    let initialized = match init {
        Some(init) => run_init(engine, init, console).await,
        None => true,
    };
    let mut passed = initialized || interactive;
    if initialized && let Some(file) = file {
        passed = run_init(engine, file, console).await || interactive;
    }
    let mut number = 0;
    while passed {
        let Some(text) = console.line(&engine.prompt_text()).await else {
            break;
        };
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        let result = statement(engine, &text, start, console, !interactive).await;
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
