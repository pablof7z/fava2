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
                crate::fava_accounts(),
                crate::fava_signer_local(),
                crate::fava_event_builder(),
                crate::fava_primitives(),
            ]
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
        let asked = Arc::new(Mutex::new(Vec::new()));
        let reader = Reader::spawn(Lines {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            passwords: passwords.iter().map(|line| (*line).to_owned()).collect(),
            interactive,
            asked: Arc::clone(&asked),
        });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let engine = engine::<Mounts>(Bindings::default()).unwrap();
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
            "/expect $d.kind == 1",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            "> use fava_event_builder::EventBuilder\n\
             > $d = EventBuilder::new().kind(1).content(\"hi\")\n\
             {\"content\":\"hi\",\"created_at\":null,\"id\":null,\"kind\":1,\"pubkey\":null,\"sig\":null,\"tags\":[]}\n\
             > /expect $d.kind == 1\n1\n"
        );
    }

    #[tokio::test]
    async fn a_by_value_method_prints_the_new_value_and_leaves_the_variable() {
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "$d = EventBuilder::new()",
            "$d.kind(1)",
            "/expect $d.kind == null",
            "$d = $d.kind(1).content(\"x\")",
            "/expect $d.content == \"x\"",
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
            outcome.err.contains("EventBuilder is not mounted"),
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
            "/expect $e.error == true",
            "/expect $e.message == \"MissingKind\"",
            "$ok = EventBuilder::new().kind(1).finalize($k)",
            "/expect $ok.sig == null",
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
            "/expect $a.kind == null",
            "/expect $b.kind == 2",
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
    async fn expect_compares_json_values_with_a_required_operator() {
        let outcome = script(&[
            "/expect 1 == 1",
            "/expect \"1\" != 1",
            "/expect [1, 2] == [1, 2]",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        let outcome = script(&["/expect 1 == 2"]).await;
        assert!(
            outcome.err.starts_with("line 1: expected 2, got 1"),
            "{}",
            outcome.err
        );
        let outcome = script(&["/expect \"1\" == 1"]).await;
        assert!(!outcome.passed);
        let outcome = script(&["/expect 1 != 1"]).await;
        assert!(outcome.err.contains("other than 1"), "{}", outcome.err);
        let outcome = script(&["/expect"]).await;
        assert!(outcome.err.contains("missing operand"), "{}", outcome.err);
        let outcome = script(&["$e = /expect 1 == 2"]).await;
        assert!(!outcome.passed);
    }

    #[tokio::test]
    async fn expecting_a_missing_variable_field_or_index_is_an_error() {
        for line in [
            "/expect $nobody.x == 1",
            "/expect $a.nope != 1",
            "/expect $l.5 != 1",
            "/expect $a.text.nope != 1",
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
            "/expect \"v ${a.n} ${a.t} ${a} \\${a.t}\" == \"v 1 x {\\\"n\\\":1,\\\"t\\\":\\\"x\\\"} \\${a.t}\"",
            "$l = [$a, $a.n, \"s\"]",
            "/expect $l.count == 3",
            "/expect $l.0.t == \"x\"",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
    }

    #[tokio::test]
    async fn a_multi_line_statement_is_one_statement_and_errors_point_at_its_first_line() {
        let outcome = script(&[
            "# c",
            "$d = {\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n}",
            "/expect $d.b.0 == 2",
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
            "/help",
            "/help fava::Scope",
            "/help $fava",
            "use fava::Scope",
            "/help Scope",
        ])
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        for text in [
            "Forms:",
            "fava_event_builder",
            "pub const fn with_account(self, account: PublicKey) -> Self",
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
        // A signer for an account nothing can sign for: signing waits.
        let outcome = script(&[
            "use fava_event_builder::EventBuilder",
            "use fava::Scope",
            "use fava_signer_local::LocalSigner",
            "$k = LocalSigner::generate().public_key()",
            "$a = $fava.accounts().add_account($k)",
            "$s = $fava.scoped(Scope::new().with_account($k))",
            "$s.sign(EventBuilder::new().kind(1).finalize($k))",
            "$fava",
        ])
        .await;
        assert!(!outcome.passed);
        assert!(
            outcome
                .err
                .starts_with("line 7: did not finish within the 30 s command deadline"),
            "{}",
            outcome.err
        );
        assert!(!outcome.out.contains("\"Fava\"\n"));
    }
}
