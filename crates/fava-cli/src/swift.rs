//! `fava-cli swift`: an app's native crate as a Swift package.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::{Metadata, MetadataCommand, Package};
use uniffi_bindgen::bindings::{SwiftBindingsOptions, generate_swift_bindings};

/// The name of the Swift package, its library and the target an app imports: the crates'
/// hand-written Swift, in Swift 6 language mode, which re-exports [`GENERATED`].
const PACKAGE: &str = "Fava";
/// The target that holds the Swift UniFFI generates, in Swift 5 language mode: UniFFI 0.32.2's
/// async callback code does not compile in Swift 6 mode.
const GENERATED: &str = "FavaGenerated";
/// The oldest OS the package supports. The libraries are built for it too, so the linker has no
/// newer version to warn about.
const IOS: &str = "17";
const MACOS: &str = "14";

/// The name of the XCFramework, which holds the native libraries and their C headers.
const FRAMEWORK: &str = "FavaFFI";

pub fn package(native_crate: &Utf8Path, out: &Utf8Path, targets: &[String]) -> Result<()> {
    let manifest = manifest_path(native_crate)?;
    let metadata = MetadataCommand::new()
        .manifest_path(&manifest)
        .exec()
        .with_context(|| format!("reading the metadata of {manifest}"))?;
    let native = metadata
        .root_package()
        .with_context(|| format!("{manifest} is not a package manifest"))?;
    let library_file = format!("lib{}.a", staticlib_name(native)?.replace('-', "_"));
    let developer = developer_dir()?;

    let libraries = targets
        .iter()
        .map(|target| build(&manifest, &metadata, target, &library_file, &developer))
        .collect::<Result<Vec<_>>>()?;

    if out.exists() {
        std::fs::remove_dir_all(out).with_context(|| format!("clearing {out}"))?;
    }
    let sources = out.join("Sources").join(PACKAGE);
    let generated = out.join("Sources").join(GENERATED);
    for directory in [&sources, &generated] {
        std::fs::create_dir_all(directory).with_context(|| format!("creating {directory}"))?;
    }
    let headers = out.join("headers");
    std::fs::create_dir_all(&headers).with_context(|| format!("creating {headers}"))?;

    // Every slice carries the same UniFFI metadata, so the first one describes the API.
    let modules = generate(&libraries[0], &metadata, &generated, &headers)?;
    for (name, file) in &swift_files(&metadata, &modules)? {
        std::fs::copy(file, sources.join(name)).with_context(|| format!("copying {file}"))?;
    }
    std::fs::write(sources.join("Exports.swift"), exports_swift())?;
    std::fs::write(headers.join("module.modulemap"), module_map(&modules))?;
    create_xcframework(
        &libraries,
        &headers,
        &out.join(format!("{FRAMEWORK}.xcframework")),
        &developer,
    )?;
    std::fs::remove_dir_all(&headers)?;
    std::fs::write(out.join("Package.swift"), package_swift())?;
    Ok(())
}

fn manifest_path(native_crate: &Utf8Path) -> Result<Utf8PathBuf> {
    let manifest = if native_crate.is_dir() {
        native_crate.join("Cargo.toml")
    } else {
        native_crate.to_owned()
    };
    ensure!(manifest.is_file(), "{manifest} does not exist");
    manifest
        .canonicalize_utf8()
        .with_context(|| format!("resolving {manifest}"))
}

fn staticlib_name(native: &Package) -> Result<&str> {
    native
        .targets
        .iter()
        .find(|target| {
            target
                .crate_types
                .iter()
                .any(|kind| kind.to_string() == "staticlib")
        })
        .map(|target| target.name.as_str())
        .with_context(|| {
            format!(
                "{} has no staticlib: add `crate-type = [\"staticlib\"]` under [lib]",
                native.name
            )
        })
}

/// The developer directory of the Xcode this command builds with, which Cargo's linker and
/// `xcodebuild` both resolve their SDKs and tools through.
///
/// Apple's tools take `DEVELOPER_DIR` when it is set and the directory `xcode-select` chose
/// otherwise. This command needs a full Xcode (`xcodebuild -create-xcframework`, the iOS SDKs),
/// so a `DEVELOPER_DIR` that points at a directory without `xcodebuild` (the Command Line Tools,
/// which `tools/bazelw` selects for Bazel's own C toolchain) is passed over for `xcode-select`'s.
fn developer_dir() -> Result<Utf8PathBuf> {
    let from_environment = std::env::var("DEVELOPER_DIR").ok().map(Utf8PathBuf::from);
    let from_xcode_select = Command::new("xcode-select")
        .arg("--print-path")
        .env_remove("DEVELOPER_DIR")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|path| Utf8PathBuf::from(path.trim()));
    choose_developer_dir(from_environment.into_iter().chain(from_xcode_select)).context(
        "no Xcode found: fava-cli swift needs `xcodebuild` and the iOS SDKs, so install Xcode and \
         select it with `xcode-select --switch`",
    )
}

