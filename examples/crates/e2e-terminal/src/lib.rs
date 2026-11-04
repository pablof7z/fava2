//! A pseudo-terminal with a screen, for tests of programs that draw on a terminal.
//!
//! [`Terminal::spawn`] runs a program on a pty of a given size. Its output goes through the
//! `vt100` emulator, so a test reads the screen the way a person sees it, and a
//! cursor-position request from the program is answered from the emulated cursor, the way a real
//! terminal answers it. Output is only read while a test waits ([`Terminal::wait_for`],
//! [`Terminal::settle`]), so a test waits after every key it sends.

#![cfg(unix)]

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// How long a wait lasts before the test fails.
const PATIENCE: Duration = Duration::from_secs(20);
/// The program's request for the cursor position.
const CURSOR_REQUEST: &[u8] = b"\x1b[6n";
/// The program showing the cursor, which a program that keeps it on screen does when it ends a
/// frame.
const SHOW_CURSOR: &[u8] = b"\x1b[?25h";

/// A program running on a pseudo-terminal.
pub struct Terminal {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    output: Receiver<Vec<u8>>,
    screen: vt100::Parser,
    /// The start of a cursor request that a chunk of output ended in the middle of.
    held: Vec<u8>,
    /// The last bytes of output, in case a cursor-showing sequence is split across two chunks.
    tail: Vec<u8>,
    cursor_shows: usize,
    cursor_queries: usize,
    /// A window size to take, with the program stopped, as the next cursor query is answered.
    resize_with_answer: Option<PtySize>,
}

