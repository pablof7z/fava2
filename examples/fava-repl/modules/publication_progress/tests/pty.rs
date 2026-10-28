//! A live publication drawn as a card (`docs/specs/e2e-apps.md`, A85), driven through a real
//! pseudo-terminal: the card follows the publication while the person types other lines, its
//! summary goes into the scrollback when it is over, its rows are selected and acted on from the
//! keyboard, and `/show` and `/hide` bring it back and take it away. The relays are a port nothing
//! listens on, so a send never ends, and a refusing relay the test owns; no other fixture runs
//! and the app starts with no environment.
#![cfg(unix)]
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use e2e_terminal::Terminal;

const ROWS: u16 = 40;
// Wide enough that a retry line, the longest line here, is not wrapped.
const COLUMNS: u16 = 170;
const SPINNER: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";
const UNREACHABLE: &str = "ws://127.0.0.1:9";
const ESC: &str = "\x1b";
const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";
/// Option+Up as iTerm2 sends it with the Option key set to Normal: xterm modifier 3 is Alt.
const ALT_UP: &str = "\x1b[1;3A";
/// Option+Up with "Use Option as Meta key" (Terminal.app) or Esc+ (iTerm2): an Esc before Up.
const META_UP: &str = "\x1b\x1b[A";
const CTRL_C: &str = "\x03";

