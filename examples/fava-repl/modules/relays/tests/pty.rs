//! The relay pool and a relay drawn as cards (`docs/specs/e2e-apps.md`, A86), driven through a
//! real pseudo-terminal: the pool card's rows follow relays as they connect, fail and lose their
//! REQs; a relay row's `o open` reads that relay, whose own card shows its NIP-11 document and its
//! REQs; and `x hide` takes a card off with its summary. The app starts with no environment; the
//! relays are an ordinary relay the test owns and a port nothing listens on.
#![cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use e2e_terminal::Terminal;

const ROWS: u16 = 50;
const COLUMNS: u16 = 160;
const UNREACHABLE: &str = "ws://127.0.0.1:9";
const UP: &str = "\x1b[A";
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

/// The first line of `text` that holds `wanted`.
fn position(text: &str, wanted: &str) -> usize {
    text.lines()
        .position(|line| line.contains(wanted))
        .unwrap_or_else(|| panic!("no line holds {wanted:?}:\n{text}"))
}

/// The line of the screen that holds `wanted`.
fn line_with(screen: &str, wanted: &str) -> String {
    screen
        .lines()
        .nth(position(screen, wanted))
        .unwrap()
        .to_owned()
}

/// A line binding the pool's relays shows the pool card, whose rows follow each relay; a relay
/// row opens that relay's own card, with its NIP-11 document and its REQs; both cards stay until
/// hidden, and leave a summary.
pub fn the_pool_and_a_relay_are_drawn_as_cards(binary: &Path, launcher: &Path, relay: &Path) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let mut terminal = Terminal::spawn(binary, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    enter(&mut terminal, "use fava::Scope");

    // Nothing has used a relay: the pool card says so.
    enter(&mut terminal, "$pool = $fava.relays().relays()");
    terminal.wait_for("Relay pool");
    terminal.wait_for("no relays yet");
    let screen = terminal.screen();
    println!("--- the empty pool\n{screen}");
    assert!(screen.contains("0 OF 0 CONNECTED"), "{screen}");
    assert!(!screen.contains("[]"), "{screen}");

    // A read on the owned relay connects it; a read on a port nothing listens on fails. The
    // card's rows follow without another line reading the pool.
    enter(
        &mut terminal,
        &format!(
            "$sub = $fava.scoped(Scope::new().with_exclusive_relays([\"{}\"])).subscribe({{\"kinds\": [1]}})",
            relay.url
        ),
    );
    terminal.wait_for("1 OF 1 CONNECTED");
    // The subscriptions have cards of their own (A88); this test is about the pool's.
    enter(&mut terminal, "/hide $sub");
    enter(
        &mut terminal,
        &format!(
            "$bad = $fava.scoped(Scope::new().with_exclusive_relays([\"{UNREACHABLE}\"])).subscribe({{\"kinds\": [1]}})"
        ),
    );
    terminal.wait_for("1 OF 2 CONNECTED");
    terminal.wait_for("1 failed");
    enter(&mut terminal, "/hide $bad");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- one relay connected, one failed\n{screen}");
    let good = line_with(&screen, &format!("{}  ", relay.host()));
    assert!(good.contains("● "), "{screen}");
    assert!(good.contains("connected"), "{screen}");
    assert!(good.contains("1 REQ"), "{screen}");
    let bad = line_with(&screen, "127.0.0.1:9 ");
    assert!(bad.contains("✕ "), "{screen}");
    assert!(bad.contains("failed"), "{screen}");

    // Option+Up selects the pool's last row; up to the owned relay's row, which offers `o open`.
    terminal.send(ALT_UP);
    terminal.wait_for("x hide");
    for _ in 0..3 {
        let screen = terminal.screen();
        if screen
            .lines()
            .any(|line| line.contains('▸') && line.contains(relay.host()))
        {
            break;
        }
        terminal.send(UP);
        terminal.settle(Duration::from_millis(200));
    }
    let screen = terminal.screen();
    println!("--- the owned relay's row selected\n{screen}");
    assert!(line_with(&screen, "▸").contains(relay.host()), "{screen}");
    assert!(screen.contains("o open"), "{screen}");

    // `o` runs the line that reads the relay from the pool: its card shows the NIP-11 document
    // once fetched, and the read's REQ with its EOSE.
    terminal.send("o");
    terminal.wait_for(&format!(
        "fava> $fava.relays().relay(\"{}\", null)",
        relay.url
    ));
    terminal.wait_for("not bound: its widget names it $w1");
    terminal.wait_for("fava2-e2e-isolated");
    terminal.wait_for("EOSE ✓");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the relay card\n{screen}");
    assert!(screen.contains("1 on the wire"), "{screen}");
    assert!(line_with(&screen, "EOSE ✓").contains("active"), "{screen}");
    assert!(
        line_with(&screen, "EOSE ✓").contains("{\"kinds\":[1]}"),
        "{screen}"
    );
    assert!(line_with(&screen, "  NIPs").contains("11"), "{screen}");
    assert!(screen.contains("software"), "{screen}");

    // Dropping the read closes its REQ: both cards follow.
    enter(&mut terminal, "drop($sub)");
    terminal.wait_for("0 on the wire");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the read dropped\n{screen}");
    assert!(
        line_with(&screen, &format!("{}  ", relay.host())).contains("0 REQs"),
        "{screen}"
    );

    // Neither card ends; `/hide` and the `x hide` action take each off with its summary.
    enter(&mut terminal, "/hide $w1");
    terminal.wait_for(&format!("$w1: {}", relay.url));
    terminal.send(ALT_UP);
    terminal.wait_for("x hide");
    terminal.send("x");
    terminal.wait_for("fava> /hide $pool");
    terminal.wait_for("$pool: 2 relays, ");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- both hidden\n{screen}");
    assert!(!screen.contains("Relay pool"), "{screen}");
    let summary = line_with(&screen, "$pool: 2 relays");
    assert!(summary.contains("1 failed"), "{screen}");
    assert!(summary.contains("(127.0.0.1:9: "), "{screen}");
    // No line failed; the connection error in the summary is the relay's.
    assert!(
        !screen.lines().any(|line| line.starts_with("error:")),
        "{screen}"
    );
}
