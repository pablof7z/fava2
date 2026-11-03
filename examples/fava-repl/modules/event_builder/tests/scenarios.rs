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
        .args(super::support::NO_INIT)
        .env("XDG_CONFIG_HOME", super::support::config_home())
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

/// Runs the script and requires success, every statement echoed and nothing on stderr.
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
            "{name}: statement did not run: {line}"
        );
    }
    assert!(!run.stdout.contains("> #"));
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    run
}

/// The first result printed after each echo of `line`, in order.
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
    serde_json::from_value(value).expect("a printed event is an Event")
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text value").to_owned()
}

/// Two accounts sign two notes; the owner's `Event::verify` accepts both.
pub fn signed_events_verify(binary: &Path, script: &str) {
    let run = checked_in(binary, "objects.txt", script);
    let account = |line: &str| result_after(&run.stdout, line)["pubkey"].clone();
    let alice = account("$alice = $alice_signer.public_key()");
    let bob = account("$bob = $bob_signer.public_key()");
    assert_ne!(alice, bob);
    assert!(text(&alice).len() == 64);
    let first = result_after(&run.stdout, "$note = $alice_signer.sign($draft)");
    let second = result_after(
        &run.stdout,
        "$bobs_note = $bob_signer.sign(EventBuilder::new().kind(1).set_content(\"Count me in\"))",
    );
    assert_eq!(first["pubkey"], alice);
    assert_eq!(second["pubkey"], bob);
    assert_eq!(
        first["tags"],
        serde_json::json!([["t", "nostr"], ["p", bob]])
    );
    assert_eq!(
        first["content"],
        "Trying fava2 this weekend with Bob #nostr"
    );
    assert_eq!(second["content"], "Count me in");
    // `verify()` returns null when the event verifies.
    assert_eq!(result_after(&run.stdout, "$note.verify()"), Value::Null);
    assert_eq!(
        result_after(&run.stdout, "$bobs_note.verify()"),
        Value::Null
    );
    // No account is set anywhere, so signing without one fails.
    assert_eq!(
        result_after(&run.stdout, "$none = $fava.sign($draft)"),
        serde_json::json!({ "error": true, "message": "NoSigner" })
    );
    assert_eq!(event(first).verify(), Ok(()));
    assert_eq!(event(second).verify(), Ok(()));
}

/// The drafts script covers JSON import, by-value methods, interpolation and finalizing.
pub fn drafts_script_passes(binary: &Path, script: &str) {
    let run = checked_in(binary, "drafts.txt", script);
    // A by-value method on a variable, alone on its line, says it did not bind.
    assert!(
        run.stdout
            .contains("not bound: $draft is unchanged; $draft = $draft.kind(7) keeps it\n"),
        "{}",
        run.stdout
    );
    assert_eq!(run.stdout.matches("not bound").count(), 1);
    let signed = event(result_after(
        &run.stdout,
        "$signed = $alice_signer.sign($draft)",
    ));
    assert_eq!(signed.verify(), Ok(()));
    assert_eq!(signed.created_at.as_secs(), 10000);
}

