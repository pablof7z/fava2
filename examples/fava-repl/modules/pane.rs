//! Interactive side-by-side panes driven by a coordinator session via `pane!()` and `$pane.run()`.

use std::any::Any;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::Color;
use ratatui::text::Text;
use tokio::sync::{mpsc, oneshot};

use super::params;
use crate::complete::LanguageCompleter;
use crate::console::{Console, Input, Printed, serve_input};
use crate::engine::Bindings;
use crate::error::CommandError;
use crate::module::{Call, Failure, Function, Module, Receiver, Registry, TypeBinding};
use crate::run::{Control, StatementFile, drive_pane};
use crate::value::{AppObject, Native, Value};

/// Options passed when creating a pane via `pane!(title [, startup_or_options])`.
pub(crate) struct PaneOptions {
    pub(crate) startup: Option<StatementFile>,
    pub(crate) init: Option<StatementFile>,
    pub(crate) vars: Vec<(String, Value)>,
    pub(crate) color: Option<Color>,
}

/// Handle to a running child pane, exposed as an `AppObject` of type `Pane`.
#[derive(Clone)]
pub(crate) struct PaneHandle {
    id: usize,
    title: String,
    commands: mpsc::UnboundedSender<Control>,
    coordinator: Console,
    closed: Arc<AtomicBool>,
}

impl PaneHandle {
    pub(crate) async fn run(&self, line: String) -> Result<Value, Failure> {
        let (animated_tx, animated_rx) = oneshot::channel();
        let (reply, answer) = oneshot::channel();
        let (settled_tx, settled_rx) = oneshot::channel();
        self.commands
            .send(Control::Run {
                line,
                animated: animated_tx,
                reply,
                settled: settled_tx,
            })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        // Exclude visual typing animation time from the coordinator's 30 s statement deadline,
        // while still timing the actual execution once typing completes.
        self.coordinator
            .pausing_deadline(async {
                let _ = animated_rx.await;
            })
            .await;
        let result = answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        // Exclude the post-command visual settle pause from the coordinator's statement deadline.
        self.coordinator
            .pausing_deadline(async {
                let _ = settled_rx.await;
            })
            .await;
        result.map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) async fn eval(&self, code: String) -> Result<Value, Failure> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Control::Eval { code, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?
            .map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) async fn set(&self, name: String, value: Value) -> Result<(), Failure> {
        let (reply, done) = oneshot::channel();
        self.commands
            .send(Control::Set { name, value, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        done.await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))
    }

    pub(crate) async fn get(&self, name: String) -> Result<Value, Failure> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Control::Get { name, reply })
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?;
        answer
            .await
            .map_err(|_| Failure::repl(format!("pane `{}` is closed", self.title)))?
            .map_err(|error| Failure::repl(format!("pane `{}`: {error}", self.title)))
    }

    pub(crate) async fn focus(&self) {
        self.coordinator
            .pausing_deadline(self.coordinator.focus_pane(self.id))
            .await;
    }

    pub(crate) async fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let (reply, done) = oneshot::channel();
        if self.commands.send(Control::Close { reply }).is_ok() {
            let _ = done.await;
        }
    }
}

impl AppObject for PaneHandle {
    fn type_name(&self) -> &'static str {
        "Pane"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!({ "pane": self.title })
    }

    fn field(&self, name: &str) -> Option<Value> {
        (name == "title").then(|| Value::Text(self.title.clone()))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Non-interactive input source for a child pane running without a terminal screen.
struct HeadlessInput(bool);

impl Input for HeadlessInput {
    fn interactive(&self) -> bool {
        self.0
    }

    fn line(&mut self) -> Option<String> {
        None
    }

    fn answer(&mut self, _name: &str) -> Option<String> {
        None
    }
}

/// Forwards each printed line from a headless child pane to the coordinator with a `[Title]` tag.
#[derive(Clone)]
struct PrefixedSink {
    title: String,
    coordinator: Console,
    buffer: Vec<u8>,
}

impl PrefixedSink {
    fn new(title: String, coordinator: Console) -> Self {
        Self {
            title,
            coordinator,
            buffer: Vec::new(),
        }
    }

    fn flush_lines(&mut self) {
        while let Some(newline) = self.buffer.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&self.buffer[..newline]).into_owned();
            self.buffer.drain(..=newline);
            self.coordinator.print(Printed::Text(Text::from(format!(
                "[{}] {line}",
                self.title
            ))));
        }
    }
}

