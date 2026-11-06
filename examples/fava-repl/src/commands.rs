//! Where the text of a packaged command comes from (`docs/specs/e2e-apps.md`, A113): the file
//! `<name>.fava` in the user's commands directory, else the bundled command of that name. A name
//! such as `profiles/alice` is the file `profiles/alice.fava`.

use std::io::ErrorKind;
use std::path::Path;

use crate::run::Init;

/// The commands the REPL ships, by name: every `commands/**/*.fava` of the crate. Bazel writes the
/// table (`bundled_commands` in `BUILD.bazel`) and points `FAVA_REPL_COMMANDS` at it.
const BUNDLED: &[(&str, &str)] = include!(env!("FAVA_REPL_COMMANDS"));

/// The command `name`: the user's file when `directory` holds one, else the bundled command.
/// The file is read on each call, so an edit takes effect on the next `run!`.
pub(crate) fn find(directory: Option<&Path>, name: &str) -> Result<Init, String> {
    let user = directory.map(|directory| directory.join(format!("{name}.fava")));
    if let Some(path) = &user {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                return Ok(Init {
                    file: path.display().to_string(),
                    text,
                });
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    match BUNDLED.iter().find(|(bundled, _)| *bundled == name) {
        Some((_, text)) => Ok(Init {
            file: format!("{name}.fava (bundled)"),
            text: (*text).to_owned(),
        }),
        None => Err(format!(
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
        )),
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
    fn every_command_file_of_the_crate_is_bundled_by_its_name() {
        let print = find(None, "print").unwrap();
        assert_eq!(print.file, "print.fava (bundled)");
        assert!(print.text.contains("${1}"), "{}", print.text);
        let profile = find(None, "new-profile").unwrap();
        assert!(profile.text.contains("LocalSigner::generate()"));
    }

    #[test]
    fn a_user_path_that_cannot_be_read_is_an_error_and_not_a_fallback() {
        // A directory where the file should be.
        let user = directory(&[("print.fava/inside", "1")]);
        let error = find(Some(&user), "print").unwrap_err();
        assert!(error.contains("print.fava"), "{error}");
    }
}
