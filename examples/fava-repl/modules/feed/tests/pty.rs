//! A feed as a chip and a card (`docs/specs/e2e-apps.md`, A85, A89), driven through a real
//! pseudo-terminal: a bound `Feed::new` line is a chip that counts the events; `/show` expands it
//! to a card of the events newest first; `l` on the card loads older events. The app starts with
//! no environment; the relay is an ordinary relay the test owns.
#![cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use e2e_terminal::Terminal;

const ROWS: u16 = 50;
const COLUMNS: u16 = 160;
const UP: &str = "\x1b[A";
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

/// The feed over three notes on one relay, reading one at a time: its chip counts what it shows,
/// its card lists it, a `load_older` line and the card's `l` key each add the next older note.
pub fn a_feed_is_a_chip_and_a_card_that_loads_older(binary: &Path, launcher: &Path, relay: &Path) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let mut terminal = Terminal::spawn(
        binary,
        &super::support::NO_INIT,
        &[("XDG_CONFIG_HOME", &super::support::config_home())],
        ROWS,
        COLUMNS,
    );
    terminal.wait_for("fava>");
    enter(&mut terminal, super::support::ASSEMBLE_FAVA);
    terminal.wait_for_last_row("fava>");
    enter(&mut terminal, "$k = LocalSigner::generate()");
    enter(&mut terminal, "$pk = $k.public_key()");
    for (content, at) in [("oldest note", 1), ("middle note", 2), ("newest note", 3)] {
        enter(
            &mut terminal,
            &format!(
                "seed($k, \"{}\", EventBuilder::new().kind(1).set_content(\"{content}\").created_at({}))",
                relay.url,
                1_700_000_000 + at
            ),
        );
        terminal.wait_for(&format!("\"created_at\": {}", 1_700_000_000 + at));
        terminal.settle(Duration::from_millis(300));
    }

    // Assigned, a feed is a chip: the events it shows.
    enter(
        &mut terminal,
        &format!(
            "$feed = Feed::new([$fava.subscribe({{\"authors\": [$pk], \"kinds\": [1], \"limit\": 1}}).only_on_relays([\"{}\"])])",
            relay.url
        ),
    );
    terminal.wait_for("≡ ↓1");

    // `/show` expands the card: the newest note only.
    enter(&mut terminal, "/show $feed");
    terminal.wait_for("1 event");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card\n{screen}");
    assert!(screen.contains("FEED"), "{screen}");
    assert!(
        line_with(&screen, "kind 1  ").contains("newest note"),
        "{screen}"
    );
    assert_eq!(screen.matches("kind 1  ").count(), 1, "{screen}");

    // A line loads the next older note from the relay.
    enter(&mut terminal, "$feed.load_older(1)");
    terminal.wait_for("2 events");
    terminal.wait_for("middle note");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- after load_older\n{screen}");
    assert!(screen.contains("≡ ↓2"), "{screen}");

    // The card's `l` key runs the same call with its page size.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(UP);
    terminal.wait_for("l load older");
    terminal.send("l");
    terminal.wait_for("fava> $feed.load_older(20)");
    terminal.wait_for("3 events");
    terminal.wait_for("oldest note");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- after l\n{screen}");
    assert!(screen.contains("≡ ↓3"), "{screen}");
    assert!(
        !screen.lines().any(|line| line.starts_with("error:")),
        "{screen}"
    );
}

/// The card's relay rows and provenance, and the arrivals it holds back: a note that arrives live
/// is counted as `↑1 new` and drawn only after the `n` key.
pub fn a_card_lists_its_relays_and_holds_new_arrivals_back(
    binary: &Path,
    launcher: &Path,
    relay: &Path,
) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let host = relay.url.trim_start_matches("ws://").to_owned();
    let mut terminal = Terminal::spawn(
        binary,
        &super::support::NO_INIT,
        &[("XDG_CONFIG_HOME", &super::support::config_home())],
        ROWS,
        COLUMNS,
    );
    terminal.wait_for("fava>");
    enter(&mut terminal, super::support::ASSEMBLE_FAVA);
    terminal.wait_for_last_row("fava>");
    enter(&mut terminal, "$k = LocalSigner::generate()");
    enter(&mut terminal, "$pk = $k.public_key()");
    enter(
        &mut terminal,
        &format!(
            "seed($k, \"{}\", EventBuilder::new().kind(1).set_content(\"first note\").created_at(1700000001))",
            relay.url
        ),
    );
    terminal.wait_for("\"created_at\": 1700000001");
    terminal.settle(Duration::from_millis(300));
    enter(
        &mut terminal,
        &format!(
            "$feed = Feed::new([$fava.subscribe({{\"authors\": [$pk], \"kinds\": [1], \"limit\": 1}}).only_on_relays([\"{}\"])])",
            relay.url
        ),
    );
    terminal.wait_for("≡ ↓1");
    enter(&mut terminal, "/show $feed");
    terminal.wait_for("Relays");
    terminal.wait_for("head ✓");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card\n{screen}");
    // The relay's row: subscription, relay, status, head, pages. The event row names its relay.
    let relay_row = screen
        .lines()
        .find(|line| line.contains("#0") && line.contains("head ✓"))
        .unwrap_or_else(|| panic!("no relay row:\n{screen}"));
    assert!(relay_row.contains(&host), "{screen}");
    assert!(relay_row.contains("ready"), "{screen}");
    assert!(relay_row.contains("0 pages"), "{screen}");
    assert!(line_with(&screen, "first note").contains(&host), "{screen}");

    // A note that arrives live is held back: the chip and the card count it.
    enter(
        &mut terminal,
        &format!(
            "seed($k, \"{}\", EventBuilder::new().kind(1).set_content(\"second note\").created_at(1700000002))",
            relay.url
        ),
    );
    terminal.wait_for("↑1 new");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- held back\n{screen}");
    assert!(screen.contains("≡ ↓2"), "{screen}");
    assert!(
        !screen.contains("kind 1  ") || !line_with(&screen, "kind 1  ").contains("second note")
    );

    // `n` shows it.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(UP);
    terminal.wait_for("n show new");
    terminal.send("n");
    terminal.wait_for("fava> $feed.reveal()");
    terminal.wait_for("second note");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- after n\n{screen}");
    assert!(!screen.contains("↑1 new"), "{screen}");
    assert!(
        !screen.lines().any(|line| line.starts_with("error:")),
        "{screen}"
    );
}
