//! Where lines and prompt answers come from.
//!
//! Every input reads on one dedicated thread, one request at a time: a line or
//! one prompt's answer. Reading never runs ahead of a request, so an answer
//! never lands in the next command line, and fava2's own tasks keep running
//! while a read blocks.

use std::io::BufRead;
use std::sync::mpsc;

use reedline::{DefaultPrompt, DefaultPromptSegment, Reedline, Signal};
use tokio::sync::mpsc as async_mpsc;

/// A blocking source of lines and answers.
pub(crate) trait Input: Send + 'static {
    /// Whether a person is typing: prompts are asked, not failed.
    fn interactive(&self) -> bool;
    /// The next command line, or `None` at the end of input.
    fn line(&mut self) -> Option<String>;
    /// One answer to a prompt for `name`.
    fn answer(&mut self, name: &str) -> Option<String>;
}

/// A script piped to standard input: never interactive.
pub(crate) struct Script<R>(pub(crate) R);

impl<R: BufRead + Send + 'static> Input for Script<R> {
    fn interactive(&self) -> bool {
        false
    }

    fn line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.0.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        }
    }

    fn answer(&mut self, _name: &str) -> Option<String> {
        None
    }
}

/// A person at a terminal: line editing and history for the session only.
pub(crate) struct Terminal {
    editor: Reedline,
}

impl Terminal {
    pub(crate) fn new() -> Self {
        Self {
            editor: Reedline::create(),
        }
    }

    fn read(&mut self, label: &str) -> Option<String> {
        let prompt = DefaultPrompt::new(
            DefaultPromptSegment::Basic(label.to_owned()),
            DefaultPromptSegment::Empty,
        );
        loop {
            match self.editor.read_line(&prompt) {
                Ok(Signal::Success(line)) => return Some(line),
                Ok(Signal::CtrlC) => {}
                Ok(Signal::CtrlD) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }
}

impl Input for Terminal {
    fn interactive(&self) -> bool {
        true
    }

    fn line(&mut self) -> Option<String> {
        self.read("fava")
    }

    fn answer(&mut self, name: &str) -> Option<String> {
        self.read(name)
    }
}

enum Ask {
    Line,
    Answer { name: String },
}

/// The engine's end of an input thread.
pub(crate) struct Reader {
    interactive: bool,
    asks: mpsc::Sender<Ask>,
    replies: async_mpsc::UnboundedReceiver<Option<String>>,
}

impl Reader {
    pub(crate) fn spawn(mut input: impl Input) -> Self {
        let interactive = input.interactive();
        let (asks, requests) = mpsc::channel::<Ask>();
        let (reply, replies) = async_mpsc::unbounded_channel();
        std::thread::spawn(move || {
            while let Ok(ask) = requests.recv() {
                let text = match ask {
                    Ask::Line => input.line(),
                    Ask::Answer { name } => input.answer(&name),
                };
                if reply.send(text).is_err() {
                    break;
                }
            }
        });
        Self {
            interactive,
            asks,
            replies,
        }
    }

    pub(crate) fn interactive(&self) -> bool {
        self.interactive
    }

    pub(crate) async fn line(&mut self) -> Option<String> {
        self.request(Ask::Line).await
    }

    pub(crate) async fn answer(&mut self, name: &str) -> Option<String> {
        self.request(Ask::Answer {
            name: name.to_owned(),
        })
        .await
    }

    async fn request(&mut self, ask: Ask) -> Option<String> {
        self.asks.send(ask).ok()?;
        self.replies.recv().await.flatten()
    }
}
