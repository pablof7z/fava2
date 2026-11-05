//! The REPL driven through a real pseudo-terminal and read back through a terminal
//! emulator: password entry, line editing, completion, and the inline viewport changing height
//! and following a window resize.
#![cfg(unix)]
use std::path::Path;
use std::time::Duration;

use e2e_terminal::Terminal;
use fava_nip19::{Nip19, encode};
use fava_nip49::{KeySecurity, encrypt};
use fava_signer::Signer;
use fava_signer_local::LocalSigner;

const KEY: [u8; 32] = [7; 32];
const PASSWORD: &str = "pässword-секрет";
const UP: &str = "\x1b[A";
const CTRL_C: &str = "\x03";
const CTRL_D: &str = "\x04";
const ROWS: u16 = 14;
// Wide enough that the longest line typed here, a password-protected key, never scrolls sideways.
const COLUMNS: u16 = 260;
const ACCOUNT: &str = "$fava.current_pubkey()";

fn public_key() -> String {
    LocalSigner::try_from(KEY).unwrap().public_key().to_hex()
}

fn ncryptsec_for(password: &str) -> String {
    encrypt(KEY, password, 4, KeySecurity::Untracked).unwrap()
}

fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

/// The call that imports `key`, which a password-protected key asks a password for, and
/// gives its public key: the signer itself prints its private key, which a hex key already
/// shows as typed.
fn import(key: &str) -> String {
    format!("fava_signer_local::LocalSigner::try_from(\"{key}\").public_key()")
}

fn start(binary: &Path) -> Terminal {
    let mut terminal = Terminal::spawn(binary, &super::support::NO_INIT, &[], ROWS, COLUMNS);
    terminal.wait_for("fava>");
    terminal
}

/// A terminal whose `$fava` is built by the first line typed, as an init file would.
fn start_with_fava(binary: &Path) -> Terminal {
    let mut terminal = start(binary);
    enter(&mut terminal, super::support::ASSEMBLE_FAVA);
    terminal.wait_for_last_row("fava>");
    terminal
}

/// A terminal that runs the init file `text` before its first prompt.
fn start_with_init(binary: &Path, name: &str, text: &str) -> Terminal {
    let init = super::support::init_file(name, text);
    let mut terminal = Terminal::spawn(binary, &["-c", init.to_str().unwrap()], &[], ROWS, COLUMNS);
    terminal.wait_for_last_row("fava>");
    terminal
}

/// The init file runs before the first prompt, shows neither statements nor results, and what it
/// builds is there to use.
pub fn an_init_file_runs_before_the_first_prompt(binary: &Path) {
    let text = format!("# the session\n{}\n$x = 7\n", super::support::ASSEMBLE_FAVA);
    let mut terminal = start_with_init(binary, "runs", &text);
    let screen = terminal.screen();
    assert!(!screen.contains("Fava::new("), "{screen}");
    assert!(!screen.contains("$x = 7"), "{screen}");
    assert!(!screen.contains("# the session"), "{screen}");
    enter(&mut terminal, "$fava.current_pubkey()");
    terminal.wait_for("null");
}

/// A failing statement ends the file, names the file and line, and leaves the prompt.
pub fn a_failing_init_file_leaves_the_prompt(binary: &Path) {
    let mut terminal = start_with_init(binary, "fails", "$a = 1\n$b = $nobody\n$c = 3\n");
    let screen = terminal.screen();
    assert!(
        screen.contains("-fails.fava line 2: `$nobody` is not bound"),
        "{screen}"
    );
    assert!(!screen.contains("$c = 3"), "{screen}");
    enter(&mut terminal, "$a");
    terminal.wait_for("1");
    enter(&mut terminal, "$c");
    terminal.wait_for("`$c` is not bound");
}

/// A file named on the command line runs as typed lines (echoed, results drawn) and leaves the
/// prompt; a failing statement stops the file.
pub fn a_file_argument_runs_as_typed_lines_at_a_terminal(binary: &Path) {
    let text = format!(
        "# the session\n{}\n$x = 7\n$x\n$b = $nobody\n$c = 3\n",
        super::support::ASSEMBLE_FAVA
    );
    let file = super::support::init_file("file-at-terminal", &text);
    let mut terminal = Terminal::spawn(
        binary,
        &["-c", "/dev/null", file.to_str().unwrap()],
        &[],
        ROWS,
        COLUMNS,
    );
    terminal.wait_for("`$nobody` is not bound");
    terminal.wait_for_last_row("fava>");
    let screen = terminal.screen();
    assert!(screen.contains("fava> $x = 7"), "{screen}");
    assert!(!screen.contains("# the session"), "{screen}");
    assert!(!screen.contains("$c = 3"), "{screen}");
    // The session goes on at the prompt, with what the file built.
    enter(&mut terminal, "$x");
    terminal.wait_for("7");
}

/// Types a line and presses Enter.
fn enter(terminal: &mut Terminal, text: &str) {
    terminal.send(text);
    terminal.send("\r");
}

