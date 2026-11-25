//! Interactive command history, oldest first. Disk records use JSON strings so newlines remain
//! part of an entry rather than starting another one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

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

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<String>,
    path: Option<PathBuf>,
}

impl History {
    pub(crate) fn load(path: Option<PathBuf>) -> Self {
        let entries = path
            .as_deref()
            .and_then(|path| read(path).ok())
            .unwrap_or_default();
        Self { entries, path }
    }

    pub(crate) fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Keep the entry in session history even if the disk is unavailable. Report the first write
    /// failure so the terminal can tell the user, then stay in memory for the session.
    pub(crate) fn push(&mut self, text: &str, persist: bool) -> io::Result<()> {
        if text.trim().is_empty() || self.entries.last().is_some_and(|last| last == text) {
            return Ok(());
        }
        self.entries.push(text.to_owned());
        if persist
            && let Some(path) = &self.path
            && let Err(error) = append(path, text)
        {
            self.path = None;
            return Err(error);
        }
        Ok(())
    }
}

fn read(path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    file.lock_shared()?;
    let entries = BufReader::new(file)
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_slice::<String>(&line).ok())
        .filter(|entry| !entry.trim().is_empty())
        .collect();
    Ok(entries)
}

fn append(path: &Path, text: &str) -> io::Result<()> {
    let mut record = serde_json::to_vec(text)?;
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
        if last != [b'\n'] {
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

    #[test]
    fn round_trips_multiline_commands_and_keeps_private_input_in_memory() {
        let directory = Directory::new();
        let path = directory.0.join("state/history.jsonl");
        let mut history = History::load(Some(path.clone()));
        let multiline = "print!(\n    \"hello 世界\"\n)";
        history.push(multiline, true).unwrap();
        history.push(multiline, true).unwrap();
        history.push(" ", true).unwrap();
        history.push("private input", false).unwrap();
        assert_eq!(history.entries(), [multiline, "private input"]);
        assert_eq!(History::load(Some(path.clone())).entries(), [multiline]);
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
                let mut history = History::load(Some(path.clone()));
                threads.spawn(move || {
                    for index in 0..32 {
                        history.push(&format!("{label}\n{index}"), true).unwrap();
                    }
                });
            }
        });
        let history = History::load(Some(path));
        assert_eq!(history.entries().len(), 64);
        for label in ["first", "second"] {
            let records: Vec<_> = history
                .entries()
                .iter()
                .filter(|entry| entry.starts_with(label))
                .collect();
            assert_eq!(records.len(), 32);
            for (index, entry) in records.into_iter().enumerate() {
                assert_eq!(entry, &format!("{label}\n{index}"));
            }
        }
    }

    #[test]
    fn an_interrupted_append_does_not_hide_the_next_command() {
        let directory = Directory::new();
        let path = directory.0.join("history.jsonl");
        fs::write(&path, b"\"prior\"\n\"truncated").unwrap();
        let mut history = History::load(Some(path.clone()));
        assert_eq!(history.entries(), ["prior"]);
        history.push("next", true).unwrap();
        assert_eq!(History::load(Some(path)).entries(), ["prior", "next"]);
    }

    #[test]
    fn an_unwritable_history_reports_one_error_and_keeps_session_recall() {
        let directory = Directory::new();
        let mut history = History::load(Some(directory.0.clone()));
        assert!(history.push("first", true).is_err());
        assert!(history.push("second", true).is_ok());
        assert_eq!(history.entries(), ["first", "second"]);
    }
}
