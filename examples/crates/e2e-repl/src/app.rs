//! An app of the object-shaped REPL: the modules it mounts, beside its event cache and
//! `configure` (`docs/specs/e2e-apps.md`, A72).

use std::error::Error;
use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava::Fava;
use fava_event_store::EventCache;
use fava_transport_websocket::WebSocketTransport;

use crate::complete::LanguageCompleter;
use crate::engine::{Bindings, Engine};
use crate::input::{Reader, Script, Terminal};
use crate::module::{Module, Registry};
use crate::run::{drive_with, execute, memory_cache};
use crate::syntax;

/// What an app lists: the modules it mounts, its own included.
pub trait App: 'static {
    /// The modules whose items `use` and `Path::` reach in this app. Every module's types keep
    /// their methods callable whether it is mounted or not.
    fn modules() -> Vec<Module>;

    /// The event cache supplied while assembling the session's `Fava`.
    fn event_cache() -> Result<Arc<dyn EventCache>, Box<dyn Error>> {
        Ok(memory_cache())
    }

    /// Completes the session's `Fava` while it is built. The default keeps it unchanged.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        Ok(fava)
    }
}

/// Assembles the session's `Fava` through its normal construction path. Call it within Tokio:
/// fava2 starts its tasks when it is built.
pub(crate) fn engine<A: App>(bindings: Bindings) -> Result<Engine, Box<dyn Error>> {
    let fava = Fava::new(
        MemoryPublicationStore::new(),
        A::event_cache()?,
        Arc::new(WebSocketTransport::new()),
        [],
    )?;
    let fava = A::configure(fava)?;
    Ok(Engine::new(
        fava,
        Arc::new(Registry::new(A::modules())),
        bindings,
    ))
}

