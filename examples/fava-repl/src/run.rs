//! Driving a session: the event cache, the runtime and the loop that reads statements.

use std::future::Future;
use std::process::ExitCode;

use fava_event_store::EventCache;

use crate::app::{self, App};
use crate::console::{Console, Printed};
use crate::engine::{Bindings, Engine};
use crate::error::CommandError;
use crate::settings::{self, Origin, Settings};
use crate::syntax::{self, Kind, Macro, Parsed, Statement};

pub(crate) fn memory_cache() -> std::sync::Arc<dyn EventCache> {
    std::sync::Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).unwrap(),
        ),
    ))
}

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

/// What the first statement of a session did.
enum First {
    /// A blank line or a comment: the session still waits for its first statement.
    Nothing,
    /// `setup!` built the session; it has nothing to run.
    Setup(Engine),
    /// An ordinary statement built the session from its origin; the engine runs it.
    Statement(Engine),
}

/// Builds the session of `settings`. Call it within Tokio: fava2 starts its tasks when it is
/// built.
fn build<A: App>(
    settings: &Settings,
    bindings: &Bindings,
    console: &Console,
) -> Result<Engine, CommandError> {
    let mut engine = app::engine::<A>(bindings.clone(), settings)
        .map_err(|error| CommandError::new(error.to_string()))?;
    engine.attach(console.clone());
    Ok(engine)
}

/// Reads the statement a session has to start with. The session does not exist until now, so
/// that `setup!` can say what it is made of (A98).
fn begin<A: App>(
    origin: &Origin,
    bindings: &Bindings,
    console: &Console,
    text: &str,
) -> Result<First, CommandError> {
    if !text.trim_start().starts_with('/') {
        // Text that does not parse is still the first input: the session is built from its
        // origin and the engine reports the error, so a later `setup!` is refused.
        match syntax::parse(text) {
            Ok(Parsed::Nothing) => return Ok(First::Nothing),
            Ok(Parsed::Statement(Statement {
                kind: Kind::Macro(Macro::Setup(argument)),
                ..
            })) => {
                if let Some(reason) = origin.refuses_setup() {
                    return Err(CommandError::new(reason));
                }
                let settings =
                    settings::from_setup(&argument, bindings).map_err(CommandError::new)?;
                return build::<A>(&settings, bindings, console).map(First::Setup);
            }
            _ => {}
        }
    }
    let settings = origin.settings().map_err(CommandError::new)?;
    build::<A>(&settings, bindings, console).map(First::Statement)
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

/// Reads statements until the input ends or, in a script, a statement fails. The session of
/// app `A` is built from the first statement and runs the rest.
pub(crate) async fn drive<A: App>(origin: Origin, bindings: Bindings, console: Console) -> bool {
    let interactive = console.interactive();
    let mut engine: Option<Engine> = None;
    let mut number = 0;
    let mut passed = true;
    loop {
        let prompt = engine
            .as_ref()
            .map_or_else(|| "fava".to_owned(), Engine::prompt_text);
        let Some(text) = console.line(&prompt).await else {
            break;
        };
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        let result = match engine.as_mut() {
            Some(engine) => statement(engine, &text, start, &console).await,
            None => match begin::<A>(&origin, &bindings, &console, &text) {
                Ok(First::Nothing) => Ok(Reply::Silent),
                Ok(First::Setup(built)) => {
                    engine = Some(built);
                    Ok(Reply::Silent)
                }
                Ok(First::Statement(mut built)) => {
                    let result = statement(&mut built, &text, start, &console).await;
                    engine = Some(built);
                    result
                }
                Err(error) => Err(error),
            },
        };
        match result {
            Ok(Reply::Silent) => {}
            Ok(Reply::Help(help)) => console.print(Printed::Help(help)),
            Ok(Reply::Json { shown, note }) => console.print(Printed::Json { shown, note }),
            Err(error) => {
                console.print(Printed::Error {
                    line: start,
                    message: error.to_string(),
                });
                // A script stops at its first failure; a person goes on.
                passed &= interactive;
            }
        }
        if !passed {
            break;
        }
    }
    console.finish().await;
    passed
}