fn start(binary: &Path) -> Terminal {
    let mut terminal = Terminal::spawn(binary, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    for line in [
        "use fava::Scope",
        "use fava_signer_local::LocalSigner",
        "use fava_event_builder::EventBuilder",
        "$k = LocalSigner::generate()",
    ] {
        enter(&mut terminal, line);
    }
    terminal.wait_for("\"npub\"");
    terminal
}

fn enter(terminal: &mut Terminal, text: &str) {
    terminal.send(text);
    terminal.send("\r");
}

/// Binds `$name` to a scope that signs with `$k` and sends to `relays` only.
fn scope(terminal: &mut Terminal, name: &str, relays: &[&str]) {
    let relays: Vec<String> = relays.iter().map(|relay| format!("\"{relay}\"")).collect();
    enter(
        terminal,
        &format!(
            "${name} = $fava.scoped(Scope::new().with_signer($k).with_exclusive_relays([{}]))",
            relays.join(", ")
        ),
    );
    terminal.wait_for("\"account\"");
}

/// Publishes `content` through scope `$scope` and binds `$name` to the live publication, or
/// leaves it unbound when `name` is empty.
fn publish(terminal: &mut Terminal, name: &str, scope: &str, content: &str) {
    let binding = if name.is_empty() {
        String::new()
    } else {
        format!("${name} = ")
    };
    enter(
        terminal,
        &format!(
            "{binding}${scope}.publication(${scope}.publish(EventBuilder::new().kind(1).content(\"{content}\").finalize($k.public_key())))"
        ),
    );
    terminal.wait_for(&format!("“{content}”"));
}

fn stop(name: &str) -> String {
    format!("$fava.default().stop_publication(${name}.record.id)")
}

fn spinning(screen: &str) -> bool {
    screen.chars().any(|character| SPINNER.contains(character))
}

fn spinner_frame(screen: &str) -> Option<char> {
    screen
        .chars()
        .find(|character| SPINNER.contains(*character))
}

/// Everything the terminal shows or has scrolled off, oldest first.
fn history(terminal: &mut Terminal) -> String {
    format!("{}\n{}", terminal.scrollback(), terminal.screen())
}

/// The first line of `text` that holds `wanted`.
fn position(text: &str, wanted: &str) -> usize {
    text.lines()
        .position(|line| line.contains(wanted))
        .unwrap_or_else(|| panic!("no line holds {wanted:?}:\n{text}"))
}

fn last_line(screen: &str) -> &str {
    screen.lines().last().unwrap_or_default()
}

/// A relay that refuses every event, owned by the test.
struct RefusingRelay {
    child: Child,
    url: String,
}

impl RefusingRelay {
    fn start(script: &Path) -> Self {
        let mut child = Command::new("python3")
            .arg("-u")
            .arg(script)
            .args(["--mode", "refuse"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the refusing relay");
        let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
        let url = loop {
            let line = lines
                .next()
                .expect("the relay announces its address")
                .expect("read the relay");
            if let Some(url) = line.strip_prefix("PUBLICATION_BOUND=") {
                break url.to_owned();
            }
        };
        Self { child, url }
    }

    fn host(&self) -> &str {
        self.url.trim_start_matches("ws://")
    }
}

impl Drop for RefusingRelay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A line whose value is a live publication shows the card in place of the value's JSON; the
/// card follows the publication while the prompt waits, animates on its own, and leaves a
/// summary when it is over.
pub fn a_live_publication_is_drawn_as_a_card_that_follows_it(binary: &Path, relay_script: &Path) {
    let relay = RefusingRelay::start(relay_script);
    let mut terminal = start(binary);
    scope(&mut terminal, "two", &[&relay.url, UNREACHABLE]);
    publish(&mut terminal, "p", "two", "hello");
    // The refusal arrives after the line has returned: no line asks for it.
    terminal.wait_for("1 of 2 relays answered");
    terminal.wait_for("refused by owned fixture");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the card\n{screen}");
    assert!(screen.contains("SENDING"), "{screen}");
    assert!(screen.contains("✓ signed"), "{screen}");
    assert!(spinning(&screen), "{screen}");
    assert!(!screen.contains("\"record\""), "{screen}");
    // The card sits under the echoed line, apart from it by a blank row, with the selection hint
    // under it and the prompt last.
    let lines: Vec<&str> = screen.lines().collect();
    let card = position(&screen, "Publication");
    assert!(
        position(&screen, "fava> $p = $two.publication(") < card,
        "{screen}"
    );
    assert!(lines[card - 1].trim().is_empty(), "{screen}");
    let last = lines.len() - 1;
    assert!(lines[last].starts_with("fava>"), "{screen}");
    assert!(lines[last - 1].contains("⌥↑ select a widget"), "{screen}");

    // The spinner advances on its own tick.
    let before = spinner_frame(&terminal.screen());
    terminal.settle(Duration::from_millis(350));
    assert_ne!(before, spinner_frame(&terminal.screen()));

    // `$p` reads the current state; stopping it ends the card, whose summary joins the
    // scrollback under the stop line.
    enter(&mut terminal, "$p.record.answers.count");
    terminal.wait_for("fava> $p.record.answers.count");
    enter(&mut terminal, &stop("p"));
    terminal.wait_for("$p: stopped after 1 of 2 relays answered");
    terminal.settle(Duration::from_millis(400));
    let screen = terminal.screen();
    println!("--- after the stop\n{screen}");
    assert!(!spinning(&screen), "{screen}");
    assert!(!screen.contains("Publication"), "{screen}");
    assert!(
        position(&screen, &format!("fava> {}", stop("p"))) < position(&screen, "$p: stopped"),
        "{screen}"
    );
    assert!(last_line(&screen).starts_with("fava>"), "{screen}");

    // An unbound line's card is named for its actions.
    publish(&mut terminal, "", "two", "unbound");
    terminal.wait_for("not bound: its widget names it $w1");
    enter(&mut terminal, &stop("w1"));
    terminal.wait_for("$w1: stopped");
}

/// Live cards sit between the output and the prompt; a summary goes where the card was and then
/// scrolls with the lines after it.
pub fn summaries_stay_inline_and_scroll_with_the_output(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "one", "s", "first");
    publish(&mut terminal, "two", "s", "second");
    enter(&mut terminal, "$k.public_key()");
    terminal.wait_for("fava> $k.public_key()");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- two cards under the output\n{screen}");
    // Both cards are below every line, in start order, above the prompt.
    let later = position(&screen, "fava> $k.public_key()");
    let first = position(&screen, "“first”");
    let second = position(&screen, "“second”");
    assert!(later < first && first < second, "{screen}");

    // The first card ends: its summary appears above the cards, between blank rows, and the
    // second card stays below it.
    enter(&mut terminal, &stop("one"));
    terminal.wait_for("$one: stopped");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- the first card ended\n{screen}");
    let lines: Vec<&str> = screen.lines().collect();
    let summary = position(&screen, "$one: stopped");
    assert!(lines[summary - 1].trim().is_empty(), "{screen}");
    assert!(lines[summary + 1].trim().is_empty(), "{screen}");
    assert!(summary < position(&screen, "“second”"), "{screen}");
    assert!(!screen.contains("“first”"), "{screen}");

    // A later line and its output go under the summary, above the second card.
    enter(&mut terminal, "$k.public_key()");
    terminal.settle(Duration::from_millis(400));
    let screen = terminal.screen();
    println!("--- a later line\n{screen}");
    let summary = position(&screen, "$one: stopped");
    let after = screen
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("fava> $k.public_key()"))
        .map(|(index, _)| index)
        .last()
        .expect("the later line");
    assert!(summary < after, "{screen}");
    assert!(after < position(&screen, "“second”"), "{screen}");

    // Output enough to push the summary off the screen: it is in the terminal's history, with
    // the lines around it unchanged.
    for _ in 0..4 {
        enter(&mut terminal, "help!()");
        terminal.settle(Duration::from_millis(250));
    }
    let history = history(&mut terminal);
    let summary = position(&history, "$one: stopped");
    let lines: Vec<&str> = history.lines().collect();
    assert!(lines[summary - 1].trim().is_empty(), "{history}");
    assert!(lines[summary + 1].trim().is_empty(), "{history}");
    assert!(
        lines[summary + 2].starts_with("fava> $k.public_key()"),
        "{history}"
    );
    assert!(
        terminal.screen().contains("“second”"),
        "{}",
        terminal.screen()
    );
}

/// Option+Up selects the last row of the cards, arrows move between rows and cards, an action's key
/// runs its line as if typed, and Esc goes back to the prompt.
pub fn a_row_is_selected_and_its_action_runs_as_a_typed_line(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "one", "s", "one");
    publish(&mut terminal, "two", "s", "two");
    terminal.settle(Duration::from_millis(300));

    // Something half typed waits while a row is selected.
    terminal.send("$k.pub");
    terminal.send(ALT_UP);
    terminal.wait_for("s stop");
    let screen = terminal.screen();
    println!("--- the last row selected\n{screen}");
    assert!(screen.contains("↑↓ move"), "{screen}");
    assert!(screen.contains("esc back to the prompt"), "{screen}");
    // The selection is on the last card's relay row, under its event.
    let mark = position(&screen, "▸");
    assert!(position(&screen, "“two”") < mark, "{screen}");

    // Up goes to the last card's title bar.
    terminal.send(UP);
    terminal.settle(Duration::from_millis(250));
    let screen = terminal.screen();
    println!("--- the second card selected\n{screen}");
    let mark = position(&screen, "▸");
    assert!(mark < position(&screen, "“two”"), "{screen}");
    assert!(mark > position(&screen, "“one”"), "{screen}");
    // Up again goes through the first card's relay row, still below the first card's event.
    terminal.send(UP);
    terminal.settle(Duration::from_millis(250));
    let screen = terminal.screen();
    let mark = position(&screen, "▸");
    assert!(mark > position(&screen, "“one”"), "{screen}");
    assert!(mark < position(&screen, "“two”"), "{screen}");
    // And down again to the last card's title bar, where `s` stops `$two`.
    terminal.send(DOWN);
    terminal.settle(Duration::from_millis(250));

    // `s` runs the stop line on `$two` as if typed: echoed, and the card's summary follows.
    terminal.send("s");
    terminal.wait_for("$two: stopped");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    println!("--- after the stop action\n{screen}");
    assert!(
        screen.contains(&format!("fava> {}", stop("two"))),
        "{screen}"
    );
    assert!(screen.contains("“one”"), "{screen}");
    assert!(!screen.contains("“two”"), "{screen}");
    assert!(!screen.contains("▸"), "{screen}");
    // The half-typed line is back at the prompt.
    assert!(last_line(&screen).starts_with("fava> $k.pub"), "{screen}");
    // The action went into the history like a typed line.
    terminal.send(CTRL_C);
    terminal.send(UP);
    terminal.wait_for(&format!("fava> {}", stop("two")));

    // Esc goes back to the prompt without running anything.
    terminal.send(CTRL_C);
    terminal.send(ALT_UP);
    terminal.wait_for("esc back to the prompt");
    terminal.send(ESC);
    terminal.wait_for("⌥↑ select a widget");
    // Esc at the prompt selects nothing.
    terminal.send(ESC);
    terminal.settle(Duration::from_millis(300));
    assert!(!terminal.screen().contains("▸"), "{}", terminal.screen());
    assert!(!terminal.screen().contains("▸"), "{}", terminal.screen());
}