/// Fills the window with output so the viewport sits on its last rows.
fn fill_window(terminal: &mut Terminal) {
    enter(terminal, "help!()");
    // The last module help lists: the registry keeps modules sorted by name.
    terminal.wait_for("  fava_transport_websocket");
    terminal.settle(Duration::from_millis(300));
}

pub fn import_masks_the_password(binary: &Path) {
    let mut terminal = start_with_fava(binary);
    enter(&mut terminal, &import(&ncryptsec_for(PASSWORD)));
    terminal.wait_for("Password:");
    terminal.send(PASSWORD);
    terminal.wait_for(&"*".repeat(PASSWORD.chars().count()));
    assert!(!terminal.screen().contains(PASSWORD));
    terminal.send("\r");
    terminal.wait_for(&quoted(&public_key()));
    assert!(!terminal.screen().contains(PASSWORD));
    // The statement is over once the bare prompt is back; Ctrl-C before that interrupts it.
    terminal.wait_for_last_row("fava>");

    // Up recalls the command line, never the password.
    terminal.send(UP);
    terminal.wait_for("fava> fava_signer_local::LocalSigner::try_from(\"ncryptsec1");
    assert!(!terminal.screen().contains(PASSWORD));
    terminal.send(CTRL_C);

    // Ordinary line entry works after the password prompt.
    enter(&mut terminal, ACCOUNT);
    terminal.wait_for("null");
}

pub fn cancelling_returns_the_error(binary: &Path) {
    let mut terminal = start_with_fava(binary);
    enter(&mut terminal, &import(&ncryptsec_for(PASSWORD)));
    terminal.wait_for("Password:");
    terminal.send("ab");
    terminal.send(CTRL_C);
    terminal.wait_for("password entry cancelled");
    enter(&mut terminal, ACCOUNT);
    terminal.wait_for("null");
}

pub fn a_wrong_password_returns_the_error(binary: &Path) {
    let mut terminal = start_with_fava(binary);
    enter(&mut terminal, &import(&ncryptsec_for(PASSWORD)));
    terminal.wait_for("Password:");
    enter(&mut terminal, "wrong");
    terminal.wait_for("password is wrong or ncryptsec was modified");
    enter(&mut terminal, ACCOUNT);
    terminal.wait_for("null");
}

/// Decryption succeeds only if spaces, `$name` and quotes arrive exactly as typed.
pub fn a_password_is_taken_verbatim(binary: &Path) {
    const VERBATIM: &str = "  $name \"q\" 'r'  ";
    let mut terminal = start(binary);
    enter(&mut terminal, &import(&ncryptsec_for(VERBATIM)));
    terminal.wait_for("Password:");
    enter(&mut terminal, VERBATIM);
    terminal.wait_for(&quoted(&public_key()));
}

pub fn hex_and_nsec_keys_ask_for_no_password(binary: &Path) {
    let hex: String = KEY.iter().map(|byte| format!("{byte:02x}")).collect();
    let nsec = encode(&Nip19::Nsec(KEY)).unwrap();
    for key in [hex, nsec] {
        let mut terminal = start(binary);
        enter(&mut terminal, &import(&key));
        terminal.wait_for(&quoted(&public_key()));
        assert!(!terminal.screen().contains("Password"));
    }
}

/// The viewport grows with a multi-line edit and shrinks again, first near the top of the window
/// and then on its last rows, where growing scrolls the output above it.
pub fn the_viewport_changes_height_with_the_edit(binary: &Path) {
    let mut terminal = start(binary);
    for _ in 0..2 {
        // An open string continues on the next line.
        enter(&mut terminal, "$s = \"open");
        terminal.send("still\"");
        terminal.wait_for("      still\"");
        let screen = terminal.screen();
        let rows: Vec<&str> = screen.lines().collect();
        let first = rows.len() - 2;
        assert!(rows[first].starts_with("fava> $s = \"open"), "{screen}");
        assert_eq!(usize::from(terminal.cursor().0), rows.len() - 1, "{screen}");
        terminal.send("\r");
        terminal.wait_for("\"open\\nstill\"");
        // The editor is one row again.
        terminal.settle(Duration::from_millis(300));
        let screen = terminal.screen();
        assert_eq!(screen.lines().last(), Some("fava>"), "{screen}");
        fill_window(&mut terminal);
    }
    // The output above the editor is intact.
    assert!(terminal.scrollback().contains("$s = \"open"));
}

/// Growing the editor on the window's last rows: two typed rows show, the cursor follows them.
pub fn a_second_line_shows_below_the_first_on_the_last_rows(binary: &Path) {
    let mut terminal = start(binary);
    fill_window(&mut terminal);
    enter(&mut terminal, "$s = \"a");
    terminal.send("Z");
    terminal.wait_for("      Z");
    let screen = terminal.screen();
    let rows: Vec<&str> = screen.lines().collect();
    assert!(
        rows[rows.len() - 2].starts_with("fava> $s = \"a"),
        "{screen}"
    );
    assert!(rows[rows.len() - 1].starts_with("      Z"), "{screen}");
    assert_eq!(terminal.cursor(), (ROWS - 1, 7));
    terminal.send("\"\r");
    terminal.wait_for("\"a\\nZ\"");
}

