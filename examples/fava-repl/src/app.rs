//! What a session mounts and how its `Fava` is completed (`docs/specs/e2e-apps.md`, A72, A86):
//! `fava-repl` mounts every module; the engine's tests mount their own.

use std::error::Error;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava::Fava;
use fava_transport_websocket::WebSocketTransport;

use crate::complete::LanguageCompleter;
use crate::console::{Console, Script, serve_input};
use crate::engine::{Bindings, Engine};
use crate::module::{Module, Registry, Session, State};
use crate::run::{drive, execute};
use crate::settings::{
    Origin, Raw, RawEventCache, RawRouter, RawRouters, RouterOptions, Settings,
    default_config_path, read_config,
};
use crate::value::{ReplFava, Value};
use crate::{screen, syntax};

/// What a session mounts and how its `Fava` is completed.
pub trait App: 'static {
    /// The modules whose items are in scope by their bare name and by `Path::`. Every module's types keep their methods
    /// callable whether it is mounted or not.
    fn modules() -> Vec<Module>;

    /// Completes the session's `Fava` while it is built, and keeps in `state` what the app's
    /// module functions read through `Call::state`. `routers` is what the session's settings
    /// install (the flags, the config file or `setup!`). The default keeps the `Fava` unchanged
    /// and the state empty. A module function reaches the `Fava` and the event cache
    /// through `Call::fava` and `Call::event_cache`, so neither needs keeping.
    fn configure(
        fava: ReplFava,
        _routers: &RouterOptions,
        _state: &mut State,
    ) -> Result<ReplFava, Box<dyn Error>> {
        Ok(fava)
    }

    /// The variables bound when the session starts, besides `$fava`, for the `Fava` `configure`
    /// returned. The default binds none.
    fn predefined(_fava: &ReplFava, _routers: &RouterOptions) -> Vec<(&'static str, Value)> {
        Vec::new()
    }
}

/// Assembles the session's `Fava` through its normal construction path. Call it within Tokio:
/// fava2 starts its tasks when it is built.
pub(crate) fn engine<A: App>(
    bindings: Bindings,
    settings: &Settings,
) -> Result<Engine, Box<dyn Error>> {
    let routers = &settings.routers;
    let event_cache = settings.open_event_cache()?;
    let fava = Fava::new(
        MemoryPublicationStore::new(),
        Arc::clone(&event_cache),
        Arc::new(WebSocketTransport::new()),
    )?;
    let mut state = State::default();
    let fava = A::configure(ReplFava::new(fava), routers, &mut state)?;
    for (name, value) in A::predefined(&fava, routers) {
        bindings.bind(name, value);
    }
    Ok(Engine::new(
        Arc::new(Session {
            fava,
            event_cache,
            state,
        }),
        Arc::new(Registry::new(A::modules())),
        bindings,
    ))
}

const USAGE: &str = "usage: fava-repl [-c <config>] [--var <name>=<text>]...
                 [--event-cache <path>] [--routers <list>]
                 [--app-router-relay <url>]... [--outbox-router-relay <url>]...
                 [--fallback-router-relay <url>]...

Reads fava calls from a terminal, or runs standard input as a script.

The session is chosen once. With no flag, it comes from the config file
($XDG_CONFIG_HOME/fava-repl/config.toml, else ~/.config/fava-repl/config.toml) if there is one.
A script's first statement `setup!({ .. })` chooses it instead; help!() shows it.

  -c <config>                      read this config file instead (it has to exist)
  --var <name>=<text>              bind $<name> to the text before the first statement
                                   (repeatable)
  --event-cache <path>             keep the event cache in this SQLite file (default: in memory)
  --routers <list>                 install these routers, comma-separated from app, outbox and
                                   fallback; each is defined as $app_router, $outbox_router or
                                   $fallback_router (default: none)
  --app-router-relay <url>         install the app router with this relay, which every read and
                                   publication also goes to (repeatable)
  --outbox-router-relay <url>      install the outbox router with this indexer (repeatable)
  --fallback-router-relay <url>    install the fallback router with this relay (repeatable)

--event-cache, --routers and the three --<router>-router-relay flags choose the session
themselves, so they cannot go with -c or `setup!`.
Routers run in the order app, outbox, fallback, whatever the order of the flags.";

