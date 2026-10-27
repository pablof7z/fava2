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
    // Validating returns the event unchanged.
    assert_eq!(result_after(&run.stdout, "/event validate $event1"), first);
    assert_eq!(result_after(&run.stdout, "/event validate $event2"), second);
    // No account is set anywhere, so signing without one fails.
    assert_eq!(
        result_after(&run.stdout, "$none = /event sign $event1"),
        serde_json::json!({ "error": true, "message": "NoAccount" })
    );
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

    // `/event validate` agrees with `Event::verify`: it returns the event when it verifies, and
    // fails with the `VerifyError` name when it does not.
    for validated in results(&run.stdout, "/event validate $note") {
        assert_eq!(event(validated).verify(), Ok(()));
    }
    let failures: Vec<Value> = results(&run.stdout, "$v = /event validate $note");
    let messages: Vec<&str> = failures
        .iter()
        .map(|failure| {
            assert_eq!(failure["error"], true);
            failure["message"].as_str().unwrap()
        })
        .collect();
    assert_eq!(messages, ["Id", "Id", "Id", "Unsigned", "Signature"]);
    let unsigned = event(result_after(&run.stdout, "$unsigned = /inspect $note"));
    assert_eq!(unsigned.verify(), Err(VerifyError::Unsigned));
    let forged = event(result_after(&run.stdout, "$forged = /inspect $note"));
    assert_eq!(forged.verify(), Err(VerifyError::Signature));
}