/// `tag_pubkey` and `tag_event` yield the rows the builder chooses, once each, and a written
/// duplicate is kept.
pub fn tagging_a_draft_adds_the_builders_rows(binary: &Path, script: &str) {
    let run = checked_in(binary, "tagging.txt", script);
    let key = |line: &str| text(&result_after(&run.stdout, line)["pubkey"]);
    let alice = key("$alice = $alice_signer.public_key()");
    let bob = key("$bob = $bob_signer.public_key()");
    let id = |line: &str| text(&result_after(&run.stdout, line)["id"]);
    let note = id(
        "$note = $alice_signer.sign(EventBuilder::new().kind(1).set_content(\"Who's coming to the meetup on Friday?\"))",
    );
    let article = id(
        "$article = $alice_signer.sign(EventBuilder::new().kind(30023).set_content(\"Relays are servers, and that is fine.\").tag([\"d\", \"relays-are-servers\"]))",
    );
    let tags = |line: &str| result_after(&run.stdout, line)["tags"].clone();
    let coordinate = format!("30023:{alice}:relays-are-servers");
    let shared = serde_json::json!([
        ["a", coordinate],
        ["e", article, "", alice],
        ["p", alice],
        ["e", note, "", alice]
    ]);

    assert_eq!(
        tags(
            "$share = EventBuilder::new().kind(1).set_content(\"Two good reads from Alice\").tag_event($article).tag_event($note)"
        ),
        shared
    );
    assert_eq!(result_after(&run.stdout, "$share.tags"), shared);
    assert_eq!(
        tags("$again = $share.tag_event($article).tag_pubkey($alice)"),
        shared
    );
    let mut with_bob = shared.as_array().unwrap().clone();
    with_bob.push(serde_json::json!(["p", bob]));
    assert_eq!(
        tags("$share = $share.tag_pubkey($bob)"),
        serde_json::Value::Array(with_bob)
    );
    assert_eq!(
        tags("$written = EventBuilder::new().tag([\"p\", \"${alice.pubkey}\"]).tag_pubkey($alice)"),
        serde_json::json!([["p", alice]])
    );
    assert_eq!(
        tags("$written = $written.tag([\"p\", \"${alice.pubkey}\"])"),
        serde_json::json!([["p", alice], ["p", alice]])
    );
    let signed = event(result_after(
        &run.stdout,
        "$shared = $bob_signer.sign($share)",
    ));
    assert_eq!(signed.verify(), Ok(()));
    assert_eq!(signed.tags.len(), 5);
}

/// `EventBuilder::reply` yields the NIP-10 rows for a reply to a note and to that reply, and the
/// signed replies verify.
pub fn replying_to_events_yields_nip10_tags(binary: &Path, script: &str) {
    let run = checked_in(binary, "reply.txt", script);
    let key = |line: &str| text(&result_after(&run.stdout, line)["pubkey"]);
    let alice = key("$alice = $alice_signer.public_key()");
    let bob = key("$bob = $bob_signer.public_key()");
    let carol = key("$carol = $carol_signer.public_key()");
    let signed = |line: &str| event(result_after(&run.stdout, line));
    let note = signed(
        "$note = $alice_signer.sign(EventBuilder::new().kind(1).set_content(\"Who's coming to the meetup on Friday?\").tag_pubkey($carol))",
    );
    let first = signed(
        "$reply = $bob_signer.sign(EventBuilder::reply($note).set_content(\"I'll be there\"))",
    );
    let second = signed(
        "$answer = $carol_signer.sign(EventBuilder::reply($reply).set_content(\"Me too, see you both\"))",
    );

    let rows = |event: &Event| serde_json::to_value(&event.tags).unwrap();
    assert_eq!(
        rows(&first),
        serde_json::json!([
            ["e", note.id.to_hex(), "", "root", alice],
            ["p", alice],
            ["p", carol]
        ])
    );
    assert_eq!(first.kind.as_u16(), 1);
    assert_eq!(
        rows(&second),
        serde_json::json!([
            ["e", note.id.to_hex(), "", "root", alice],
            ["e", first.id.to_hex(), "", "reply", bob],
            ["p", bob],
            ["p", alice],
            ["p", carol]
        ])
    );
    assert_eq!(second.verify(), Ok(()));
    assert_eq!(second.content, "Me too, see you both");
}