/// The first of `candidates` that holds `xcodebuild`.
fn choose_developer_dir(candidates: impl IntoIterator<Item = Utf8PathBuf>) -> Option<Utf8PathBuf> {
    candidates
        .into_iter()
        .find(|directory| directory.join("usr/bin/xcodebuild").is_file())
}

/// A command that runs in the Xcode of `developer`, with that Xcode's C compiler and SDK.
///
/// `CC`, `CXX` and `SDKROOT` are removed: `tools/bazelw` exports them for Bazel's own toolchain,
/// which is the Command Line Tools' clang without a sysroot, and a build script that compiles C
/// (SQLite's) would take that clang over the one in `developer`.
fn xcode_command(program: &str, developer: &Utf8Path) -> Command {
    let mut command = Command::new(program);
    command
        .env("DEVELOPER_DIR", developer)
        .env_remove("CC")
        .env_remove("CXX")
        .env_remove("SDKROOT");
    command
}

/// Builds the native crate's static library for `target` and returns its path.
///
/// A Rust panic aborts the app: UniFFI would turn one in a call into a Swift error, and Tokio
/// swallows one in a task, so a dead listener would stop pushing without a sign.
fn build(
    manifest: &Utf8Path,
    metadata: &Metadata,
    target: &str,
    library_file: &str,
    developer: &Utf8Path,
) -> Result<Utf8PathBuf> {
    let status = xcode_command("cargo", developer)
        .args(["build", "--release", "--target", target, "--manifest-path"])
        .arg(manifest)
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        .env("IPHONEOS_DEPLOYMENT_TARGET", IOS)
        .env("MACOSX_DEPLOYMENT_TARGET", MACOS)
        .status()
        .context("running cargo")?;
    ensure!(status.success(), "cargo build for {target} failed");
    let library = metadata
        .target_directory
        .join(target)
        .join("release")
        .join(library_file);
    ensure!(library.is_file(), "cargo did not produce {library}");
    Ok(library)
}

/// The configuration `uniffi_bindgen` reads: where each crate's root is, so that the
/// `uniffi.toml` in a crate (its `[bindings.swift]` options, such as `omit_argument_labels`)
/// applies to that crate's generated Swift. The bindgen library finds crate roots by itself only
/// with its `cargo-metadata` feature, which this command leaves off.
fn bindgen_config(metadata: &Metadata) -> Result<String> {
    let mut config = String::from("[crate-roots]\n");
    // Only this repository's crates (path packages) carry a `uniffi.toml`; a registry crate can
    // appear in two versions, which would repeat a key.
    for package in metadata
        .packages
        .iter()
        .filter(|package| package.source.is_none())
    {
        let root = package
            .manifest_path
            .parent()
            .context("a manifest has a directory")?;
        let escaped = root.as_str().replace('\\', "\\\\").replace('"', "\\\"");
        config.push_str(&format!(
            "\"{}\" = \"{escaped}\"\n",
            package.name.replace('-', "_")
        ));
    }
    Ok(config)
}

/// The prefix of a projected function that only a crate's own `swift/` code may call.
///
/// UniFFI 0.32.2 writes every top-level function `public`, and a Swift file cannot make it less.
/// A crate whose Swift API is an extension (`fava.profile(key)`) exports the function under a
/// name that starts with this prefix and one uppercase letter (`packageProfile`), and
/// [`package_visible`] turns the generated declaration into a `package` one: visible to the
/// package's `Fava` target, which holds the extension, and to no app. The extension is then the
/// only door.
const PACKAGE_PREFIX: &str = "package";

/// `source` with each generated `public func packageX` declaration made `package`.
fn package_visible(source: &str) -> String {
    let public = format!("public func {PACKAGE_PREFIX}");
    let mut result = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        match line.strip_prefix(&public) {
            Some(rest) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => {
                result.push_str("package func ");
                result.push_str(PACKAGE_PREFIX);
                result.push_str(rest);
            }
            _ => result.push_str(line),
        }
    }
    result
}

