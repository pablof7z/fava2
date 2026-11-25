//! Where the text of a packaged command comes from (`docs/specs/e2e-apps.md`, A118): the file
//! `<name>.fava` in the user's commands directory, else the bundled command of that name. A name
//! such as `profiles/alice` is the file `profiles/alice.fava`.

use std::io::ErrorKind;
use std::path::{Component, Path};

use crate::run::{ScriptLocation, StatementFile};

/// The commands the REPL ships, by name: every `commands/**/*.fava` of the crate. `build.rs` writes
/// the table, for Cargo and Bazel alike.
const BUNDLED: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/bundled_commands.rs"));

/// The command `name`: the user's file when `directory` holds one, else the bundled command.
/// The file is read on each call, so an edit takes effect on the next `run!`.
pub(crate) fn find(directory: Option<&Path>, name: &str) -> Result<StatementFile, String> {
    let user = directory.map(|directory| directory.join(format!("{name}.fava")));
    if let Some(path) = &user {
        match StatementFile::read(path) {
            Ok(command) => return Ok(command),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    bundled(name).ok_or_else(|| format!(
            "no command `{name}`: there is no {} and no bundled command of that name; the bundled ones are {}",
            user.as_ref().map_or_else(
                || format!("{name}.fava in a commands directory"),
                |path| path.display().to_string()
            ),
            BUNDLED
                .iter()
                .map(|(bundled, _)| *bundled)
                .collect::<Vec<_>>()
                .join(", ")
        ))
}

pub(crate) fn bundled(name: &str) -> Option<StatementFile> {
    BUNDLED
        .iter()
        .find_map(|(key, text)| (*key == name).then(|| StatementFile::bundled(key, text)))
}

impl ScriptLocation {
    pub(crate) fn sibling(&self, name: &Path) -> Result<Self, String> {
        match self {
            Self::File(path) => Ok(Self::File(path.with_file_name(name))),
            Self::Bundled(key) => {
                let mut parts = key.split('/').collect::<Vec<_>>();
                parts.pop();
                let name = name.with_extension("");
                for component in name.components() {
                    match component {
                        Component::Normal(part) => parts.push(
                            part.to_str()
                                .ok_or("expected a text path to a bundled .fava file")?,
                        ),
                        Component::CurDir => {}
                        Component::ParentDir if parts.pop().is_some() => {}
                        _ => return Err("expected a path inside the bundled commands".to_owned()),
                    }
                }
                Ok(Self::Bundled(parts.join("/")))
            }
        }
    }

    pub(crate) fn read(&self) -> Result<StatementFile, String> {
        match self {
            Self::File(path) => {
                StatementFile::read(path).map_err(|error| format!("{}: {error}", path.display()))
            }
            Self::Bundled(key) => {
                bundled(key).ok_or_else(|| format!("no bundled command `{key}.fava`"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(files: &[(&str, &str)]) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "fava-repl-commands-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        for (name, text) in files {
            let path = directory.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_user_path_that_cannot_be_read_is_an_error_and_not_a_fallback() {
        // A directory where the file should be.
        let user = directory(&[("greet.fava/inside", "1")]);
        let error = find(Some(&user), "greet").unwrap_err();
        assert!(error.contains("greet.fava"), "{error}");
    }

    #[test]
    fn a_bundled_sibling_stays_in_the_bundle() {
        let user = directory(&[("net/online.fava", "false")]);
        assert_eq!(find(Some(&user), "net/online").unwrap().text, "false");

        let source = find(Some(&user), "net/offline").unwrap().source;
        let sibling = source
            .location
            .unwrap()
            .sibling(Path::new("online.fava"))
            .unwrap()
            .read()
            .unwrap();
        assert!(sibling.text.contains("$net.online()"));
        assert_eq!(sibling.source.label, "net/online.fava (bundled)");
    }
}