/// What the command line says: where the session's settings come from, and the variables bound
/// before the first statement.
#[derive(Debug)]
struct Launch {
    origin: Origin,
    vars: Vec<(String, String)>,
}

/// Reads the command line. An empty error is a request for the usage.
fn launch(mut args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let mut config: Option<PathBuf> = None;
    let mut vars: Vec<(String, String)> = Vec::new();
    let mut chosen = Raw::default();
    let mut session_flag: Option<String> = None;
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
                if ["fava", "app_router", "outbox_router", "fallback_router"].contains(&name) {
                    return Err(format!("--var {name}: `${name}` is the session's own"));
                }
                if vars.iter().any(|(bound, _)| bound == name) {
                    return Err(format!("--var {name} is given twice"));
                }
                vars.push((name.to_owned(), text.to_owned()));
            }
            "--event-cache" => {
                if chosen.event_cache.is_some() {
                    return Err("--event-cache is given twice".to_owned());
                }
                let path = args.next().ok_or("--event-cache needs a path")?;
                chosen.event_cache = Some(RawEventCache {
                    adapter: Some("sqlite".to_owned()),
                    path: Some(path),
                });
                session_flag.get_or_insert(arg);
            }
            "--routers" => {
                let list = args.next().ok_or("--routers needs a list")?;
                let routers = chosen.routers.get_or_insert_with(RawRouters::default);
                for name in list.split(',') {
                    match name {
                        "app" => routers.app.get_or_insert_with(RawRouter::default),
                        "outbox" => routers.outbox.get_or_insert_with(RawRouter::default),
                        "fallback" => routers.fallback.get_or_insert_with(RawRouter::default),
                        other => {
                            return Err(format!(
                                "--routers {list}: `{other}` is not app, outbox or fallback"
                            ));
                        }
                    };
                }
                session_flag.get_or_insert(arg);
            }
            "--app-router-relay" | "--outbox-router-relay" | "--fallback-router-relay" => {
                let url = args.next().ok_or(format!("{arg} needs a url"))?;
                let routers = chosen.routers.get_or_insert_with(RawRouters::default);
                let router = match arg.as_str() {
                    "--app-router-relay" => &mut routers.app,
                    "--outbox-router-relay" => &mut routers.outbox,
                    _ => &mut routers.fallback,
                };
                router
                    .get_or_insert_with(RawRouter::default)
                    .relays
                    .push(url);
                session_flag.get_or_insert(arg);
            }
            "-h" | "--help" => return Err(String::new()),
            _ => return Err(format!("unexpected argument `{arg}`")),
        }
    }
    let origin = match (config, session_flag) {
        (Some(_), Some(flag)) => {
            return Err(format!("-c and {flag} both choose the session: give one"));
        }
        (Some(path), None) => Origin::Config(read_config(&path)?),
        (None, Some(_)) => Origin::Flags(chosen.into_settings()?),
        (None, None) => Origin::Open {
            config: default_config_path(),
        },
    };
    Ok(Launch { origin, vars })
}

