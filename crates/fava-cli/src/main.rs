//! The `fava-cli` command.
#![doc = include_str!("../README.md")]

mod swift;

use anyhow::Result;
use camino::Utf8PathBuf;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "fava-cli", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build an app's native crate into a Swift package.
    ///
    /// Builds the crate's static library for each target, generates the Swift API of every
    /// projected crate it links, and writes a package named Fava: an XCFramework of the libraries
    /// and one Swift target holding the generated files and the linked crates' own Swift files.
    Swift {
        /// The native crate: its directory or its Cargo.toml.
        native_crate: Utf8PathBuf,
        /// The directory to write the package to; its previous contents are replaced.
        #[arg(long)]
        out: Utf8PathBuf,
        /// A Rust target to build for; repeat for several.
        #[arg(
            long = "target",
            default_values_t = ["aarch64-apple-ios".to_owned(), "aarch64-apple-ios-sim".to_owned()],
        )]
        targets: Vec<String>,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Swift {
            native_crate,
            out,
            targets,
        } => swift::package(&native_crate, &out, &targets),
    }
}