/// `EventBuilder::reply` to a kind 30023 article yields the NIP-22 rows, and so does a reply to that
/// comment, which keeps the comment's root scope; the signed comments verify.
pub fn replying_to_other_kinds_yields_nip22_comments(binary: &Path, script: &str) {
    let run = checked_in(binary, "comment.txt", script);
    let key = |line: &str| text(&result_after(&run.stdout, line)["pubkey"]);
    let alice = key("$alice = $alice_signer.public_key()");
    let bob = key("$bob = $bob_signer.public_key()");
    let signed = |line: &str| event(result_after(&run.stdout, line));
    let article = signed(
        "$article = $alice_signer.sign(EventBuilder::new().kind(30023).set_content(\"Relays are servers, and that is fine.\").tag([\"d\", \"relays-are-servers\"]).tag([\"title\", \"Relays are servers\"]))",
    );
    let comment = signed(
        "$comment = $bob_signer.sign(EventBuilder::reply($article).set_content(\"Great read, bookmarked\"))",
    );
    let answer = signed(
        "$answer = $carol_signer.sign(EventBuilder::reply($comment).set_content(\"Same, the part on outbox routing especially\"))",
    );
    let coordinate = format!("30023:{alice}:relays-are-servers");
    let rows = |event: &Event| serde_json::to_value(&event.tags).unwrap();

    assert_eq!(comment.kind.as_u16(), 1111);
    assert_eq!(
        rows(&comment),
        serde_json::json!([
            ["A", coordinate],
            ["K", "30023"],
            ["P", alice],
            ["a", coordinate],
            ["e", article.id.to_hex(), "", alice],
            ["k", "30023"],
            ["p", alice]
        ])
    );
    assert_eq!(
        rows(&answer),
        serde_json::json!([
            ["A", coordinate],
            ["K", "30023"],
            ["P", alice],
            ["e", comment.id.to_hex(), "", bob],
            ["k", "1111"],
            ["p", bob]
        ])
    );
    assert_eq!(comment.verify(), Ok(()));
    assert_eq!(comment.content, "Great read, bookmarked");
    assert_eq!(answer.verify(), Ok(()));
    assert_eq!(
        answer.content,
        "Same, the part on outbox routing especially"
    );
}

/// Events built through the builder's `id`, `pubkey` and `sig` fail `Event::verify` with the name
/// each failure has, and the script's own checks agree.
pub fn built_events_fail_verification_by_name(binary: &Path, script: &str) {
    let run = checked_in(binary, "tampering.txt", script);
    let printed = |line: &str| event(result_after(&run.stdout, line));
    let note = printed(
        "$note = $alice_signer.sign(EventBuilder::new().kind(1).set_content(\"Meetup on Friday at 7\").add_tags([[\"t\", \"nostr\"]]).created_at(10000))",
    );
    assert_eq!(note.verify(), Ok(()));
    let wrong_id = printed(
        "$wrong_id = $copy.id(\"0000000000000000000000000000000000000000000000000000000000000000\").finalize($alice)",
    );
    assert_eq!(wrong_id.verify(), Err(VerifyError::Id));
    let signed_wrong = printed(
        "$signed_wrong = $alice_signer.sign($copy.id(\"0000000000000000000000000000000000000000000000000000000000000000\"))",
    );
    assert_eq!(signed_wrong.verify(), Err(VerifyError::Id));
    assert_ne!(signed_wrong.sig, None);
    let edited = printed(
        "$edited = EventBuilder::from($note).set_content(\"Meetup is cancelled\").created_at($note.created_at).id($note.id).sig($note.sig).finalize($alice)",
    );
    assert_eq!((edited.id, edited.sig), (note.id, note.sig));
    assert_eq!(edited.verify(), Err(VerifyError::Id));
    let unsigned = printed("$unsigned = $copy.finalize($alice)");
    assert_eq!(unsigned.verify(), Err(VerifyError::Unsigned));
    let forged = printed("$forged = $copy.sig($other.sig).finalize($alice)");
    assert_eq!(forged.verify(), Err(VerifyError::Signature));
    let restored = printed("$restored = $copy.id($note.id).sig($note.sig).finalize($alice)");
    assert_eq!(restored, note);
    assert_eq!(restored.verify(), Ok(()));
    // The script's `assert_eq!`s check the same names.
    for name in ["Id", "Id", "Id", "Unsigned", "Signature"] {
        assert!(
            run.stdout.contains(&format!(
                "> assert_eq!($v.message, \"{name}\")\n\"{name}\"\n"
            )),
            "{name}: {}",
            run.stdout
        );
    }
}

