//! The relay pool and a relay as chips and cards (`docs/specs/e2e-apps.md`, A86, A89), driven
//! through a real pseudo-terminal: the pool card's rows follow relays as they connect, fail and
//! lose their REQs; a relay row's `o open` reads that relay into a variable, whose card shows its
//! NIP-11 document and its REQs; and `x hide` collapses a card to its chip. The app starts with no
//! environment; the relays are an ordinary relay the test owns and a port nothing listens on.
#![cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use e2e_terminal::Terminal;

const ROWS: u16 = 50;
const COLUMNS: u16 = 160;
const UNREACHABLE: &str = "ws://127.0.0.1:9";
const UP: &str = "\x1b[A";
/// Option+Down as iTerm2 sends it with the Option key set to Normal: xterm modifier 3 is Alt.
const ALT_DOWN: &str = "\x1b[1;3B";
const RIGHT: &str = "\x1b[C";
const TAB: &str = "\t";
const ESC: &str = "\x1b";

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

/// Only the card, excluding ordinary command echoes/results in terminal scrollback.
fn traffic_card(screen: &str) -> String {
    screen
        .lines()
        .skip_while(|line| !line.contains("Traffic log ·"))
        .take_while(|line| !line.starts_with("fava>"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The card with its screen wrapping removed: a 160-column row cuts long raw events mid-token.
fn traffic_text(screen: &str) -> String {
    traffic_card(screen).replace('\n', "")
}

fn wait_for_traffic(terminal: &mut Terminal, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !traffic_text(&terminal.screen()).contains(text) {
        assert!(
            Instant::now() < deadline,
            "the traffic card never showed {text:?}:\n{}",
            terminal.screen()
        );
        terminal.settle(Duration::from_millis(10));
    }
}

pub fn traffic_is_a_live_widget_with_complete_navigable_history(
    binary: &Path,
    launcher: &Path,
    relay_binary: &Path,
    script: &Path,
) {
    let relay = OrdinaryRelay::start(launcher, relay_binary);
    let relay_var = format!("relay={}", relay.url);
    let mut terminal = Terminal::spawn(
        binary,
        &["-c", script.to_str().unwrap(), "--var", &relay_var],
        &[],
        ROWS,
        COLUMNS,
    );
    terminal.wait_for("Traffic log · 5 observations");
    wait_for_traffic(&mut terminal, "[\"EOSE\",\"fava-2\"]");
    wait_for_traffic(&mut terminal, "Alice: already on the relay");
    wait_for_traffic(&mut terminal, "Bob: an independent subscription");
    let initial = traffic_text(&terminal.screen());
    assert!(initial.contains("Alice: already on the relay"), "{initial}");
    assert!(
        initial.contains("Bob: an independent subscription"),
        "{initial}"
    );
    assert_eq!(initial.matches("[\"REQ\",").count(), 1, "{initial}");
    println!(
        "--- ordinary traffic widget after the actual init script\n{}",
        terminal.screen()
    );

    // Two logical subscriptions share one written REQ. The script already checks each one's
    // own event list; these assertions check the shared wire demand and retained observations.
    enter(&mut terminal, "/hide $traffic");
    terminal.wait_until_gone("Traffic log ·");
    enter(&mut terminal, "assert_eq!($r.subscriptions().count, 2)");
    enter(&mut terminal, "assert_eq!($r.subscriptions().1.holders, 2)");
    enter(
        &mut terminal,
        "assert_eq!($r.subscriptions().1.filters.0.authors.count, 2)",
    );
    enter(&mut terminal, "assert_eq!($traffic.entries.count, 5)");

    // Changing the same live Filter updates $main. Keep $peer alive: its shared base REQ must
    // stay unchanged, with Carol backfilled separately and no fold yet.
    enter(&mut terminal, "$filter.authors([$alice, $carol])");
    terminal.wait_for("⇅9");
    assert!(
        !terminal.screen().contains("Carol: backfill me when added"),
        "hidden traffic must not leak into console output"
    );
    enter(&mut terminal, "wait!($main.event_count == 2)");
    enter(
        &mut terminal,
        "assert_eq!($main.events, [$carol_note, $alice_note])",
    );
    enter(&mut terminal, "assert_eq!($peer.events, [$bob_note])");
    enter(&mut terminal, "assert_eq!($r.subscriptions().count, 3)");
    enter(&mut terminal, "assert_eq!($r.subscriptions().1.holders, 2)");
    enter(&mut terminal, "assert_eq!($r.subscriptions().2.holders, 1)");
    enter(
        &mut terminal,
        "assert_eq!($r.subscriptions().2.filters.0.authors, [$carol])",
    );
    enter(&mut terminal, "assert_eq!($traffic.entries.count, 9)");
    enter(&mut terminal, "/show $traffic");
    terminal.wait_for("Traffic log · 9 observations");
    wait_for_traffic(&mut terminal, "[\"EOSE\",\"fava-3\"]");
    let shared = traffic_text(&terminal.screen());
    assert!(shared.contains("Carol: backfill me when added"), "{shared}");
    assert_eq!(shared.matches("[\"REQ\",").count(), 2, "{shared}");
    assert!(!shared.contains("\"limit\""), "{shared}");
    assert!(!shared.contains("[\"CLOSE\","), "{shared}");
    println!(
        "--- reactive addition while the original REQ still has two holders\n{}",
        terminal.screen()
    );

    // Only releasing the peer makes the growing subscription the sole holder. Its fold uses
    // the current Alice/Carol filter, excluding Bob despite his presence in the old shared REQ.
    enter(&mut terminal, "drop($peer)");
    enter(&mut terminal, "wait!($r.subscriptions().count == 2)");
    enter(
        &mut terminal,
        "assert_eq!($r.subscriptions().1.filters.0.authors, $main.requests().0.filters.0.authors)",
    );
    terminal.wait_for("Traffic log · 17 observations");
    wait_for_traffic(&mut terminal, "[\"CLOSE\",\"fava-2\"]");
    wait_for_traffic(&mut terminal, "[\"CLOSE\",\"fava-3\"]");
    let screen = terminal.screen();
    let card = traffic_text(&screen);
    assert!(card.contains("\"limit\":1"), "{screen}");
    let union_eose = card.find("[\"EOSE\",\"fava-4\"]").unwrap();
    assert!(union_eose < card.find("[\"CLOSE\",\"fava-2\"]").unwrap());
    assert!(union_eose < card.find("[\"CLOSE\",\"fava-3\"]").unwrap());
    assert!(card.contains("[\"CLOSE\",\"fava-2\"]"), "{screen}");
    assert!(card.contains("[\"CLOSE\",\"fava-3\"]"), "{screen}");
    println!("--- retained folding conversation, shown through the same widget\n{screen}");

    // One raw EVENT exceeds the entire viewport. Both ends must be reachable through paging.
    let body = format!(
        "LONG-BEGIN{}LONG-MIDDLE{}LONG-END",
        "x".repeat(7_500),
        "x".repeat(7_500)
    );
    terminal.send(&format!(
        "\x1b[200~$long_note = cmd!(\"nak event --sec ${{alice_signer.private_key}} -k 1 -c '{body}' --ts 1700000013 ${{relay}}\")\x1b[201~"
    ));
    terminal.send("\r");
    terminal.wait_for("Traffic log · 18 observations");
    wait_for_traffic(&mut terminal, "LONG-END");
    assert!(!traffic_text(&terminal.screen()).contains("LONG-BEGIN"));

    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(RIGHT);
    terminal.wait_for("$r ");
    terminal.send(RIGHT);
    terminal.wait_for("$traffic ⇅");
    terminal.send("\x1b[5~"); // PageUp, handled by the selected widget.
    wait_for_traffic(&mut terminal, "LONG-MIDDLE");
    assert!(traffic_text(&terminal.screen()).contains("LONG-MIDDLE"));
    assert!(!traffic_text(&terminal.screen()).contains("LONG-END"));
    println!(
        "--- a page inside the oversized raw event\n{}",
        terminal.screen()
    );
    terminal.send("\x1b[H"); // Home.
    wait_for_traffic(&mut terminal, "0001 →");
    assert!(traffic_text(&terminal.screen()).contains("0001 →"));
    wait_for_traffic(&mut terminal, "LONG-BEGIN");
    terminal.send("\x1b[F"); // End resumes following the latest.
    wait_for_traffic(&mut terminal, "LONG-END");
    assert!(traffic_text(&terminal.screen()).contains("LONG-END"));
    terminal.send(ESC);
    terminal.wait_for("⌥↓ status bar");
    enter(&mut terminal, "/hide $traffic");
    terminal.wait_until_gone("Traffic log ·");
    enter(&mut terminal, "$traffic.stop()");
    terminal.wait_for("null");
    enter(&mut terminal, "assert_eq!($traffic.entries.count, 18)");
    enter(&mut terminal, "assert_eq!($main.event_count, 3)");
    enter(&mut terminal, "\"reactive traffic verified\"");
    terminal.wait_for("\n\"reactive traffic verified\"\nfava>");
    let ordinary = format!("{}\n{}", terminal.scrollback(), terminal.screen());
    assert!(!ordinary.contains("error:"), "{ordinary}");
    enter(&mut terminal, "/show $traffic");
    terminal.wait_for("Traffic log · 18 observations");
    wait_for_traffic(&mut terminal, "LONG-END");
    println!(
        "--- stopped capture retains its complete navigable widget\n{}",
        terminal.screen()
    );
    assert!(
        !terminal.screen().contains("error:"),
        "{}",
        terminal.screen()
    );
}

/// A line binding the pool's relays puts a chip on the bar, the relays counted by connection state, and
/// `/show` expands the pool card, whose rows follow each relay; a relay row opens that relay into
/// a variable, whose chip is the host and its REQs and whose card shows its NIP-11 document and
/// its REQs; `x hide` on a card collapses it to its chip, which stays on the bar.
pub fn the_pool_and_a_relay_are_chips_and_cards(binary: &Path, launcher: &Path, relay: &Path) {
    let relay = OrdinaryRelay::start(launcher, relay);
    let mut terminal = Terminal::spawn(binary, &super::support::NO_INIT, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    enter(&mut terminal, super::support::ASSEMBLE_FAVA);
    terminal.wait_for_last_row("fava>");

    // Nothing has used a relay: the chip counts none, and the card says so.
    enter(&mut terminal, "$pool = $fava.relays().relays()");
    terminal.wait_for("no relays");
    let screen = terminal.screen();
    println!("--- the empty pool's chip\n{screen}");
    assert!(!screen.contains("Relay pool"), "{screen}");
    // The pool line's own output: the assembly line above it ends in `[]` (no routers).
    let after_pool_line = screen
        .split_once("$pool = $fava.relays().relays()")
        .unwrap_or_else(|| panic!("the pool line is not on the screen:\n{screen}"))
        .1;
    assert!(!after_pool_line.contains("[]"), "{screen}");
    enter(&mut terminal, "/show $pool");
    terminal.wait_for("Relay pool");
    terminal.wait_for("no relays yet");
    let screen = terminal.screen();
    println!("--- the empty pool\n{screen}");
    assert!(screen.contains("0 OF 0 CONNECTED"), "{screen}");

    // A read on the owned relay connects it; a read on a port nothing listens on fails. The
    // card's rows follow without another line reading the pool.
    enter(
        &mut terminal,
        &format!(
            "$sub = $fava.subscribe({{\"kinds\": [1]}}).only_on_relays([\"{}\"]).start()",
            relay.url
        ),
    );
    terminal.wait_for("1 OF 1 CONNECTED");
    enter(
        &mut terminal,
        &format!(
            "$bad = $fava.subscribe({{\"kinds\": [1]}}).only_on_relays([\"{UNREACHABLE}\"]).start()"
        ),
    );
    terminal.wait_for("1 OF 2 CONNECTED");
    terminal.wait_for("1 retrying");
    terminal.wait_for("● 1 ✕ 1");
    let screen = terminal.screen();
    println!("--- one relay connected, one failed\n{screen}");
    let good = line_with(&screen, &format!("{}  ", relay.host()));
    assert!(good.contains("● "), "{screen}");
    assert!(good.contains("connected"), "{screen}");
    assert!(good.contains("1 REQ"), "{screen}");
    let bad = line_with(&screen, "127.0.0.1:9 ");
    assert!(bad.contains("✕ "), "{screen}");
    assert!(bad.contains("retrying"), "{screen}");
    // The pool's chip, one connected relay and one retrying, is on the bar with the two
    // subscriptions' chips beside it.
    assert!(line_with(&screen, "● 1 ✕ 1").contains("↓0"), "{screen}");

    // Option+Down moves into the bar, on the pool's chip; Up selects the pool's last row, then up
    // to the owned relay's row, which offers `o open`.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(UP);
    terminal.wait_for("x hide");
    let selected = format!("▸● {}", relay.host());
    if !terminal.screen().contains(&selected) {
        terminal.send(UP);
        terminal.wait_for(&selected);
    }
    let screen = terminal.screen();
    println!("--- the owned relay's row selected\n{screen}");
    assert!(line_with(&screen, "▸").contains(relay.host()), "{screen}");
    assert!(screen.contains("o open"), "{screen}");

    // `o` runs the line that reads the relay from the pool into a variable named for its host:
    // its chip joins the bar, and `/show` draws its card on the Overview tab: the read's REQ with
    // its EOSE, and no NIP-11 document, which is the next tab.
    let variable = format!("$relay_{}", relay.host().replace(['.', ':'], "_"));
    terminal.send("o");
    terminal.wait_for(&format!(
        "fava> {variable} = $fava.relays().relay(\"{}\")",
        relay.url
    ));
    enter(&mut terminal, &format!("/show {variable}"));
    terminal.wait_for("EOSE ✓");
    terminal.wait_for("1 on the wire");
    terminal.wait_for("⇄1");
    let screen = terminal.screen();
    println!("--- the relay card\n{screen}");
    assert!(screen.contains("1 on the wire"), "{screen}");
    assert!(line_with(&screen, "EOSE ✓").contains("active"), "{screen}");
    assert!(
        line_with(&screen, "EOSE ✓").contains("{\"kinds\":[1]}"),
        "{screen}"
    );
    assert!(screen.contains("[Overview]"), "{screen}");
    assert!(!screen.contains("software"), "{screen}");
    assert!(!screen.contains("NIPs"), "{screen}");
    assert!(
        screen
            .lines()
            .any(|line| line.contains(relay.host()) && line.contains("⇄1") && line.contains('▾')),
        "the relay's chip, expanded, with its REQ: {screen}"
    );

    // Tab on the relay's chip switches its card to the NIP-11 tab, which shows the document once
    // fetched; Tab again returns to the Overview.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    for _ in 0..3 {
        if terminal.screen().contains("next tab") {
            break;
        }
        terminal.send(RIGHT);
        terminal.settle(Duration::from_millis(200));
    }
    terminal.wait_for("next tab");
    terminal.send(TAB);
    terminal.wait_for("fava2-e2e-isolated");
    terminal.wait_for("[NIP-11]");
    terminal.wait_for("software");
    terminal.wait_for("  NIPs");
    let screen = terminal.screen();
    println!("--- the NIP-11 tab\n{screen}");
    assert!(screen.contains("[NIP-11]"), "{screen}");
    assert!(line_with(&screen, "  NIPs").contains("11"), "{screen}");
    assert!(screen.contains("software"), "{screen}");
    assert!(!screen.contains("1 on the wire"), "{screen}");
    terminal.send(TAB);
    terminal.wait_for("1 on the wire");
    assert!(
        !terminal.screen().contains("software"),
        "{}",
        terminal.screen()
    );
    // The prompt takes the next keys only after Esc was read on its own, not as Alt with the next.
    terminal.send(ESC);
    terminal.wait_for("⌥↓ status bar");

    // Dropping the read closes its REQ: both cards and the relay's chip follow.
    enter(&mut terminal, "drop($sub)");
    terminal.wait_for("0 on the wire");
    terminal.wait_for("⇄0");
    terminal.wait_for("0 REQs");
    let screen = terminal.screen();
    println!("--- the read dropped\n{screen}");
    assert!(
        line_with(&screen, &format!("{}  ", relay.host())).contains("0 REQs"),
        "{screen}"
    );
    assert!(screen.contains("⇄0"), "{screen}");

    // Neither value ends. `/hide` and the `x hide` action collapse a card to its chip, which stays
    // on the bar with no summary.
    enter(&mut terminal, &format!("/hide {variable}"));
    terminal.wait_until_gone("[Overview]");
    assert!(!terminal.screen().contains("NIPs"), "{}", terminal.screen());
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send(UP);
    terminal.wait_for("x hide");
    terminal.send("x");
    terminal.wait_for("fava> /hide $pool");
    // The collapsed pool's chip is no longer selected, and the bar sits right under the prompt.
    terminal.wait_for("fava>\n ✕ 1 ○ 1");
    let screen = terminal.screen();
    println!("--- both collapsed\n{screen}");
    assert!(!screen.contains("Relay pool"), "{screen}");
    assert!(!screen.contains("$pool: "), "{screen}");
    assert!(!screen.contains(&format!("{variable}: ")), "{screen}");
    // Both chips stay on the bar.
    assert!(
        line_with(&screen, "✕ 1 ○ 1").contains(relay.host()),
        "{screen}"
    );
    // No line failed.
    assert!(
        !screen.lines().any(|line| line.starts_with("error:")),
        "{screen}"
    );
}
