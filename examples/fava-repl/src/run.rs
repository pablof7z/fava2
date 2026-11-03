//! Driving a session: the runtime, the init file and the loop that reads statements.

use std::future::Future;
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

/// The init file a session runs before its first input (A98): its name, as errors give it, and
/// its text.
#[derive(Clone, Debug)]
pub(crate) struct Init {
    pub(crate) file: String,
    pub(crate) text: String,
}

/// Runs `work` on a new Tokio runtime and returns the exit status its result gives.
pub(crate) fn execute(work: impl Future<Output = bool>) -> ExitCode {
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
    if runtime.block_on(work) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs one statement of a session.
async fn statement(
    engine: &mut Engine,
    text: &str,
    start: usize,
    console: &Console,
) -> Result<Reply, CommandError> {
    // A line starting with `/` is an instruction to the terminal, never the language (A85).
    if text.trim_start().starts_with('/') {
        engine.screen_instruction(text, console).await
    } else {
        engine.line(text, start, console).await
    }
}

/// Prints what a statement gave. Returns whether it succeeded; `error` shapes a failure.
fn print_reply(
    console: &Console,
    result: Result<Reply, CommandError>,
    error: impl FnOnce(String) -> Printed,
) -> bool {
    match result {
        Ok(Reply::Silent) => {}
        Ok(Reply::Help(help)) => console.print(Printed::Help(help)),
        Ok(Reply::Json { shown, note }) => console.print(Printed::Json { shown, note }),
        Err(failure) => {
            console.print(error(failure.to_string()));
            return false;
        }
    }
    true
}

/// Runs the init file's statements as if they had been typed: the same statement splitting as a
/// script's, the same evaluation, each statement echoed as an input line is. The first failure
/// ends the file, prints `<file> line N: ..` and returns `false`.
async fn run_init(engine: &mut Engine, init: &Init, console: &Console) -> bool {
    let mut lines = Script::new(std::io::Cursor::new(init.text.clone()), syntax::unfinished);
    let mut number = 0;
    while let Some(text) = Input::line(&mut lines) {
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        if !is_statement(&text) {
            continue;
        }
        console.echo(&engine.prompt_text(), &text);
        let result = statement(engine, &text, start, console).await;
        let shaped = |message| Printed::InitError(format!("{} line {start}: {message}", init.file));
        if !print_reply(console, result, shaped) {
            return false;
        }
    }
    true
}

/// Runs the init file, then reads statements until the input ends or, in a script, a statement
/// fails. An init file that fails ends a script and leaves a terminal at its prompt.
pub(crate) async fn drive<A: App>(
    init: Option<Init>,
    bindings: Bindings,
    console: Console,
) -> bool {
    let interactive = console.interactive();
    let mut engine = Engine::new(Arc::new(Registry::new(A::modules())), bindings);
    engine.attach(console.clone());
    let mut passed = true;
    if let Some(init) = &init
        && !run_init(&mut engine, init, &console).await
    {
        passed = interactive;
    }
    let mut number = 0;
    while passed {
        let Some(text) = console.line(&engine.prompt_text()).await else {
            break;
        };
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        let result = statement(&mut engine, &text, start, &console).await;
        // A script stops at its first failure; a person goes on.
        if !print_reply(&console, result, |message| Printed::Error {
            line: start,
            message,
        }) {
            passed = interactive;
        }
    }
    console.finish().await;
    passed
}
