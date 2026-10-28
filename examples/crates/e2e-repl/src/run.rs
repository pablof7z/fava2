//! Driving a session: the event cache, the runtime and the loop that reads statements.

use std::future::Future;
use std::process::ExitCode;

use fava_event_store::EventCache;

use crate::console::{Console, Printed};
use crate::engine::Engine;
use crate::error::CommandError;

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

/// Reads statements until the input ends or, in a script, a statement fails, running each
/// through `engine`.
pub(crate) async fn drive_with(mut engine: Engine, console: Console) -> bool {
    let interactive = console.interactive();
    engine.attach(console.clone());
    let mut number = 0;
    let mut passed = true;
    while let Some(text) = console.line(&engine.prompt_text()).await {
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        // A line starting with `/` is an instruction to the terminal, never the language (A85).
        let result: Result<Reply, CommandError> = if text.trim_start().starts_with('/') {
            engine.screen_instruction(&text, &console).await
        } else {
            engine.line(&text, start, &console).await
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