/// A resize while the editor is open asks the terminal where the cursor is; the program stays
/// responsive and keeps drawing the editor.
pub fn a_window_resize_keeps_the_editor_working(binary: &Path) {
    let mut terminal = start_with_fava(binary);
    fill_window(&mut terminal);
    terminal.send("$fava.current_p");
    terminal.wait_for("fava> $fava.current_p");
    terminal.resize(ROWS - 4, COLUMNS - 40);
    terminal.settle(Duration::from_millis(500));
    terminal.send("ubkey()");
    terminal.wait_for("fava> $fava.current_pubkey()");
    terminal.resize(ROWS + 4, COLUMNS);
    terminal.settle(Duration::from_millis(500));
    terminal.send("\r");
    terminal.wait_for("null");
    terminal.settle(Duration::from_millis(300));
    let (row, column) = terminal.cursor();
    let screen = terminal.screen();
    let rows: Vec<&str> = screen.lines().collect();
    let prompt = rows
        .iter()
        .rposition(|row| *row == "fava>")
        .unwrap_or_else(|| panic!("{screen}"));
    assert_eq!((usize::from(row), column), (prompt, 6), "{screen}");
}

pub fn tab_completes_and_lists_choices(binary: &Path) {
    let mut terminal = start(binary);
    terminal.send("$x = fava_event_b");
    terminal.send("\t");
    terminal.wait_for("fava> $x = fava_event_builder::");
    terminal.send("\x03$x = fava::\t");
    // The words share nothing more, so the choices are listed under the line.
    terminal.wait_for("fava::Subscription::");
    let screen = terminal.screen();
    assert!(screen.contains("fava::QueryBuilder::"), "{screen}");
    // Typing closes the list.
    terminal.send("Subscrip");
    terminal.wait_until_gone("fava::QueryBuilder::");
    terminal.send("\t");
    terminal.wait_for("fava> $x = fava::Subscription::");
}

pub fn up_recalls_the_previous_line(binary: &Path) {
    let mut terminal = start_with_fava(binary);
    enter(&mut terminal, ACCOUNT);
    terminal.wait_for("null");
    terminal.send(UP);
    terminal.wait_for(&format!("fava> {ACCOUNT}"));
    terminal.send("\r");
    terminal.settle(Duration::from_millis(300));
    assert_eq!(
        terminal.scrollback().matches("null").count() + terminal.screen().matches("null").count(),
        2
    );
}

/// A pasted statement with line breaks is one edit and does not run until Enter.
pub fn a_paste_with_line_breaks_does_not_submit(binary: &Path) {
    let mut terminal = start(binary);
    terminal.send("\x1b[200~$p = 1\n$q = 2\x1b[201~");
    terminal.wait_for("$q = 2");
    terminal.settle(Duration::from_millis(300));
    let screen = terminal.screen();
    let rows: Vec<&str> = screen.lines().collect();
    assert!(rows[rows.len() - 2].starts_with("fava> $p = 1"), "{screen}");
    assert!(rows[rows.len() - 1].starts_with("      $q = 2"), "{screen}");
}

/// Keys that arrive together are applied together and drawn once: a long line typed on a
/// loaded host would otherwise cost one frame per key, and the terminal falls behind the typing.
pub fn keys_that_arrive_together_are_drawn_once(binary: &Path) {
    const KEYS: usize = 200;
    let mut terminal = start(binary);
    terminal.settle(Duration::from_millis(300));
    let before = terminal.cursor_shows();
    // The same words in one write, so that the program reads them in one go.
    terminal.send(&"abcdefghij".repeat(KEYS / 10));
    terminal.wait_for(&"abcdefghij".repeat(KEYS / 10));
    terminal.settle(Duration::from_millis(300));
    let frames = terminal.cursor_shows() - before;
    assert!(
        frames < KEYS / 10,
        "{KEYS} keys written together took {frames} frames:\n{}",
        terminal.screen()
    );
}

pub fn a_missing_argument_is_asked_for(binary: &Path) {
    let mut terminal = start(binary);
    enter(
        &mut terminal,
        "$k = fava_signer_local::LocalSigner::try_from()",
    );
    terminal.wait_for("bytes: [u8; 32]>");
    enter(&mut terminal, &quoted(&"07".repeat(32)));
    enter(&mut terminal, "$k.public_key()");
    terminal.wait_for(&quoted(&public_key()));
}

pub fn control_d_ends_the_session(binary: &Path) {
    let mut terminal = start(binary);
    terminal.send(CTRL_D);
    assert!(terminal.wait_exit());
}