/// `help!()` shows the forms and the mounted modules; `help!` of a path lists its signatures.
pub fn help_shows_the_forms_and_the_bindings(binary: &Path) {
    let top = run(binary, "help!()\n");
    assert_eq!(top.status, Some(0), "{}", top.stderr);
    for text in [
        "Forms:",
        "assert_eq!(a, b)",
        "fava_event_builder",
        "fava_signer_local",
    ] {
        assert!(top.stdout.contains(text), "{text}: {}", top.stdout);
    }
    let builder = run(binary, "help!(fava_event_builder::EventBuilder)\n");
    assert_eq!(builder.status, Some(0), "{}", builder.stderr);
    for text in [
        "fn kind(self, kind: impl Into<Kind>) -> Self",
        "pub fn finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError>",
        "fn from(event: &Event) -> Self",
    ] {
        assert!(builder.stdout.contains(text), "{text}: {}", builder.stdout);
    }
    let value = run(
        binary,
        &format!("{}\nhelp!($fava)\n", super::support::ASSEMBLE_FAVA),
    );
    assert!(value.stdout.contains("pub fn publish("), "{}", value.stdout);
    // The slash built-ins and the old `/sign` are gone from the language.
    for gone in ["/sign x y\n", "/expect 1 == 1\n", "/help\n"] {
        assert_eq!(run(binary, gone).status, Some(1), "{gone}");
    }
}

/// A failing line ends a script, names its number and exits nonzero; no later line runs.
pub fn a_failing_script_reports_its_line(binary: &Path) {
    let prelude = "$a = LocalSigner::generate().public_key()\n";
    let signing = format!(
        "{}\n$d = EventBuilder::new().kind(1)\n$fava.sign($d)\n$fava\n",
        super::support::ASSEMBLE_FAVA
    );
    for (script, line, message) in [
        // fava's own errors end a script unless a binding captures them.
        (
            "$e = EventBuilder::new()\n$e.finalize($a)\n$fava\n",
            "line 3:",
            "MissingKind",
        ),
        (signing.as_str(), "line 4:", "NoSigner"),
        (
            "$e = EventBuilder::new().kind(1).finalize($a)\n$e.verify()\n$fava\n",
            "line 3:",
            "Unsigned",
        ),
        // The REPL's own errors end a script even under a binding.
        ("$x = $nobody\n$fava\n", "line 2:", "`$nobody` is not bound"),
        (
            "$x = EventBuilder::new().kind(\"one\")\n$fava\n",
            "line 2:",
            "argument `kind: impl Into<Kind>`",
        ),
        (
            "$x = EventBuilder::new().finalize(\"nope\")\n$fava\n",
            "line 2:",
            "argument `pubkey: PublicKey`",
        ),
        (
            "$d = EventBuilder::new()\n$x = EventBuilder::reply($d)\n$fava\n",
            "line 3:",
            "expected Event, got EventBuilder",
        ),
        (
            "$d = EventBuilder::new().nope()\n$fava\n",
            "line 2:",
            "has no method `nope`",
        ),
        ("$d.kind = 1\n$fava\n", "line 2:", "expected"),
        ("$d = EventBuilder::new(\n", "line 2:", "never closed"),
        (
            "$x = fava_groups::Group::new()\n$fava\n",
            "line 2:",
            "no module or item is named `fava_groups`",
        ),
        ("assert_eq!(1, 2)\n$fava\n", "line 2:", "expected 2, got 1"),
        (
            "assert!($a.nope() == 1)\n$fava\n",
            "line 2:",
            "has no method `nope`",
        ),
    ] {
        let script = format!("{prelude}{script}");
        let run = run(binary, &script);
        assert_eq!(run.status, Some(1), "{script}\n{}", run.stderr);
        assert!(run.stderr.starts_with(line), "{script}: {}", run.stderr);
        assert!(run.stderr.contains(message), "{script}: {}", run.stderr);
        assert!(
            !run.stdout.trim_end().ends_with("\"Fava\""),
            "no line runs after the failing one: {script}"
        );
    }
}