/// Appending an account or a signed event to a draft's tags yields the rows `tag_pubkey` and
/// `tag_event` choose, once each, and a written duplicate is kept.
pub fn appending_accounts_and_events_tags_the_draft(binary: &Path, script: &str) {
    let run = checked_in(binary, "tagging.txt", script);
    let alice = result_after(&run.stdout, "$alice = /account new")["pubkey"]
        .as_str()
        .unwrap()
        .to_owned();
    let bob = result_after(&run.stdout, "$bob = /account new")["pubkey"]
        .as_str()
        .unwrap()
        .to_owned();
    let id = |line: &str| {
        result_after(&run.stdout, line)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let note = id("/event sign $note $alice");
    let article = id("/event sign $article $alice");

    // One account is one p row, however often it is appended.
    let tags = |line: &str| result_after(&run.stdout, line)["tags"].clone();
    assert_eq!(
        results(&run.stdout, "$draft.tags << $bob")[0]["tags"],
        serde_json::json!([["p", bob]])
    );
    assert_eq!(
        results(&run.stdout, "$draft.tags << $bob")[1]["tags"],
        serde_json::json!([["p", bob]])
    );
    // A p row written by hand already references the account; a second written one is kept.
    assert_eq!(
        tags("$written.tags << $alice"),
        serde_json::json!([["p", alice]])
    );
    let written = results(&run.stdout, "$written.tags << [\"p\", \"${alice.pubkey}\"]");
    assert_eq!(written[0]["tags"], serde_json::json!([["p", alice]]));
    assert_eq!(
        written[1]["tags"],
        serde_json::json!([["p", alice], ["p", alice]])
    );
    // A regular event is an e row that carries its author, then a p row for the author.
    assert_eq!(
        tags("$tagged = /inspect $draft"),
        serde_json::json!([["p", bob], ["e", note, "", alice], ["p", alice]])
    );
    // An addressable event also adds its coordinate; the author's p row is already there.
    let coordinate = format!("30023:{alice}:my-article");
    assert_eq!(
        tags("$both = /inspect $draft"),
        serde_json::json!([
            ["p", bob],
            ["e", note, "", alice],
            ["p", alice],
            ["a", coordinate],
            ["e", article, "", alice]
        ])
    );
    // Appending again changes nothing, and the tagged draft signs and verifies.
    assert_eq!(
        tags("$again = $draft.tags << $article"),
        tags("$both = /inspect $draft")
    );
    assert_eq!(
        event(result_after(&run.stdout, "/event validate $draft")).verify(),
        Ok(())
    );
}

/// `/event reply` yields the NIP-10 rows `EventBuilder::reply` chooses, for a reply to a note and
/// for a reply to that reply, and the signed reply verifies.
pub fn replying_to_events_yields_nip10_tags(binary: &Path, script: &str) {
    let run = checked_in(binary, "reply.txt", script);
    let account = |line: &str| {
        result_after(&run.stdout, line)["pubkey"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (alice, bob, carol) = (
        account("$alice = /account new"),
        account("$bob = /account new"),
        account("$carol = /account new"),
    );
    let id = |line: &str| {
        result_after(&run.stdout, line)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let note = id("/event sign $note $alice");
    let first = id("/event sign $first $bob");

    let draft = result_after(&run.stdout, "$firstDraft = /inspect $first");
    assert_eq!(draft["kind"], 1);
    assert_eq!(
        draft["tags"],
        serde_json::json!([["e", note, "", "root", alice], ["p", alice], ["p", carol]])
    );
    let draft = result_after(&run.stdout, "$secondDraft = /inspect $second");
    assert_eq!(draft["kind"], 1);
    assert_eq!(
        draft["tags"],
        serde_json::json!([
            ["e", note, "", "root", alice],
            ["e", first, "", "reply", bob],
            ["p", bob],
            ["p", alice],
            ["p", carol]
        ])
    );
    let second = event(result_after(&run.stdout, "/event validate $second"));
    assert_eq!(second.verify(), Ok(()));
    assert_eq!(second.content, "hi both");
}

/// `/event reply` to a kind 30023 article yields the NIP-22 rows `EventBuilder::reply` chooses, and
/// so does a reply to that comment, which keeps the comment's root scope; the signed comments verify.
pub fn replying_to_other_kinds_yields_nip22_comments(binary: &Path, script: &str) {
    let run = checked_in(binary, "comment.txt", script);
    let account = |line: &str| {
        result_after(&run.stdout, line)["pubkey"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (alice, bob) = (
        account("$alice = /account new"),
        account("$bob = /account new"),
    );
    let id = |line: &str| {
        result_after(&run.stdout, line)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let article = id("/event sign $article $alice");
    let comment = id("/event sign $comment $bob");
    let coordinate = format!("30023:{alice}:post");

    let draft = result_after(&run.stdout, "$commentDraft = /inspect $comment");
    assert_eq!(draft["kind"], 1111);
    assert_eq!(
        draft["tags"],
        serde_json::json!([
            ["A", coordinate],
            ["K", "30023"],
            ["P", alice],
            ["a", coordinate],
            ["e", article, "", alice],
            ["k", "30023"],
            ["p", alice]
        ])
    );
    let draft = result_after(&run.stdout, "$answerDraft = /inspect $answer");
    assert_eq!(draft["kind"], 1111);
    assert_eq!(
        draft["tags"],
        serde_json::json!([
            ["A", coordinate],
            ["K", "30023"],
            ["P", alice],
            ["e", comment, "", bob],
            ["k", "1111"],
            ["p", bob]
        ])
    );
    let commented = event(result_after(&run.stdout, "/event sign $comment $bob"));
    assert_eq!(commented.verify(), Ok(()));
    assert_eq!(commented.content, "nice article");
    let answer = event(result_after(&run.stdout, "/event validate $answer"));
    assert_eq!(answer.verify(), Ok(()));
    assert_eq!(answer.content, "thanks");
}

/// An assignment prints what was assigned, not the edited event, and a binding keeps that value.
pub fn an_assignment_prints_what_was_assigned(binary: &Path) {
    let first = run(binary, "$e = /event new\n$e.kind = 1\n");
    assert_eq!(first.status, Some(0), "{}", first.stderr);
    assert!(first.stderr.is_empty(), "{}", first.stderr);
    let lines: Vec<&str> = first.stdout.lines().collect();
    assert_eq!(lines.len(), 4, "{}", first.stdout);
    assert_eq!(&lines[2..], ["> $e.kind = 1", "1"]);

    let run = run(
        binary,
        concat!(
            "$e = /event new\n$k = $e.content = \"first\"\n$e.content = \"later\"\n",
            "/expect $k == first\n/expect $e.content == later\n",
            "$t = $e.tags << [\"a\"]\n/expect $t.tags.0.0 == a\n"
        ),
    );
    assert_eq!(run.status, Some(0), "{}\n{}", run.stdout, run.stderr);
    assert!(
        run.stdout
            .contains("> $k = $e.content = \"first\"\n\"first\"\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("> $e.content = \"later\"\n\"later\"\n"),
        "{}",
        run.stdout
    );
}

/// Help shows the new forms and `/sign` no longer exists.
pub fn help_shows_event_sign_and_validate(binary: &Path) {
    let event = run(binary, "/event --help\n");
    assert_eq!(event.status, Some(0), "{}", event.stderr);
    for form in ["\n  sign ", "\n  validate "] {
        assert!(event.stdout.contains(form), "{form}: {}", event.stdout);
    }
    let sign = run(binary, "/event sign --help\n");
    assert_eq!(sign.status, Some(0), "{}", sign.stderr);
    assert!(
        sign.stdout.contains("Usage: event sign <EVENT> [ACCOUNT]"),
        "{}",
        sign.stdout
    );
    let validate = run(binary, "/event validate --help\n");
    assert_eq!(validate.status, Some(0), "{}", validate.stderr);
    assert!(
        validate.stdout.contains("Usage: event validate <EVENT>"),
        "{}",
        validate.stdout
    );
    let top = run(binary, "/help\n");
    assert!(!top.stdout.contains("\n  sign "), "{}", top.stdout);
    assert!(
        top.stdout
            .contains("shared event objects: make a draft, sign it, validate it"),
        "{}",
        top.stdout
    );
    let gone = run(binary, "/sign x y\n");
    assert_eq!(gone.status, Some(1));
    assert!(
        gone.stderr.contains("unrecognized subcommand 'sign'"),
        "{}",
        gone.stderr
    );
}

/// A failing line ends a script, names its number and exits nonzero; no later line runs.
pub fn a_failing_script_reports_its_line(binary: &Path) {
    for (script, line, message) in [
        (
            "$a = /account new\n$e = /event new\n/event sign $e $a\n/event new\n",
            "line 3:",
            "MissingKind",
        ),
        (
            "$e = /event new\n/event sign $e\n/event new\n",
            "line 2:",
            "no account to finalize the draft",
        ),
        (
            "$e = /event new\n/event validate $e\n/event new\n",
            "line 2:",
            "a draft is not an event",
        ),
        (
            concat!(
                "$a = /account new\n$e = /event new\n$e.kind = 1\n",
                "/event sign $e $a\n$e.content = \"x\"\n/event validate $e\n/event new\n"
            ),
            "line 6:",
            ": Id",
        ),
        (
            "$a = /account new\n$e = /event new\n$e.kind = 1\n/event sign $e $a\n/event sign $e\n",
            "line 5:",
            ": NoAccount",
        ),
        (
            "$e = /event new\n$e.nope = 1\n/event new\n",
            "line 2:",
            "no field `nope`",
        ),
        (
            "/event sign $nobody $nobody\n/event new\n",
            "line 1:",
            "is not bound",
        ),
        ("/event new\n$e.kind = 1\n", "line 2:", "is not bound"),
        (
            "$e = /event new\n/event sign typed $e\n",
            "line 2:",
            "expected an object reference",
        ),
        (
            "$e = /event new\n/event sign $e typed\n",
            "line 2:",
            "invalid value 'typed' for '[ACCOUNT]'",
        ),
        (
            "$a = /account new\n/event sign $a $a\n",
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
