//! Interactive side-by-side panes driven by a coordinator session via `pane!()` and `$pane.run()`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::Color;
use tokio::sync::{mpsc, oneshot};

use crate::complete::LanguageCompleter;
use crate::console::{Ask, Console, Printed};
use crate::engine::{Bindings, Engine};
use crate::error::CommandError;
use crate::module::{Failure, Function, Receiver, Registry, TypeBinding};
use crate::params;
use crate::run::{Reply, StatementFile, statements};
use crate::value::{Native, Value};

/// Options passed when creating a pane via `pane!(title [, startup_or_options])`.
pub(crate) struct PaneOptions {
    pub(crate) startup: Option<StatementFile>,
    pub(crate) init: Option<StatementFile>,
    pub(crate) vars: Vec<(String, Value)>,
    pub(crate) color: Option<Color>,
}

pub(crate) enum PaneCommand {
    Run {
        line: String,
        reply: oneshot::Sender<Result<Value, CommandError>>,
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

/// Handle to a running child pane, bound as a `Value::Native(Native::Pane(..))`.
#[derive(Clone)]
pub struct PaneHandle {
    id: usize,
    title: String,
    commands: mpsc::UnboundedSender<PaneCommand>,
    coordinator: Console,
    closed: Arc<AtomicBool>,
}

impl PaneHandle {
    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) async fn run(&self, line: String) -> Result<Value, Failure> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(PaneCommand::Run { line, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?
            .map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) async fn eval(&self, code: String) -> Result<Value, Failure> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(PaneCommand::Eval { code, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?
            .map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) async fn set(&self, name: String, value: Value) -> Result<(), Failure> {
        let (reply, done) = oneshot::channel();
        self.commands
            .send(PaneCommand::Set { name, value, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        done.await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))
    }

    pub(crate) async fn get(&self, name: String) -> Result<Value, Failure> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(PaneCommand::Get { name, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?
            .map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) fn focus(&self) {
        self.coordinator.focus_pane(self.id);
    }

    pub(crate) async fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let (reply, done) = oneshot::channel();
        if self.commands.send(PaneCommand::Close { reply }).is_ok() {
            let _ = done.await;
        }
    }
}

/// Spawns an independent `Engine` task for a child pane, attaches it to the terminal screen (when
/// running interactively on a terminal), runs its preset/init/startup files, and returns its handle.
pub(crate) fn spawn_pane(
    id: usize,
    title: String,
    options: PaneOptions,
    registry: Arc<Registry>,
    commands_dir: Option<PathBuf>,
    coordinator: Console,
) -> crate::module::BoxFuture<Result<PaneHandle, CommandError>> {
    Box::pin(async move {
        let interactive = coordinator.interactive();
        let bindings = Bindings::default();
        for (name, value) in options.vars {
            bindings.bind(&name, value);
        }
        let completer = LanguageCompleter::new(Arc::clone(&registry), bindings.clone());
        let (pane_console, pane_asks) = Console::new(interactive);
        let returned_asks = coordinator
            .add_pane(id, title.clone(), options.color, pane_asks, completer)
            .await;
        let attached_to_screen = returned_asks.is_none() && interactive;
        if let Some(asks) = returned_asks {
            let title_for_headless = title.clone();
            let parent_for_headless = coordinator.clone();
            tokio::spawn(serve_headless(
                asks,
                title_for_headless,
                parent_for_headless,
            ));
        }

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = oneshot::channel();
        let handle = PaneHandle {
            id,
            title: title.clone(),
            commands: cmd_tx,
            coordinator: coordinator.clone(),
            closed: Arc::new(AtomicBool::new(false)),
        };
        let closed = Arc::clone(&handle.closed);
        tokio::spawn(pane_loop(
            id,
            title,
            options.init,
            options.startup,
            registry,
            bindings,
            commands_dir,
            pane_console,
            coordinator,
            attached_to_screen,
            cmd_rx,
            ready_tx,
            closed,
        ));

        match ready_rx.await {
            Ok(Ok(())) => Ok(handle),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(CommandError::new("pane failed to start")),
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn pane_loop(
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
    mut commands: mpsc::UnboundedReceiver<PaneCommand>,
    ready: oneshot::Sender<Result<(), CommandError>>,
    closed: Arc<AtomicBool>,
) {
    let mut engine = Engine::new_child(registry, bindings).with_commands(commands_dir);
    engine.attach(console.clone());
    let preset = console
        .interactive()
        .then(|| crate::commands::bundled("showcase").expect("the showcase preset is bundled"));
    for (file, is_startup) in [
        (preset.as_ref(), true),
        (init.as_ref(), false),
        (startup.as_ref(), true),
    ] {
        if let Some(file) = file
            && let Err(error) = run_pane_file(&mut engine, file, &console, is_startup).await
        {
            engine.exit(&console).await;
            coordinator.remove_pane(id).await;
            console.finish().await;
            closed.store(true, Ordering::SeqCst);
            let _ = ready.send(Err(CommandError::new(format!("pane `{title}`: {error}"))));
            return;
        }
    }
    let _ = ready.send(Ok(()));

    let mut line_number = 0usize;
    let mut close_reply = None;
    loop {
        if attached_to_screen {
            let line_fut = async {
                match engine.mode_prompt() {
                    Some(prompt) => console.mode_line(prompt).await,
                    None => console.line(&engine.prompt_text()).await,
                }
            };
            tokio::select! {
                biased;
                command = commands.recv() => {
                    match command {
                        None => break,
                        Some(PaneCommand::Close { reply }) => {
                            close_reply = Some(reply);
                            break;
                        }
                        Some(command) => {
                            handle_command(&mut engine, &console, &mut line_number, command).await;
                        }
                    }
                }
                input = line_fut => {
                    let Some(text) = input else {
                        break;
                    };
                    let start = line_number + 1;
                    line_number += text.split('\n').count();
                    let result = engine.terminal_line(&text, start, &console).await;
                    match result {
                        Ok(reply) => reply.print(&console),
                        Err(error) => console.print(Printed::Error {
                            line: start,
                            message: error.to_string(),
                        }),
                    }
                }
            }
        } else {
            let Some(command) = commands.recv().await else {
                break;
            };
            match command {
                PaneCommand::Close { reply } => {
                    close_reply = Some(reply);
                    break;
                }
                command => {
                    handle_command(&mut engine, &console, &mut line_number, command).await;
                }
            }
        }
    }

    closed.store(true, Ordering::SeqCst);
    engine.exit(&console).await;
    coordinator.remove_pane(id).await;
    console.finish().await;
    if let Some(reply) = close_reply {
        let _ = reply.send(());
    }
}

async fn handle_command(
    engine: &mut Engine,
    console: &Console,
    line_number: &mut usize,
    command: PaneCommand,
) {
    match command {
        PaneCommand::Run { line, reply } => {
            let start = *line_number + 1;
            *line_number += line.split('\n').count();
            let result = engine.run_pane_line(&line, start, console).await;
            if let Err(error) = &result {
                console.print(Printed::Error {
                    line: start,
                    message: error.to_string(),
                });
            }
            let _ = reply.send(result);
        }
        PaneCommand::Eval { code, reply } => {
            let result = engine.eval_pane_code(&code, console).await;
            let _ = reply.send(result);
        }
        PaneCommand::Set { name, value, reply } => {
            engine.set_binding(&name, value);
            let _ = reply.send(());
        }
        PaneCommand::Get { name, reply } => {
            let _ = reply.send(engine.get_binding(&name));
        }
        PaneCommand::Close { reply } => {
            let _ = reply.send(());
        }
    }
}

async fn run_pane_file(
    engine: &mut Engine,
    file: &StatementFile,
    console: &Console,
    startup: bool,
) -> Result<(), CommandError> {
    engine.begin_file(file.source.clone(), startup);
    let mut failure = None;
    for (start, text) in statements(&file.text) {
        let reply = if text.trim_start().starts_with('/') {
            engine.screen_instruction(&text, console).await
        } else {
            engine.line(&text, start, console, true).await
        };
        match reply {
            Ok(Reply::EndCommand) => break,
            Ok(reply) => reply.print(console),
            Err(error) => {
                let message = format!("{} line {start}: {error}", file.source.label);
                console.print(Printed::InitError(message.clone()));
                failure = Some(CommandError::new(message));
                break;
            }
        }
    }
    engine.finish_file(failure.is_none(), console).await;
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Handles a pane's `Ask` messages when running without a terminal screen (e.g. unit tests or
/// piped scripts).
async fn serve_headless(
    mut asks: mpsc::UnboundedReceiver<Ask>,
    title: String,
    coordinator: Console,
) {
    let interactive = coordinator.interactive();
    while let Some(ask) = asks.recv().await {
        match ask {
            Ask::Line { reply, .. }
            | Ask::ModeLine { reply, .. }
            | Ask::Answer { reply, .. }
            | Ask::Password { reply } => {
                let _ = reply.send(None);
            }
            Ask::Form { reply, .. } => {
                let _ = reply.send(None);
            }
            Ask::Print(printed) => {
                let (_, text) = printed.plain(interactive);
                let prefixed = text
                    .lines()
                    .map(|line| format!("[{title}] {line}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                coordinator.print(Printed::Text(ratatui::text::Text::from(prefixed)));
            }
            Ask::Show(_)
            | Ask::ShowMode(_)
            | Ask::Forget { .. }
            | Ask::Commands(_)
            | Ask::FocusPane { .. } => {}
            Ask::ClearMode { reply } | Ask::RemovePane { reply, .. } => {
                let _ = reply.send(());
            }
            Ask::Present { reply, .. } => {
                let _ = reply.send(Err("there is no terminal screen".to_owned()));
            }
            Ask::AddPane { asks, reply, .. } => {
                let _ = reply.send(Some(asks));
            }
            Ask::Finish { reply } => {
                let _ = reply.send(());
                break;
            }
        }
    }
}

/// Method bindings for `Pane` handles returned by `pane!()`.
pub(crate) fn pane_type_binding() -> TypeBinding {
    TypeBinding::new(
        "Pane",
        vec![
            Function::asynchronous(
                "run",
                Some(Receiver::Ref),
                params![("line", "&str")],
                "REPL only: fn run(&self, line: &str) -> Value",
                "Runs a line in this pane as if typed (handling slash commands, modes and statements) and returns its value.",
                |call| {
                    let pane = pane_receiver(&call);
                    let arg = call.args.first().cloned();
                    async move {
                        let pane = pane?;
                        let Some(Value::Text(line)) = arg else {
                            return Err(Failure::repl("argument `line: &str`: expected text"));
                        };
                        pane.run(line).await
                    }
                },
            ),
            Function::asynchronous(
                "eval",
                Some(Receiver::Ref),
                params![("code", "&str")],
                "REPL only: fn eval(&self, code: &str) -> Value",
                "Evaluates language statement(s) quietly in this pane (bypassing any active mode) and returns the last value.",
                |call| {
                    let pane = pane_receiver(&call);
                    let arg = call.args.first().cloned();
                    async move {
                        let pane = pane?;
                        let Some(Value::Text(code)) = arg else {
                            return Err(Failure::repl("argument `code: &str`: expected text"));
                        };
                        pane.eval(code).await
                    }
                },
            ),
            Function::asynchronous(
                "set",
                Some(Receiver::Ref),
                params![("name", "&str"), ("value", "Value")],
                "REPL only: fn set(&self, name: &str, value: Value)",
                "Binds $<name> in this pane to `value`.",
                |call| {
                    let pane = pane_receiver(&call);
                    let name = call.args.first().cloned();
                    let value = call.args.get(1).cloned();
                    async move {
                        let pane = pane?;
                        let Some(Value::Text(name)) = name else {
                            return Err(Failure::repl("argument `name: &str`: expected text"));
                        };
                        let name = name.strip_prefix('$').unwrap_or(&name);
                        if name.is_empty()
                            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            return Err(Failure::repl(format!("`{name}` is not a variable name")));
                        }
                        let Some(value) = value else {
                            return Err(Failure::repl("argument `value: Value`: missing"));
                        };
                        pane.set(name.to_owned(), value).await?;
                        Ok(Value::Null)
                    }
                },
            ),
            Function::asynchronous(
                "get",
                Some(Receiver::Ref),
                params![("name", "&str")],
                "REPL only: fn get(&self, name: &str) -> Value",
                "Reads $<name> from this pane.",
                |call| {
                    let pane = pane_receiver(&call);
                    let name = call.args.first().cloned();
                    async move {
                        let pane = pane?;
                        let Some(Value::Text(name)) = name else {
                            return Err(Failure::repl("argument `name: &str`: expected text"));
                        };
                        let name = name.strip_prefix('$').unwrap_or(&name);
                        pane.get(name.to_owned()).await
                    }
                },
            ),
            Function::sync(
                "focus",
                Some(Receiver::Ref),
                params![],
                "REPL only: fn focus(&self)",
                "Moves terminal keyboard focus to this pane.",
                |call| {
                    let pane = pane_receiver(&call)?;
                    pane.focus();
                    Ok(Value::Null)
                },
            ),
            Function::asynchronous(
                "close",
                Some(Receiver::Ref),
                params![],
                "REPL only: fn close(&self)",
                "Closes this pane, running its exit hooks and removing it from the screen.",
                |call| {
                    let pane = pane_receiver(&call);
                    async move {
                        let pane = pane?;
                        pane.close().await;
                        Ok(Value::Null)
                    }
                },
            ),
        ],
    )
}

fn pane_receiver(call: &crate::module::Call) -> Result<PaneHandle, Failure> {
    match &call.this {
        Some(Value::Native(Native::Pane(pane))) => Ok(pane.clone()),
        _ => Err(Failure::repl(
            "internal: the receiver is not a Pane handle",
        )),
    }
}

#[cfg(test)]
mod tests {
    use crate::app::tests::script;

    #[tokio::test]
    async fn panes_have_isolated_bindings_and_pass_native_values_with_coordinator() {
        let outcome = script(&[
            "$alice = pane!(\"Alice\", { init: null, color: \"cyan\" })",
            "$bob = pane!(\"Bob\", { init: null, color: \"yellow\" })",
            "assert_eq!($alice.title, \"Alice\")",
            "assert_eq!($bob.title, \"Bob\")",
            "$alice_signer = LocalSigner::generate()",
            "$alice.set(\"signer\", $alice_signer)",
            "$alice_pk = $alice.run(\"$signer.public_key()\")",
            "assert_eq!($alice_pk, $alice_signer.public_key())",
            "$bob.run(\"$x = 42\")",
            "assert_eq!($bob.get(\"x\"), 42)",
            "assert_eq!($bob.eval(\"$x\"), 42)",
            "$e = $alice.eval(\"$x\")",
            "$alice.close()",
            "$bob.close()",
        ])
        .await;
        assert!(!outcome.passed, "reading $x from Alice should fail");
        assert!(
            outcome.err.contains("`$x` is not bound"),
            "unexpected error: {}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn pane_options_prebind_vars_and_reject_nested_panes() {
        let outcome = script(&[
            "$signer = LocalSigner::generate()",
            "$p = pane!(\"Alice\", { init: null, vars: { me: $signer } })",
            "$pk = $p.eval(\"$me.public_key()\")",
            "assert_eq!($pk, $signer.public_key())",
            "$p.close()",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);

        let nested = script(&[
            "$p = pane!(\"Outer\", { init: null })",
            "$p.run(\"pane!(\\\"Inner\\\")\")",
        ])
        .await;
        assert!(!nested.passed);
        assert!(
            nested.err.contains("nested `pane!` calls are not supported"),
            "{}",
            nested.err
        );
    }

    #[tokio::test]
    async fn pane_exit_hooks_run_when_coordinator_exits() {
        let marker = std::env::temp_dir().join(format!(
            "fava-repl-pane-exit-{}.txt",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&marker);
        let cmd_dir = std::env::temp_dir().join(format!(
            "fava-repl-pane-cmds-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&cmd_dir).unwrap();
        let hook_file = cmd_dir.join("touch_marker.fava");
        std::fs::write(&hook_file, "cmd!(\"echo cleaned > ${1}\")\n").unwrap();

        let (console, asks) = crate::console::Console::new(false);
        let lines = vec![
            "$p = pane!(\"Alice\", { init: null })".to_owned(),
            format!("$p.eval(\"hook!(\\\"on_exit\\\", \\\"touch_marker\\\", \\\"{}\\\")\")", marker.display()),
        ];
        let input = std::io::Cursor::new(lines.join("\n"));
        let script = crate::console::Script::new(input, crate::syntax::unfinished);
        let server = std::thread::spawn(move || {
            crate::console::serve_input(script, Vec::new(), Vec::new(), asks)
        });
        let passed = crate::run::drive::<crate::app::tests::Mounts>(
            None,
            None,
            None,
            crate::engine::Bindings::default(),
            Some(cmd_dir.clone()),
            console,
        )
        .await;
        let (_out, err) = server.join().unwrap();
        assert!(passed, "{}", String::from_utf8_lossy(&err));
        assert!(
            marker.exists(),
            "child pane on_exit hook should have run when coordinator exited"
        );
        let _ = std::fs::remove_file(&marker);
        let _ = std::fs::remove_dir_all(&cmd_dir);
    }
}
