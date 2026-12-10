//! What a session mounts (`docs/specs/e2e-apps.md`, A72, A86, A98): `fava-repl` mounts every
//! module; the engine's tests mount their own. The session defines no variable: the init file
//! builds `$fava`.

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use crate::complete::LanguageCompleter;
use crate::console::{Console, Script, serve_input};
use crate::engine::Bindings;
use crate::history::{self, History};
use crate::module::{Module, Registry};
use crate::run::{StatementFile, drive, execute};
use crate::value::Value;
use crate::{screen, syntax};

/// What a session mounts.
pub trait App: 'static {
    /// The modules whose items are in scope by their bare name and by `Path::`. Every module's types keep their methods
    /// callable whether it is mounted or not.
    fn modules() -> Vec<Module>;
}

/// The init file a person gets when they have none: `examples/fava-repl/init.fava`.
pub(crate) const DEFAULT_INIT: &str = include_str!("../init.fava");

const USAGE: &str = "usage: fava-repl [-c <init>] [--var <name>=<text>]... [<file>]

Reads fava calls from a terminal, or runs standard input as a script. With a <file>, that file is
the session's input: at a terminal it runs before leaving you at the prompt; otherwise it runs
as if piped. Scripts hide input and output by default. Append // input=true and/or output=true
to select what one statement renders, including printed text and widgets.

Before the first input it runs an init file, which builds $fava (and anything else the session
starts with) in the same language: $XDG_CONFIG_HOME/fava-repl/init.fava, else
~/.config/fava-repl/init.fava. With no such file the REPL runs the init.fava it ships, which keeps
the event cache in memory and installs an app router and an outbox router.

run!(\"name\", args..) runs a command: the file <name>.fava in $XDG_CONFIG_HOME/fava-repl/commands
(else ~/.config/fava-repl/commands), or the bundled command of that name.

  -c <init>              run this init file instead (it has to exist); -c /dev/null runs none
  --var <name>=<text>    bind $<name> to the text before the init file runs (repeatable)";

/// `$XDG_CONFIG_HOME/fava-repl`, with `~/.config` for an unset `XDG_CONFIG_HOME`.
fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(base.join("fava-repl"))
}

/// `<config>/init.fava`.
fn default_init_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("init.fava"))
}

/// What the command line says: the init file, and the variables bound before it runs.
#[derive(Debug)]
struct Launch {
    init: StatementFile,
    /// The file named on the command line: the session's input in place of standard input.
    file: Option<StatementFile>,
    vars: Vec<(String, String)>,
    /// `<config>/commands`, where a file overrides the bundled command of its name.
    commands: Option<PathBuf>,
}

/// Reads the init file at `path`.
fn read_init(path: &Path) -> Result<StatementFile, String> {
    StatementFile::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Reads the command line. An empty error is a request for the usage.
fn launch(mut args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let mut config: Option<PathBuf> = None;
    let mut vars: Vec<(String, String)> = Vec::new();
    let mut file: Option<StatementFile> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" => {
                if config.is_some() {
                    return Err("-c is given twice".to_owned());
                }
                config = Some(args.next().ok_or("-c needs a path")?.into());
            }
            "--var" => {
                let var = args.next().ok_or("--var needs <name>=<text>")?;
                let (name, text) = var
                    .split_once('=')
                    .ok_or(format!("--var {var}: write it as <name>=<text>"))?;
                if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    return Err(format!("--var {var}: `{name}` is not a variable name"));
                }
                if vars.iter().any(|(bound, _)| bound == name) {
                    return Err(format!("--var {name} is given twice"));
                }
                vars.push((name.to_owned(), text.to_owned()));
            }
            "-h" | "--help" => return Err(String::new()),
            _ if arg.starts_with('-') => return Err(format!("unexpected argument `{arg}`")),
            _ => {
                if file.is_some() {
                    return Err(format!("only one file can be run, and `{arg}` is another"));
                }
                file = Some(read_init(Path::new(&arg))?);
            }
        }
    }
    let init = match config {
        Some(path) => read_init(&path)?,
        None => match default_init_path() {
            Some(path) if path.exists() => read_init(&path)?,
            _ => StatementFile::embedded("init.fava (the default)", DEFAULT_INIT),
        },
    };
    Ok(Launch {
        init,
        file,
        vars,
        commands: config_dir().map(|dir| dir.join("commands")),
    })
}

