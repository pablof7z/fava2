//! Interactive command history, oldest first.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

pub(crate) fn default_path() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/state"))
        })?;
    Some(root.join("fava-repl/history.jsonl"))
}

pub(crate) struct HistoryEntry {
    pub(crate) command: String,
    pub(crate) session: Option<Session>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) label: String,
    pub(crate) showcase: Option<PathBuf>,
}

pub(crate) struct History {
    entries: Vec<HistoryEntry>,
    session: Session,
    path: Option<PathBuf>,
}

impl Default for History {
    fn default() -> Self {
        Self::load(None, None)
    }
}

impl History {
    pub(crate) fn load(path: Option<PathBuf>, showcase: Option<PathBuf>) -> Self {
        let entries = path
            .as_deref()
            .and_then(|path| read(path).ok())
            .unwrap_or_default();
        Self {
            entries,
            session: Session {
                label: session_label(),
                showcase,
            },
            path,
        }
    }

    pub(crate) fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub(crate) fn showcase(&self) -> Option<&Path> {
        self.session.showcase.as_deref()
    }

    /// Keep the entry in session history even if the disk is unavailable. Report the first write
    /// failure so the terminal can tell the user, then stay in memory for the session.
    pub(crate) fn push(&mut self, text: &str, persist: bool) -> io::Result<()> {
        if text.trim().is_empty()
            || self.entries.last().is_some_and(|last| {
                last.command == text && last.session.as_ref() == Some(&self.session)
            })
        {
            return Ok(());
        }
        self.entries.push(HistoryEntry {
            command: text.to_owned(),
            session: Some(self.session.clone()),
        });
        if persist
            && let Some(path) = &self.path
            && let Err(error) = append(path, text, &self.session)
        {
            self.path = None;
            return Err(error);
        }
        Ok(())
    }
}

fn session_label() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let seconds = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let mut time = std::mem::MaybeUninit::<libc::tm>::uninit();
    let seconds = seconds as libc::time_t;
    // gmtime_r initializes the supplied tm only when it returns a non-null pointer.
    let formatted = unsafe { libc::gmtime_r(&seconds, time.as_mut_ptr()).as_ref() }
        .map(|time| {
            format!(
                "{:02}-{:02} {:02}:{:02}:{:02}Z",
                time.tm_mon + 1,
                time.tm_mday,
                time.tm_hour,
                time.tm_min,
                time.tm_sec,
            )
        })
        .unwrap_or_else(|| seconds.to_string());
    format!("{formatted} · {pid:x}.{number:x}")
}

fn read(path: &Path) -> io::Result<Vec<HistoryEntry>> {
    let file = File::open(path)?;
    file.lock_shared()?;
    let entries = BufReader::new(file)
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| {
            let value: serde_json::Value = serde_json::from_slice(&line).ok()?;
            if let Some(command) = value.as_str() {
                return Some(HistoryEntry {
                    command: command.to_owned(),
                    session: None,
                });
            }
            Some(HistoryEntry {
                command: value.get("command")?.as_str()?.to_owned(),
                session: Some(Session {
                    label: value.get("session")?.as_str()?.to_owned(),
                    showcase: value
                        .get("showcase")
                        .and_then(|path| path.as_str())
                        .map(PathBuf::from),
                }),
            })
        })
        .filter(|entry| !entry.command.trim().is_empty())
        .collect();
    Ok(entries)
}

fn append(path: &Path, command: &str, session: &Session) -> io::Result<()> {
    let mut value = serde_json::json!({ "command": command, "session": session.label });
    if let Some(showcase) = session.showcase.as_ref().and_then(|path| path.to_str()) {
        value["showcase"] = showcase.into();
    }
    let mut record = serde_json::to_vec(&value)?;
    record.push(b'\n');
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.read(true).append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.lock()?;
    if file.metadata()?.len() != 0 {
        // An interrupted writer may have left a partial record. Finish its line so the new
        // record remains readable. The loader ignores malformed records.
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            file.write_all(b"\n")?;
        }
    }
    file.write_all(&record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "fava-repl-history-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn commands(history: &History) -> Vec<&str> {
        history
            .entries()
            .iter()
            .map(|entry| entry.command.as_str())
            .collect()
    }

    #[test]
    fn round_trips_multiline_commands_and_keeps_private_input_in_memory() {
        let directory = Directory::new();
        let path = directory.0.join("state/history.jsonl");
        let showcase = directory.0.join("examples/session-example.fava");
        let mut history = History::load(Some(path.clone()), Some(showcase.clone()));
        let multiline = "print!(\n    \"hello 世界\"\n)";
        history.push(multiline, true).unwrap();
        history.push(multiline, true).unwrap();
        history.push(" ", true).unwrap();
        history.push("private input", false).unwrap();
        assert_eq!(commands(&history), [multiline, "private input"]);
        let reopened = History::load(Some(path.clone()), None);
        assert_eq!(commands(&reopened), [multiline]);
        assert_eq!(
            reopened.entries()[0].session.as_ref(),
            Some(&history.session)
        );
        assert_eq!(history.showcase(), Some(showcase.as_path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
        }
    }

    #[test]
    fn concurrent_sessions_append_without_overwriting_or_interleaving_entries() {
        let directory = Directory::new();
        let path = directory.0.join("history.jsonl");
        std::thread::scope(|threads| {
            for label in ["first", "second"] {
                let mut history = History::load(Some(path.clone()), None);
                threads.spawn(move || {
                    for index in 0..32 {
                        history.push(&format!("{label}\n{index}"), true).unwrap();
                    }
                });
            }
        });
        let history = History::load(Some(path), None);
        assert_eq!(history.entries().len(), 64);
        for label in ["first", "second"] {
            let records: Vec<_> = history
                .entries()
                .iter()
                .filter(|entry| entry.command.starts_with(label))
                .collect();
            assert_eq!(records.len(), 32);
            let session = &records[0].session;
            assert!(session.is_some());
            for (index, entry) in records.into_iter().enumerate() {
                assert_eq!(entry.command, format!("{label}\n{index}"));
                assert_eq!(&entry.session, session);
            }
        }
        let first = &history.entries()[0].session;
        assert!(
            history
                .entries()
                .iter()
                .any(|entry| &entry.session != first)
        );
    }

    #[test]
    fn an_interrupted_append_does_not_hide_the_next_command() {
        let directory = Directory::new();
        let path = directory.0.join("history.jsonl");
        fs::write(&path, b"\"prior\"\n\"truncated").unwrap();
        let mut history = History::load(Some(path.clone()), None);
        assert_eq!(commands(&history), ["prior"]);
        assert!(history.entries()[0].session.is_none());
        history.push("prior", true).unwrap();
        let mut reopened = History::load(Some(path.clone()), None);
        reopened.push("prior", true).unwrap();
        let reopened = History::load(Some(path), None);
        assert_eq!(commands(&reopened), ["prior", "prior", "prior"]);
        assert!(reopened.entries()[0].session.is_none());
        assert_ne!(reopened.entries()[1].session, reopened.entries()[2].session);
    }

    #[test]
    fn an_unwritable_history_reports_one_error_and_keeps_session_recall() {
        let directory = Directory::new();
        let mut history = History::load(Some(directory.0.clone()), None);
        assert!(history.push("first", true).is_err());
        assert!(history.push("second", true).is_ok());
        assert_eq!(commands(&history), ["first", "second"]);
    }
}