/// Writes each projected crate's Swift file into `sources` and its C header into `headers`,
/// and returns the C modules' names.
fn generate(
    library: &Utf8Path,
    metadata: &Metadata,
    sources: &Utf8Path,
    headers: &Utf8Path,
) -> Result<Vec<String>> {
    let scratch = headers.with_file_name("generated");
    std::fs::create_dir_all(&scratch)?;
    let config = scratch.join("bindgen.toml");
    std::fs::write(&config, bindgen_config(metadata)?)?;
    generate_swift_bindings(SwiftBindingsOptions {
        generate_swift_sources: true,
        generate_headers: true,
        generate_modulemap: false,
        source: library.to_owned(),
        out_dir: scratch.clone(),
        config: Some(config),
        ..Default::default()
    })?;
    let mut modules = BTreeSet::new();
    for entry in scratch.read_dir_utf8()? {
        let path = entry?.into_path();
        let name = path.file_name().context("a generated file has a name")?;
        match path.extension() {
            Some("swift") => {
                let source = package_visible(&std::fs::read_to_string(&path)?);
                std::fs::write(sources.join(name), source)?;
            }
            Some("h") => {
                std::fs::copy(&path, headers.join(name))?;
                modules.insert(path.file_stem().context("a header has a name")?.to_owned());
            }
            _ => {}
        }
    }
    std::fs::remove_dir_all(&scratch)?;
    ensure!(
        !modules.is_empty(),
        "{library} links no crate that projects itself: turn on the `uniffi` feature of the crates it lists"
    );
    Ok(modules.into_iter().collect())
}

/// One C module per projected crate, each over its own header: the Swift file of a crate imports
/// `<crate>FFI`.
fn module_map(modules: &[String]) -> String {
    modules
        .iter()
        .map(|module| format!("module {module} {{\n    header \"{module}.h\"\n    export *\n}}\n"))
        .collect()
}

fn create_xcframework(
    libraries: &[Utf8PathBuf],
    headers: &Utf8Path,
    output: &Utf8Path,
    developer: &Utf8Path,
) -> Result<()> {
    let mut command = xcode_command("xcodebuild", developer);
    command.arg("-create-xcframework");
    for library in libraries {
        command
            .arg("-library")
            .arg(library)
            .arg("-headers")
            .arg(headers);
    }
    let status = command
        .arg("-output")
        .arg(output)
        .status()
        .context("running xcodebuild")?;
    ensure!(status.success(), "xcodebuild -create-xcframework failed");
    Ok(())
}

fn package_swift() -> String {
    format!(
        r#"// swift-tools-version: 6.0
// Written by fava-cli. Rewritten on every run.
import PackageDescription

let package = Package(
    name: "{PACKAGE}",
    platforms: [.iOS(.v{IOS}), .macOS(.v{MACOS})],
    products: [.library(name: "{PACKAGE}", targets: ["{PACKAGE}"])],
    targets: [
        .binaryTarget(name: "{FRAMEWORK}", path: "{FRAMEWORK}.xcframework"),
        // UniFFI's generated async callback code does not compile in Swift 6 mode.
        .target(
            name: "{GENERATED}",
            dependencies: ["{FRAMEWORK}"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // The crates' own Swift, checked for data races, on top of the generated target.
        .target(
            name: "{PACKAGE}",
            dependencies: ["{GENERATED}"],
            swiftSettings: [.swiftLanguageMode(.v6)]
        ),
    ]
)
"#
    )
}

/// What the `Fava` target exports, so an app that imports it sees the generated API too.
fn exports_swift() -> String {
    format!("// Written by fava-cli.\n@_exported import {GENERATED}\n")
}

/// The Swift files of the crates whose API the built library projects, by file name. A crate's
/// `swift/` directory holds the Swift that belongs to it beside what UniFFI generates, so it goes
/// in the package exactly when the library has that crate's UniFFI module: `modules` is what
/// [`generate`] found in the library Cargo built, which is the one place that says which crates
/// were linked with their projection. Cargo's metadata cannot say it: it unifies features across
/// the whole workspace, so a crate can show `uniffi` on that the native crate's own build left off.
fn swift_files(metadata: &Metadata, modules: &[String]) -> Result<BTreeMap<String, Utf8PathBuf>> {
    let mut files = BTreeMap::new();
    for package in &metadata.packages {
        let module = format!("{}FFI", package.name.replace('-', "_"));
        if !modules.contains(&module) {
            continue;
        }
        let directory = package
            .manifest_path
            .parent()
            .context("a manifest has a directory")?
            .join("swift");
        if !directory.is_dir() {
            continue;
        }
        for entry in directory.read_dir_utf8()? {
            let path = entry?.into_path();
            if path.extension() != Some("swift") || !path.is_file() {
                continue;
            }
            let name = path.file_name().context("a file has a name")?.to_owned();
            if let Some(other) = files.insert(name.clone(), path.clone()) {
                bail!("{other} and {path} are both named {name}");
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests;
