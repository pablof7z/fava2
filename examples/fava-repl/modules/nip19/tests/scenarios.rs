//! Process assertions shared by the Cargo and Bazel harnesses. The app needs no relay.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use fava_nip19::{Nip19, decode};
use fava_primitives::{Event, PublicKey};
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
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    run
}

/// The result printed after the one echo of `line`.
fn result_after(stdout: &str, line: &str) -> Value {
    let echo = format!("> {line}");
    let mut lines = stdout.lines();
    let mut found = Vec::new();
    while let Some(text) = lines.next() {
        if text == echo {
            let result = lines.next().expect("a result follows its echo");
            found.push(serde_json::from_str(result).expect("a result is one JSON value"));
        }
    }
    assert_eq!(found.len(), 1, "{line}");
    found.remove(0)
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text value").to_owned()
}

/// What the REPL printed is what `fava-nip19` reads back: the text it wrote decodes, in the
/// library, to the event's own fields.
pub fn events_encode_to_the_references_they_should(binary: &Path, script: &str) {
    let run = checked_in(binary, "events.txt", script);
    let bob = PublicKey::from_hex(&text(
        &result_after(&run.stdout, "$bob = $bob_signer.public_key()")["pubkey"],
    ))
    .unwrap();
    let note: Event = serde_json::from_value(result_after(
        &run.stdout,
        "$note = $bob_signer.sign(EventBuilder::new().kind(1).set_content(\"Slides from today's talk are up\"))",
    ))
    .unwrap();
    let article: Event = serde_json::from_value(result_after(
        &run.stdout,
        "$article = $bob_signer.sign(EventBuilder::new().kind(30023).set_content(\"How the talk went\").tag([\"d\", \"talk-recap\"]))",
    ))
    .unwrap();
    let relays = || {
        vec![
            "wss://nos.lol".to_owned(),
            "wss://relay.damus.io".to_owned(),
        ]
    };

    let nevent = text(&result_after(
        &run.stdout,
        "$nevent = Nip19::encode_event($note, [\"wss://nos.lol\", \"wss://relay.damus.io\"])",
    ));
    assert_eq!(
        decode(&nevent).unwrap(),
        Nip19::Nevent {
            id: note.id,
            relays: relays(),
            author: Some(bob),
            kind: Some(1),
        }
    );
    let naddr = text(&result_after(
        &run.stdout,
        "$naddr = Nip19::encode_event($article, [\"wss://nos.lol\"])",
    ));
    assert_eq!(
        decode(&naddr).unwrap(),
        Nip19::Naddr {
            identifier: "talk-recap".into(),
            public_key: bob,
            kind: 30023,
            relays: vec!["wss://nos.lol".into()],
        }
    );
    assert_eq!(article.verify(), Ok(()));

    let nprofile = text(&result_after(
        &run.stdout,
        "$nprofile = Nip19::encode_pubkey($bob, [\"wss://nos.lol\", \"wss://relay.damus.io\"])",
    ));
    assert_eq!(
        decode(&nprofile).unwrap(),
        Nip19::Nprofile {
            public_key: bob,
            relays: relays(),
        }
    );
    let parent = text(&result_after(
        &run.stdout,
        "$parent = encode(Nip19::Nevent { id: $reply.tags.0.1, relays: [], author: $reply.tags.0.4, kind: null })",
    ));
    assert_eq!(
        decode(&parent).unwrap(),
        Nip19::Nevent {
            id: note.id,
            relays: vec![],
            author: Some(bob),
            kind: None,
        }
    );
    let bare_nevent = text(&result_after(
        &run.stdout,
        "$bare_nevent = encode(Nip19::Nevent { id: $note.id, relays: [], author: null, kind: null })",
    ));
    assert_eq!(
        decode(&bare_nevent).unwrap(),
        Nip19::Nevent {
            id: note.id,
            relays: vec![],
            author: None,
            kind: None,
        }
    );
}

/// Published NIP-19 text decodes to the documented fields, and bad text fails with the
/// library's message.
pub fn published_text_decodes_and_bad_text_fails(binary: &Path, script: &str) {
    let run = checked_in(binary, "decode.txt", script);
    let profile = result_after(
        &run.stdout,
        "$profile = decode(\"nprofile1qqsrhuxx8l9ex335q7he0f09aej04zpazpl0ne2cgukyawd24mayt8gpp4mhxue69uhhytnc9e3k7mgpz4mhxue69uhkg6nzv9ejuumpv34kytnrdaksjlyr9p\")",
    );
    assert_eq!(
        profile["Nprofile"]["relays"],
        serde_json::json!(["wss://r.x.com", "wss://djbas.sadkb.com"])
    );
    assert_eq!(
        result_after(&run.stdout, "$bad = decode(\"npub1notvalid\")"),
        serde_json::json!({
            "error": true,
            "message": "NIP-19 text has invalid Bech32 encoding or checksum"
        })
    );
}

/// `help!` lists the module's signatures.
pub fn help_shows_the_bindings(binary: &Path) {
    let module = run(binary, "help!()\n");
    assert_eq!(module.status, Some(0), "{}", module.stderr);
    assert!(module.stdout.contains("fava_nip19"), "{}", module.stdout);
    let item = run(binary, "help!(fava_nip19::Nip19)\n");
    assert_eq!(item.status, Some(0), "{}", item.stderr);
    for text in [
        "pub fn encode_event<R: Into<String>>(event: &Event, relays: impl IntoIterator<Item = R>) -> Result<String, Error>",
        "Npub(public_key: PublicKey)",
        "Nprofile { public_key: PublicKey, relays: Vec<String> }",
    ] {
        assert!(item.stdout.contains(text), "{text}: {}", item.stdout);
    }
    let functions = run(binary, "help!(fava_nip19)\n");
    assert!(
        functions
            .stdout
            .contains("pub fn decode(text: &str) -> Result<Nip19, Error>"),
        "{}",
        functions.stdout
    );
}

/// A call the REPL cannot convert ends the script and names the parameter.
pub fn a_failing_script_reports_its_line(binary: &Path) {
    let prelude = "";
    for (script, line, message) in [
        (
            "$x = Nip19::Npub(\"nope\")\n",
            "line 1:",
            "argument `public_key: PublicKey`",
        ),
        (
            "$x = encode(\"npub1\")\n",
            "line 1:",
            "argument `value: &Nip19`: expected Nip19",
        ),
        (
            "$x = Nip19::Nprofile(\"k\", [])\n",
            "line 1:",
            "`Nip19::Nprofile` is a struct, written `Nprofile { public_key: PublicKey, relays: Vec<String> }`",
        ),
        (
            "$x = Nip19::Npub { public_key: \"k\" }\n",
            "line 1:",
            "`Nip19::Npub` is a function, called `Npub(public_key: PublicKey)`",
        ),
        (
            "$x = Nip19::Nprofile { public_key: \"k\", relay: [] }\n",
            "line 1:",
            "`Nip19::Nprofile` has no field `relay`",
        ),
        (
            "$x = Nip19::Nprofile { relays: [] }\n",
            "line 1:",
            "`Nip19::Nprofile` is missing field(s) public_key",
        ),
        (
            "$x = Nip19::Nprofile { public_key: \"k\", relays: [] }\n",
            "line 1:",
            "argument `public_key: PublicKey`",
        ),
    ] {
        let script = format!("{prelude}{script}");
        let run = run(binary, &script);
        assert_eq!(run.status, Some(1), "{script}\n{}", run.stderr);
        assert!(run.stderr.starts_with(line), "{script}: {}", run.stderr);
        assert!(run.stderr.contains(message), "{script}: {}", run.stderr);
    }
}