/// A refused relay's row offers a retry: a line that publishes the signed event again to that
/// relay only, as a new publication with its own card.
pub fn a_refusing_relay_can_be_retried_from_its_row(binary: &Path, relay_script: &Path) {
    let relay = RefusingRelay::start(relay_script);
    let mut terminal = start(binary);
    // A second relay that never answers keeps the card up.
    scope(&mut terminal, "two", &[&relay.url, UNREACHABLE]);
    publish(&mut terminal, "q", "two", "retry me");
    terminal.wait_for("1 of 2 relays answered");
    terminal.settle(Duration::from_millis(300));
    terminal.send(ALT_UP);
    terminal.wait_for("s stop");
    // Up to the refused relay's row: `r retry` is offered next to `s stop`.
    for _ in 0..3 {
        if terminal.screen().contains("r retry") {
            break;
        }
        terminal.send(UP);
        terminal.settle(Duration::from_millis(200));
    }
    let screen = terminal.screen();
    println!("--- the refused relay's row selected\n{screen}");
    assert!(screen.contains("r retry"), "{screen}");
    assert!(screen.contains("s stop"), "{screen}");

    terminal.send("r");
    terminal.wait_for(&format!(
        "fava> $fava.default().publication($fava.scoped(fava::Scope::new().with_exclusive_relays([\"{}\"])).publish($q.record.event))",
        relay.url
    ));
    // The retry is a new publication, named for its card, and the relay refuses it again.
    terminal.wait_for("not bound: its widget names it $w1");
    terminal.wait_for(&format!(
        "$w1: delivered to 0 of 1 relays ({} refused: refused by owned fixture)",
        relay.host()
    ));
    // It is the same signed event, and the first publication goes on.
    enter(
        &mut terminal,
        "assert_eq!($w1.record.event.id, $q.record.event.id)",
    );
    enter(&mut terminal, "assert_ne!($w1.record.id, $q.record.id)");
    enter(&mut terminal, &stop("q"));
    terminal.wait_for("$q: stopped after 1 of 2 relays answered");
    assert!(
        !terminal.screen().contains("error:"),
        "{}",
        terminal.screen()
    );
}

