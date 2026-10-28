//! Driving a session: the event cache, the runtime and the loop that reads statements.

use std::future::Future;
use std::io::Write;
use std::process::ExitCode;

use fava_event_store::EventCache;

use crate::engine::Engine;
use crate::error::CommandError;
use crate::input::Reader;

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
    /// Help text, printed as it is.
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
pub(crate) async fn drive_with(
    mut engine: Engine,
    mut reader: Reader,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> bool {
    let interactive = reader.interactive();
    let styled = reader.styled();
    engine.attach(reader.passwords());
    let mut number = 0;
    let mut passed = true;
    while let Some(text) = reader.line(&engine.prompt_text()).await {
        // A statement may span lines; an error points at the line it starts on.
        let start = number + 1;
        number += text.split('\n').count();
        let is_statement = !text.trim().is_empty() && !text.trim_start().starts_with('#');
        if !interactive && is_statement {
            for line in text.split('\n') {
                let _ = writeln!(out, "> {line}");
            }
        }
        let result: Result<Reply, CommandError> = engine.line(&text, start, &mut reader).await;
        match result {
            Ok(Reply::Silent) => {}
            Ok(Reply::Help(help)) => {
                let _ = writeln!(out, "{}", help.trim_end());
            }
            Ok(Reply::Json { shown, note }) => {
                let _ = if styled {
                    writeln!(out, "{}", crate::render::styled(&shown))
                } else {
                    writeln!(out, "{shown}")
                };
                if let Some(note) = note {
                    let _ = writeln!(out, "{note}");
                }
            }
            Err(error) if styled => {
                let _ = writeln!(err, "\x1b[1;31merror:\x1b[0m \x1b[31m{error}\x1b[0m");
            }
            Err(error) if interactive => {
                let _ = writeln!(err, "error: {error}");
            }
            Err(error) => {
                let _ = writeln!(err, "line {start}: {error}");
                passed = false;
            }
        }
        let _ = out.flush();
        let _ = err.flush();
        if !passed {
            break;
        }
    }
    passed
}
