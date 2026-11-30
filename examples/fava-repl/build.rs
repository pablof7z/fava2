//! Writes the table of bundled commands (`src/commands.rs` includes it): every
//! `commands/**/*.fava`, by its path without the `.fava`. A new file is bundled by being there.
//! Cargo and Bazel (`cargo_build_script` in `BUILD.bazel`) both run this one generator.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn collect(directory: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, found)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "fava")
        {
            found.push(path);
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let root = manifest.join("commands");
    println!("cargo:rerun-if-changed=commands");
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    let mut table = String::from("&[\n");
    for file in files {
        let relative = file.strip_prefix(&root).expect("under commands");
        let name = relative.with_extension("");
        let name = name.to_string_lossy().replace('\\', "/");
        let path = format!(
            "/commands/{}",
            relative.to_string_lossy().replace('\\', "/")
        );
        writeln!(
            table,
            "    ({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {path:?}))),"
        )
        .expect("a String takes writes");
    }
    table.push_str("]\n");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    fs::write(out.join("bundled_commands.rs"), table)
}