/// Runs the REPL on standard input and returns the exit status.
///
/// A terminal runs interactively. Any other input runs as a script: presentation is opt-in, and
/// the run stops at the first failure. The init file runs first and shows nothing unless it fails.
/// A file named on the command line is the input in place of standard input (A106): at a terminal
/// its statements run before the session stays at the prompt; otherwise it is a script.
pub fn run<A: App>() -> ExitCode {
    let Launch {
        init,
        file,
        vars,
        commands,
    } = match launch(std::env::args().skip(1)) {
        Ok(launch) => launch,
        Err(message) if message.is_empty() => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let bindings = Bindings::default();
    for (name, text) in vars {
        bindings.bind(&name, Value::Text(text));
    }
    let interactive = io::stdin().is_terminal() && (file.is_none() || io::stdout().is_terminal());
    execute(async {
        let (console, asks) = Console::new(interactive);
        let preset = interactive
            .then(|| crate::commands::bundled("showcase").expect("the showcase preset is bundled"));
        let startup = if interactive { file.clone() } else { None };
        let screen = if interactive {
            let registry = Arc::new(Registry::new(A::modules()));
            let completer = LanguageCompleter::new(registry, bindings.clone());
            let showcase = startup.as_ref().and_then(StatementFile::showcase);
            let history = History::load(history::default_path(), showcase);
            let screen_console = console.clone();
            Some(tokio::spawn(async move {
                let result = screen::serve(asks, completer, screen_console.clone(), history).await;
                if result.is_err() {
                    screen_console.stop(1);
                }
                result
            }))
        } else if let Some(file) = file {
            let script = Script::new(io::Cursor::new(file.text), syntax::unfinished);
            std::thread::spawn(move || serve_input(script, io::stdout(), io::stderr(), asks));
            None
        } else {
            let script = Script::new(io::BufReader::new(io::stdin()), syntax::unfinished);
            std::thread::spawn(move || serve_input(script, io::stdout(), io::stderr(), asks));
            None
        };
        // fava2 starts its tasks when it is built, so the init file runs on the runtime.
        let mut passed = drive::<A>(
            preset,
            Some(init),
            startup,
            bindings,
            commands,
            console.clone(),
        )
        .await;
        if let Some(screen) = screen {
            match screen.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    eprintln!("error: {error}");
                    passed = false;
                }
                Err(error) => {
                    eprintln!("error: the terminal screen failed: {error}");
                    passed = false;
                }
            }
        }
        if let Some(status) = console.exit_status() {
            ExitCode::from(status)
        } else if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;
    use crate::console::Input;
    use crate::engine::Engine;
    use crate::run::statements;

    pub(crate) struct Mounts;

    impl App for Mounts {
        fn modules() -> Vec<Module> {
            vec![
                crate::bindings::fava(),
                crate::bindings::fava_signer_local(),
                crate::bindings::fava_event_builder(),
                crate::bindings::fava_primitives(),
                crate::bindings::fava_relay_pools(),
                crate::bindings::fava_router_app(),
                crate::bindings::fava_router_outbox(),
                crate::bindings::fava_router_fallback(),
                crate::bindings::fava_event_store(),
                crate::bindings::fava_event_store_memory(),
                crate::bindings::fava_event_store_sqlite(),
                crate::bindings::fava_transport_websocket(),
                crate::bindings::network(),
                crate::bindings::auth_prompt(),
                crate::bindings::fava_publications_store_memory(),
                hang(),
            ]
        }
    }

    /// A module whose one function never finishes, like a call on a signer that is offline.
    fn hang() -> Module {
        use crate::bindings::params;
        use crate::module::Function;
        Module {
            name: "hang",
            extensions: Vec::new(),
            types: Vec::new(),
            functions: vec![Function::asynchronous(
                "forever",
                None,
                params![],
                "fn forever()",
                "Never finishes.",
                |_| std::future::pending(),
            )],
        }
    }

    pub(crate) struct Lines {
        lines: VecDeque<String>,
        answers: VecDeque<String>,
        passwords: VecDeque<String>,
        interactive: bool,
        pub(crate) asked: Arc<Mutex<Vec<String>>>,
    }

    impl Input for Lines {
        fn interactive(&self) -> bool {
            self.interactive
        }

        fn line(&mut self) -> Option<String> {
            self.lines.pop_front()
        }

        fn answer(&mut self, name: &str) -> Option<String> {
            self.asked.lock().unwrap().push(name.to_owned());
            self.answers.pop_front()
        }

        fn password(&mut self) -> Option<String> {
            self.asked.lock().unwrap().push("Password".to_owned());
            self.passwords.pop_front()
        }
    }

    pub(crate) struct Outcome {
        pub(crate) passed: bool,
        pub(crate) out: String,
        pub(crate) err: String,
        pub(crate) asked: Vec<String>,
    }

    pub(crate) async fn play(
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        play_in::<Mounts>(Bindings::default(), interactive, lines, answers, passwords).await
    }

    /// A `Fava` over an in-memory cache, for a test that wants `$fava` bound without an init file.
    fn fresh_fava() -> Value {
        let cache =
            fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ));
        let fava = fava::Fava::builder(
            fava_publications_store_memory::MemoryPublicationStore::new(),
            Arc::new(cache),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(
                fava_transport_websocket::WebSocketTransport::new(),
            )),
        )
        .build()
        .unwrap();
        Value::Native(crate::value::Native::Fava(fava))
    }

    /// Plays a session of app `A` whose variables start as `bindings` and `$fava`.
    pub(crate) async fn play_in<A: App>(
        bindings: Bindings,
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        bindings.bind("fava", fresh_fava());
        play_init::<A>(None, bindings, interactive, lines, answers, passwords).await
    }

    /// Plays a session of app `A` that runs `init` before the first line, with no `$fava`
    /// unless `init` binds it.
    pub(crate) async fn play_init<A: App>(
        init: Option<StatementFile>,
        bindings: Bindings,
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        play_full::<A>(init, None, bindings, interactive, lines, answers, passwords).await
    }

    /// Plays a session of app `A` whose user commands are the files of `commands`, with `$fava`.
    async fn play_commands<A: App>(commands: &Path, interactive: bool, lines: &[&str]) -> Outcome {
        let bindings = Bindings::default();
        bindings.bind("fava", fresh_fava());
        play_full::<A>(
            None,
            Some(commands.to_path_buf()),
            bindings,
            interactive,
            lines,
            &[],
            &[],
        )
        .await
    }

    /// Plays a session of app `A` with every setting a session has.
    async fn play_full<A: App>(
        init: Option<StatementFile>,
        commands: Option<PathBuf>,
        bindings: Bindings,
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (console, asks) = Console::new(interactive);
        let input = Lines {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            passwords: passwords.iter().map(|line| (*line).to_owned()).collect(),
            interactive,
            asked: Arc::clone(&asked),
        };
        let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
        let passed = drive::<A>(None, init, None, bindings, commands, console).await;
        let (out, err) = server.join().unwrap();
        Outcome {
            passed,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            asked: asked.lock().unwrap().clone(),
        }
    }

    pub(crate) async fn script(lines: &[&str]) -> Outcome {
        play(false, lines, &[], &[]).await
    }

    #[tokio::test]
    async fn a_passing_script_is_quiet_unless_a_statement_selects_its_rendering() {
        let outcome = script(&[
            "# a comment",
            "",
            "$d = EventBuilder::new().kind(1).set_content(\"hi\")",
            "assert_eq!($d.kind, 1)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.out.is_empty(), "{}", outcome.out);
    }

    #[tokio::test]
    async fn rendering_comments_apply_only_to_their_statement_and_named_channel() {
        let outcome = script(&[
            "$a = \"hidden\"",
            "print!(\"hidden too\")",
            "$a = 1 // input=true",
            "$a = 2 // output=true",
            "$a = 3 // input=true output=true",
            "$a = 4 // input=false output=false",
            "print!(\"visible\") // output=true",
            "$a = 5",
            "assert_eq!($a, 5)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.out, "> $a = 1\n2\n> $a = 3\n3\nvisible\n");
    }

    #[tokio::test]
    async fn print_narrates_with_interpolation_and_plain_script_output() {
        let outcome = script(&[
            "$person = \"Alice\" // input=true output=true",
            "print!(\"Here: \", {text: \"${person}\\nand Bob\", color: \"cyan\"}, \".\") // input=true output=true",
            "print!() // input=true output=true",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> $person = \"Alice\"\n\"Alice\"\n\
             > print!(\"Here: \", {text: \"${person}\\nand Bob\", color: \"cyan\"}, \".\")\n\
             Here: Alice\nand Bob.\n\
             > print!()\n\n"
        );
        assert!(outcome.err.is_empty(), "{}", outcome.err);
    }

    #[tokio::test]
    async fn print_rejects_a_bad_part_before_printing_the_line() {
        for (line, expected) in [
            ("print!(\"prefix\", 7)", "takes text"),
            (
                "print!({text: \"Alice\", colour: \"cyan\"})",
                "colored text takes",
            ),
            (
                "print!({text: \"Alice\", color: \"no-such-color\"})",
                "does not know color `no-such-color`",
            ),
        ] {
            let visible = format!("{line} // input=true");
            let outcome = script(&[&visible]).await;
            assert!(!outcome.passed);
            assert!(outcome.err.contains(expected), "{}", outcome.err);
            assert_eq!(outcome.out, format!("> {line}\n"));
        }
    }

    #[tokio::test]
    async fn print_and_presentations_share_styled_scalar_text() {
        let outcome = play_in::<crate::bindings::Repl>(
            Bindings::default(),
            false,
            &[
                "print!(\"Count: \", {text: 7, color: \"cyan\"}) // output=true",
                "PresentationWidget::new(\"Count: \", {text: 7, color: \"cyan\"}) // output=true",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.out, "Count: 7\nCount: 7\n");
    }

    #[tokio::test]
    async fn cmd_binds_json_output_and_text_output() {
        let outcome = script(&[
            "$x = cmd!(\"printf '{\\\"a\\\":1}'\")",
            "assert_eq!($x.a, 1)",
            "$t = cmd!(\"printf hi\")",
            "assert_eq!($t, \"hi\")",
            "$y = \"q\"",
            "$u = cmd!(\"echo ${y}\")",
            "assert_eq!($u, \"q\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_failing_cmd_ends_the_script_even_when_bound_to_an_error() {
        let outcome = script(&["$e = cmd!(\"echo boom >&2; exit 3\")", "assert_eq!(1, 1)"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("`cmd!` exited with status 3: boom"),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("assert_eq"), "{}", outcome.out);
    }

    #[tokio::test]
    async fn a_by_value_method_prints_the_new_value_and_leaves_the_variable() {
        let outcome = script(&[
            "$d = EventBuilder::new()",
            "$d.kind(1) // output=true",
            "assert_eq!($d.kind, null)",
            "$d = $d.kind(1).set_content(\"x\")",
            "assert_eq!($d.content, \"x\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .out
                .contains("not bound: $d is unchanged; $d = $d.kind(1) keeps it\n"),
            "{}",
            outcome.out
        );
        assert_eq!(outcome.out.matches("not bound").count(), 1);
    }

    #[tokio::test]
    async fn a_module_that_is_not_mounted_is_unreachable() {
        let outcome = script(&["$x = fava_nope::OutboxRouter::builder([]).build()"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .contains("no module or item is named `fava_nope`; `help!()` lists the modules"),
            "{}",
            outcome.err
        );
        let outcome = script(&["$x = Nope::new()"]).await;
        assert!(
            outcome
                .err
                .contains("no module or item is named `Nope`; `help!()` lists the modules"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn every_mounted_modules_items_are_in_scope_from_the_first_line() {
        let outcome = script(&["EventBuilder::new()", "help!(SubscribeBuilder)"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["fava_event_builder::EventBuilder::new()"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["use fava::SubscribeBuilder"]).await;
        assert!(!outcome.passed);
        let outcome = script(&["$fava"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["$nobody"]).await;
        assert!(
            outcome.err.contains("`$nobody` is not bound"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_returned_err_is_captured_by_a_binding_and_the_repl_s_own_errors_are_not() {
        let outcome = script(&["$e = EventBuilder::new().finalize(\"00\")"]).await;
        assert!(
            !outcome.passed,
            "a conversion failure is the REPL's own error"
        );
        let outcome = script(&[
            "$k = LocalSigner::generate().public_key()",
            "$e = EventBuilder::new().finalize($k)",
            "assert_eq!($e.error, true)",
            "assert_eq!($e.message, \"MissingKind\")",
            "$ok = EventBuilder::new().kind(1).finalize($k)",
            "assert_eq!($ok.sig, null)",
            "$bad = EventBuilder::nope()",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 7:"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_subscription_is_not_clone_so_it_is_moved() {
        let outcome = script(&[
            "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
            "$copy = $sub",
            "$sub",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 3: $sub was moved on line 2"),
            "{}",
            outcome.err
        );
        // A dropped subscription is gone, and a second drop fails: the variable is unbound.
        let outcome = script(&[
            "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
            "drop($sub)",
            "drop($sub)",
        ])
        .await;
        assert!(
            outcome.err.starts_with("line 3: $sub was moved on line 2"),
            "{}",
            outcome.err
        );
        // A `Live` a subscription returned is a handle: it is copied, not moved.
        let outcome = script(&[
            "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
            "$requests = $sub.requests()",
            "$again = $requests",
            "assert_eq!($requests, [])",
            "assert_eq!($again, [])",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_cloned_value_survives_being_passed() {
        let outcome = script(&[
            "$d = EventBuilder::new()",
            "$a = $d",
            "$b = $d.kind(2)",
            "assert_eq!($a.kind, null)",
            "assert_eq!($b.kind, 2)",
            "drop($d)",
            "$d",
        ])
        .await;
        assert!(
            outcome.err.contains("$d was moved on line 6"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn asserts_compare_json_values() {
        let outcome = script(&[
            "assert_eq!(1, 1)",
            "assert_ne!(\"1\", 1)",
            "assert_eq!([1, 2], [1, 2])",
            "assert!(1 == 1)",
            "assert!(\"1\" != 1)",
            "assert!(true)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["assert_eq!(1, 2)"]).await;
        assert!(
            outcome.err.starts_with("line 1: expected 2, got 1"),
            "{}",
            outcome.err
        );
        let outcome = script(&["assert!(1 == 2)"]).await;
        assert!(
            outcome.err.starts_with("line 1: expected 2, got 1"),
            "{}",
            outcome.err
        );
        let outcome = script(&["assert_eq!(\"1\", 1)"]).await;
        assert!(!outcome.passed);
        let outcome = script(&["assert_ne!(1, 1)"]).await;
        assert!(outcome.err.contains("other than 1"), "{}", outcome.err);
        let outcome = script(&["assert!(1)"]).await;
        assert!(
            outcome
                .err
                .starts_with("line 1: assertion failed: expected true, got 1"),
            "{}",
            outcome.err
        );
        let outcome = script(&["assert!(\"true\")"]).await;
        assert!(!outcome.passed);
    }

    #[tokio::test]
    async fn a_macro_is_a_statement_that_is_not_bound_chained_or_a_method() {
        for line in [
            "$e = assert_eq!(1, 2)",
            "assert_eq!(1, 1).x()",
            "$fava.assert_eq!(1, 1)",
            "assert_eq!(1)",
            "assert_eq!()",
            "unknown!(1)",
            "/expect 1 == 1",
        ] {
            let outcome = script(&[line]).await;
            assert!(!outcome.passed, "{line}");
            assert!(
                outcome.err.starts_with("line 1:"),
                "{line}: {}",
                outcome.err
            );
        }
        // A macro asks for nothing: a missing argument is an error at a terminal too.
        let outcome = play(true, &["assert_eq!(1)", "assert_eq!(1, 1)"], &["2"], &[]).await;
        assert!(
            outcome.err.contains("`assert_eq!` takes two"),
            "{}",
            outcome.err
        );
        assert!(outcome.asked.is_empty());
    }

    #[tokio::test]
    async fn a_macro_argument_is_not_evaluated_until_the_macro_says_so() {
        // `help!` reads a path that is no value, and a variable that is not bound is only read
        // by the macro that evaluates it.
        let outcome = script(&["help!(fava::SubscribeBuilder)"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["assert_eq!($nobody, 1)"]).await;
        assert!(
            outcome.err.starts_with("line 1: `$nobody` is not bound"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn asserting_on_a_missing_variable_field_or_index_is_an_error() {
        for line in [
            "assert_eq!($nobody.x, 1)",
            "assert_ne!($a.nope, 1)",
            "assert_ne!($l.5, 1)",
            "assert_ne!($a.text.nope, 1)",
        ] {
            let outcome = script(&["$a = {\"text\": \"hi\"}", "$l = [1]", line]).await;
            assert!(!outcome.passed, "{line}");
            assert!(
                outcome.err.starts_with("line 3:"),
                "{line}: {}",
                outcome.err
            );
        }
    }

    #[tokio::test]
    async fn strings_interpolate_and_literals_hold_expressions() {
        let outcome = script(&[
            "$a = {\"n\": 1, \"t\": \"x\"}",
            "assert_eq!(\"v ${a.n} ${a.t} ${a} \\${a.t}\", \"v 1 x {\\\"n\\\":1,\\\"t\\\":\\\"x\\\"} \\${a.t}\")",
            "$l = [$a, $a.n, \"s\"]",
            "assert_eq!($l.count, 3)",
            "assert_eq!($l.0.t, \"x\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_multi_line_statement_is_one_statement_and_errors_point_at_its_first_line() {
        let outcome = script(&[
            "# c",
            "$d = {\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n} // input=true",
            "assert_eq!($d.b.0, 2)",
            "$x = {\n \"k\": $nobody\n}",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 9:"), "{}", outcome.err);
        assert!(outcome.out.contains("> $d = {\n> "));
    }

    const RELAY: &str = "$relay = $relay ?? input!(\"Relay to be used\", [[\"Damus relay\", \"wss://relay.damus.io\"], [\"Primal relay\", \"wss://relay.primal.net\"]])";

    #[tokio::test]
    async fn input_asks_only_for_an_unbound_variable() {
        // A number picks an option's value.
        let outcome = play(
            true,
            &[RELAY, "assert_eq!($relay, \"wss://relay.primal.net\")"],
            &["2"],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, ["Relay to be used"]);
        assert!(outcome.out.contains("1) Damus relay"), "{}", outcome.out);
        assert!(outcome.out.contains("2) Primal relay"), "{}", outcome.out);
        // A label picks it too; anything else is the value itself.
        let outcome = play(
            true,
            &[RELAY, "assert_eq!($relay, \"wss://relay.damus.io\")"],
            &["Damus relay"],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = play(
            true,
            &[RELAY, "assert_eq!($relay, \"ws://127.0.0.1:7777\")"],
            &["ws://127.0.0.1:7777"],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // A bound variable is not asked, in a script too.
        let outcome = script(&[
            "$relay = \"ws://x\"",
            RELAY,
            "assert_eq!($relay, \"ws://x\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.asked.is_empty());
        // Without options: free text. In a script with nobody to ask: a failure.
        let outcome = play(
            true,
            &["$n = input!(\"Name\")", "assert_eq!($n, \"bob\")"],
            &["bob"],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = play(
            true,
            &[
                "print!(input!(\"Press enter to continue\"))",
                "print!(\"continued\")",
            ],
            &[""],
            &[],
        )
        .await;
        assert!(outcome.err.is_empty(), "{}", outcome.err);
        assert_eq!(outcome.asked, ["Press enter to continue"]);
        assert!(outcome.out.ends_with("continued\n"), "{}", outcome.out);
        for (line, answers) in [(RELAY, &[""][..]), ("input!(\"Continue\")", &[][..])] {
            let outcome = play(true, &[line], answers, &[]).await;
            assert!(outcome.err.contains("was not answered"), "{}", outcome.err);
        }
        let outcome = script(&[RELAY]).await;
        assert!(
            outcome.err.contains("needs a person to answer"),
            "{}",
            outcome.err
        );
        let outcome = script(&["$x ?? 1", "$x.a ?? 1"]).await;
        assert!(
            outcome.err.contains("`??` takes a variable"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_person_is_asked_for_a_missing_argument_and_a_script_fails() {
        let outcome = play(true, &["$d = EventBuilder::new().kind()"], &["1"], &[]).await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, ["kind: u16"]);
        assert!(outcome.out.contains("\"kind\":1"), "{}", outcome.out);
        let outcome = script(&["EventBuilder::new().kind()"]).await;
        assert!(
            outcome.err.contains("missing argument `kind: u16`"),
            "{}",
            outcome.err
        );
        assert!(outcome.asked.is_empty());
    }

    #[tokio::test]
    async fn help_lists_forms_modules_and_items() {
        let outcome = script(&[
            "help!() // output=true",
            "help!(fava::SubscribeBuilder) // output=true",
            "help!($fava) // output=true",
            "help!(PublishBuilder) // output=true",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        for text in [
            "Forms:",
            "assert_eq!(a, b)",
            "help!([path | $x])",
            "fava_event_builder",
            "pub fn with_session(self, session: impl Into<Session>) -> SubscribeBuilder",
            "pub fn query(&self, filters: impl Into<Vec<Filter>>) -> QueryBuilder",
        ] {
            assert!(outcome.out.contains(text), "{text}: {}", outcome.out);
        }
    }

    #[tokio::test]
    async fn an_interactive_error_shows_and_reading_continues() {
        let outcome = play(true, &["$nobody", "$fava"], &[], &[]).await;
        assert!(outcome.passed);
        assert!(outcome.err.starts_with("error: `$nobody` is not bound"));
        assert!(outcome.out.contains("Fava"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_statement_that_never_finishes_fails_naming_the_deadline() {
        let outcome = script(&["hang::forever()", "$fava"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .starts_with("line 1: did not finish within the 30 s command deadline"),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("\"Fava\"\n"));
    }

    /// An app with one function that takes a `Subscription` by value and one by reference, both
    /// of which return `Err`.
    struct Takes;

    impl App for Takes {
        fn modules() -> Vec<Module> {
            use crate::bindings::params;
            use crate::module::{Failure, Function};
            vec![Module {
                name: "takes",
                extensions: Vec::new(),
                types: Vec::new(),
                functions: vec![
                    Function::sync(
                        "by_value",
                        None,
                        params![("subscription", "Subscription")],
                        "pub fn by_value(subscription: Subscription) -> Result<(), E>",
                        "Takes it and fails.",
                        |_| Err(Failure::Call("E".to_owned())),
                    ),
                    Function::sync(
                        "by_ref",
                        None,
                        params![("subscription", "&Subscription")],
                        "pub fn by_ref(subscription: &Subscription) -> Result<(), E>",
                        "Borrows it and fails.",
                        |_| Err(Failure::Call("E".to_owned())),
                    ),
                ],
            }]
        }
    }

    #[tokio::test]
    async fn a_by_value_argument_is_moved_even_when_the_call_returns_err() {
        let outcome = play_in::<Takes>(
            Bindings::default(),
            false,
            &[
                "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
                "$e = takes::by_ref($sub)",
                "assert_eq!($e.error, true)",
                "$e = takes::by_value($sub)",
                "assert_eq!($e.message, \"E\")",
                "$sub",
            ],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 6: $sub was moved on line 4"),
            "{}",
            outcome.err
        );
    }

    /// An app type whose methods are its module's `TypeBinding`.
    struct Counter(fava_live::Value<u64>);

    impl crate::value::AppObject for Counter {
        fn type_name(&self) -> &'static str {
            "Counter"
        }

        fn render(&self) -> serde_json::Value {
            serde_json::json!({ "count": *self.0.snapshot() })
        }

        fn field(&self, name: &str) -> Option<crate::value::Value> {
            (name == "live").then(|| {
                crate::value::Value::Native(crate::value::Native::Live(
                    crate::value::LiveView::new(self.0.live(), |count| {
                        crate::value::Value::Number((*count).into())
                    }),
                ))
            })
        }

        fn watch(&self) -> Vec<fava_live::Changes> {
            vec![self.0.live().changes()]
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    struct Counting;

    impl App for Counting {
        fn modules() -> Vec<Module> {
            use crate::bindings::params;
            use crate::module::{Failure, Function, Receiver, TypeBinding};
            use crate::value::{Native, Value};
            vec![
                Module::new("counting")
                    .function(Function::sync(
                        "counter",
                        None,
                        params![],
                        "pub fn counter() -> Counter",
                        "A counter at zero.",
                        |_| {
                            Ok(Value::Native(Native::App(std::sync::Arc::new(Counter(
                                fava_live::Value::new(0),
                            )))))
                        },
                    ))
                    .with_type(TypeBinding::new(
                        "Counter",
                        vec![Function::sync(
                            "bump",
                            Some(Receiver::Ref),
                            params![("by", "u64")],
                            "pub fn bump(&self, by: u64)",
                            "Adds to the count.",
                            |call| {
                                let counter = call.app::<Counter>()?;
                                let Value::Number(by) = call.arg(0).clone() else {
                                    return Err(Failure::repl("by is a number"));
                                };
                                let next = *counter.0.snapshot() + by.as_u64().unwrap_or(0);
                                counter.0.set(next).map_err(|error| Failure::call(&error))?;
                                Ok(Value::Null)
                            },
                        )],
                    )),
            ]
        }
    }

    #[tokio::test]
    async fn an_app_module_defines_functions_and_a_type_with_methods_fields_and_wake_ups() {
        let outcome = play_in::<Counting>(
            Bindings::default(),
            false,
            &[
                "$c = counter()",
                "assert_eq!($c.count, 0)",
                "$c.bump(2)",
                "assert_eq!($c.live, 2)",
                "assert_eq!($c.live.snapshot(), 2)",
                "wait!($c.live == 2)",
                "help!(counting) // output=true",
                "help!($c) // output=true",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains("pub fn bump(&self, by: u64)"),
            "{}",
            outcome.out
        );
        let outcome = play_in::<Counting>(
            Bindings::default(),
            false,
            &["$c = counter()", "$c.nope()"],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome.err.contains("`Counter` has no method `nope`"),
            "{}",
            outcome.err
        );
    }

    struct Twins;

    impl App for Twins {
        fn modules() -> Vec<Module> {
            use crate::bindings::params;
            use crate::module::Function;
            use crate::value::Value;
            ["fava_one", "fava_two", "fava_three"]
                .into_iter()
                .map(|name| {
                    Module::new(name).function(Function::sync(
                        "twin",
                        None,
                        params![],
                        "pub fn twin()",
                        "Exists in every module.",
                        |_| Ok(Value::Null),
                    ))
                })
                .collect()
        }
    }

    #[tokio::test]
    async fn a_name_two_modules_export_fails_only_when_used() {
        let outcome =
            play_in::<Twins>(Bindings::default(), false, &["$fava", "twin()"], &[], &[]).await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .contains("twin is in fava_one, fava_three and fava_two; write the full path"),
            "{}",
            outcome.err
        );
        let outcome =
            play_in::<Twins>(Bindings::default(), false, &["fava_two::twin()"], &[], &[]).await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn the_relay_pool_lists_nothing_before_a_relay_is_used() {
        let outcome = script(&[
            "assert_eq!($fava.pool().relays(), [])",
            "assert_eq!($fava.pool().relays().snapshot(), [])",
            "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
            "assert_eq!($sub.requests(), [])",
            "assert_eq!($sub.heard.eose, [])",
            "assert_eq!($sub.event_count, 0)",
            "assert_eq!($sub.events, [])",
            "assert_eq!($sub, {\"heard\": {\"eose\": [], \"closed\": {}, \"skipped\": [], \"events_seen\": 0}, \"event_count\": 0, \"events\": []})",
            "assert_eq!($fava.publication($fava.pool()), null)",
        ])
        .await;
        // A relay pool is not a publication id: the REPL's own conversion error.
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .starts_with("line 9: argument `id: PublicationId`: expected PublicationId"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn pool_relay_accepts_optional_account_and_exposes_authentication() {
        let outcome = script(&[
            "$pk = LocalSigner::generate().public_key()",
            "$r1 = $fava.pool().relay(\"wss://a.example\")",
            "$r2 = $fava.pool().relay(\"wss://a.example\", null)",
            "$r3 = $fava.pool().relay(\"wss://a.example\", $pk)",
            "assert_eq!($r1.authentication(), \"Unauthenticated\")",
            "assert_eq!($r2.authentication(), \"Unauthenticated\")",
            "assert_eq!($r3.authentication(), \"Unauthenticated\")",
            "assert_eq!($fava.pool().relays().count, 1)",
            "assert_eq!($fava.pool().relays().0.authentication, \"Unauthenticated\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);

        let too_many = script(&[
            "$pk = LocalSigner::generate().public_key()",
            "$fava.pool().relay(\"wss://a.example\", $pk, $pk)",
        ])
        .await;
        assert!(!too_many.passed);
        assert!(
            too_many
                .err
                .contains("`relay` takes 1 or 2 arguments, got 3"),
            "{}",
            too_many.err
        );
    }

    #[tokio::test]
    async fn wait_evaluates_again_on_each_change_of_a_live_value_it_read() {
        use crate::value::{LiveView, Native, Value};
        let counter = fava_live::Value::new(0_u64);
        let bindings = Bindings::default();
        bindings.bind(
            "count",
            Value::Native(Native::Live(LiveView::new(counter.live(), |count| {
                Value::Number((*count).into())
            }))),
        );
        let bump = tokio::spawn({
            let counter = counter.clone();
            async move {
                for next in 1..=3 {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    counter.set(next).unwrap();
                }
            }
        });
        let outcome = play_in::<Mounts>(
            bindings,
            false,
            &[
                "wait!($count == 3) // input=true output=true",
                "assert_eq!($count, 3)",
            ],
            &[],
            &[],
        )
        .await;
        bump.await.unwrap();
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains("> wait!($count == 3)\n3\n"),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn wait_fails_when_nothing_can_change_or_a_live_value_closes() {
        let outcome = script(&["wait!(1 == 2)"]).await;
        assert!(
            outcome
                .err
                .starts_with("line 1: nothing in this line can change: expected 2, got 1"),
            "{}",
            outcome.err
        );
        use crate::value::{LiveView, Native, Value};
        let counter = fava_live::Value::new(0_u64);
        let bindings = Bindings::default();
        bindings.bind(
            "count",
            Value::Native(Native::Live(LiveView::new(counter.live(), |count| {
                Value::Number((*count).into())
            }))),
        );
        let close = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            drop(counter);
        });
        let outcome = play_in::<Mounts>(bindings, false, &["wait!($count == 1)"], &[], &[]).await;
        close.await.unwrap();
        assert!(
            outcome
                .err
                .contains("every value this line waits on closed: expected 1, got 0"),
            "{}",
            outcome.err
        );
        // A wait is a comparison.
        let outcome = script(&["wait!($fava)", "wait!(1, 2)"]).await;
        assert!(
            outcome.err.contains("`wait!` takes a comparison"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_that_runs_out_of_time_shows_the_last_value_it_found() {
        use crate::value::{LiveView, Native, Value};
        let counter = fava_live::Value::new(0_u64);
        let bindings = Bindings::default();
        bindings.bind(
            "count",
            Value::Native(Native::Live(LiveView::new(counter.live(), |count| {
                Value::Number((*count).into())
            }))),
        );
        let outcome = play_in::<Mounts>(bindings, false, &["wait!($count == 1)"], &[], &[]).await;
        drop(counter);
        assert!(
            outcome.err.starts_with(
                "line 1: did not finish within the 30 s command deadline: expected 1, got 0"
            ),
            "{}",
            outcome.err
        );
    }

    const SECRET: [u8; 32] = [7; 32];

    fn secret_hex() -> String {
        use fava::Signer;
        fava_signer_local::LocalSigner::try_from(SECRET)
            .unwrap()
            .public_key()
            .to_hex()
    }

    fn import_ncryptsec(password: &str) -> String {
        let ncryptsec =
            fava_nip49::encrypt(SECRET, password, 4, fava_nip49::KeySecurity::Untracked).unwrap();
        format!("$s = LocalSigner::try_from(\"{ncryptsec}\")")
    }

    #[tokio::test]
    async fn an_ncryptsec_argument_asks_for_its_password_and_imports_the_key() {
        let outcome = play(
            true,
            &[
                &import_ncryptsec("pw"),
                &format!("assert_eq!($s.public_key(), \"{}\")", secret_hex()),
            ],
            &[],
            &["pw"],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, ["Password"]);
    }

    #[tokio::test]
    async fn an_ncryptsec_with_the_wrong_password_returns_err_and_a_binding_captures_it() {
        let line = import_ncryptsec("pw").replacen("$s =", "$e =", 1);
        let outcome = play(
            true,
            &[&line, "assert_eq!($e.error, true)"],
            &[],
            &["not pw"],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .out
                .contains("password is wrong or ncryptsec was modified"),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn an_ncryptsec_without_a_person_or_a_password_fails_as_the_call() {
        let line = import_ncryptsec("pw").replacen("$s =", "$e =", 1);
        // A script cannot ask.
        let outcome = script(&[
            &line,
            "assert_eq!($e.message, \"a password is needed but this input cannot ask for one\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.asked.is_empty());
        // A person who cancels the entry.
        let outcome = play(true, &[&line], &[], &[]).await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains("password entry cancelled"),
            "{}",
            outcome.out
        );
        // An argument that is not any private key is the REPL's own error.
        let outcome = script(&["$e = LocalSigner::try_from(\"abc\")"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("argument `bytes: [u8; 32]`"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_key_prints_as_one_hex_scalar_and_stays_typed() {
        let outcome = script(&[
            "$signer = LocalSigner::generate() // output=true",
            "$signer // output=true",
            "$pk = $signer.public_key() // output=true",
            "$signer.public_key() // output=true",
            "[$pk] // output=true",
            "$fava.current_pubkey() // output=true",
            "\"${pk}|${signer}\" // output=true",
            "$pk.to_hex() // output=true",
            "assert_eq!($pk, $signer.public_key()) // output=true",
            "assert_eq!($signer, $signer.private_key_bytes()) // output=true",
            "help!($signer) // output=true",
            "$pk.npub",
        ])
        .await;
        assert!(!outcome.out.contains("Fields:"), "{}", outcome.out);
        assert!(
            outcome.err.contains("PublicKey has no field `npub`"),
            "{}",
            outcome.err
        );
        let lines: Vec<serde_json::Value> = outcome
            .out
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let hex64 = |value: &serde_json::Value| {
            value
                .as_str()
                .is_some_and(|text| text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        };
        assert!(
            hex64(&lines[0]),
            "generate prints its private key: {}",
            outcome.out
        );
        // A binding prints its value too: lines 0 and 1 are the private key, 2 and 3 the
        // public key.
        assert_eq!(lines[0], lines[1]);
        assert!(hex64(&lines[2]), "{}", outcome.out);
        assert_ne!(lines[0], lines[2]);
        assert_eq!(lines[2], lines[3], "public_key() prints the hex public key");
        assert_eq!(lines[4], serde_json::json!([lines[2].clone()]));
        assert_eq!(lines[5], serde_json::Value::Null);
        let text = lines[6].as_str().unwrap();
        let parts: Vec<&str> = text.split('|').collect();
        assert_eq!(parts[0], lines[2].as_str().unwrap());
        assert_eq!(parts[1], lines[0].as_str().unwrap());
        assert_eq!(lines[7], lines[2]);
    }

    #[tokio::test]
    async fn signers_and_scopes_work_through_every_binding() {
        let outcome = script(&[
            // LocalSigner
            "$signer = LocalSigner::generate()",
            "$pk = $signer.public_key()",
            "assert_eq!($signer.public_key(), $pk)",
            "$bytes = $signer.private_key_bytes()",
            "assert_eq!($bytes, $signer.private_key_bytes())",
            "$again = LocalSigner::try_from($bytes)",
            "assert_eq!($again.public_key(), $pk)",
            // Fava has no session until one logs in
            "assert_eq!($fava.current_pubkey(), null)",
            // Relay settings and the session chain on the builders
            "assert_eq!($fava.query({\"kinds\": [1]}).get(), [])",
            "assert_eq!($fava.query({\"kinds\": [1]}).only_on_relays([\"wss://a.example\"]).get(), [])",
            // A statement that ends in a query runs it (A108)
            "$known = $fava.query({\"kinds\": [1]}).only_on_relays([\"wss://a.example\"])",
            "assert_eq!($known, [])",
            "$sub = $fava.subscribe({\"kinds\": [1]}).on_relays([\"wss://a.example\"]).only_on_relays([\"wss://b.example\"]).use_relays(false).with_session($signer).start()",
            "assert_eq!($sub.requests(), [])",
            "$read_only = $fava.subscribe({\"kinds\": [1]}).with_session($pk).use_relays(false).start()",
            "assert_eq!($read_only.requests(), [])",
            "$fava.log_in($signer)",
            "assert_eq!($fava.current_pubkey(), $pk)",
            "$fava.log_out()",
            "assert_eq!($fava.current_pubkey(), null)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_casual_filter_literal_becomes_the_live_filter() {
        let outcome = script(&[
            "$signer = LocalSigner::generate()",
            "$pk = $signer.public_key()",
            // Unquoted keys, a scalar for a list, and any variable in a field position.
            "$who = $fava.current_pubkey()",
            "$filter = { kinds: 1, authors: $who, \"#t\": \"nostr\", limit: 5 }",
            "$b = $fava.subscribe($filter)",
            "assert_eq!($b.filters.0.kinds, [1])",
            "assert_eq!($b.filters.0.authors, [])",
            "$fava.log_in($signer)",
            "assert_eq!($b.filters.0.authors, [$pk])",
            "assert_eq!($b.filters.0.limit, 5)",
            "assert_eq!($b.filters.0, { kinds: [1], authors: [$pk], \"#t\": [\"nostr\"], limit: 5 })",
            "$fava.log_out()",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["$fava.subscribe({ kinds: \"x\" })"]).await;
        assert!(!outcome.passed);
        assert!(outcome.err.contains("`kinds`"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn the_installed_routers_are_handles_the_session_changes_at_runtime() {
        const INSTALL: [&str; 1] = [
            "$fava = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).routers([AppRouter::build([]), OutboxRouter::builder([]).build(), FallbackRouter::build([])]).build()",
        ];
        async fn repl(lines: &[&str]) -> Outcome {
            let mut all = INSTALL.to_vec();
            all.extend_from_slice(lines);
            script(&all).await
        }
        let outcome = repl(&[
            "$app = $fava.router(\"AppRouter\")",
            "assert_eq!($app.relays(), [])",
            "$app.add(\"wss://a.example\")",
            "$app.add(\"wss://b.example\")",
            "$app.remove(\"wss://a.example\")",
            "assert_eq!($fava.router(\"AppRouter\").relays(), [\"wss://b.example\"])",
            "$app.set([\"wss://c.example\", \"wss://d.example\"])",
            "assert_eq!($app.relays().count, 2)",
            "$outbox = $fava.router(\"OutboxRouter\")",
            "$outbox.add(\"wss://i.example\")",
            "assert_eq!($fava.router(\"OutboxRouter\").relays(), [\"wss://i.example\"])",
            "$outbox.set([])",
            "assert_eq!($outbox.relays(), [])",
            "assert_eq!($outbox.author_max_write_relays(), null)",
            "$outbox.set_author_max_write_relays(2)",
            "assert_eq!($outbox.author_max_write_relays(), 2)",
            "$fallback = $fava.router(\"FallbackRouter\")",
            "$fallback.set([\"wss://f.example\"])",
            "$fallback.remove(\"wss://f.example\")",
            "assert_eq!($fava.router(\"FallbackRouter\").relays(), [])",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = repl(&["$fava.router(\"Nope\")"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("`Nope` is not a router type"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_router_that_was_not_listed_is_null_and_listed_ones_are_moved_into_the_fava() {
        let outcome = script(&[
            "$app = AppRouter::build([])",
            "$fava = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).routers([$app]).build()",
            "assert_eq!($fava.router(\"AppRouter\").relays(), [])",
            "assert_eq!($fava.router(\"FallbackRouter\"), null)",
            "$app",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$app was moved on line 2"),
            "{}",
            outcome.err
        );
        let outcome = script(&[
            "$fava = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).build()",
            "assert_eq!($fava.router(\"AppRouter\"), null)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn an_array_holding_a_value_that_is_not_clone_moves_with_it() {
        let outcome = script(&[
            "$routers = [AppRouter::build([])]",
            "$nested = [$routers]",
            "$routers",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$routers was moved on line 2"),
            "{}",
            outcome.err
        );
        let outcome = script(&[
            "$nested = [[AppRouter::build([])]]",
            "$other = $nested",
            "$nested",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$nested was moved on line 2"),
            "{}",
            outcome.err
        );
        // An object that holds a value that is not `Clone` moves it, as an array does.
        let outcome = script(&[
            "$app = AppRouter::build([])",
            "$held = {\"router\": $app}",
            "$app",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$app was moved on line 2"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn consuming_a_part_of_an_array_moves_the_array() {
        let outcome = script(&[
            "$routers = [AppRouter::build([])]",
            "$fava = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).routers([$routers.0]).build()",
            "$routers",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$routers was moved on line 2"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("internal"), "{}", outcome.err);
    }

    /// The new `Fava` over `pool` and `routers`.
    fn fava_over(pool: &str, routers: &str) -> String {
        format!(
            "$made = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), {pool}).routers({routers}).build()"
        )
    }

    #[tokio::test]
    async fn a_value_moved_twice_on_a_line_moves_nothing() {
        let build = "FavaRelayPools::builder(WebSocketTransport::new())";
        // The same router twice in one list is refused before `.routers(...)` takes the builder
        // or the router: both are still usable.
        let outcome = play(
            true,
            &[
                &format!(
                    "$builder = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), {build})"
                ),
                "$app = AppRouter::build([])",
                "$made = $builder.routers([$app, $app]).build()",
                "$made = $builder.routers([$app]).build()",
                "assert_eq!($made.router(\"AppRouter\").relays(), [])",
            ],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome.err.contains("$app is moved more than once"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("moved on line"), "{}", outcome.err);
        assert!(!outcome.err.contains("internal"), "{}", outcome.err);
        assert!(!outcome.err.contains("assertion"), "{}", outcome.err);
        // A nested array that fails its outer array moves nothing.
        let outcome = play(
            true,
            &[
                "$app = AppRouter::build([])",
                &fava_over(build, "[[$app], $typo]"),
                &fava_over(build, "[$app]"),
                "assert_eq!($made.router(\"AppRouter\").relays(), [])",
            ],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome.err.contains("`$typo` is not bound"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("was moved"), "{}", outcome.err);
        assert!(!outcome.err.contains("assertion"), "{}", outcome.err);
    }

    fn command_line(flags: &[&str]) -> Result<Launch, String> {
        launch(flags.iter().map(|flag| (*flag).to_owned()))
    }

    #[test]
    fn the_command_line_names_an_init_file_and_binds_text() {
        let file = std::env::temp_dir().join(format!("fava-repl-init-{}.fava", std::process::id()));
        std::fs::write(&file, "$a = 1\n").unwrap();
        let launched = command_line(&[
            "-c",
            file.to_str().unwrap(),
            "--var",
            "a=b=c",
            "--var",
            "d=",
        ])
        .unwrap();
        assert_eq!(launched.init.source.label, file.display().to_string());
        assert_eq!(launched.init.text, "$a = 1\n");
        assert_eq!(
            launched.vars,
            [("a".into(), "b=c".into()), ("d".into(), String::new())]
        );
        std::fs::remove_file(file).unwrap();
        // The file has to exist.
        let error = command_line(&["-c", "/nowhere/init.fava"]).unwrap_err();
        assert!(error.starts_with("/nowhere/init.fava: "), "{error}");
        for bad in [["--var", "novalue"], ["--var", "=x"], ["--var", "a b=x"]] {
            assert!(command_line(&bad).is_err(), "{bad:?}");
        }
        // Any name may be a `--var` name, `fava` included.
        assert!(command_line(&["-c", "/dev/null", "--var", "fava=x"]).is_ok());
        assert!(command_line(&["-c", "/dev/null", "--var", "a=1", "--var", "a=2"]).is_err());
        let error = command_line(&["-c", "/dev/null", "-c", "/dev/null"]).unwrap_err();
        assert!(error.contains("is given twice"), "{error}");
        // A path is the file the session runs; it has to exist, and there is one.
        let launched = command_line(&["-c", "/dev/null", "/dev/null"]).unwrap();
        assert_eq!(launched.file.unwrap().source.label, "/dev/null");
        let error = command_line(&["/nowhere/session.fava"]).unwrap_err();
        assert!(error.starts_with("/nowhere/session.fava: "), "{error}");
        let error = command_line(&["/dev/null", "/dev/null"]).unwrap_err();
        assert!(error.contains("only one file"), "{error}");
        assert_eq!(
            statements("# c\n\n$a = f({\n  1})\n$b = 2\n"),
            [(3, "$a = f({\n  1})".to_owned()), (5, "$b = 2".to_owned())]
        );
        // Nothing but `-c`, `--var` and a file configures the session.
        let error = command_line(&["--bogus", "x"]).unwrap_err();
        assert!(error.contains("unexpected argument"), "{error}");
    }

    #[tokio::test]
    async fn the_shipped_init_file_builds_fava_and_installs_its_routers() {
        let outcome = play_init::<Mounts>(
            init(DEFAULT_INIT),
            Bindings::default(),
            false,
            &[
                "assert_eq!($fava.current_pubkey(), null)",
                "assert_eq!($fava.router(\"AppRouter\").relays(), [\"wss://relay.primal.net\"])",
                "assert_eq!($fava.router(\"OutboxRouter\").relays(), [\"wss://purplepag.es\"])",
                // A router the file does not list is not installed: null.
                "assert_eq!($fava.router(\"FallbackRouter\"), null)",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    fn init(text: &str) -> Option<StatementFile> {
        Some(StatementFile::embedded("init.fava", text))
    }

    #[tokio::test]
    async fn an_init_file_builds_fava_before_the_first_line_and_shows_nothing() {
        let text = format!(
            "# the session\n\n{}\n$x = [\n  1\n]\n",
            "$fava = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).build()"
        );
        let outcome = play_init::<Mounts>(
            init(&text),
            Bindings::default(),
            false,
            &[
                "assert_eq!($fava.current_pubkey(), null) // input=true output=true",
                "assert_eq!($x, [1]) // input=true output=true",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .out
                .starts_with("> assert_eq!($fava.current_pubkey(), null)\nnull\n"),
            "{}",
            outcome.out
        );
        assert!(
            outcome.out.contains("> assert_eq!($x, [1])\n"),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn an_init_file_that_fails_names_its_file_and_line_and_ends_a_script() {
        let outcome = play_init::<Mounts>(
            init("$a = 1\n$b = [\n  2\n]\n$c = $nobody\n$d = 4"),
            Bindings::default(),
            false,
            &["$a"],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert_eq!(outcome.err, "init.fava line 5: `$nobody` is not bound\n");
        // Nothing of the file is shown, and the script is not read.
        assert_eq!(outcome.out, "");
    }

    #[tokio::test]
    async fn at_a_terminal_a_failed_init_file_leaves_the_prompt() {
        let outcome = play_init::<Mounts>(
            init("$a = 1\n$b = $nobody\n$c = 3"),
            Bindings::default(),
            true,
            &["assert_eq!($a, 1)", "$c"],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome
                .err
                .starts_with("error: init.fava line 2: `$nobody` is not bound"),
            "{}",
            outcome.err
        );
        // The statements before the failure ran; the ones after it did not.
        assert!(outcome.err.contains("`$c` is not bound"), "{}", outcome.err);
    }

    /// The lines that assemble `$name`, a `Fava` over an in-memory cache.
    fn assemble(name: &str) -> String {
        format!(
            "${name} = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new())).build()"
        )
    }

    #[tokio::test]
    async fn a_fava_is_built_from_its_constructors_and_its_routers() {
        let outcome = script(&[
            "$other = Fava::builder(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new()).req_debounce(0)).routers([AppRouter::build([\"wss://a.example\"]), OutboxRouter::builder([]).build(), FallbackRouter::build([])]).build()",
            // The handles are the installed routers.
            "$other.router(\"AppRouter\").add(\"wss://b.example\")",
            "assert_eq!($other.router(\"AppRouter\").relays(), [\"wss://a.example\", \"wss://b.example\"])",
            "assert_eq!($other.router(\"FallbackRouter\").relays(), [])",
            // The session's own Fava lists none of them.
            "assert_eq!($fava.router(\"AppRouter\"), null)",
        ])
        .await;
        assert!(outcome.passed, "{}\n{}", outcome.out, outcome.err);
        let outcome = script(&["MemoryStoreBackend::new(0)"]).await;
        assert!(
            outcome.err.contains("expected a number above 0"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn fava_is_an_ordinary_variable() {
        let outcome = script(&[
            &assemble("fava"),
            "assert_eq!($fava.current_pubkey(), null)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_field_read_of_an_event_gives_the_public_key_it_holds() {
        let outcome = script(&[
            "$pk = LocalSigner::generate().public_key()",
            "$e = EventBuilder::new().kind(1).finalize($pk)",
            "assert_eq!($e.pubkey, $pk)",
            "assert_eq!($e.pubkey.to_hex(), \"${pk}\")",
            "assert_eq!($e.kind, 1)",
            "assert_eq!($e.tags.count, 0)",
            "$d = EventBuilder::from($e)",
            "assert_eq!($d.pubkey, null)",
        ])
        .await;
        // `pubkey` is the `PublicKey` the event holds, so it has methods; the rendering of a
        // key has none.
        assert!(outcome.passed, "{}", outcome.err);
    }

    /// Lines that make a live publication on a relay nothing listens on, bound to `$p`.
    const PUBLICATION: [&str; 3] = [
        "$k = fava_signer_local::LocalSigner::generate()",
        "$id = $fava.publish(EventBuilder::new().kind(1).set_content(\"hi\")).with_session($k).only_on_relays([\"ws://127.0.0.1:9\"]).start()",
        "$p = $fava.publication($id)",
    ];

    #[tokio::test]
    async fn the_publication_card_s_stop_and_retry_lines_are_ordinary_lines() {
        let relay: fava_primitives::RelayUrl = "ws://127.0.0.1:10".parse().unwrap();
        let retry = crate::bindings::publication_card::retry_line("$p", &relay);
        let stop = crate::bindings::publication_card::stop_line("$p");
        let mut lines = PUBLICATION.to_vec();
        lines.extend([
            "wait!($p.record.event.sig != null)",
            // A retry is a new publication of the same signed event, to that relay only.
            &retry,
            "assert_eq!($p_retry.record.targets, [\"ws://127.0.0.1:10\"])",
            "assert_eq!($p_retry.record.event.id, $p.record.event.id)",
            "assert_ne!($p_retry.record.id, $p.record.id)",
            &stop,
            "assert_eq!($p.record.stopped, true)",
            "assert_eq!($p_retry.record.stopped, false)",
        ]);
        let outcome = script(&lines).await;
        assert!(outcome.passed, "{}\n{}", outcome.out, outcome.err);
    }

    #[tokio::test]
    async fn a_script_hides_bound_values_but_rejects_other_terminal_instructions() {
        let mut hidden = PUBLICATION.to_vec();
        hidden.push("/hide $p");
        let outcome = script(&hidden).await;
        assert!(outcome.passed, "{}", outcome.err);
        for line in ["/collapse $p", "/expand $p", "/other"] {
            let mut lines = PUBLICATION.to_vec();
            lines.push(line);
            let outcome = script(&lines).await;
            assert!(!outcome.passed, "{line}");
            assert!(
                outcome.err.starts_with("line 4: "),
                "{line}: {}",
                outcome.err
            );
            let expected = if line == "/other" {
                "`/other` is not a terminal instruction"
            } else {
                "is a terminal instruction, not part of the language: a script cannot use it"
            };
            assert!(outcome.err.contains(expected), "{line}: {}", outcome.err);
        }
    }

    #[tokio::test]
    async fn at_a_terminal_only_a_bound_widget_value_has_a_widget() {
        let mut lines = PUBLICATION.to_vec();
        lines.extend([
            // A bound value is drawn, so its line prints nothing.
            "$w = $fava.publication($id)",
            // An unbound value has no widget, so it prints as JSON.
            "$fava.publication($id)",
            "/expand $w",
            "/collapse $w",
            "/hide $w",
            "/collapse $k",
            "/expand $nobody",
            "/hide $w extra",
            // A line that only reads a variable prints it and shows no widget.
            "$q = $w",
            "/hide $q",
            // Binding the name to something else forgets its widget.
            "$w = 1",
            "/hide $w",
        ]);
        let outcome = play(true, &lines, &[], &[]).await;
        // Printed by the unbound line and by `$q = $w`, not by `$w = ...`.
        assert_eq!(
            outcome.out.matches("routing_finished").count(),
            2,
            "{}",
            outcome.out
        );
        assert!(!outcome.out.contains("not bound"), "{}", outcome.out);
        assert!(!outcome.out.contains("dropped"), "{}", outcome.out);
        for expected in [
            "error: /collapse: $k never had a widget",
            "error: `$nobody` is not bound",
            "error: `/hide` takes one variable, such as `/hide $p`",
            "error: /hide: $w never had a widget",
        ] {
            assert!(
                outcome.err.contains(expected),
                "{expected}: {}",
                outcome.err
            );
        }
        assert!(!outcome.err.contains("assert"), "{}", outcome.err);
    }

    /// A user commands directory of its own holding `files`, `(name, text)`; a name may have `/`.
    fn commands_dir(files: &[(&str, &str)]) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "fava-repl-app-commands-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        for (name, text) in files {
            let path = directory.join(format!("{name}.fava"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        directory
    }

    /// Where the file of command `name` in `directory` is, as errors name it.
    fn file_of(directory: &Path, name: &str) -> String {
        directory.join(format!("{name}.fava")).display().to_string()
    }

    #[tokio::test]
    async fn print_in_a_command_is_visible_once_and_preserves_its_result() {
        let directory = commands_dir(&[(
            "narrate",
            "print!(\"Hello \", {text: $1, color: \"#00ffff\"}) // output=true\n7\n",
        )]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$result = run!(\"narrate\", \"Alice\") // input=true output=true",
                "assert_eq!($result, 7) // input=true output=true",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> $result = run!(\"narrate\", \"Alice\")\nHello Alice\n7\n\
             > assert_eq!($result, 7)\n7\n"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn exit_hooks_capture_each_nested_calls_arguments_until_session_eof() {
        let directory = commands_dir(&[
            (
                "register",
                "$relay = $1\nhook!(\"on_exit\", $cleanup, $relay.pid)\n$relay\n",
            ),
            ("record", "$seen = \"${seen}${1};\"\n"),
        ]);
        let bindings = Bindings::default();
        let outcome = play_full::<Mounts>(
            None,
            Some(directory),
            bindings.clone(),
            false,
            &[
                "$seen = \"\"",
                "$cleanup = \"record\"",
                "run!(\"register\", {pid: 11})",
                "assert_eq!($seen, \"\")",
                "run!(\"register\", {pid: 22})",
                "$cleanup = \"missing\"",
                "$relay = {pid: 33}",
                "assert_eq!($seen, \"\")",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.err.is_empty(), "{}", outcome.err);
        assert_eq!(bindings.read("seen").unwrap().to_json(), "11;22;");
        assert_eq!(
            bindings.read("1").unwrap().to_json(),
            serde_json::Value::Null
        );
    }

    #[tokio::test]
    async fn exit_hooks_keep_native_values_and_move_them_at_registration() {
        let directory =
            commands_dir(&[("clean", "assert_eq!($1.event_count, 0)\n$cleaned = true\n")]);
        let bindings = Bindings::default();
        bindings.bind("fava", fresh_fava());
        let outcome = play_full::<Mounts>(
            None,
            Some(directory),
            bindings.clone(),
            false,
            &[
                "$sub = $fava.subscribe({kinds: [1]}).start()",
                "hook!(\"on_exit\", \"clean\", $sub)",
                "$sub",
            ],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("$sub was moved on line 2"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("on_exit `clean`"), "{}", outcome.err);
        assert_eq!(bindings.read("cleaned").unwrap().to_json(), true);
    }

    #[tokio::test]
    async fn invalid_exit_hooks_leave_native_arguments_with_the_caller() {
        let directory =
            commands_dir(&[("clean", "assert_eq!($1.event_count, 0)\n$cleaned = true\n")]);
        let bindings = Bindings::default();
        bindings.bind("fava", fresh_fava());
        let outcome = play_full::<Mounts>(
            None,
            Some(directory),
            bindings.clone(),
            true,
            &[
                "$sub = $fava.subscribe({kinds: [1]}).start()",
                "hook!(\"other\", \"clean\", $sub)",
                "assert_eq!($sub.event_count, 0)",
                "hook!(\"on_exit\", 7, $sub)",
                "assert_eq!($sub.event_count, 0)",
                "hook!(\"on_exit\", \"clean\", $sub, $sub)",
                "assert_eq!($sub.event_count, 0)",
                "hook!(\"on_exit\", \"clean\", $sub)",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.err.contains("takes the event \"on_exit\""),
            "{}",
            outcome.err
        );
        assert!(
            outcome
                .err
                .contains("`hook!` takes the command's name as text"),
            "{}",
            outcome.err
        );
        assert!(
            outcome.err.contains("$sub is moved more than once"),
            "{}",
            outcome.err
        );
        assert_eq!(outcome.err.lines().count(), 3, "{}", outcome.err);
        assert_eq!(bindings.read("cleaned").unwrap().to_json(), true);
    }

    #[tokio::test]
    async fn exit_hooks_run_after_init_failure_and_continue_after_cleanup_errors() {
        let directory = commands_dir(&[
            ("bad", "assert_eq!(1, 2)\n"),
            ("clean", "$cleaned = true\n"),
        ]);
        for fail in [false, true] {
            let bindings = Bindings::default();
            let init = StatementFile::embedded(
                "init.fava",
                format!(
                    "hook!(\"on_exit\", \"missing\")\nhook!(\"on_exit\", \"bad\")\nhook!(\"on_exit\", \"clean\")\n{}",
                    if fail { "assert_eq!(1, 2)\n" } else { "" },
                ),
            );
            let outcome = play_full::<Mounts>(
                Some(init),
                Some(directory.clone()),
                bindings.clone(),
                false,
                &[],
                &[],
                &[],
            )
            .await;
            assert_eq!(outcome.passed, !fail, "{}", outcome.err);
            assert!(
                outcome
                    .err
                    .contains("on_exit `missing`: no command `missing`"),
                "{}",
                outcome.err
            );
            assert!(outcome.err.contains("on_exit `bad`: "), "{}", outcome.err);
            assert_eq!(bindings.read("cleaned").unwrap().to_json(), true);
        }
    }

    #[tokio::test]
    async fn a_quiet_script_binding_mounts_its_widget_only_when_explicitly_requested() {
        use crate::console::Ask;
        let bindings = Bindings::default();
        bindings.bind("fava", fresh_fava());
        let mut engine = Engine::new(
            Arc::new(Registry::new(crate::bindings::Repl::modules())),
            bindings,
        );
        let (console, mut asks) = Console::new(true);
        assert!(matches!(
            engine
                .line("$pool = $fava.pool().relays()", 1, &console, true)
                .await
                .unwrap(),
            crate::run::Reply::Silent
        ));
        assert!(
            asks.try_recv().is_err(),
            "quiet binding must not mount a widget"
        );
        engine
            .screen_instruction("/hide $pool", &console)
            .await
            .unwrap();
        assert!(
            asks.try_recv().is_err(),
            "hiding an unmounted widget has nothing to draw"
        );
        let server = async {
            let Some(Ask::Show(shown)) = asks.recv().await else {
                panic!("explicit expansion mounts the widget")
            };
            assert_eq!(shown.name, "$pool");
            let Some(Ask::Present {
                id,
                presentation,
                reply,
            }) = asks.recv().await
            else {
                panic!("explicit expansion presents the mounted widget")
            };
            assert_eq!(id, shown.id);
            assert_eq!(presentation, crate::widget::Presentation::Expanded);
            reply.send(Ok(())).unwrap();
        };
        let (expanded, ()) =
            tokio::join!(engine.screen_instruction("/expand $pool", &console), server);
        assert!(expanded.is_ok());
    }

    fn presentation_engine(bindings: Bindings) -> Engine {
        Engine::new(
            Arc::new(Registry::new(crate::bindings::Repl::modules())),
            bindings,
        )
    }

    fn card_text(shown: &crate::widget::Shown) -> String {
        let frame = shown.view.read();
        let card = shown
            .drawing
            .inline_snapshot(&frame)
            .expect("presentation snapshot");
        crate::console::Printed::Card(card).plain(true).1
    }

    #[tokio::test]
    async fn inline_presentations_freeze_output_without_registering_or_following_a_widget() {
        use crate::console::{Ask, Printed};
        let bindings = Bindings::default();
        let mut engine = presentation_engine(bindings.clone());
        let (console, mut asks) = Console::new(true);
        engine.line("$a = 1", 1, &console, false).await.unwrap();
        engine
            .line(
                "PresentationWidget::new(\"Value: \", {text: ref!($a), color: \"cyan\"})",
                2,
                &console,
                false,
            )
            .await
            .unwrap();
        let Ask::Print(Printed::Card(snapshot)) = asks.try_recv().unwrap() else {
            panic!("inline card")
        };
        assert_eq!(Printed::Card(snapshot.clone()).plain(true).1, "Value: 1");
        engine.line("$a = 2", 3, &console, false).await.unwrap();
        assert_eq!(Printed::Card(snapshot).plain(true).1, "Value: 1");
        assert!(
            asks.try_recv().is_err(),
            "no retained widget or later transcript replacement"
        );
        engine
            .line("PresentationWidget::new(\"quiet\")", 4, &console, true)
            .await
            .unwrap();
        assert!(
            asks.try_recv().is_err(),
            "script selection applies to inline cards"
        );
        engine
            .line(
                "PresentationWidget::new(\"selected\") // output=true",
                5,
                &console,
                true,
            )
            .await
            .unwrap();
        assert!(matches!(
            asks.try_recv().unwrap(),
            Ask::Print(Printed::Card(_))
        ));
        assert_eq!(bindings.names(), ["a"]);
    }

    #[tokio::test]
    async fn retained_presentations_follow_explicit_paths_while_eager_parts_keep_their_value() {
        use crate::console::Ask;
        let mut engine = presentation_engine(Bindings::default());
        let (console, mut asks) = Console::new(true);
        engine
            .line("$a = {items: [1]}", 1, &console, false)
            .await
            .unwrap();
        engine.line("$demo = PresentationWidget::new(\"Value: \", {text: ref!($a.items.0), color: \"cyan\"})", 2, &console, false).await.unwrap();
        let Ask::Show(shown) = asks.try_recv().unwrap() else {
            panic!("retained presentation")
        };
        assert_eq!(card_text(&shown), "Value: 1");
        let changes = shown.view.changes();
        engine
            .line("$a = {items: [2]}", 3, &console, false)
            .await
            .unwrap();
        crate::wait::any_changed(changes).await.unwrap();
        assert_eq!(card_text(&shown), "Value: 2");
        engine.line("$snapshot = PresentationWidget::new(\"Value: \", {text: $a.items.0, color: \"cyan\"})", 4, &console, false).await.unwrap();
        let Ask::Show(snapshot) = asks.try_recv().unwrap() else {
            panic!("static presentation")
        };
        assert!(
            snapshot.view.changes().is_empty(),
            "static cards create no change source"
        );
        assert!(!snapshot.drawing.done(&snapshot.view.read()));
        engine
            .line("$a = {items: [3]}", 5, &console, false)
            .await
            .unwrap();
        assert_eq!(card_text(&snapshot), "Value: 2");
        assert_eq!(card_text(&shown), "Value: 3");
        for instruction in [
            "/expand $snapshot",
            "/collapse $snapshot",
            "/hide $snapshot",
        ] {
            let respond = async {
                let Some(Ask::Present { id, reply, .. }) = asks.recv().await else {
                    panic!("presentation control")
                };
                assert_eq!(id, snapshot.id);
                reply.send(Ok(())).unwrap();
            };
            let (result, ()) =
                tokio::join!(engine.screen_instruction(instruction, &console), respond);
            result.unwrap();
        }
    }

    #[tokio::test]
    async fn a_retained_presentation_follows_a_numeric_variable_without_reexpansion() {
        use crate::console::Ask;
        let mut engine = presentation_engine(Bindings::default());
        let (console, mut asks) = Console::new(true);
        engine.line("$a = 1", 1, &console, false).await.unwrap();
        engine
            .line(
                "$demo = PresentationWidget::new(\"Value: \", {text: ref!($a), color: \"cyan\"})",
                2,
                &console,
                false,
            )
            .await
            .unwrap();
        let Ask::Show(shown) = asks.try_recv().unwrap() else {
            panic!("retained presentation")
        };
        assert_eq!(card_text(&shown), "Value: 1");
        let changes = shown.view.changes();
        engine.line("$a = 2", 3, &console, false).await.unwrap();
        crate::wait::any_changed(changes).await.unwrap();
        assert_eq!(card_text(&shown), "Value: 2");
        assert!(
            asks.try_recv().is_err(),
            "updates use the already retained widget"
        );
    }

    #[tokio::test]
    async fn retained_presentations_reuse_referenced_native_live_field_wakes() {
        use crate::console::Ask;
        use crate::value::{LiveView, Native};
        let producer = fava_live::Value::new(1_u64);
        let bindings = Bindings::default();
        bindings.bind(
            "source",
            Value::Object(std::collections::BTreeMap::from([(
                "count".to_owned(),
                Value::Native(Native::Live(LiveView::new(producer.live(), |count| {
                    Value::Number((*count).into())
                }))),
            )])),
        );
        let mut engine = presentation_engine(bindings);
        let (console, mut asks) = Console::new(true);
        engine.line("$demo = PresentationWidget::new(\"Count: \", {text: ref!($source.count), color: \"cyan\"})", 1, &console, false).await.unwrap();
        let Ask::Show(shown) = asks.try_recv().unwrap() else {
            panic!("retained presentation")
        };
        assert_eq!(card_text(&shown), "Count: 1");
        let changes = shown.view.changes();
        producer.set(2).unwrap();
        crate::wait::any_changed(changes).await.unwrap();
        assert_eq!(card_text(&shown), "Count: 2");
        assert!(
            asks.try_recv().is_err(),
            "updates reuse the existing widget"
        );
    }

    #[tokio::test]
    async fn an_unavailable_presentation_reference_draws_an_error_and_recovers_on_rebinding() {
        use crate::console::Ask;
        let mut engine = presentation_engine(Bindings::default());
        let (console, mut asks) = Console::new(true);
        engine.line("$a = 1", 1, &console, false).await.unwrap();
        engine
            .line(
                "$demo = PresentationWidget::new({text: ref!($a), color: \"cyan\"})",
                2,
                &console,
                false,
            )
            .await
            .unwrap();
        let Ask::Show(shown) = asks.try_recv().unwrap() else {
            panic!("retained presentation")
        };
        let changes = shown.view.changes();
        engine.line("drop($a)", 3, &console, false).await.unwrap();
        crate::wait::any_changed(changes).await.unwrap();
        let frame = shown.view.read();
        let error = shown.drawing.inline_snapshot(&frame).unwrap();
        assert_eq!(error.plain(), "error: $a was moved on line 3");
        assert!(
            error
                .lines(80)
                .iter()
                .flat_map(|line| &line.spans)
                .any(|span| span.style.fg == Some(ratatui::style::Color::Red))
        );
        let changes = shown.view.changes();
        engine.line("$a = 2", 4, &console, false).await.unwrap();
        crate::wait::any_changed(changes).await.unwrap();
        assert_eq!(card_text(&shown), "2");
    }

    #[tokio::test]
    async fn presentations_reject_references_to_reference_handles_or_other_presentations() {
        use crate::console::Ask;
        let mut engine = presentation_engine(Bindings::default());
        let (console, mut asks) = Console::new(true);
        engine.line("$a = 1", 1, &console, false).await.unwrap();
        engine
            .line("$reference = ref!($a)", 2, &console, false)
            .await
            .unwrap();
        let failure = engine
            .line(
                "PresentationWidget::new(ref!($reference))",
                3,
                &console,
                false,
            )
            .await
            .err()
            .unwrap();
        assert!(
            failure
                .message()
                .contains("expected text or a scalar, got a binding reference")
        );
        assert!(asks.try_recv().is_err());
        engine
            .line(
                "$demo = PresentationWidget::new(\"card\")",
                4,
                &console,
                false,
            )
            .await
            .unwrap();
        assert!(matches!(asks.try_recv().unwrap(), Ask::Show(_)));
        let failure = engine
            .line("PresentationWidget::new(ref!($demo))", 5, &console, false)
            .await
            .err()
            .unwrap();
        assert!(
            failure
                .message()
                .contains("expected text or a scalar, got PresentationWidget")
        );
        assert!(asks.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_failed_init_skips_the_startup_script_before_returning_to_the_terminal() {
        let bindings = Bindings::default();
        let (console, asks) = Console::new(true);
        let input = Script::new(std::io::Cursor::new(""), syntax::unfinished);
        let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
        let passed = drive::<Mounts>(
            None,
            init("$nobody"),
            Some(StatementFile::embedded("startup.fava", "$ran = true")),
            bindings.clone(),
            None,
            console,
        )
        .await;
        let (_, errors) = server.join().unwrap();
        assert!(
            passed,
            "a terminal returns to its prompt after init failure"
        );
        assert!(
            bindings.read("ran").is_err(),
            "the startup file must not run after failed initialization"
        );
        assert!(String::from_utf8(errors).unwrap().contains("$nobody"));
    }

    async fn play_startup(path: &Path, interactive: bool, lines: &[&str]) -> Outcome {
        let bindings = Bindings::default();
        let (console, asks) = Console::new(interactive);
        let input = Lines {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: Default::default(),
            passwords: Default::default(),
            interactive,
            asked: Arc::default(),
        };
        let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
        let passed = drive::<crate::bindings::Repl>(
            None,
            None,
            Some(StatementFile::read(path).unwrap()),
            bindings,
            None,
            console,
        )
        .await;
        let (out, err) = server.join().unwrap();
        Outcome {
            passed,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            asked: Vec::new(),
        }
    }

    #[tokio::test]
    async fn startup_aliases_run_relative_handlers_with_typed_arguments() {
        let directory = commands_dir(&[
            ("startup", r#"command!("change", "handlers/change.fava")"#),
            (
                "handlers/change",
                "$changed = $1.set_content($2)\nassert_eq!($3, \"\\$name\")",
            ),
        ]);
        let outcome = play_startup(
            &directory.join("startup.fava"),
            true,
            &[
                "$draft = EventBuilder::new().kind(9)",
                r#"/change $draft "hello world" "$name""#,
                r#"assert_eq!($changed.content, "hello world")"#,
                "assert_eq!($changed.kind, 9)",
                "assert_eq!($1, null)",
                "help!()",
            ],
        )
        .await;
        assert!(outcome.passed && outcome.err.is_empty(), "{}", outcome.err);
        assert!(
            outcome.out.contains("Client commands:\n  /change"),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn only_opted_in_aliases_receive_named_fields() {
        let directory = commands_dir(&[
            (
                "startup",
                r#"command!("fields", "fields.fava", {description: "Edit fields", arguments: "fields"})
command!("literal", "literal.fava")"#,
            ),
            ("fields", "$patch = form!(null, $1)\n$received = $patch"),
            ("literal", "$ordinary = $1"),
        ]);
        let outcome = play_startup(
            &directory.join("startup.fava"),
            true,
            &[
                r#"/fields name="My Name" some-field=value=with=equals blank="""#,
                r#"assert_eq!($received, {name: "My Name", "some-field": "value=with=equals", blank: ""})"#,
                "/fields name=First name=Second",
                r#"assert_eq!($received.name, "My Name")"#,
                "/literal name=value",
                r#"assert_eq!($ordinary, "name=value")"#,
                "/help",
            ],
        )
        .await;
        assert!(outcome.passed);
        assert_eq!(outcome.err.lines().count(), 1, "{}", outcome.err);
        assert!(
            outcome
                .err
                .contains("field `name` was supplied more than once")
        );
        assert!(outcome.out.contains("/fields   Edit fields"));
    }

    #[tokio::test]
    async fn a_cancelled_or_unchanged_form_ends_its_handler_without_a_failure() {
        use crate::console::Ask;

        let directory = commands_dir(&[
            ("startup", r#"command!("edit", "edit.fava")"#),
            (
                "edit",
                r#"$patch = form!([{key: "name", label: "Name", value: "Alice"}], null)
$published = $patch.name"#,
            ),
        ]);
        let startup = StatementFile::read(&directory.join("startup.fava")).unwrap();
        let bindings = Bindings::default();
        let (console, mut asks) = Console::new(true);
        let screen = async {
            assert!(matches!(asks.recv().await, Some(Ask::Commands(_))));
            for (answer, expected) in [
                (None, "Canceled."),
                (Some(Default::default()), "No changes."),
            ] {
                assert!(bindings.read("published").is_err());
                let Some(Ask::Line { reply, .. }) = asks.recv().await else {
                    panic!("expected the REPL prompt before editing");
                };
                reply.send(Some("/edit".into())).unwrap();
                let Some(Ask::Form { fields, reply }) = asks.recv().await else {
                    panic!("expected the form request");
                };
                assert_eq!(fields[0].value, "Alice");
                reply.send(answer).unwrap();
                let Some(Ask::Print(crate::console::Printed::Text(text))) = asks.recv().await
                else {
                    panic!("expected a readable form outcome");
                };
                assert_eq!(text.to_string(), expected);
            }
            let Some(Ask::Line { reply, .. }) = asks.recv().await else {
                panic!("the REPL must return to its prompt after the form ends");
            };
            assert!(bindings.read("published").is_err());
            reply.send(None).unwrap();
            let Some(Ask::Finish { reply }) = asks.recv().await else {
                panic!("terminal must finish cleanly");
            };
            reply.send(()).unwrap();
        };
        let (passed, ()) = tokio::join!(
            drive::<crate::bindings::Repl>(
                None,
                None,
                Some(startup),
                bindings.clone(),
                None,
                console
            ),
            screen,
        );
        assert!(passed);
    }

    #[tokio::test]
    async fn slash_help_lists_the_startup_client_aliases_in_order_and_dump() {
        let directory = commands_dir(&[
            (
                "startup",
                r#"$subject = "items"
command!("zebra", "handler.fava", "Show ${subject}")
command!("add-item", "handler.fava", "Add one item")
command!("bare", "handler.fava")"#,
            ),
            ("handler", "assert!(false)"),
        ]);
        let startup = directory.join("startup.fava");
        let outcome = play_startup(&startup, true, &["/help"]).await;
        assert!(outcome.passed && outcome.err.is_empty(), "{}", outcome.err);
        let commands =
            "Client commands:\n  /add-item  Add one item\n  /bare\n  /zebra     Show items\n";
        let shared = "\nShared commands:\n  /dump [file]  Save this run's transcript (default fava-repl-dump.txt)\n";
        assert_eq!(outcome.out, format!("{commands}{shared}"));

        let overview = play_startup(&startup, true, &["help!()"]).await;
        assert!(
            overview.passed && overview.err.is_empty(),
            "{}",
            overview.err
        );
        assert!(overview.out.contains(commands), "{}", overview.out);
    }

    #[tokio::test]
    async fn slash_help_without_a_client_reports_no_commands_at_the_terminal() {
        let directory = commands_dir(&[("startup", "")]);
        let startup = directory.join("startup.fava");
        let terminal = play_startup(&startup, true, &["/help"]).await;
        assert!(
            terminal.passed && terminal.err.is_empty(),
            "{}",
            terminal.err
        );
        assert_eq!(
            terminal.out,
            "No client commands registered.\n\nShared commands:\n  /dump [file]  Save this run's transcript (default fava-repl-dump.txt)\n"
        );
        let script = play_startup(&startup, false, &["/help"]).await;
        assert!(!script.passed);
        assert!(
            script.err.contains("a script cannot use it"),
            "{}",
            script.err
        );
    }

    #[tokio::test]
    async fn invalid_startup_aliases_leave_no_partial_client() {
        for (alias, cause) in [
            ("open", "already registered"),
            ("expand", "reserved command"),
            ("event", "reserved command"),
            ("help", "reserved command"),
        ] {
            let directory = commands_dir(&[(
                "startup",
                &format!("command!(\"open\", \"open.fava\")\ncommand!(\"{alias}\", \"open.fava\")"),
            )]);
            let startup = directory.join("startup.fava");
            let terminal = play_startup(&startup, true, &["/open"]).await;
            assert!(
                terminal.passed && terminal.err.contains(cause),
                "{}",
                terminal.err
            );
            assert!(
                terminal.err.contains("is not a terminal instruction"),
                "{}",
                terminal.err
            );
            let script = play_startup(&startup, false, &[]).await;
            assert!(
                !script.passed && script.err.contains("requires a terminal"),
                "{}",
                script.err
            );
        }
    }

    #[tokio::test]
    async fn a_mode_runs_literal_lines_with_captured_arguments_and_resumes_the_repl() {
        let directory = commands_dir(&[
            ("startup", r#"command!("chat", "modes/chat.fava")"#),
            (
                "modes/chat",
                r#"mode!({
                    prompt: "room> ",
                    on_line: $handler,
                    args: [$target],
                    view: PresentationWidget::new("live"),
                    exit: "/chat stop"
                })"#,
            ),
            (
                "modes/send",
                "$received = [$1, $2]\n$target = \"other room\"\nprint!(\"sent\") // output=true\n\"quiet result\"",
            ),
            ("modes/annotated", "\"annotated result\" // output=true"),
            ("modes/fail", "assert!(false)"),
        ]);
        let outcome = play_startup(
            &directory.join("startup.fava"),
            true,
            &[
                "$target = \"first room\"",
                "$handler = \"send.fava\"",
                "/chat",
                "first line",
                "  /raw # $name  ",
                "/chat stop",
                r#"assert_eq!($received, ["  /raw # $name  ", "first room"])"#,
                "$target = \"first room\"",
                "/chat",
                "/help",
                "/chat stop",
                r#"assert_eq!($received, ["/help", "first room"])"#,
                "assert_eq!($1, null)",
                "$handler = \"annotated.fava\"",
                "/chat",
                "test annotated result",
                "/chat stop",
                "$handler = \"fail.fava\"",
                "/chat",
                "test handler failure",
                "/chat stop",
                "assert_eq!($1, null)",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.err.contains("fail.fava line 1: assertion failed"),
            "{}",
            outcome.err
        );
        assert_eq!(outcome.err.lines().count(), 1, "{}", outcome.err);
        assert!(outcome.out.contains("sent"), "{}", outcome.out);
        assert!(!outcome.out.contains("quiet result"), "{}", outcome.out);
        assert!(
            outcome.out.contains("\"annotated result\""),
            "{}",
            outcome.out
        );
    }

    #[tokio::test]
    async fn terminal_eof_waits_for_mode_teardown_before_finishing() {
        use crate::console::Ask;

        let directory = commands_dir(&[(
            "startup",
            r#"mode!({prompt: "room> ", on_line: "send.fava", args: [],
                view: PresentationWidget::new("live"), exit: "/stop"})"#,
        )]);
        let startup = StatementFile::read(&directory.join("startup.fava")).unwrap();
        let (console, mut asks) = Console::new(true);
        let screen = async {
            let Some(Ask::ShowMode(_)) = asks.recv().await else {
                panic!("startup must attach a mode view");
            };
            let Some(Ask::ModeLine { prompt, reply }) = asks.recv().await else {
                panic!("mode must ask for literal input");
            };
            assert_eq!(prompt, "room> ");
            reply.send(None).unwrap();
            let Some(Ask::ClearMode { reply }) = asks.recv().await else {
                panic!("EOF must detach the mode view");
            };
            reply.send(()).unwrap();
            let Some(Ask::Finish { reply }) = asks.recv().await else {
                panic!("terminal must finish after detaching the mode");
            };
            reply.send(()).unwrap();
        };
        let (passed, ()) = tokio::join!(
            drive::<crate::bindings::Repl>(
                None,
                None,
                Some(startup),
                Bindings::default(),
                None,
                console
            ),
            screen,
        );
        assert!(passed);
    }

    #[tokio::test]
    async fn interactive_statement_failure_keeps_exit_hooks_until_eof() {
        let directory = commands_dir(&[("clean", "$cleaned = true\n")]);
        let bindings = Bindings::default();
        let outcome = play_full::<Mounts>(
            None,
            Some(directory),
            bindings.clone(),
            true,
            &[
                "$cleaned = false",
                "hook!(\"on_exit\", \"clean\")",
                "assert_eq!(1, 2)",
                "assert_eq!($cleaned, false)",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.err, "error: expected 2, got 1\n");
        assert_eq!(bindings.read("cleaned").unwrap().to_json(), true);
    }

    #[tokio::test]
    async fn cancelling_a_running_command_runs_exit_hooks_after_its_frame_is_dropped() {
        use crate::console::Ask;
        let directory = commands_dir(&[
            ("blocked", "help!() // output=true\nhang::forever()\n"),
            ("clean", "$cleaned = $1\n"),
        ]);
        let bindings = Bindings::default();
        bindings.bind("1", Value::Text("caller".into()));
        let (console, mut asks) = Console::new(true);
        let mut lines = [
            "hook!(\"on_exit\", \"clean\", \"captured\")",
            "run!(\"blocked\", \"inner\")",
        ]
        .into_iter();
        let server = async {
            while let Some(ask) = asks.recv().await {
                match ask {
                    Ask::Line { reply, .. } => {
                        let _ = reply.send(lines.next().map(str::to_owned));
                    }
                    Ask::Print(crate::console::Printed::Help(_)) => console.interrupt(),
                    Ask::Finish { reply } => {
                        let _ = reply.send(());
                        break;
                    }
                    _ => panic!("unexpected console request"),
                }
            }
        };
        let (passed, ()) = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            tokio::join!(
                drive::<Mounts>(
                    None,
                    None,
                    None,
                    bindings.clone(),
                    Some(directory),
                    console.clone()
                ),
                server
            )
        })
        .await
        .expect("cancellation reaches cleanup without waiting for the statement deadline");
        assert!(!passed);
        assert_eq!(console.exit_status(), Some(130));
        assert_eq!(bindings.read("cleaned").unwrap().to_json(), "captured");
        assert_eq!(bindings.read("1").unwrap().to_json(), "caller");
    }

    #[tokio::test]
    async fn a_command_reads_the_callers_variables_as_they_are_at_each_call() {
        let directory = commands_dir(&[("greet", "\"hello ${hello}, ${1}\"\n")]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$hello = \"world\"",
                "run!(\"greet\", \"bob\") // input=true output=true",
                "$hello = \"nicer bob\"",
                "$full = run!(\"greet\", \"sam\")",
                "assert_eq!($full, \"hello nicer bob, sam\")",
                "assert_eq!($1, null)",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // The unbound call shows its result once, through the caller's ordinary printing.
        assert!(
            outcome
                .out
                .contains("> run!(\"greet\", \"bob\")\n\"hello world, bob\"\n"),
            "{}",
            outcome.out
        );
        assert_eq!(outcome.out.matches("hello world, bob").count(), 1);
    }

    #[tokio::test]
    async fn arguments_are_real_values_and_the_callers_are_restored_after_nested_calls() {
        let directory = commands_dir(&[
            ("fields", "\"${1.name}/${2}/${3}\"\n"),
            ("inner", "\"${1}/${2}\"\n"),
            (
                "outer",
                "$__inner = run!(\"inner\", \"from-outer\")\n$counter = 5\n\"${1}/${2}\"\n",
            ),
        ]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$a = run!(\"fields\", { name: \"alice\" }, \"b\")",
                "assert_eq!($a, \"alice/b/null\")",
                "$r = run!(\"outer\", \"x\", \"y\")",
                // `outer` still has its own `$1` and `$2` after the nested call took `$1` alone.
                "assert_eq!($r, \"x/y\")",
                "assert_eq!($__inner, \"from-outer/null\")",
                // Ordinary assignments of a command persist; its arguments do not.
                "assert_eq!($counter, 5)",
                "assert_eq!($1, null)",
                "assert_eq!($2, null)",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_failing_nested_command_names_the_call_chain_and_leaves_no_arguments_behind() {
        let directory = commands_dir(&[
            ("a", "# calls b\nrun!(\"b\", \"from-a\")\n\"unreached\"\n"),
            ("b", "$__b = \"set\"\n\n$nobody\n"),
        ]);
        let outcome = play_commands::<Mounts>(
            &directory,
            true,
            &[
                "run!(\"a\", \"arg\")",
                "assert_eq!($1, null)",
                "assert_eq!($__b, \"set\")",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.err,
            format!(
                "error: {} line 2: {} line 3: `$nobody` is not bound\n",
                file_of(&directory, "a"),
                file_of(&directory, "b")
            )
        );
        // A script says where the call is too.
        let outcome = play_commands::<Mounts>(&directory, false, &["run!(\"a\", \"arg\")"]).await;
        assert!(
            outcome.err.starts_with(&format!(
                "line 1: {} line 2: {} line 3: ",
                file_of(&directory, "a"),
                file_of(&directory, "b")
            )),
            "{}",
            outcome.err
        );
        // A bundled command is named as bundled.
        let outcome = play_init::<Mounts>(
            None,
            Bindings::default(),
            false,
            &["run!(\"plain-sqlite\")"],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome
                .err
                .starts_with("line 1: plain-sqlite.fava (bundled) line 2: "),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_native_value_a_command_returns_or_is_given_follows_rust_ownership() {
        let directory = commands_dir(&[
            (
                "sub",
                "$__sub = $fava.subscribe({\"kinds\": [1]}).start()\n$__sub\n",
            ),
            ("take", "$1\n"),
        ]);
        // The command returns its subscription: the caller owns it, and the command's variable
        // that held it is moved, on the caller's line that bound it, as inlining would move it.
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$sub = run!(\"sub\")",
                "assert_eq!($sub.event_count, 0)",
                "$__sub",
            ],
        )
        .await;
        assert!(
            outcome
                .err
                .starts_with("line 3: $__sub was moved on line 1"),
            "{}",
            outcome.err
        );
        // An unbound `run!` only shows the value, as the bare `$__sub` typed inline would: the
        // command's variable keeps what it holds.
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &["run!(\"sub\")", "assert_eq!($__sub.event_count, 0)"],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // A subscription passed in is moved into the call on the caller's line, and the command
        // gives it back as the returned value.
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$sub = run!(\"sub\")",
                "$kept = run!(\"take\", $sub)",
                "assert_eq!($kept.event_count, 0)",
                "assert_eq!($1, null)",
                "$sub",
            ],
        )
        .await;
        assert!(
            outcome.err.starts_with("line 5: $sub was moved on line 2"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("assert"), "{}", outcome.err);
        // A `Clone` value is copied into the call.
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$k = LocalSigner::generate()",
                "$same = run!(\"take\", $k)",
                "assert_eq!($same.public_key(), $k.public_key())",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // The same variable twice is refused before anything moves, and a command that does not
        // exist moves nothing.
        let outcome = play_commands::<Mounts>(
            &directory,
            true,
            &[
                "$sub = run!(\"sub\")",
                "run!(\"take\", [$sub], $sub)",
                "run!(\"nobody\", $sub)",
                "assert_eq!($sub.event_count, 0)",
            ],
        )
        .await;
        assert!(
            outcome.err.contains("$sub is moved more than once"),
            "{}",
            outcome.err
        );
        assert!(
            outcome.err.contains("no command `nobody`"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("was moved"), "{}", outcome.err);
        assert!(!outcome.err.contains("assert"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_command_returns_its_last_value_and_renders_only_selected_statements() {
        let directory = commands_dir(&[
            ("multi", "\"first\"\n$x = \"second\"\n$x\n"),
            (
                "ops",
                "assert_eq!(1, 1)\nhelp!(fava::SubscribeBuilder) // output=true\n\"ok\"\n",
            ),
            ("bad", "assert_eq!(1, 2)\n\"unreached\"\n"),
            ("ends_bound", "$y = \"bound\"\n"),
        ]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "run!(\"multi\") // input=true output=true",
                "assert_eq!($x, \"second\") // input=true output=true",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> run!(\"multi\")\n\"second\"\n> assert_eq!($x, \"second\")\n\"second\"\n"
        );
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$r = run!(\"ops\")",
                "$e = run!(\"ends_bound\")",
                "assert_eq!($e, null)",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains(
                "pub fn with_session(self, session: impl Into<Session>) -> SubscribeBuilder"
            ),
            "{}",
            outcome.out
        );
        assert!(!outcome.out.contains("\n1\n"), "{}", outcome.out);
        let outcome = play_commands::<Mounts>(&directory, false, &["run!(\"bad\")"]).await;
        assert!(
            outcome.err.starts_with(&format!(
                "line 1: {} line 1: expected 2, got 1",
                file_of(&directory, "bad")
            )),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("unreached"), "{}", outcome.out);
    }

    #[tokio::test]
    async fn a_user_file_overrides_the_bundled_command_and_a_slash_names_a_subdirectory() {
        let directory = commands_dir(&[
            ("plain", "\"custom ${1}\"\n"),
            ("profiles/alice", "\"alice says ${1}\"\n"),
        ]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$a = run!(\"plain\", \"bob\")",
                "assert_eq!($a, \"custom bob\")",
                "$b = run!(\"profiles/alice\", \"hi\")",
                "assert_eq!($b, \"alice says hi\")",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // A directory with no file of the name leaves the bundled command.
        let other = commands_dir(&[("unrelated", "1\n")]);
        let outcome = play_commands::<Mounts>(
            &other,
            false,
            &[
                "$a = run!(\"plain\")",
                "assert_eq!($fava.current_pubkey(), null)",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = play_commands::<Mounts>(&other, false, &["run!(\"nope\")"]).await;
        assert!(
            outcome.err.contains(&format!(
                "no command `nope`: there is no {}",
                file_of(&other, "nope")
            )),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn dollar_signs_in_a_shell_command_stay_the_shell_s_and_braces_interpolate() {
        let directory = commands_dir(&[(
            "shell",
            "$__shell = cmd!(\"echo \\\"<$1>\\\"\")\ncmd!(\"echo ${1}\")\n",
        )]);
        let outcome = play_commands::<Mounts>(
            &directory,
            false,
            &[
                "$r = run!(\"shell\", \"bob\")",
                "assert_eq!($r, \"bob\")",
                "assert_eq!($__shell, \"<>\")",
            ],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    /// An app with a function that takes 20 s and the one that never finishes.
    struct Naps;

    impl App for Naps {
        fn modules() -> Vec<Module> {
            use crate::bindings::params;
            use crate::module::{Failure, Function};
            vec![
                Module::new("naps").function(Function::asynchronous(
                    "twenty",
                    None,
                    params![],
                    "pub async fn twenty()",
                    "Takes 20 s.",
                    |_| async {
                        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                        Ok::<_, Failure>(Value::Null)
                    },
                )),
                hang(),
            ]
        }
    }

    #[tokio::test(start_paused = true)]
    async fn each_statement_of_a_command_has_its_own_deadline() {
        let directory = commands_dir(&[
            ("naps", "naps::twenty()\nnaps::twenty()\n\"rested\"\n"),
            ("stuck", "naps::twenty()\nhang::forever()\n\"unreached\"\n"),
        ]);
        // Two statements of 20 s run past 30 s in all, and each is within its own.
        let outcome = play_commands::<Naps>(
            &directory,
            false,
            &["$r = run!(\"naps\")", "assert_eq!($r, \"rested\")"],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = play_commands::<Naps>(&directory, false, &["run!(\"stuck\")", "$fava"]).await;
        assert!(
            outcome.err.starts_with(&format!(
                "line 1: {} line 2: did not finish within the 30 s command deadline",
                file_of(&directory, "stuck")
            )),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("unreached"), "{}", outcome.out);
    }

    #[tokio::test]
    async fn live_and_static_profile_widgets_mount_present_and_warn_when_unbound() {
        use crate::console::Ask;
        use crate::widget::{Presentation, Pulse};

        let bindings = Bindings::default();
        bindings.bind("fava", fresh_fava());
        let mut engine = presentation_engine(bindings);
        let (console, mut asks) = Console::new(true);

        engine
            .line(
                "$alice = LocalSigner::generate().public_key()",
                1,
                &console,
                false,
            )
            .await
            .unwrap();

        // Bound live profile mounts a widget immediately even while its snapshot is `None`.
        let reply = engine
            .line(
                "$p = $fava.profile($alice).start().live()",
                2,
                &console,
                false,
            )
            .await
            .unwrap();
        assert!(matches!(reply, crate::run::Reply::Silent));
        let Some(Ask::Show(shown)) = asks.recv().await else {
            panic!("bound `$fava.profile($alice).start().live()` must mount a widget");
        };
        assert_eq!(shown.name, "$p");
        let frame = shown.view.read();
        let chip: String = shown
            .drawing
            .chip(&frame, Pulse::new(std::time::Duration::ZERO))
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect();
        assert!(
            chip.starts_with("◌ npub1"),
            "unexpected waiting chip: {chip}"
        );
        assert!(!shown.drawing.done(&frame));
        assert!(shown.drawing.ends_when_dropped());

        // `/expand`, `/collapse`, and `/hide` work on the live profile widget.
        for (command, expected) in [
            ("/expand $p", Presentation::Expanded),
            ("/collapse $p", Presentation::Collapsed),
            ("/hide $p", Presentation::Hidden),
        ] {
            let server = async {
                let Some(Ask::Present {
                    id,
                    presentation,
                    reply,
                }) = asks.recv().await
                else {
                    panic!("{command} must send Ask::Present");
                };
                assert_eq!(id, shown.id);
                assert_eq!(presentation, expected);
                reply.send(Ok(())).unwrap();
            };
            let (result, ()) = tokio::join!(engine.screen_instruction(command, &console), server);
            result.unwrap();
        }

        // Unbound `$fava.profile($alice).start().live()` prints the dropped hint and mounts no widget.
        let unbound = engine
            .line("$fava.profile($alice).start().live()", 3, &console, false)
            .await
            .unwrap();
        match unbound {
            crate::run::Reply::Json { shown, note } => {
                assert_eq!(shown, serde_json::Value::Null);
                assert_eq!(note.as_deref(), Some("dropped: assign it to keep it open"));
            }
            _ => panic!("expected JSON reply with dropped hint"),
        }
        assert!(asks.try_recv().is_err());

        // Static `Profile` bound to a variable mounts `ProfileCard` and supports `/expand`..`/hide`.
        let reply = engine
            .line(
                "$s = Profile::new().set_name(\"alice\").set_display_name(\"Alice Smith\").set_nip05(\"example.com\").set_about(\"Bio\").set(\"pronouns\", \"she/her\").created_at(42)",
                4,
                &console,
                false,
            )
            .await
            .unwrap();
        assert!(matches!(reply, crate::run::Reply::Silent));
        let Some(Ask::Show(static_shown)) = asks.recv().await else {
            panic!("bound static `Profile` must mount a widget");
        };
        assert_eq!(static_shown.name, "$s");
        let static_frame = static_shown.view.read();
        let static_chip: String = static_shown
            .drawing
            .chip(&static_frame, Pulse::new(std::time::Duration::ZERO))
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect();
        assert_eq!(static_chip, "● Alice Smith");
        assert!(!static_shown.drawing.done(&static_frame));
        assert!(!static_shown.drawing.ends_when_dropped());

        for (command, expected) in [
            ("/expand $s", Presentation::Expanded),
            ("/collapse $s", Presentation::Collapsed),
            ("/hide $s", Presentation::Hidden),
        ] {
            let server = async {
                let Some(Ask::Present {
                    id,
                    presentation,
                    reply,
                }) = asks.recv().await
                else {
                    panic!("{command} must send Ask::Present");
                };
                assert_eq!(id, static_shown.id);
                assert_eq!(presentation, expected);
                reply.send(Ok(())).unwrap();
            };
            let (result, ()) = tokio::join!(engine.screen_instruction(command, &console), server);
            result.unwrap();
        }

        // Unbound static `Profile` prints JSON without a dropped warning.
        let unbound_static = engine
            .line("Profile::new().set_name(\"Bob\")", 5, &console, false)
            .await
            .unwrap();
        match unbound_static {
            crate::run::Reply::Json { note, .. } => assert!(note.is_none(), "{note:?}"),
            _ => panic!("expected JSON reply"),
        }
        assert!(asks.try_recv().is_err());

        // Exercise full `Profile` reader and constructor bindings (`Profile::from`).
        for (line_no, statement) in [
            (6, "assert_eq!($s.name_to_show(), \"Alice Smith\")"),
            (7, "assert_eq!($s.name(), \"alice\")"),
            (8, "assert_eq!($s.display_name(), \"Alice Smith\")"),
            (9, "assert_eq!($s.nip05(), \"_@example.com\")"),
            (10, "assert_eq!($s.about(), \"Bio\")"),
            (11, "assert_eq!($s.get(\"pronouns\"), \"she/her\")"),
            (
                12,
                "$ev = EventBuilder::new().kind(0).set_content(\"{\\\"name\\\":\\\"Carol\\\",\\\"website\\\":\\\"https://carol.example\\\",\\\"picture\\\":\\\"https://carol.example/p.png\\\",\\\"banner\\\":\\\"https://carol.example/b.png\\\",\\\"lud16\\\":\\\"carol@ln.example\\\"}\").finalize($alice)",
            ),
            (13, "$from_ev = Profile::from($ev)"),
            (14, "assert_eq!($from_ev.name(), \"Carol\")"),
            (
                15,
                "assert_eq!($from_ev.website(), \"https://carol.example\")",
            ),
            (
                16,
                "assert_eq!($from_ev.picture(), \"https://carol.example/p.png\")",
            ),
            (
                17,
                "assert_eq!($from_ev.banner(), \"https://carol.example/b.png\")",
            ),
            (18, "assert_eq!($from_ev.lud16(), \"carol@ln.example\")"),
        ] {
            engine
                .line(statement, line_no, &console, true)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn fava_builder_auth_policies_chains_prepared_policies_and_is_cloneable() {
        let outcome = script(&[
            "$auth = AuthPrompt::new()",
            "assert_eq!($auth.pending_count, 0)",
            "assert_eq!($auth.pending, [])",
            "assert_eq!($auth.history, [])",
            "$accept = AcceptUserRelays::prepare()",
            "$prompt_policy = $auth.policy()",
            "$decline = Decline::prepare()",
            "$cache = EventStore::new(MemoryStoreBackend::new(100))",
            "$built = Fava::builder(MemoryPublicationStore::new(), $cache, FavaRelayPools::builder(WebSocketTransport::new())).auth_policies([$accept, $prompt_policy, $decline]).build()",
            "assert_eq!($built, \"Fava\")",
            "$built2 = Fava::builder(MemoryPublicationStore::new(), $cache, FavaRelayPools::builder(WebSocketTransport::new())).auth_policies([AcceptUserRelays::prepare(), $auth.policy(), Decline::prepare()]).build()",
            "assert_eq!($built2, \"Fava\")",
            "assert_eq!($accept, \"PreparedAuthPolicy\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn auth_prompt_wait_and_decision_methods_work_in_scripts() {
        use fava::Session;
        use fava_live::Value as LiveValue;
        use fava_relay::{AuthenticationChallenge, AuthenticationDecision};
        use fava_test_support::TestAccount;

        let alice = TestAccount::new("repl-auth-alice");
        let alice_pk = alice.public_key();
        let session = LiveValue::new(Some(Session::from(alice.signer())));
        let (prompt_value, policy) = crate::bindings::test_auth_prompt(session.live());
        let bindings = Bindings::default();
        bindings.bind("auth", prompt_value);

        let policy_bg = Arc::clone(&policy);

        let challenge_task = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let first = policy_bg
                .decide(AuthenticationChallenge {
                    relay: "wss://signed.example".parse().unwrap(),
                    challenge: "ch-1".into(),
                    account: Some(alice_pk),
                })
                .await;
            let second = policy_bg
                .decide(AuthenticationChallenge {
                    relay: "wss://anon.example".parse().unwrap(),
                    challenge: "ch-2".into(),
                    account: None,
                })
                .await;
            let third = policy_bg
                .decide(AuthenticationChallenge {
                    relay: "wss://deny.example".parse().unwrap(),
                    challenge: "ch-3".into(),
                    account: None,
                })
                .await;
            let fourth = policy_bg
                .decide(AuthenticationChallenge {
                    relay: "wss://pass.example".parse().unwrap(),
                    challenge: "ch-4".into(),
                    account: None,
                })
                .await;
            (first, second, third, fourth)
        });

        let outcome = play_in::<Mounts>(
            bindings,
            false,
            &[
                "$bob = LocalSigner::generate()",
                "wait!($auth.pending_count == 1)",
                "assert_eq!($auth.pending.0.id, 1)",
                "assert_eq!($auth.pending.0.relay, \"wss://signed.example\")",
                "assert_eq!($auth.pending.0.has_signer, true)",
                "$auth.approve(1)",
                "wait!($auth.pending_count == 1)",
                "assert_eq!($auth.pending.0.id, 2)",
                "assert_eq!($auth.pending.0.has_signer, false)",
                "$missing = $auth.approve(2)",
                "assert_eq!($missing.error, true)",
                "assert_eq!($auth.pending_count, 1)",
                "$auth.approve_as(2, $bob)",
                "wait!($auth.pending_count == 1)",
                "assert_eq!($auth.pending.0.id, 3)",
                "$auth.decline(3)",
                "wait!($auth.pending_count == 1)",
                "assert_eq!($auth.pending.0.id, 4)",
                "$auth.pass(4)",
                "assert_eq!($auth.pending_count, 0)",
                "assert_eq!($auth.history.count, 4)",
                "assert_eq!($auth.history.0.decision, \"approved\")",
                "assert_eq!($auth.history.1.decision, \"approved\")",
                "assert_eq!($auth.history.2.decision, \"declined\")",
                "assert_eq!($auth.history.3.decision, \"passed\")",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);

        let (first, second, third, fourth) = challenge_task.await.unwrap();
        assert!(matches!(
            first,
            Some(AuthenticationDecision::Authenticate { signer }) if signer.public_key() == alice_pk
        ));
        assert!(matches!(
            second,
            Some(AuthenticationDecision::Authenticate { .. })
        ));
        assert!(matches!(third, Some(AuthenticationDecision::Decline)));
        assert!(fourth.is_none());
    }
}
