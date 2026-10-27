//! Process assertions shared by the Cargo and Bazel harnesses. The app needs no relay.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use fava_primitives::{Event, VerifyError};
use serde_json::Value;

pub struct Run {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

pub fn run(binary: &Path, script: &str) -> Run {
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    Run {
        status: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// Runs the script and requires success, every command echoed and nothing on stderr.
pub fn checked_in(binary: &Path, name: &str, script: &str) -> Run {
    let run = run(binary, script);
    assert_eq!(
        run.status,
        Some(0),
        "{name}\n{}\n{}",
        run.stdout,
        run.stderr
    );
    for line in script
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        assert!(
            run.stdout.contains(&format!("> {line}\n")),
            "{name}: command did not run: {line}"
        );
    }
    assert!(!run.stdout.contains("> #"));
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    run
}

/// The result printed after each echo of `line`, in order.
fn results(stdout: &str, line: &str) -> Vec<Value> {
    let echo = format!("> {line}");
    let mut lines = stdout.lines();
    let mut found = Vec::new();
    while let Some(text) = lines.next() {
        if text == echo {
            let result = lines.next().expect("a result follows its echo");
            found.push(serde_json::from_str(result).expect("a result is one JSON value"));
        }
    }
    found
}

fn result_after(stdout: &str, line: &str) -> Value {
    let mut found = results(stdout, line);
    assert_eq!(found.len(), 1, "{line}");
    found.remove(0)
}

fn event(value: Value) -> Event {
    serde_json::from_value(value).expect("an inspected finished event is an Event")
}

/// Two accounts sign two events; the owner's `Event::verify` accepts both.
pub fn signed_events_verify(binary: &Path, script: &str) {
    let run = checked_in(binary, "objects.txt", script);
    let alice = &result_after(&run.stdout, "$alice = /account new")["pubkey"];
    let bob = &result_after(&run.stdout, "$bob = /account new")["pubkey"];
    assert_ne!(alice, bob);
    let first = result_after(&run.stdout, "/inspect $event1");
    let second = result_after(&run.stdout, "/inspect $event2");
    assert_eq!(&first["pubkey"], alice);
    assert_eq!(&second["pubkey"], bob);
    assert_eq!(
        first["tags"],
        serde_json::json!([["t", "nostr"], ["client", "repl"]])
    );
    assert_eq!(first["content"], "hello world");
    assert_eq!(second["content"], "");
    assert_eq!(event(first).verify(), Ok(()));
    assert_eq!(event(second).verify(), Ok(()));
}

/// Editing a signed event keeps its id and signature; it no longer verifies and signing again
/// does not repair the id.
pub fn edited_events_are_detectably_invalid(binary: &Path, script: &str) {
    let run = checked_in(binary, "tampering.txt", script);
    let signed = event(result_after(&run.stdout, "$signed = /inspect $note"));
    assert_eq!(signed.verify(), Ok(()));
    let later: Vec<Event> = results(&run.stdout, "/inspect $note")
        .into_iter()
        .map(event)
        .collect();
    // Edited content, edited tags, an edited id, then signed again with the id as it stood.
    assert_eq!(later.len(), 4);
    for edited in &later {
        assert_eq!(edited.pubkey, signed.pubkey);
        assert_eq!(edited.created_at, signed.created_at);
        assert_eq!(edited.verify(), Err(VerifyError::Id), "{edited:?}");
    }
    assert_eq!((later[0].id, later[0].sig), (signed.id, signed.sig));
    assert_eq!((later[1].id, later[1].sig), (signed.id, signed.sig));
    assert_ne!(later[2].id, signed.id);
    assert_eq!(later[2].sig, signed.sig);
    assert_eq!(later[3].id, signed.id);
    assert_ne!(later[3].sig, signed.sig);
}

/// A failing line ends a script, names its number and exits nonzero; no later line runs.
pub fn a_failing_script_reports_its_line(binary: &Path) {
    for (script, line, message) in [
        (
            "$a = /account new\n$e = /event new\n/sign $e $a\n/event new\n",
            "line 3:",
            "MissingKind",
        ),
        (
            "$e = /event new\n$e.nope = 1\n/event new\n",
            "line 2:",
            "no field `nope`",
        ),
        (
            "/sign $nobody $nobody\n/event new\n",
            "line 1:",
            "is not bound",
        ),
        ("/event new\n$e.kind = 1\n", "line 2:", "is not bound"),
        (
            "$e = /event new\n/sign typed $e\n",
            "line 2:",
            "expected an object reference",
        ),
        (
            "$e = /event new\n/sign $e typed\n",
            "line 2:",
            "invalid value 'typed' for '<ACCOUNT>'",
        ),
        (
            "$a = /account new\n/sign $a $a\n",
            "line 2:",
            "expected an object reference",
        ),
        (
            "$e = /event new\n$a = /account new\n$a.kind = 1\n",
            "line 3:",
            "accounts have no editable fields",
        ),
    ] {
        let run = run(binary, script);
        assert_eq!(run.status, Some(1), "{script}\n{}", run.stderr);
        assert!(run.stderr.starts_with(line), "{script}: {}", run.stderr);
        assert!(run.stderr.contains(message), "{script}: {}", run.stderr);
        let failed: usize = line
            .trim_start_matches("line ")
            .trim_end_matches(':')
            .parse()
            .unwrap();
        let echoed = run
            .stdout
            .lines()
            .filter(|text| text.starts_with("> "))
            .count();
        assert_eq!(
            echoed, failed,
            "no line runs after the failing one: {script}"
        );
    }
}