/// Runs the REPL on standard input and returns the exit status.
///
/// A terminal runs interactively. Any other input runs as a script: each statement is echoed, and
/// the run stops at the first failure.
pub fn run<A: App>() -> ExitCode {
    let Launch { origin, vars } = match launch(std::env::args().skip(1)) {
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
    let interactive = io::stdin().is_terminal();
    execute(async {
        let (console, asks) = Console::new(interactive);
        let screen = if interactive {
            let registry = Arc::new(Registry::new(A::modules()));
            let completer = LanguageCompleter::new(registry, bindings.clone());
            Some(tokio::spawn(screen::serve(asks, completer)))
        } else {
            let script = Script::new(io::BufReader::new(io::stdin()), syntax::unfinished);
            std::thread::spawn(move || serve_input(script, io::stdout(), io::stderr(), asks));
            None
        };
        // fava2 starts its tasks when it is built, so it is built on the runtime.
        let mut passed = drive::<A>(origin, bindings, console).await;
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
        passed
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;
    use crate::console::Input;
    use crate::settings::EventCacheChoice;

    pub(crate) struct Mounts;

    impl App for Mounts {
        fn modules() -> Vec<Module> {
            vec![
                crate::bindings::fava(),
                crate::bindings::fava_signer_local(),
                crate::bindings::fava_event_builder(),
                crate::bindings::fava_primitives(),
                crate::bindings::fava_routing(),
                crate::bindings::fava_router_app(),
                crate::bindings::fava_router_outbox(),
                crate::bindings::fava_router_fallback(),
                crate::bindings::fava_event_store(),
                crate::bindings::fava_event_store_memory(),
                crate::bindings::fava_event_store_sqlite(),
                crate::bindings::fava_transport_websocket(),
                crate::bindings::e2e_support(),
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

    /// Plays a session of app `A` whose variables start as `bindings`.
    pub(crate) async fn play_in<A: App>(
        bindings: Bindings,
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        play_origin::<A>(
            Origin::Open { config: None },
            bindings,
            interactive,
            lines,
            answers,
            passwords,
        )
        .await
    }

    /// Plays a session of app `A` that flags asked to install `routers`.
    pub(crate) async fn play_routed<A: App>(
        routers: &RouterOptions,
        bindings: Bindings,
        interactive: bool,
        lines: &[&str],
        answers: &[&str],
        passwords: &[&str],
    ) -> Outcome {
        let flags = Origin::Flags(Settings {
            routers: routers.clone(),
            ..Settings::default()
        });
        play_origin::<A>(flags, bindings, interactive, lines, answers, passwords).await
    }

    /// Plays a session of app `A` whose settings come from `origin`.
    pub(crate) async fn play_origin<A: App>(
        origin: Origin,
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
        let passed = drive::<A>(origin, bindings, console).await;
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
    async fn a_passing_script_echoes_each_statement_and_prints_each_result() {
        let outcome = script(&[
            "# a comment",
            "",
            "$d = EventBuilder::new().kind(1).set_content(\"hi\")",
            "assert_eq!($d.kind, 1)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> $d = EventBuilder::new().kind(1).set_content(\"hi\")\n\
             {\"content\":\"hi\",\"created_at\":null,\"id\":null,\"kind\":1,\"pubkey\":null,\"sig\":null,\"tags\":[]}\n\
             > assert_eq!($d.kind, 1)\n1\n"
        );
    }

    #[tokio::test]
    async fn a_by_value_method_prints_the_new_value_and_leaves_the_variable() {
        let outcome = script(&[
            "$d = EventBuilder::new()",
            "$d.kind(1)",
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
        let outcome = script(&["$x = fava_nope::OutboxRouter::new()"]).await;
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
            "$d = {\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n}",
            "assert_eq!($d.b.0, 2)",
            "$x = {\n \"k\": $nobody\n}",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(outcome.err.starts_with("line 9:"), "{}", outcome.err);
        assert!(outcome.out.contains("> $d = {\n> "));
    }

    #[tokio::test]
    async fn a_person_is_asked_for_a_missing_argument_and_a_script_fails() {
        let outcome = play(true, &["$d = EventBuilder::new().kind()"], &["1"], &[]).await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, ["kind: impl Into<Kind>"]);
        assert!(outcome.out.contains("\"kind\":1"), "{}", outcome.out);
        let outcome = script(&["EventBuilder::new().kind()"]).await;
        assert!(
            outcome
                .err
                .contains("missing argument `kind: impl Into<Kind>`"),
            "{}",
            outcome.err
        );
        assert!(outcome.asked.is_empty());
    }

    #[tokio::test]
    async fn help_lists_forms_modules_and_items() {
        let outcome = script(&[
            "help!()",
            "help!(fava::SubscribeBuilder)",
            "help!($fava)",
            "help!(PublishBuilder)",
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
                "help!(counting)",
                "help!($c)",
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

    struct Greeting(&'static str);

    struct Configured;

    impl App for Configured {
        fn modules() -> Vec<Module> {
            use crate::bindings::params;
            use crate::module::Function;
            use crate::value::Value;
            vec![
                Module::new("configured")
                    .function(Function::sync(
                        "greeting",
                        None,
                        params![],
                        "pub fn greeting() -> String",
                        "What configure kept.",
                        |call| Ok(Value::Text(call.state::<Greeting>()?.0.to_owned())),
                    ))
                    .function(Function::sync(
                        "missing",
                        None,
                        params![],
                        "pub fn missing() -> String",
                        "Reads state configure never kept.",
                        |call| Ok(Value::Text(call.state::<u8>()?.to_string())),
                    ))
                    .function(Function::sync(
                        "cached",
                        None,
                        params![],
                        "pub fn cached() -> usize",
                        "How many events the session's cache holds.",
                        |call| {
                            Ok(Value::Number(
                                call.event_cache()
                                    .query(
                                        &[fava_primitives::FilterSnapshot::new().limit(usize::MAX)],
                                        None,
                                    )
                                    .len()
                                    .into(),
                            ))
                        },
                    )),
            ]
        }

        fn configure(
            fava: ReplFava,
            _routers: &RouterOptions,
            state: &mut State,
        ) -> Result<ReplFava, Box<dyn Error>> {
            state.set(Greeting("hello"));
            Ok(fava)
        }
    }

    #[tokio::test]
    async fn an_app_module_function_reaches_the_session_cache_and_state() {
        let outcome = play_in::<Configured>(
            Bindings::default(),
            false,
            &[
                "assert_eq!(configured::greeting(), \"hello\")",
                "assert_eq!(configured::cached(), 0)",
                "configured::missing()",
            ],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("the app's configure kept no `u8`"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn the_relay_pool_lists_nothing_before_a_relay_is_used() {
        let outcome = script(&[
            "assert_eq!($fava.relays().relays(), [])",
            "assert_eq!($fava.relays().relays().snapshot(), [])",
            "$sub = $fava.subscribe({\"kinds\": [1]}).start()",
            "assert_eq!($sub.requests(), [])",
            "assert_eq!($sub.heard.eose, [])",
            "assert_eq!($sub.event_count, 0)",
            "assert_eq!($sub.events, [])",
            "assert_eq!($sub, {\"heard\": {\"eose\": [], \"closed\": {}, \"skipped\": [], \"events_seen\": 0}, \"event_count\": 0, \"events\": []})",
            "assert_eq!($fava.publication($fava.relays()), null)",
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
            &["wait!($count == 3)", "assert_eq!($count, 3)"],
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
                &format!("assert_eq!($s.public_key, \"{}\")", secret_hex()),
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
    async fn signers_and_scopes_work_through_every_binding() {
        let outcome = script(&[
            // LocalSigner
            "$signer = LocalSigner::generate()",
            "$pk = $signer.public_key()",
            "assert_eq!($signer.public_key, $pk)",
            "$bytes = $signer.private_key_bytes()",
            "assert_eq!($bytes, $signer.private_key)",
            "$again = LocalSigner::try_from($bytes)",
            "assert_eq!($again.public_key, $pk)",
            "$nsec = LocalSigner::try_from($signer.nsec)",
            "assert_eq!($nsec.public_key, $pk)",
            // Fava has no session until one logs in
            "assert_eq!($fava.current_pubkey(), null)",
            // Relay settings and the session chain on the builders
            "assert_eq!($fava.query({\"kinds\": [1]}).get(), [])",
            "assert_eq!($fava.query({\"kinds\": [1]}).only_on_relays([\"wss://a.example\"]).get(), [])",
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
        let all = RouterOptions {
            app: Some(Vec::new()),
            outbox: Some(Vec::new()),
            fallback: Some(Vec::new()),
        };
        let repl = |lines: &'static [&'static str]| {
            play_routed::<crate::bindings::Repl>(&all, Bindings::default(), false, lines, &[], &[])
        };
        let outcome = repl(&[
            "assert_eq!($app_router.relays(), [])",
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
            outcome.err.contains("`Nope` is not an installed router"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn only_the_routers_the_command_line_named_are_installed_and_defined() {
        let only_outbox = RouterOptions {
            outbox: Some(vec!["wss://i.example".parse().unwrap()]),
            fallback: Some(Vec::new()),
            ..RouterOptions::default()
        };
        let outcome = play_routed::<crate::bindings::Repl>(
            &only_outbox,
            Bindings::default(),
            false,
            &[
                "assert_eq!($outbox_router.relays(), [\"wss://i.example\"])",
                "assert_eq!($fallback_router.relays(), [])",
                "$fallback_router.add(\"wss://f.example\")",
                "assert_eq!($fava.router(\"FallbackRouter\").relays(), [\"wss://f.example\"])",
                "$app_router",
            ],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("`$app_router` is not bound"),
            "{}",
            outcome.err
        );
        let outcome = play_routed::<crate::bindings::Repl>(
            &only_outbox,
            Bindings::default(),
            false,
            &["$fava.router(\"AppRouter\")"],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .contains("`AppRouter` is not an installed router"),
            "{}",
            outcome.err
        );
    }

    fn command_line(flags: &[&str]) -> Result<Launch, String> {
        launch(flags.iter().map(|flag| (*flag).to_owned()))
    }

    fn arguments(flags: &[&str]) -> Result<RouterOptions, String> {
        match command_line(flags)?.origin {
            Origin::Flags(settings) => Ok(settings.routers),
            _ => Ok(RouterOptions::default()),
        }
    }

    #[test]
    fn the_flags_say_where_the_settings_come_from() {
        let origin = |flags: &[&str]| command_line(flags).unwrap().origin;
        // Without a session flag or `-c`, the default config file; `--var` changes nothing.
        for flags in [&[][..], &["--var", "a=b"][..]] {
            assert!(matches!(
                origin(flags),
                Origin::Open { config: Some(path) } if path.ends_with("fava-repl/config.toml")
            ));
        }
        assert!(matches!(
            origin(&["--event-cache", "/tmp/e.db"]),
            Origin::Flags(Settings {
                event_cache: EventCacheChoice::Sqlite(_),
                ..
            })
        ));
        // The config file and the flags that choose the session do not mix.
        for flags in [
            ["-c", "x.toml", "--routers", "app"],
            ["--event-cache", "e.db", "-c", "x.toml"],
        ] {
            let error = command_line(&flags).unwrap_err();
            assert!(error.contains("both choose the session"), "{error}");
        }
        // `--var` binds text and does not choose the session.
        let launched = command_line(&["--var", "a=b=c", "--var", "d="]).unwrap();
        assert_eq!(
            launched.vars,
            [("a".into(), "b=c".into()), ("d".into(), String::new())]
        );
        for bad in [
            ["--var", "novalue"],
            ["--var", "=x"],
            ["--var", "a b=x"],
            ["--var", "fava=x"],
            ["--var", "app_router=x"],
            ["--var", "outbox_router=x"],
            ["--var", "fallback_router=x"],
        ] {
            assert!(command_line(&bad).is_err(), "{bad:?}");
        }
        assert!(command_line(&["--var", "a=1", "--var", "a=2"]).is_err());
        for twice in [["-c", "x"], ["--event-cache", "x"]] {
            let error = command_line(&[twice[0], twice[1], twice[0], twice[1]]).unwrap_err();
            assert!(error.contains("is given twice"), "{error}");
        }
        assert!(command_line(&["--routers", "app", "--app-router-relay", "nope"]).is_err());
    }

    #[test]
    fn router_flags_install_the_routers_they_name_with_the_relays_they_give() {
        let none = arguments(&[]).unwrap();
        assert!(none.app.is_none() && none.outbox.is_none() && none.fallback.is_none());
        let listed = arguments(&["--routers", "fallback,app"]).unwrap();
        assert_eq!(listed.app, Some(Vec::new()));
        assert_eq!(listed.fallback, Some(Vec::new()));
        assert_eq!(listed.outbox, None);
        let relayed = arguments(&[
            "--fallback-router-relay",
            "wss://f.example",
            "--app-router-relay",
            "wss://1.example",
            "--app-router-relay",
            "wss://2.example",
        ])
        .unwrap();
        assert_eq!(relayed.app.unwrap().len(), 2);
        assert_eq!(relayed.fallback.unwrap().len(), 1);
        assert_eq!(relayed.outbox, None);
        assert!(arguments(&["--routers", "app,nope"]).is_err());
        assert!(arguments(&["--relay", "wss://r.example"]).is_err());
    }

    fn bound(vars: &[(&str, &str)]) -> Bindings {
        let bindings = Bindings::default();
        for (name, text) in vars {
            bindings.bind(name, Value::Text((*text).to_owned()));
        }
        bindings
    }

    #[tokio::test]
    async fn setup_as_the_first_statement_builds_the_session_from_literals_and_var_names() {
        let outcome = play_in::<crate::bindings::Repl>(
            bound(&[("indexer", "wss://i.example")]),
            false,
            &[
                "# the session comes first",
                "",
                "setup!({ routers: { outbox: { relays: [$indexer] }, fallback: {}, app: { relays: [\"wss://a.example\"] } } })",
                "assert_eq!($outbox_router.relays(), [\"wss://i.example\"])",
                "assert_eq!($fallback_router.relays(), [])",
                "assert_eq!($app_router.relays(), [\"wss://a.example\"])",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.out.contains("> setup!("), "{}", outcome.out);
    }

    #[tokio::test]
    async fn setup_chooses_the_event_cache() {
        let path = std::env::temp_dir().join(format!("fava-repl-setup-{}.db", std::process::id()));
        let outcome = play_in::<crate::bindings::Repl>(
            bound(&[("cache", path.to_str().unwrap())]),
            false,
            &[
                "setup!({ event_cache: { adapter: \"sqlite\", path: $cache } })",
                "$fava",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(path.exists());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn setup_is_only_the_first_statement_and_only_literals() {
        let later = script(&["$fava", "setup!({})"]).await;
        assert!(!later.passed);
        assert!(
            later
                .err
                .starts_with("line 2: `setup!` is only the first statement"),
            "{}",
            later.err
        );
        for (line, expected) in [
            ("setup!({ routers: { nope: {} } })", "unknown field `nope`"),
            ("setup!({ routers: { app: [] } })", "invalid type"),
            (
                "setup!({ routers: { app: { relays: [$missing] } } })",
                "`$missing` is not bound",
            ),
            (
                "setup!({ routers: { app: { relays: [$fava.router(\"x\")] } } })",
                "takes literals",
            ),
            (
                "setup!({ event_cache: { adapter: \"sqlite\" } })",
                "needs a `path`",
            ),
            (
                "setup!({ routers: { app: { relays: [\"not a url\"] } } })",
                "routers.app: not a url",
            ),
        ] {
            let outcome = script(&[line]).await;
            assert!(!outcome.passed, "{line}");
            assert!(outcome.err.contains(expected), "{line}: {}", outcome.err);
        }
        // A failed `setup!` builds nothing: the next statement is still a first statement.
        let outcome = play(
            true,
            &["setup!({ nope: 1 })", "setup!({})", "$fava"],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome.err.contains("unknown field `nope`"),
            "{}",
            outcome.err
        );
        assert!(!outcome.err.contains("only the first"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn the_flags_and_the_config_file_are_not_mixed_with_setup() {
        let flags = Origin::Flags(Settings::default());
        let outcome = play_origin::<crate::bindings::Repl>(
            flags,
            Bindings::default(),
            false,
            &["setup!({})"],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.contains("--event-cache, --routers"),
            "{}",
            outcome.err
        );
        let outcome = play_origin::<crate::bindings::Repl>(
            Origin::Config(Settings::default()),
            Bindings::default(),
            false,
            &["setup!({})"],
            &[],
            &[],
        )
        .await;
        assert!(
            outcome.err.contains("cannot follow `-c`"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn the_config_file_is_read_for_an_ordinary_first_statement_and_not_for_setup() {
        let file =
            std::env::temp_dir().join(format!("fava-repl-config-{}.toml", std::process::id()));
        std::fs::write(
            &file,
            "[routers.fallback]\nrelays = [\"wss://f.example\"]\n",
        )
        .unwrap();
        let open = Origin::Open {
            config: Some(file.clone()),
        };
        let outcome = play_origin::<crate::bindings::Repl>(
            open.clone(),
            Bindings::default(),
            false,
            &["assert_eq!($fallback_router.relays(), [\"wss://f.example\"])"],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        // `setup!` chooses, so the file is not read: a broken file is not noticed.
        std::fs::write(&file, "nonsense = ").unwrap();
        let outcome = play_origin::<crate::bindings::Repl>(
            open.clone(),
            Bindings::default(),
            false,
            &["setup!({ routers: { app: {} } })", "$app_router"],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = play_origin::<crate::bindings::Repl>(
            open,
            Bindings::default(),
            false,
            &["$fava"],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 1: ") && outcome.err.contains("fava-repl-config-"),
            "{}",
            outcome.err
        );
        std::fs::remove_file(file).unwrap();
    }

    #[tokio::test]
    async fn a_failed_first_input_still_builds_the_session_so_setup_is_refused_after_it() {
        let outcome = play(true, &["$x = )", "setup!({})"], &[], &[]).await;
        assert!(
            outcome.err.contains("`setup!` is only the first statement"),
            "{}",
            outcome.err
        );
    }

    #[test]
    fn a_named_config_file_is_read_and_checked_at_startup() {
        let error = command_line(&["-c", "/nowhere/config.toml"]).unwrap_err();
        assert!(error.starts_with("/nowhere/config.toml: "), "{error}");
        let file = std::env::temp_dir().join(format!("fava-repl-bad-{}.toml", std::process::id()));
        std::fs::write(&file, "nonsense = 1").unwrap();
        let error = command_line(&["-c", file.to_str().unwrap()]).unwrap_err();
        assert!(error.contains("unknown field `nonsense`"), "{error}");
        std::fs::remove_file(file).unwrap();
    }

    /// The lines that assemble `$name`, a `Fava` over an in-memory cache.
    fn assemble(name: &str) -> String {
        format!(
            "${name} = Fava::new(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), WebSocketTransport::new())"
        )
    }

    #[tokio::test]
    async fn a_fava_is_built_from_its_constructors_and_its_routers_install_once() {
        let outcome = script(&[
            &assemble("other"),
            "$app = AppRouter::new([\"wss://a.example\"])",
            "$outbox = OutboxRouter::new($other)",
            "$fallback = FallbackRouter::new()",
            "$other.routing().install(Routers::new().with($app).with($outbox).with($fallback))",
            // The handles are the installed routers.
            "$app.add(\"wss://b.example\")",
            "assert_eq!($other.router(\"AppRouter\").relays(), [\"wss://a.example\", \"wss://b.example\"])",
            "assert_eq!($other.router(\"FallbackRouter\").relays(), [])",
            // The session's own Fava has none of them.
            "$fava.router(\"AppRouter\")",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .starts_with("line 9: `AppRouter` is not an installed router"),
            "{}\n{}",
            outcome.out,
            outcome.err
        );
        let outcome = script(&[
            &assemble("other"),
            "$routers = Routers::new()",
            "$other.routing().install($routers)",
            "$other.routing().install(Routers::new())",
        ])
        .await;
        assert!(
            outcome
                .err
                .starts_with("line 4: routers are already installed"),
            "{}",
            outcome.err
        );
        // A consumed value is moved.
        let outcome = script(&[
            &assemble("other"),
            "$routers = Routers::new()",
            "$other.routing().install($routers)",
            "$routers",
        ])
        .await;
        assert!(
            outcome
                .err
                .starts_with("line 4: $routers was moved on line 3"),
            "{}",
            outcome.err
        );
        let outcome = script(&[
            "$backend = MemoryStoreBackend::new(10)",
            "$cache = EventStore::new($backend)",
            "$again = EventStore::new($backend)",
        ])
        .await;
        assert!(
            outcome.err.starts_with("line 3: `$backend` is not bound")
                || outcome
                    .err
                    .starts_with("line 3: $backend was moved on line 2"),
            "{}",
            outcome.err
        );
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
            "assert_eq!($e.pubkey.npub, $pk.npub)",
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
        "$id = $fava.publish(EventBuilder::new().kind(1).set_content(\"hi\").finalize($k.public_key())).with_session($k).only_on_relays([\"ws://127.0.0.1:9\"]).start()",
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
    async fn a_script_rejects_the_terminal_s_slash_instructions() {
        for line in ["/show $p", "/hide $p", "/other"] {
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
            "/show $w",
            "/hide $w",
            "/show $k",
            "/show $nobody",
            "/show $w extra",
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
            "error: /show: $k never had a widget",
            "error: `$nobody` is not bound",
            "error: `/show` takes one variable, such as `/show $p`",
            "error: /hide: $q never had a widget",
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
}
