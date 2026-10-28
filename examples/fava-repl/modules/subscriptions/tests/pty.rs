//! A subscription drawn as a card (`docs/specs/e2e-apps.md`, A88), driven through a real
//! pseudo-terminal: a `subscribe` line that binds nothing keeps its REQ open under its widget's
//! name; the card follows the relay's EOSE and the events that arrive; a relay row opens the
//! relay's own card; and `drop` closes the REQ and ends the card with a summary. The app starts
//! with no environment; the relay is an ordinary relay the test owns.
#![cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use e2e_terminal::Terminal;

const ROWS: u16 = 50;
const COLUMNS: u16 = 160;
const UP: &str = "\x1b[A";
const DOWN: &str = "\x1b[B";
/// Option+Up as iTerm2 sends it with the Option key set to Normal: xterm modifier 3 is Alt.
const ALT_UP: &str = "\x1b[1;3A";

/// An ordinary relay the test owns, which serves a NIP-11 document named `fava2-e2e-isolated`.
struct OrdinaryRelay {
    child: Child,
    url: String,
}

impl OrdinaryRelay {
    fn start(launcher: &Path, relay: &Path) -> Self {
        let mut child = Command::new(launcher)
            .env("FAVA_E2E_RELAY_BIN", relay)
            .env("FAVA_E2E_RELAY_PORT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the ordinary relay");
        let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
        let url = loop {
            let line = lines
                .next()
                .expect("the relay announces its address")
                .expect("read the relay");
            if let Some(url) = line.strip_prefix("RELAY_BOUND=") {
                break url.to_owned();
            }
        };
        // The relay logs to the same pipe: keep reading it so the relay never blocks.
        std::thread::spawn(move || for _ in lines {});
        Self { child, url }
    }

    fn host(&self) -> &str {
        self.url.trim_start_matches("ws://")
    }
}

impl Drop for OrdinaryRelay {
    /// SIGTERM, so the launcher stops the relay and deletes its data.
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .arg(self.child.id().to_string())
            .status();
        let _ = self.child.wait();
    }
}

fn enter(terminal: &mut Terminal, text: &str) {
    terminal.send(text);
    terminal.send("\r");
}

/// The first line of `screen` that holds `wanted`.
fn line_with(screen: &str, wanted: &str) -> String {
    screen
        .lines()
        .find(|line| line.contains(wanted))
        .unwrap_or_else(|| panic!("no line holds {wanted:?}:\n{screen}"))
        .to_owned()
}

/// An unassigned `subscribe` line shows the card under `$w1` and keeps the subscription open: the
/// relay answers EOSE and a published note arrives. A relay row opens the relay's card, where the
/// REQ is on the wire; `drop($w1)` closes it, the relay card follows and the subscription card
/// leaves with its summary.
pub fn a_subscription_is_drawn_as_a_card_that_ends_on_drop(
    binary: &Path,
    launcher: &Path,
    relay: &Path,
) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let mut terminal = Terminal::spawn(binary, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    enter(&mut terminal, "use fava::Scope");
    enter(&mut terminal, "use fava_signer_local::LocalSigner");
    enter(&mut terminal, "use fava_event_builder::EventBuilder");
    enter(&mut terminal, "$k = LocalSigner::generate()");

    // Nothing is assigned: the card names the subscription, which stays open under that name.
    enter(
        &mut terminal,
        &format!(
            "$fava.scoped(Scope::new().with_exclusive_relays([\"{}\"])).subscribe({{\"kinds\": [1]}})",
            relay.url
        ),
    );
    terminal.wait_for("not bound: its widget names it $w1");
    terminal.wait_for("EOSE RECEIVED");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card after EOSE\n{screen}");
    assert!(screen.contains("Subscription"), "{screen}");
    assert!(screen.contains("1 relay request"), "{screen}");
    assert!(screen.contains("0 events"), "{screen}");
    assert!(screen.contains("none yet"), "{screen}");
    let row = line_with(&screen, &format!("{}  ", relay.host()));
    assert!(row.contains("● "), "{screen}");
    assert!(row.contains("active"), "{screen}");
    assert!(row.contains("EOSE ✓"), "{screen}");
    assert!(row.contains("{\"kinds\":[1]}"), "{screen}");

    // A note published to that relay reaches the subscription; the card lists it.
    enter(
        &mut terminal,
        &format!(
            "$s = $fava.scoped(Scope::new().with_signer($k).with_exclusive_relays([\"{}\"]))",
            relay.url
        ),
    );
    enter(
        &mut terminal,
        "$s.publish(EventBuilder::new().kind(1).content(\"hello subscription card\").finalize($k.public_key()))",
    );
    terminal.wait_for("1 event");
    terminal.wait_for("hello subscription card");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card with an event\n{screen}");
    let event = line_with(&screen, "kind 1  ");
    assert!(event.contains("hello subscription card"), "{screen}");
    assert!(event.contains("s ago"), "{screen}");

    // Option+Up selects the card's last row, the relay's, which offers `o open`; up from it is the
    // title bar.
    terminal.send(ALT_UP);
    terminal.wait_for("o open");
    terminal.send(UP);
    terminal.wait_for("d drop");
    let screen = terminal.screen();
    println!("--- the title bar selected\n{screen}");
    for action in ["c close REQs", "s stop", "d drop"] {
        assert!(screen.contains(action), "{action}: {screen}");
    }
    terminal.send(DOWN);
    terminal.wait_for("o open");
    terminal.send("o");
    terminal.wait_for(&format!(
        "fava> $fava.relays().relay(\"{}\", null)",
        relay.url
    ));
    terminal.wait_for("fava2-e2e-isolated");
    terminal.wait_for("1 on the wire");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the relay's card\n{screen}");
    assert!(screen.contains("Relay  "), "{screen}");

    // Dropping the subscription closes its REQ: the relay's card follows, and the subscription's
    // card leaves with a summary that keeps what it last showed.
    enter(&mut terminal, "drop($w1)");
    terminal.wait_for("$w1: dropped, 1 event, EOSE received, 1 relay request");
    terminal.wait_for("0 on the wire");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- dropped\n{screen}");
    assert!(!screen.contains("EOSE RECEIVED"), "{screen}");
    assert!(
        !screen.lines().any(|line| line.starts_with("error:")),
        "{screen}"
    );
}