impl Write for PrefixedSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        self.flush_lines();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_lines();
        Ok(())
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
        let showcase = options.startup.as_ref().and_then(StatementFile::showcase);
        let returned_asks = coordinator
            .add_pane(
                id,
                title.clone(),
                options.color,
                showcase,
                pane_asks,
                completer,
            )
            .await;
        let attached_to_screen = returned_asks.is_none() && interactive;
        if let Some(asks) = returned_asks {
            let out = PrefixedSink::new(title.clone(), coordinator.clone());
            let err = out.clone();
            std::thread::spawn(move || serve_input(HeadlessInput(interactive), out, err, asks));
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
        tokio::spawn(drive_pane(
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

/// Module binding the `Pane` handle type returned by `pane!()`.
pub(super) fn pane() -> Module {
    Module::new("pane").with_type(TypeBinding::new(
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
            Function::asynchronous(
                "focus",
                Some(Receiver::Ref),
                params![],
                "REPL only: fn focus(&self)",
                "Moves terminal keyboard focus to this pane.",
                |call| {
                    let pane = pane_receiver(&call);
                    async move {
                        let pane = pane?;
                        pane.focus().await;
                        Ok(Value::Null)
                    }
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
    ))
}

fn pane_receiver(call: &Call) -> Result<PaneHandle, Failure> {
    match &call.this {
        Some(Value::Native(Native::App(object))) => object
            .as_any()
            .downcast_ref::<PaneHandle>()
            .cloned()
            .ok_or_else(|| Failure::repl("internal: the receiver is not a Pane handle")),
        _ => Err(Failure::repl("internal: the receiver is not a Pane handle")),
    }
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{Mounts, play_init, script};
    use crate::engine::Bindings;
    use crate::run::StatementFile;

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
    async fn pane_inherits_custom_init_config_when_init_option_is_omitted() {
        let custom_init = StatementFile::embedded("custom-init.fava", "$from_init = \"custom\"\n");
        let outcome = play_init::<Mounts>(
            Some(custom_init),
            Bindings::default(),
            false,
            &[
                "assert_eq!($from_init, \"custom\")",
                "$p = pane!(\"Child\")",
                "assert_eq!($p.get(\"from_init\"), \"custom\")",
                "$p.close()",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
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
            nested
                .err
                .contains("nested `pane!` calls are not supported"),
            "{}",
            nested.err
        );
    }

    #[tokio::test]
    async fn pane_exit_hooks_run_when_coordinator_exits() {
        let marker =
            std::env::temp_dir().join(format!("fava-repl-pane-exit-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let cmd_dir =
            std::env::temp_dir().join(format!("fava-repl-pane-cmds-{}", std::process::id()));
        std::fs::create_dir_all(&cmd_dir).unwrap();
        let hook_file = cmd_dir.join("touch_marker.fava");
        std::fs::write(&hook_file, "cmd!(\"echo cleaned > ${1}\")\n").unwrap();

        let (console, asks) = crate::console::Console::new(false);
        let lines = vec![
            "$p = pane!(\"Alice\", { init: null })".to_owned(),
            format!(
                "$p.eval(\"hook!(\\\"on_exit\\\", \\\"touch_marker\\\", \\\"{}\\\")\")",
                marker.display()
            ),
        ];
        let input = std::io::Cursor::new(lines.join("\n"));
        let script = crate::console::Script::new(input, crate::syntax::unfinished);
        let server = std::thread::spawn(move || {
            crate::console::serve_input(script, Vec::new(), Vec::new(), asks)
        });
        let passed = crate::run::drive::<Mounts>(
            None,
            None,
            None,
            Bindings::default(),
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
