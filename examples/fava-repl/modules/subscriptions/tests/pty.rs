//! A subscription as a chip and a card (`docs/specs/e2e-apps.md`, A88, A89), driven through a real
//! pseudo-terminal: a `subscribe` line that binds nothing is dropped on the spot and says so; a
//! bound one is a chip that follows the relay's EOSE and the events that arrive, and a card when
//! expanded; a relay row opens the relay into a variable; and `drop` closes the REQ and ends the
//! chip with a summary. The app starts with no environment; the relay is an ordinary relay the
//! test owns.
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
/// Option+Down as iTerm2 sends it with the Option key set to Normal: xterm modifier 3 is Alt.
const ALT_DOWN: &str = "\x1b[1;3B";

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

/// An unassigned `subscribe` line has no widget and says it dropped; a bound one is a chip with
/// an EOSE glyph and an event count, which `/show` expands: the relay answers EOSE and a
/// published note arrives. A relay row opens the relay's chip, where the REQ is on the wire;
/// `drop($sub)` closes it, the relay follows and the subscription leaves the bar with its
/// summary.
pub fn a_subscription_is_a_chip_that_ends_on_drop(binary: &Path, launcher: &Path, relay: &Path) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let mut terminal = Terminal::spawn(binary, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    enter(&mut terminal, "use fava::Scope");
    enter(&mut terminal, "use fava_signer_local::LocalSigner");
    enter(&mut terminal, "use fava_event_builder::EventBuilder");
    enter(&mut terminal, "$k = LocalSigner::generate()");

    // Nothing is assigned: the subscription is dropped on the spot and the line says so. No chip
    // appears.
    enter(
        &mut terminal,
        &format!(
            "$fava.scoped(Scope::new().with_exclusive_relays([\"{}\"])).subscribe({{\"kinds\": [1]}})",
            relay.url
        ),
    );
    terminal.wait_for("dropped: assign it to keep it open");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- unassigned\n{screen}");
    assert!(!screen.contains("⌥↓"), "{screen}");
    assert!(!screen.contains("not bound"), "{screen}");

    // Assigned, it is a chip: the EOSE glyph and the events collected.
    enter(
        &mut terminal,
        &format!(
            "$sub = $fava.scoped(Scope::new().with_exclusive_relays([\"{}\"])).subscribe({{\"kinds\": [1]}})",
            relay.url
        ),
    );
    terminal.wait_for("● ↓0");
    let screen = terminal.screen();
    println!("--- the chip after EOSE\n{screen}");
    assert!(!screen.contains("Subscription"), "{screen}");
    assert!(!last_but_one(&screen).contains("$sub"), "{screen}");

    // `/show` expands the card.
    enter(&mut terminal, "/show $sub");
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

    // A note published to that relay reaches the subscription; the card lists it and the chip
    // counts it.
    enter(
        &mut terminal,
        &format!(
            "$s = $fava.scoped(Scope::new().with_signer($k).with_exclusive_relays([\"{}\"]))",
            relay.url
        ),
    );
    enter(
        &mut terminal,
        "$p = $s.publication($s.publish(EventBuilder::new().kind(1).content(\"hello subscription card\").finalize($k.public_key())))",
    );
    terminal.wait_for("1 event");
    terminal.wait_for("hello subscription card");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card with an event\n{screen}");
    let event = line_with(&screen, "kind 1  ");
    assert!(event.contains("hello subscription card"), "{screen}");
    assert!(event.contains("s ago"), "{screen}");
    assert!(last_but_one(&screen).contains("↓1"), "{screen}");

    // Option+Down moves into the bar; Up selects the card's last row, the relay's, which offers
    // `o open`; up from it is the title bar.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(UP);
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
    let variable = format!("$relay_{}", relay.host().replace(['.', ':'], "_"));
    terminal.wait_for(&format!(
        "fava> {variable} = $fava.relays().relay(\"{}\", null)",
        relay.url
    ));
    enter(&mut terminal, &format!("/show {variable}"));
    terminal.wait_for("fava2-e2e-isolated");
    terminal.wait_for("1 on the wire");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the relay's card\n{screen}");
    assert!(screen.contains("Relay  "), "{screen}");

    // Dropping the subscription closes its REQ: the relay's card follows, and the subscription
    // leaves the bar with a summary that keeps what it last showed.
    enter(&mut terminal, "drop($sub)");
    terminal.wait_for("$sub: dropped, 1 event, EOSE received, 1 relay request");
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

/// The status bar's last row, which is the one above the hint.
fn last_but_one(screen: &str) -> &str {
    let lines: Vec<&str> = screen.lines().collect();
    lines.len().checked_sub(2).map_or("", |index| lines[index])
}