fn size(rows: u16, columns: u16) -> PtySize {
    PtySize {
        rows,
        cols: columns,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn nonzero(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("a terminal has at least one row and column")
}

impl Terminal {
    /// Runs `program` with `arguments` and `environment` on a terminal of `rows` by `columns`.
    pub fn spawn(
        program: &Path,
        arguments: &[&str],
        environment: &[(&str, &str)],
        rows: u16,
        columns: u16,
    ) -> Self {
        // Opening a pty fails now and then while many tests open theirs at once.
        let mut attempts = 0;
        let pair = loop {
            match native_pty_system().openpty(size(rows, columns)) {
                Ok(pair) => break pair,
                Err(_) if attempts < 50 => {
                    attempts += 1;
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(error) => panic!("open a pty: {error}"),
            }
        };
        let mut command = CommandBuilder::new(program);
        command.args(arguments);
        command.env("TERM", "xterm-256color");
        for (name, value) in environment {
            command.env(name, value);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .expect("start the program on the pty");
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().expect("read the pty");
        let writer = pair.master.take_writer().expect("write the pty");
        let (chunks, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 || chunks.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Self {
            master: pair.master,
            writer,
            child,
            output,
            screen: vt100::Parser::new(nonzero(rows), nonzero(columns), 1000),
            held: Vec::new(),
            tail: Vec::new(),
            cursor_shows: 0,
            cursor_queries: 0,
            resize_with_answer: None,
        }
    }

    /// Makes the window resize and the next cursor-position answer reach the program as close
    /// together as a terminal can: the program is stopped when it asks, the window resized, the
    /// program continued and the answer written straight after, so the program gets the resize
    /// signal and the answer before it has looked at either. A terminal cannot make them land in
    /// the same wake of the program every time, so a test repeats this. The resize and the answer
    /// happen while a test waits.
    pub fn resize_with_next_cursor_answer(&mut self, rows: u16, columns: u16) {
        self.resize_with_answer = Some(size(rows, columns));
    }

    /// How many times the program has asked where the cursor is, and been answered, so far. A
    /// program asks after a window resize it follows, so a test waits for this to grow to know
    /// the program saw the resize.
    pub fn cursor_queries(&self) -> usize {
        self.cursor_queries
    }

    /// How many times the program has shown the cursor so far, counting only output read by a
    /// wait. A program that draws a frame with a cursor shows it once per frame, so the
    /// difference between two readings is the number of frames drawn in between.
    pub fn cursor_shows(&self) -> usize {
        self.cursor_shows
    }

    /// Types `text`, as a terminal sends it: Enter is `\r`, Up is `\x1b[A`.
    pub fn send(&mut self, text: &str) {
        self.writer.write_all(text.as_bytes()).expect("type");
        self.writer.flush().expect("type");
    }

    /// Resizes the window; the program learns of it as it would on a real terminal.
    pub fn resize(&mut self, rows: u16, columns: u16) {
        self.master
            .resize(size(rows, columns))
            .expect("resize the pty");
        self.screen.set_size(nonzero(rows), nonzero(columns));
    }

    /// The visible rows, trailing blanks and empty rows at the end removed.
    pub fn screen(&self) -> String {
        let (_, columns) = self.screen.screen().size();
        let rows: Vec<String> = self
            .screen
            .screen()
            .rows(0, columns.get())
            .map(|row| row.trim_end().to_owned())
            .collect();
        rows.join("\n").trim_end().to_owned()
    }

    /// Everything the program printed above the visible rows, oldest first.
    pub fn scrollback(&mut self) -> String {
        let total = self.screen.screen().scrollback_len();
        let (rows, columns) = self.screen.screen().size();
        let mut text = Vec::new();
        for start in (0..total).step_by(usize::from(rows.get())) {
            // Scrolled back by `total - start` rows, the screen's top row is scrollback row
            // `start`.
            self.screen.screen_mut().set_scrollback(total - start);
            let shown = usize::from(rows.get()).min(total - start);
            text.extend(
                self.screen
                    .screen()
                    .rows(0, columns.get())
                    .take(shown)
                    .map(|row| row.trim_end().to_owned()),
            );
        }
        self.screen.screen_mut().set_scrollback(0);
        text.join("\n")
    }

    /// The cursor's row and column on the screen, from 0.
    pub fn cursor(&self) -> (u16, u16) {
        self.screen.screen().cursor_position()
    }

    /// Whether the program has hidden the cursor.
    pub fn cursor_hidden(&self) -> bool {
        self.screen.screen().hide_cursor()
    }

    fn absorb(&mut self, chunk: &[u8]) {
        let seen = self.tail.len();
        let mut stream = std::mem::take(&mut self.tail);
        stream.extend_from_slice(chunk);
        // A match counts when it ends in this chunk; the tail only completes one begun before.
        self.cursor_shows += stream
            .windows(SHOW_CURSOR.len())
            .enumerate()
            .filter(|(at, window)| at + SHOW_CURSOR.len() > seen && *window == SHOW_CURSOR)
            .count();
        let keep = stream.len().min(SHOW_CURSOR.len() - 1);
        self.tail = stream[stream.len() - keep..].to_vec();
        let mut bytes = std::mem::take(&mut self.held);
        bytes.extend_from_slice(chunk);
        let mut rest = bytes.as_slice();
        while let Some(at) = rest
            .windows(CURSOR_REQUEST.len())
            .position(|window| window == CURSOR_REQUEST)
        {
            self.screen.process(&rest[..at]);
            // A terminal answers with 1-based row and column.
            let (row, column) = self.screen.screen().cursor_position();
            let answer = format!("\x1b[{};{}R", row + 1, column + 1);
            self.cursor_queries += 1;
            let stopped = self.resize_with_answer.take().map(|window| {
                let process = self.child.process_id().expect("the program's process id");
                let process = libc::pid_t::try_from(process).expect("a process id");
                // SAFETY: signalling a child this terminal started.
                unsafe { libc::kill(process, libc::SIGSTOP) };
                self.master.resize(window).expect("resize the pty");
                self.screen
                    .set_size(nonzero(window.rows), nonzero(window.cols));
                process
            });
            if let Some(process) = stopped {
                // SAFETY: as above.
                unsafe { libc::kill(process, libc::SIGCONT) };
            }
            self.writer.write_all(answer.as_bytes()).expect("answer");
            self.writer.flush().expect("answer");
            rest = &rest[at + CURSOR_REQUEST.len()..];
        }
        // Hold back a tail that may be the start of a request.
        let keep = (1..CURSOR_REQUEST.len())
            .rev()
            .find(|keep| rest.ends_with(&CURSOR_REQUEST[..*keep]))
            .unwrap_or(0);
        self.screen.process(&rest[..rest.len() - keep]);
        self.held = rest[rest.len() - keep..].to_vec();
    }

    /// Reads output for `patience` or until `done` holds for the screen; returns whether it did.
    fn pump(&mut self, patience: Duration, done: &dyn Fn(&Self) -> bool) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            if done(self) {
                return true;
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            match self.output.recv_timeout(left) {
                Ok(chunk) => self.absorb(&chunk),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return done(self);
                }
            }
        }
    }

    /// Reads output until the screen shows `text`, or fails with the screen as it stands.
    pub fn wait_for(&mut self, text: &str) {
        if !self.pump(PATIENCE, &|terminal| terminal.screen().contains(text)) {
            panic!(
                "the screen never showed {text:?}; it shows:\n{}",
                self.screen()
            );
        }
    }

    /// Reads output until the last visible row is exactly `text`, or fails with the screen as it
    /// stands. Text that is already on screen higher up does not satisfy it.
    pub fn wait_for_last_row(&mut self, text: &str) {
        if !self.pump(PATIENCE, &|terminal| {
            terminal.screen().lines().last() == Some(text)
        }) {
            panic!(
                "the last row never became {text:?}; the screen shows:\n{}",
                self.screen()
            );
        }
    }

    /// Reads output until the screen shows `text` nowhere, or fails.
    pub fn wait_until_gone(&mut self, text: &str) {
        if !self.pump(PATIENCE, &|terminal| !terminal.screen().contains(text)) {
            panic!("the screen still showed {text:?}:\n{}", self.screen());
        }
    }

    /// Reads output for `duration`, so that the screen catches up with what the program drew
    /// and a test can check that something did not appear. A program that keeps drawing, such as
    /// an animation, does not extend it.
    pub fn settle(&mut self, duration: Duration) {
        self.pump(duration, &|_| false);
    }

    /// Waits for the program to end and returns whether it succeeded.
    pub fn wait_exit(&mut self) -> bool {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().expect("ask the program's status") {
                return status.success();
            }
            assert!(
                Instant::now() < deadline,
                "the program did not end:\n{}",
                self.screen()
            );
            self.settle(Duration::from_millis(50));
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}