/// The card starts and ends on the window's last rows, where the viewport grows by scrolling the
/// output above it, and survives a window resize while it runs.
pub fn a_card_works_on_the_last_rows_and_through_a_resize(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    enter(&mut terminal, "help!()");
    terminal.wait_for("continues on the next line");
    terminal.settle(Duration::from_millis(300));
    publish(&mut terminal, "p", "s", "hello");
    terminal.resize(ROWS - 20, COLUMNS - 30);
    terminal.settle(Duration::from_millis(500));
    assert!(
        terminal.screen().contains("“hello”"),
        "{}",
        terminal.screen()
    );
    terminal.resize(ROWS, COLUMNS);
    terminal.settle(Duration::from_millis(500));
    enter(&mut terminal, &stop("p"));
    terminal.wait_for("$p: stopped");
    terminal.settle(Duration::from_millis(600));
    let history = history(&mut terminal);
    assert!(history.contains("$p: stopped"), "{history}");
    assert!(!spinning(&terminal.screen()), "{}", terminal.screen());
    enter(&mut terminal, "assert_eq!($p.record.stopped, true)");
    terminal.wait_for("fava> assert_eq!($p.record.stopped, true)");
    terminal.settle(Duration::from_millis(300));
    assert!(
        !terminal.screen().contains("error:"),
        "{}",
        terminal.screen()
    );
}

/// `/hide $p` takes a running card off and prints its summary; `/show $p` brings it back, with
/// `x hide` on its rows, and it stays, redrawn, until hidden, even once the publication is over.
pub fn a_card_can_be_hidden_and_shown_again(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "p", "s", "hello");
    terminal.settle(Duration::from_millis(300));

    // Hiding a running card prints its summary and removes the card.
    enter(&mut terminal, "/hide $p");
    terminal.wait_for("$p: sending, 0 of 1 relays answered");
    terminal.settle(Duration::from_millis(400));
    let screen = terminal.screen();
    println!("--- hidden while running\n{screen}");
    assert!(!screen.contains("“hello”"), "{screen}");
    assert!(!spinning(&screen), "{screen}");
    assert!(last_line(&screen).starts_with("fava>"), "{screen}");

    // Shown again, it draws the publication as it is now.
    enter(&mut terminal, "/show $p");
    terminal.wait_for("“hello”");
    terminal.settle(Duration::from_millis(300));

    // Its rows offer `x hide` next to `s stop`. Stopping it redraws the card, which stays.
    terminal.send(ALT_UP);
    terminal.wait_for("x hide");
    let screen = terminal.screen();
    println!("--- selected, with x hide\n{screen}");
    assert!(screen.contains("s stop"), "{screen}");
    terminal.send("s");
    terminal.wait_for("STOPPED");
    terminal.settle(Duration::from_millis(500));
    let screen = terminal.screen();
    println!("--- stopped, still shown\n{screen}");
    assert!(screen.contains("“hello”"), "{screen}");
    assert!(!spinning(&screen), "{screen}");
    // A stop leaves the unanswered relay unsettled: it was not sent, it is not sending.
    assert!(screen.contains("not sent · stopped"), "{screen}");
    assert!(
        screen.contains("0 of 1 relays answered · stopped"),
        "{screen}"
    );
    assert!(!screen.contains("$p: stopped"), "{screen}");

    // `x` runs `/hide $p` as a typed line: the card goes and its summary is printed.
    terminal.send(META_UP);
    terminal.wait_for("x hide");
    terminal.send("x");
    terminal.wait_for("fava> /hide $p");
    terminal.wait_for("$p: stopped after 0 of 1 relays answered");
    terminal.settle(Duration::from_millis(400));
    assert!(
        !terminal.screen().contains("“hello”"),
        "{}",
        terminal.screen()
    );

    // A variable that never had a widget is an error.
    enter(&mut terminal, "/show $k");
    terminal.wait_for("/show: $k never had a widget");
}
