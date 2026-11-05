//! A live publication on the status bar and as a card (`docs/specs/e2e-apps.md`, A85, A89),
//! driven through a real pseudo-terminal: a bound publication is a chip that follows it while the
//! person types other lines, its card is expanded with `/show` or from the bar, its summary goes
//! into the scrollback when it is over, its rows are selected and acted on from the keyboard,
//! and `/hide` collapses it. The relays are a port nothing listens on, so a send never ends, and
//! a refusing relay the test owns; no other fixture runs and the app starts with no
//! environment.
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
const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";
/// Option+Down as iTerm2 sends it with the Option key set to Normal: xterm modifier 3 is Alt.
const ALT_DOWN: &str = "\x1b[1;3B";
/// Option+Down with "Use Option as Meta key" (Terminal.app) or Esc+ (iTerm2): an Esc before Down.
const META_DOWN: &str = "\x1b\x1b[B";
const CTRL_C: &str = "\x03";
const BAR_HINT: &str = "⌥↓ status bar";
/// What a card's title row holds. The word alone is also in `MemoryPublicationStore`, which the
/// line that builds `$fava` leaves on the screen.
const CARD_TITLE: &str = "Publication  kind";

fn start(binary: &Path) -> Terminal {
    let mut terminal = Terminal::spawn(binary, &super::support::NO_INIT, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    enter(&mut terminal, super::support::ASSEMBLE_FAVA);
    terminal.wait_for_last_row("fava>");
    enter(&mut terminal, "$k = LocalSigner::generate()");
    enter(&mut terminal, "$k.npub");
    terminal.wait_for("npub1");
    terminal
}

fn enter(terminal: &mut Terminal, text: &str) {
    terminal.send(text);
    terminal.send("\r");
}

/// Binds `$name` to the list of `relays` a publish sends to only.
fn scope(terminal: &mut Terminal, name: &str, relays: &[&str]) {
    let relays: Vec<String> = relays.iter().map(|relay| format!("\"{relay}\"")).collect();
    let line = format!("${name} = [{}]", relays.join(", "));
    enter(terminal, &line);
    wait_until(terminal, |screen| {
        screen.contains(&format!("fava> {line}")) && prompt_line(screen) == "fava>"
    });
}

/// Publishes `content` as `$k` to the relays `$scope` lists and binds `$name` to the live
/// publication, whose chip shows on the bar once it is signed and sending.
fn publish(terminal: &mut Terminal, name: &str, scope: &str, content: &str) {
    enter(
        terminal,
        &format!(
            "${name} = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content(\"{content}\").finalize($k.public_key())).with_session($k).only_on_relays(${scope}).start())"
        ),
    );
    wait_until(terminal, spinning);
}

/// Publishes as [`publish`] does and expands the card with `/show`.
fn publish_expanded(terminal: &mut Terminal, name: &str, scope: &str, content: &str) {
    publish(terminal, name, scope, content);
    enter(terminal, &format!("/show ${name}"));
    terminal.wait_for(&format!("“{content}”"));
}

/// The row of the selection mark.
fn mark_row(screen: &str) -> Option<usize> {
    screen.lines().position(|line| line.contains('▸'))
}

/// Waits until the selection mark is on another row than `from`.
fn wait_mark_moves(terminal: &mut Terminal, from: Option<usize>) {
    wait_until(terminal, |screen| {
        mark_row(screen).is_some() && mark_row(screen) != from
    });
}

/// Waits until the screen satisfies `wanted`.
fn wait_until(terminal: &mut Terminal, wanted: impl Fn(&str) -> bool) {
    for _ in 0..200 {
        if wanted(&terminal.screen()) {
            return;
        }
        terminal.settle(Duration::from_millis(50));
    }
    panic!(
        "the screen never satisfied the wait:\n{}",
        terminal.screen()
    );
}

/// Resizes the window and waits until the program followed it: it asked where the cursor is, as
/// it does after a resize, and drew a whole frame after that. The screen the resize left behind
/// can already look whole, so the screen alone does not tell.
fn follow_resize(terminal: &mut Terminal, rows: u16, columns: u16, whole: impl Fn(&str) -> bool) {
    let asked = terminal.cursor_queries();
    terminal.resize(rows, columns);
    wait_terminal(terminal, |terminal| terminal.cursor_queries() > asked);
    let frames = terminal.cursor_shows();
    wait_terminal(terminal, |terminal| {
        terminal.cursor_shows() > frames && whole(&terminal.screen())
    });
}

/// Waits until `wanted` holds of the terminal.
fn wait_terminal(terminal: &mut Terminal, wanted: impl Fn(&Terminal) -> bool) {
    for _ in 0..200 {
        if wanted(terminal) {
            return;
        }
        terminal.settle(Duration::from_millis(50));
    }
    panic!(
        "the terminal never reached the wait:\n{}",
        terminal.screen()
    );
}

fn stop(name: &str) -> String {
    format!("$fava.stop_publication(${name}.record.id)")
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

/// The last row that holds a prompt: the status bar and its hint are under it.
fn prompt_line(screen: &str) -> &str {
    screen
        .lines()
        .rev()
        .find(|line| line.starts_with("fava>"))
        .unwrap_or_default()
}

/// The status bar's last row, which is the one above the hint.
fn last_line_but_one(screen: &str) -> &str {
    let lines: Vec<&str> = screen.lines().collect();
    lines.len().checked_sub(2).map_or("", |index| lines[index])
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

/// A line that binds a live publication shows a chip under the prompt in place of the value's
/// JSON; the chip follows the publication while the prompt waits, animates on its own, shows no
/// variable name until focused, and leaves a summary when the publication is over. An unbound
/// publication prints as JSON and gets no chip.
pub fn a_live_publication_is_a_chip_that_follows_it(binary: &Path, relay_script: &Path) {
    let relay = RefusingRelay::start(relay_script);
    let mut terminal = start(binary);
    scope(&mut terminal, "two", &[&relay.url, UNREACHABLE]);
    publish(&mut terminal, "p", "two", "hello");
    // The refusal arrives after the line has returned: no line asks for it.
    wait_until(&mut terminal, |screen| {
        let lines: Vec<&str> = screen.lines().collect();
        lines.len() >= 3
            && lines[lines.len() - 1].contains(BAR_HINT)
            && lines[lines.len() - 2].contains(" 1/2")
            && lines[lines.len() - 3].starts_with("fava>")
    });
    let screen = terminal.screen();
    println!("--- the chip\n{screen}");
    assert!(spinning(&screen), "{screen}");
    assert!(!screen.contains(CARD_TITLE), "{screen}");
    assert!(!screen.contains("\"record\""), "{screen}");
    // The chip sits under the prompt, the hint under the chip, and the chip omits the name.
    let lines: Vec<&str> = screen.lines().collect();
    let last = lines.len() - 1;
    assert!(lines[last].contains(BAR_HINT), "{screen}");
    assert!(lines[last - 1].contains(" 1/2"), "{screen}");
    assert!(!lines[last - 1].contains("$p"), "{screen}");
    assert!(lines[last - 2].starts_with("fava>"), "{screen}");

    // The spinner advances on its own tick.
    let before = spinner_frame(&terminal.screen());
    wait_until(&mut terminal, |screen| {
        spinner_frame(screen).is_some() && spinner_frame(screen) != before
    });

    // `/show` expands the card between the output and the prompt: apart from the echoed line by
    // a blank row, with the chip under the prompt marked as expanded.
    enter(&mut terminal, "/show $p");
    wait_until(&mut terminal, |screen| {
        screen.contains("SENDING")
            && screen.contains("✓ signed")
            && screen.contains("refused by owned fixture")
            && screen.contains("1 of 2 relays answered")
            && last_line_but_one(screen).contains('▾')
            && screen
                .lines()
                .nth_back(2)
                .is_some_and(|line| line.starts_with("fava>"))
    });
    let screen = terminal.screen();
    println!("--- the card\n{screen}");
    assert!(screen.contains("SENDING"), "{screen}");
    assert!(screen.contains("✓ signed"), "{screen}");
    assert!(screen.contains("1 of 2 relays answered"), "{screen}");
    let lines: Vec<&str> = screen.lines().collect();
    let card = position(&screen, CARD_TITLE);
    assert!(position(&screen, "fava> /show $p") < card, "{screen}");
    assert!(lines[card - 1].trim().is_empty(), "{screen}");
    let last = lines.len() - 1;
    assert!(lines[last].contains(BAR_HINT), "{screen}");
    assert!(lines[last - 1].contains('▾'), "{screen}");
    assert!(lines[last - 2].starts_with("fava>"), "{screen}");
    assert!(position(&screen, CARD_TITLE) < last - 2, "{screen}");

    // `/hide` collapses it to the chip.
    enter(&mut terminal, "/hide $p");
    wait_until(&mut terminal, |screen| {
        !screen.contains(CARD_TITLE) && spinning(screen)
    });

    // Stopping it ends the chip, whose summary joins the scrollback under the stop line.
    enter(&mut terminal, &stop("p"));
    wait_until(&mut terminal, |screen| {
        screen.contains("$p: stopped after 1 of 2 relays answered")
            && !spinning(screen)
            && !screen.contains(BAR_HINT)
            && last_line(screen).starts_with("fava>")
    });
    let screen = terminal.screen();
    println!("--- after the stop\n{screen}");
    assert!(!spinning(&screen), "{screen}");
    assert!(!screen.contains(BAR_HINT), "{screen}");
    assert!(
        position(&screen, &format!("fava> {}", stop("p"))) < position(&screen, "$p: stopped"),
        "{screen}"
    );
    assert!(last_line(&screen).starts_with("fava>"), "{screen}");

    // An unbound publication has no widget: its JSON is printed and no chip appears.
    enter(
        &mut terminal,
        "$fava.publication($fava.publish(EventBuilder::new().kind(1).set_content(\"unbound\").finalize($k.public_key())).with_session($k).only_on_relays($two).start())",
    );
    wait_until(&mut terminal, |screen| {
        screen.contains("\"signing_error\"")
            && !screen.contains(BAR_HINT)
            && last_line(screen).starts_with("fava>")
    });
    let screen = terminal.screen();
    assert!(!screen.contains("not bound"), "{screen}");
    assert!(!screen.contains(BAR_HINT), "{screen}");
    assert!(last_line(&screen).starts_with("fava>"), "{screen}");
}

/// Live cards sit between the output and the prompt; a summary goes where the card was and then
/// scrolls with the lines after it.
pub fn summaries_stay_inline_and_scroll_with_the_output(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish_expanded(&mut terminal, "one", "s", "first");
    publish_expanded(&mut terminal, "two", "s", "second");
    enter(&mut terminal, "$k.public_key()");
    wait_until(&mut terminal, |screen| {
        let Some(echo) = screen
            .lines()
            .position(|line| line == "fava> $k.public_key()")
        else {
            return false;
        };
        let after: Vec<&str> = screen.lines().skip(echo).collect();
        let at = |wanted: &str| after.iter().position(|line| line.contains(wanted));
        matches!((at("“first”"), at("“second”")), (Some(first), Some(second)) if first < second)
    });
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
    // The summary is framed by blank rows and the second card is redrawn under it. The screen
    // drops trailing blank rows, so a frame that has the summary last does not satisfy this.
    wait_until(&mut terminal, |screen| {
        let lines: Vec<&str> = screen.lines().collect();
        let Some(summary) = lines.iter().position(|line| line.contains("$one: stopped")) else {
            return false;
        };
        summary > 0
            && lines[summary - 1].trim().is_empty()
            && lines
                .get(summary + 1)
                .is_some_and(|line| line.trim().is_empty())
            && lines
                .iter()
                .skip(summary)
                .any(|line| line.contains("“second”"))
            && !screen.contains("“first”")
    });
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
    wait_until(&mut terminal, |screen| {
        let lines: Vec<&str> = screen.lines().collect();
        let summary = lines.iter().position(|line| line.contains("$one: stopped"));
        let later = lines
            .iter()
            .rposition(|line| line.contains("fava> $k.public_key()"));
        let second = lines.iter().position(|line| line.contains("“second”"));
        matches!((summary, later, second), (Some(summary), Some(later), Some(second))
            if summary < later && later < second)
    });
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
    }
    for _ in 0..200 {
        let history = history(&mut terminal);
        // Each `help!()` ends its answer with the last module listed.
        if history.contains("$one: stopped")
            && history.matches("\n  fixture").count() == 4
            && terminal.screen().contains("“second”")
        {
            break;
        }
        terminal.settle(Duration::from_millis(50));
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

/// Option+Down moves into the bar; Up from a chip selects the last row of the cards, arrows move
/// between rows and cards, an action's key runs its line as if typed, and Esc goes back to the
/// prompt.
pub fn a_row_is_selected_and_its_action_runs_as_a_typed_line(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish_expanded(&mut terminal, "one", "s", "one");
    publish_expanded(&mut terminal, "two", "s", "two");
    terminal.settle(Duration::from_millis(300));

    // Something half typed waits while a row is selected. Option+Down focuses the first chip,
    // which shows its name; Right moves to the second; Up goes to that card's last row.
    terminal.send("$k.pub");
    terminal.send(ALT_DOWN);
    terminal.wait_for("⏎ collapse");
    let screen = terminal.screen();
    println!("--- the first chip focused\n{screen}");
    assert!(last_line_but_one(&screen).contains("$one"), "{screen}");
    terminal.send(RIGHT);
    wait_until(&mut terminal, |screen| {
        let chips = last_line_but_one(screen);
        chips.contains("$two") && !chips.contains("$one")
    });
    terminal.send(UP);
    terminal.wait_for("s stop");
    let screen = terminal.screen();
    println!("--- the last row selected\n{screen}");
    assert!(screen.contains("↑↓ move"), "{screen}");
    assert!(screen.contains("esc back to the prompt"), "{screen}");
    // The selection is on the last card's relay row, under its event.
    let mark = position(&screen, "▸");
    assert!(position(&screen, "“two”") < mark, "{screen}");

    // Up goes to the last card's title bar.
    let before = mark_row(&terminal.screen());
    terminal.send(UP);
    wait_mark_moves(&mut terminal, before);
    let screen = terminal.screen();
    println!("--- the second card selected\n{screen}");
    let mark = position(&screen, "▸");
    assert!(mark < position(&screen, "“two”"), "{screen}");
    assert!(mark > position(&screen, "“one”"), "{screen}");
    // Up again goes through the first card's relay row, still below the first card's event.
    let before = mark_row(&screen);
    terminal.send(UP);
    wait_mark_moves(&mut terminal, before);
    let screen = terminal.screen();
    let mark = position(&screen, "▸");
    assert!(mark > position(&screen, "“one”"), "{screen}");
    assert!(mark < position(&screen, "“two”"), "{screen}");
    // And down again to the last card's title bar, where `s` stops `$two`.
    let before = mark_row(&screen);
    terminal.send(DOWN);
    wait_mark_moves(&mut terminal, before);

    // `s` runs the stop line on `$two` as if typed: echoed, and the card's summary follows.
    terminal.send("s");
    wait_until(&mut terminal, |screen| {
        screen.contains("$two: stopped")
            && !screen.contains("“two”")
            && !screen.contains('▸')
            && prompt_line(screen).starts_with("fava> $k.pub")
    });
    let screen = terminal.screen();
    println!("--- after the stop action\n{screen}");
    assert!(
        screen.contains(&format!("fava> {}", stop("two"))),
        "{screen}"
    );
    assert!(screen.contains("“one”"), "{screen}");
    assert!(!screen.contains("“two”"), "{screen}");
    assert!(!screen.contains("▸"), "{screen}");
    // The half-typed line is back at the prompt, above the bar and its hint.
    assert!(prompt_line(&screen).starts_with("fava> $k.pub"), "{screen}");
    // The action went into the history like a typed line.
    terminal.send(CTRL_C);
    terminal.send(UP);
    terminal.wait_for(&format!("fava> {}", stop("two")));

    // Esc goes back to the prompt without running anything, from a chip and from a row; the
    // Esc-prefixed form of Option+Down also moves into the bar.
    terminal.send(CTRL_C);
    terminal.send(META_DOWN);
    terminal.wait_for("esc back to the prompt");
    terminal.send(UP);
    terminal.wait_for("s stop");
    terminal.send(ESC);
    terminal.wait_for(BAR_HINT);
    terminal.send(ALT_DOWN);
    terminal.wait_for("esc back to the prompt");
    terminal.send(ESC);
    terminal.wait_for(BAR_HINT);
    // Esc at the prompt selects nothing.
    terminal.send(ESC);
    terminal.settle(Duration::from_millis(300));
    assert!(!terminal.screen().contains("▸"), "{}", terminal.screen());
    assert!(
        terminal.screen().contains(BAR_HINT),
        "{}",
        terminal.screen()
    );
}

/// From the bar, Enter expands and collapses the focused chip's card and `x` takes the chip
/// off; the publication goes on, and `/show` puts the chip back with its card expanded.
pub fn a_chip_is_expanded_collapsed_and_removed_from_the_keyboard(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "one", "s", "one");
    publish(&mut terminal, "two", "s", "two");
    terminal.settle(Duration::from_millis(300));
    assert!(
        !terminal.screen().contains("“one”"),
        "{}",
        terminal.screen()
    );

    // Enter expands the focused chip's card, and again collapses it.
    terminal.send(ALT_DOWN);
    terminal.wait_for("⏎ expand");
    terminal.send("\r");
    terminal.wait_for("⏎ collapse");
    assert!(terminal.screen().contains("“one”"), "{}", terminal.screen());
    assert!(
        !terminal.screen().contains("“two”"),
        "{}",
        terminal.screen()
    );
    terminal.send("\r");
    terminal.wait_until_gone("“one”");

    // Left stays on the first chip; Right moves; `x` takes the focused chip off the bar and the
    // focus moves to the chip beside it.
    terminal.send(LEFT);
    terminal.send(RIGHT);
    wait_until(&mut terminal, |screen| {
        last_line_but_one(screen).contains("$two")
    });
    terminal.send("x");
    wait_until(&mut terminal, |screen| {
        let chips = last_line_but_one(screen);
        chips.contains("$one") && chips.matches("0/1").count() == 1
    });
    let screen = terminal.screen();
    println!("--- the second chip removed\n{screen}");
    assert!(last_line_but_one(&screen).contains("$one"), "{screen}");
    assert_eq!(
        last_line_but_one(&screen).matches("0/1").count(),
        1,
        "{screen}"
    );
    terminal.send(ESC);
    terminal.wait_for(BAR_HINT);

    // The removed publication goes on: stopping it prints nothing for the bar, and `/show`
    // brings its chip back, expanded.
    enter(&mut terminal, "assert_eq!($two.record.stopped, false)");
    enter(&mut terminal, "/show $two");
    terminal.wait_for("“two”");
    enter(&mut terminal, &stop("two"));
    // The line ran once its echo is printed. A card a `/show` put on the bar stays after its
    // publication is over, so the viewport redraws with it and nothing leaves for the scrollback.
    wait_until(&mut terminal, |screen| {
        screen
            .lines()
            .any(|line| line == format!("fava> {}", stop("two")))
            && screen.contains("“two”")
            && screen.contains(BAR_HINT)
    });
    assert!(
        !terminal.screen().contains("error:"),
        "{}",
        terminal.screen()
    );
}

/// A refused relay's row offers a retry: a line that publishes the signed event again to that
/// relay only, as a new publication with its own card.
pub fn a_refusing_relay_can_be_retried_from_its_row(binary: &Path, relay_script: &Path) {
    let relay = RefusingRelay::start(relay_script);
    let mut terminal = start(binary);
    // A second relay that never answers keeps the card up.
    scope(&mut terminal, "two", &[&relay.url, UNREACHABLE]);
    publish_expanded(&mut terminal, "q", "two", "retry me");
    terminal.wait_for("1 of 2 relays answered");
    terminal.settle(Duration::from_millis(300));
    terminal.send(ALT_DOWN);
    terminal.wait_for("⏎ collapse");
    terminal.send(UP);
    terminal.wait_for("s stop");
    // Up to the refused relay's row: `r retry` is offered next to `s stop`.
    for _ in 0..3 {
        if terminal.screen().contains("r retry") {
            break;
        }
        let before = mark_row(&terminal.screen());
        terminal.send(UP);
        wait_mark_moves(&mut terminal, before);
    }
    let screen = terminal.screen();
    println!("--- the refused relay's row selected\n{screen}");
    assert!(screen.contains("r retry"), "{screen}");
    assert!(screen.contains("s stop"), "{screen}");

    terminal.send("r");
    terminal.wait_for(&format!(
        "fava> $q_retry = $fava.publication($fava.publish($q.record.event).only_on_relays([\"{}\"]).start())",
        relay.url
    ));
    // The retry is a new publication, held by `$q_retry`, and the relay refuses it again.
    terminal.wait_for(&format!(
        "$q_retry: delivered to 0 of 1 relays ({} refused: refused by owned fixture)",
        relay.host()
    ));
    // It is the same signed event, and the first publication goes on.
    enter(
        &mut terminal,
        "assert_eq!($q_retry.record.event.id, $q.record.event.id)",
    );
    enter(
        &mut terminal,
        "assert_ne!($q_retry.record.id, $q.record.id)",
    );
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
    wait_until(&mut terminal, |screen| {
        screen.contains("continues on the next line") && prompt_line(screen) == "fava>"
    });
    publish_expanded(&mut terminal, "p", "s", "hello");
    // The card is whole when its last row is the bar's hint.
    let drawn = |screen: &str| {
        screen.contains("“hello”")
            && screen.contains("0 of 1 relays answered")
            && last_line(screen).contains(BAR_HINT)
    };
    wait_until(&mut terminal, drawn);
    follow_resize(&mut terminal, ROWS - 20, COLUMNS - 30, drawn);
    follow_resize(&mut terminal, ROWS, COLUMNS, drawn);
    enter(&mut terminal, &stop("p"));
    // A resize leaves the bar rows drawn before it above the viewport, spinner included, so only
    // the rows from the summary down show whether the chip still spins.
    wait_until(&mut terminal, |screen| {
        let from_summary = screen
            .lines()
            .skip_while(|line| !line.contains("$p: stopped"))
            .collect::<Vec<_>>()
            .join("\n");
        screen.contains("$p: stopped")
            && !spinning(&from_summary)
            && last_line(screen).starts_with("fava>")
    });
    let history = history(&mut terminal);
    assert!(history.contains("$p: stopped"), "{history}");
    enter(&mut terminal, "assert_eq!($p.record.stopped, true)");
    wait_until(&mut terminal, |screen| {
        screen.contains("fava> assert_eq!($p.record.stopped, true)")
            && prompt_line(screen) == "fava>"
    });
    assert!(
        !terminal.screen().contains("error:"),
        "{}",
        terminal.screen()
    );
}

/// A window resize that reaches the program together with the answer to its cursor query, as it
/// does when the program is slow to read its input, does not end it.
pub fn a_resize_that_arrives_with_a_cursor_answer_does_not_end_the_program(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "p", "s", "hello");
    terminal.settle(Duration::from_millis(300));
    // Expanding and collapsing the card change the viewport's height, so the program asks where
    // the cursor is each time.
    for round in 0..15 {
        let (rows, columns) = if round % 2 == 0 {
            (ROWS - 20, COLUMNS - 30)
        } else {
            (ROWS, COLUMNS)
        };
        terminal.resize_with_next_cursor_answer(rows, columns);
        enter(&mut terminal, "/show $p");
        wait_until(&mut terminal, |screen| {
            screen.contains("“hello”") && screen.contains(BAR_HINT)
        });
        terminal.resize_with_next_cursor_answer(rows, columns);
        enter(&mut terminal, "/hide $p");
        wait_until(&mut terminal, |screen| {
            !screen.contains("“hello”") && spinning(screen)
        });
    }
    enter(&mut terminal, "/show $p");
    wait_until(&mut terminal, |screen| screen.contains("“hello”"));
    enter(&mut terminal, &stop("p"));
    wait_until(&mut terminal, |screen| {
        screen.contains("$p: stopped") && last_line(screen).starts_with("fava>")
    });
}

/// `/show $p` expands a chip's card and `/hide $p` collapses it, printing nothing; a card that
/// ends while expanded leaves with its summary. A chip taken off the bar comes back with `/show`
/// and then stays, redrawn, even once the publication is over, until taken off again.
pub fn a_card_can_be_hidden_and_shown_again(binary: &Path) {
    let mut terminal = start(binary);
    scope(&mut terminal, "s", &[UNREACHABLE]);
    publish(&mut terminal, "p", "s", "hello");
    terminal.settle(Duration::from_millis(300));

    // Collapsing prints no summary and the publication stays on the bar.
    enter(&mut terminal, "/show $p");
    terminal.wait_for("“hello”");
    enter(&mut terminal, "/hide $p");
    wait_until(&mut terminal, |screen| {
        !screen.contains("“hello”") && spinning(screen)
    });
    let screen = terminal.screen();
    println!("--- collapsed while running\n{screen}");
    assert!(!screen.contains("$p: "), "{screen}");
    assert!(spinning(&screen), "{screen}");

    // Taking the chip off the bar prints nothing either, and the publication goes on.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send("x");
    wait_until(&mut terminal, |screen| {
        !spinning(screen) && !screen.contains(BAR_HINT) && last_line(screen).starts_with("fava>")
    });
    let screen = terminal.screen();
    println!("--- the chip taken off\n{screen}");
    assert!(!spinning(&screen), "{screen}");
    assert!(!screen.contains("$p: "), "{screen}");
    assert!(!screen.contains(BAR_HINT), "{screen}");
    assert!(last_line(&screen).starts_with("fava>"), "{screen}");

    // `/show` puts the chip back, expanded, drawing the publication as it is now.
    enter(&mut terminal, "/show $p");
    wait_until(&mut terminal, |screen| {
        screen.contains("“hello”") && spinning(screen) && screen.contains(BAR_HINT)
    });

    // The title bar offers `s stop`. Stopping it redraws the card, which stays: `/show` after the
    // chip was taken off keeps it on the bar until taken off again.
    terminal.send(ALT_DOWN);
    terminal.wait_for("⏎ collapse");
    terminal.send(UP);
    terminal.wait_for("s stop");
    terminal.send("s");
    wait_until(&mut terminal, |screen| {
        screen.contains("STOPPED")
            && screen.contains("not sent · stopped")
            && screen.contains("0 of 1 relays answered · stopped")
            && !spinning(screen)
    });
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

    // `x` on the chip takes it off for good, with no summary.
    terminal.send(ALT_DOWN);
    terminal.wait_for("x remove");
    terminal.send("x");
    wait_until(&mut terminal, |screen| !screen.contains("“hello”"));
    let screen = terminal.screen();
    assert!(!screen.contains("“hello”"), "{screen}");
    assert!(!screen.contains("$p: stopped"), "{screen}");

    // A variable that never had a widget is an error.
    enter(&mut terminal, "/show $k");
    terminal.wait_for("/show: $k never had a widget");

    // A card that ends while expanded and not pinned leaves with its summary.
    publish_expanded(&mut terminal, "r", "s", "bye");
    enter(&mut terminal, &stop("r"));
    wait_until(&mut terminal, |screen| {
        screen.contains("$r: stopped after 0 of 1 relays answered")
            && !screen.contains("“bye”")
            && !screen.contains(BAR_HINT)
    });
    let screen = terminal.screen();
    assert!(!screen.contains("“bye”"), "{screen}");
    assert!(!screen.contains(BAR_HINT), "{screen}");
}