/// Runs the app's REPL on standard input and returns the exit status.
///
/// A terminal runs interactively. Any other input runs as a script: each statement is echoed, and
/// the run stops at the first failure.
pub fn run<A: App>() -> ExitCode {
    let bindings = Bindings::default();
    let registry = Arc::new(Registry::new(A::modules()));
    let reader = if io::stdin().is_terminal() {
        Reader::spawn(Terminal::new(
            Box::new(LanguageCompleter::new(registry, bindings.clone())),
            syntax::unfinished,
        ))
    } else {
        Reader::spawn(Script::new(
            io::BufReader::new(io::stdin()),
            syntax::unfinished,
        ))
    };
    execute(async {
        match engine::<A>(bindings) {
            Ok(engine) => {
                let (mut out, mut err) = (io::stdout(), io::stderr());
                drive_with(engine, reader, &mut out, &mut err).await
            }
            Err(error) => {
                eprintln!("error: {error}");
                false
            }
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;
    use crate::input::Input;

    pub(crate) struct Mounts;

    impl App for Mounts {
        fn modules() -> Vec<Module> {
            vec![
                crate::fava(),
                crate::fava_signer_local(),
                crate::fava_event_builder(),
                crate::fava_primitives(),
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

        fn line(&mut self, _label: &str) -> Option<String> {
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
        let asked = Arc::new(Mutex::new(Vec::new()));
        let reader = Reader::spawn(Lines {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            passwords: passwords.iter().map(|line| (*line).to_owned()).collect(),
            interactive,
            asked: Arc::clone(&asked),
        });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let engine = engine::<A>(bindings).unwrap();
        let passed = drive_with(engine, reader, &mut out, &mut err).await;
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
            "use fava_event_builder::EventBuilder",
            "$d = EventBuilder::new().kind(1).content(\"hi\")",
            "assert_eq!($d.kind, 1)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> use fava_event_builder::EventBuilder\n\
             > $d = EventBuilder::new().kind(1).content(\"hi\")\n\
             {\"content\":\"hi\",\"created_at\":null,\"id\":null,\"kind\":1,\"pubkey\":null,\"sig\":null,\"tags\":[]}\n\
             > assert_eq!($d.kind, 1)\n1\n"
        );
    }

    #[tokio::test]
    async fn a_by_value_method_prints_the_new_value_and_leaves_the_variable() {
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "$d = EventBuilder::new()",
            "$d.kind(1)",
            "assert_eq!($d.kind, null)",
            "$d = $d.kind(1).content(\"x\")",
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
    async fn a_module_that_is_not_mounted_fails_the_use() {
        let outcome = script(&["use fava_router_outbox::Outbox"]).await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .contains("fava_router_outbox is not mounted in this app"),
            "{}",
            outcome.err
        );
        let outcome = script(&["$x = Nope::new()"]).await;
        assert!(
            outcome.err.contains("Nope is not mounted in this app"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn only_fava_env_and_drop_are_in_scope_at_the_start() {
        let outcome = script(&["EventBuilder::new()"]).await;
        assert!(
            outcome
                .err
                .contains("`use fava_event_builder::EventBuilder` first"),
            "{}",
            outcome.err
        );
        let outcome = script(&["help!(Scope)"]).await;
        assert!(
            outcome.err.contains("`use fava::Scope` first"),
            "{}",
            outcome.err
        );
        let outcome = script(&["$fava", "$env.PATH"]).await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["$env.NOT_SET_E2E_X"]).await;
        assert!(outcome.err.contains("NOT_SET_E2E_X"), "{}", outcome.err);
        let outcome = script(&["$env"]).await;
        assert!(outcome.err.contains("$env.NAME"), "{}", outcome.err);
        let outcome = script(&["$nobody"]).await;
        assert!(
            outcome.err.contains("`$nobody` is not bound"),
            "{}",
            outcome.err
        );
    }

    #[tokio::test]
    async fn a_returned_err_is_captured_by_a_binding_and_the_repl_s_own_errors_are_not() {
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "$e = EventBuilder::new().finalize(\"00\")",
        ])
        .await;
        assert!(
            !outcome.passed,
            "a conversion failure is the REPL's own error"
        );
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "use fava_signer_local::LocalSigner",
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
        assert!(outcome.err.starts_with("line 9:"), "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_value_that_is_not_clone_is_moved() {
        let engine_check = {
            let bindings = Bindings::default();
            let engine = engine::<Mounts>(bindings.clone()).unwrap();
            bindings.bind(
                "once",
                crate::value::Value::Native(crate::value::Native::Once(7)),
            );
            engine
        };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let reader = Reader::spawn(Lines {
            lines: VecDeque::from([
                "$copy = $once".to_owned(),
                "$once".to_owned(),
                "drop($copy)".to_owned(),
                "$copy".to_owned(),
            ]),
            answers: VecDeque::new(),
            passwords: VecDeque::new(),
            interactive: false,
            asked,
        });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let passed = drive_with(engine_check, reader, &mut out, &mut err).await;
        let (out, err) = (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        );
        assert!(!passed);
        assert!(
            err.starts_with("line 2: $once was moved on line 1"),
            "{err}"
        );
        // Clones are free, and a dropped value is gone.
        let _ = out;
    }

    #[tokio::test]
    async fn a_cloned_value_survives_being_passed() {
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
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
            outcome.err.contains("$d was moved on line 7"),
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
        let outcome = script(&["help!(fava::Scope)"]).await;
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
        let outcome = play(
            true,
            &[
                "use fava_event_builder::EventBuilder",
                "$d = EventBuilder::new().kind()",
            ],
            &["1"],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.asked, ["kind: impl Into<Kind>"]);
        assert!(outcome.out.contains("\"kind\":1"), "{}", outcome.out);
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "EventBuilder::new().kind()",
        ])
        .await;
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
            "help!(fava::Scope)",
            "help!($fava)",
            "use fava::Scope",
            "help!(Scope)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        for text in [
            "Forms:",
            "assert_eq!(a, b)",
            "help!([path | $x])",
            "fava_event_builder",
            "pub fn with_signer(self, signer: Arc<dyn Signer>) -> Self",
            "pub fn scoped(&self, scope: Scope) -> Scoped",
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

    /// An app with one function that takes a `Once` by value and one by reference, both of which
    /// return `Err`.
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
                        params![("once", "Once")],
                        "pub fn by_value(once: Once) -> Result<(), E>",
                        "Takes it and fails.",
                        |_| Err(Failure::Call("E".to_owned())),
                    ),
                    Function::sync(
                        "by_ref",
                        None,
                        params![("once", "&Once")],
                        "pub fn by_ref(once: &Once) -> Result<(), E>",
                        "Borrows it and fails.",
                        |_| Err(Failure::Call("E".to_owned())),
                    ),
                ],
            }]
        }
    }

    #[tokio::test]
    async fn a_by_value_argument_is_moved_even_when_the_call_returns_err() {
        let bindings = Bindings::default();
        bindings.bind(
            "once",
            crate::value::Value::Native(crate::value::Native::Once(7)),
        );
        let outcome = play_in::<Takes>(
            bindings,
            false,
            &[
                "$e = takes::by_ref($once)",
                "assert_eq!($e.error, true)",
                "$e = takes::by_value($once)",
                "assert_eq!($e.message, \"E\")",
                "$once",
            ],
            &[],
            &[],
        )
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome.err.starts_with("line 5: $once was moved on line 3"),
            "{}",
            outcome.err
        );
    }

    const SECRET: [u8; 32] = [7; 32];

    fn secret_hex() -> String {
        use fava::Signer;
        fava_signer_local::LocalSigner::from_private_key_bytes(SECRET)
            .unwrap()
            .public_key()
            .to_hex()
    }

    fn import_ncryptsec(password: &str) -> String {
        let ncryptsec =
            fava_nip49::encrypt(SECRET, password, 4, fava_nip49::KeySecurity::Untracked).unwrap();
        format!("$s = LocalSigner::from_private_key_bytes(\"{ncryptsec}\")")
    }

    #[tokio::test]
    async fn an_ncryptsec_argument_asks_for_its_password_and_imports_the_key() {
        let outcome = play(
            true,
            &[
                "use fava_signer_local::LocalSigner",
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
            &[
                "use fava_signer_local::LocalSigner",
                &line,
                "assert_eq!($e.error, true)",
            ],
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
            "use fava_signer_local::LocalSigner",
            &line,
            "assert_eq!($e.message, \"a password is needed but this input cannot ask for one\")",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(outcome.asked.is_empty());
        // A person who cancels the entry.
        let outcome = play(
            true,
            &["use fava_signer_local::LocalSigner", &line],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert!(
            outcome.out.contains("password entry cancelled"),
            "{}",
            outcome.out
        );
        // An argument that is not any private key is the REPL's own error.
        let outcome = script(&[
            "use fava_signer_local::LocalSigner",
            "$e = LocalSigner::from_private_key_bytes(\"abc\")",
        ])
        .await;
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
            "use fava::Scope",
            "use fava_signer_local::LocalSigner",
            // LocalSigner
            "$signer = LocalSigner::generate()",
            "$pk = $signer.public_key()",
            "assert_eq!($signer.public_key, $pk)",
            "$bytes = $signer.private_key_bytes()",
            "assert_eq!($bytes, $signer.private_key)",
            "$again = LocalSigner::from_private_key_bytes($bytes)",
            "assert_eq!($again.public_key, $pk)",
            "$nsec = LocalSigner::from_private_key_bytes($signer.nsec)",
            "assert_eq!($nsec.public_key, $pk)",
            // Fava's default scope has no signer until one is told
            "assert_eq!($fava.default().account(), null)",
            // Scope, Scoped and Fava
            "assert_eq!(Scope::new().signer(), \"Inherit\")",
            "assert_eq!(Scope::new().use_relays(), null)",
            "assert_eq!(Scope::new().on_relays(), null)",
            "assert_eq!(Scope::new().exclusive_relays(), \"Inherit\")",
            "assert_eq!(Scope::new().with_on_relays([\"wss://a.example\"]).on_relays(), [\"wss://a.example\"])",
            "$scope = Scope::new().with_signer($signer).with_use_relays(false).with_exclusive_relays([\"wss://b.example\"])",
            "assert_eq!($scope.signer(), {\"Set\": \"${pk}\"})",
            "assert_eq!($scope.use_relays(), false)",
            "assert_eq!($scope.exclusive_relays(), {\"Set\": [\"wss://b.example\"]})",
            "$cleared = $scope.clear_signer().clear_exclusive_relays()",
            "assert_eq!($cleared.signer(), \"Clear\")",
            "assert_eq!($cleared.exclusive_relays(), \"Clear\")",
            "assert_ne!(Scope::root().use_relays(), null)",
            "$scoped = $fava.scoped($scope)",
            "assert_eq!($scoped.account(), $pk)",
            "assert_eq!($scoped.query({\"kinds\": [1]}), [])",
            "$fava.apply(Scope::new().with_signer($signer))",
            "assert_eq!($fava.default().account(), $pk)",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_field_read_of_an_event_gives_the_public_key_it_holds() {
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "use fava_signer_local::LocalSigner",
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
}
