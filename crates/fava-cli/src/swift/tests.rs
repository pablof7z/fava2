use std::fs;

use cargo_metadata::Metadata;
use serde_json::json;

use super::*;

/// The packages `native`, `projected`, `unprojected` and `shared`, each with a `swift/` directory
/// under `root` in the tests that write one. `unprojected` declares a `uniffi` feature that
/// Cargo's workspace-wide resolution shows as on, as it does for a crate that another workspace
/// member turns it on for.
fn metadata(root: &std::path::Path) -> Metadata {
    let package = |name: &str, features: serde_json::Value| {
        json!({
            "name": name,
            "version": "0.1.0",
            "id": name,
            "source": null,
            "dependencies": [],
            "targets": [],
            "features": features,
            "manifest_path": root.join(name).join("Cargo.toml"),
            "metadata": null,
            "publish": null,
            "authors": [],
            "categories": [],
            "keywords": [],
            "readme": null,
            "repository": null,
            "homepage": null,
            "documentation": null,
            "edition": "2024",
            "links": null,
            "default_run": null,
            "rust_version": null,
            "license": null,
            "license_file": null,
            "description": null,
        })
    };
    let node = |name: &str, deps: &[&str], features: &[&str]| {
        json!({
            "id": name,
            "dependencies": deps,
            "deps": deps.iter().map(|dep| json!({
                "name": dep,
                "pkg": dep,
                "dep_kinds": [{"kind": null, "target": null}],
            })).collect::<Vec<_>>(),
            "features": features,
        })
    };
    serde_json::from_value(json!({
        "packages": [
            package("native", json!({})),
            package("projected", json!({"uniffi": []})),
            package("unprojected", json!({"uniffi": []})),
            package("shared", json!({})),
        ],
        "workspace_members": ["native"],
        "workspace_default_members": ["native"],
        "resolve": {
            "nodes": [
                node("native", &["projected", "unprojected", "shared"], &[]),
                node("projected", &[], &["uniffi"]),
                node("unprojected", &[], &["uniffi"]),
                node("shared", &[], &[]),
            ],
            "root": "native",
        },
        "target_directory": root.join("target"),
        "build_directory": null,
        "version": 1,
        "workspace_root": root,
        "metadata": null,
    }))
    .expect("the metadata is well formed")
}

fn write(root: &std::path::Path, relative: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
}

fn modules(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_crates_swift_files_are_packaged_when_the_library_has_its_module() {
    let root = tempfile::tempdir().unwrap();
    for file in [
        "native/swift/Native.swift",
        "projected/swift/Projected.swift",
        "shared/swift/Shared.swift",
        "projected/swift/Tests/Nested.swift",
        "projected/swift/notes.txt",
    ] {
        write(root.path(), file);
    }

    let files = swift_files(
        &metadata(root.path()),
        &modules(&["nativeFFI", "projectedFFI", "sharedFFI"]),
    )
    .unwrap();

    assert_eq!(
        files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Native.swift", "Projected.swift", "Shared.swift"]
    );
}

#[test]
fn a_crate_the_library_was_built_without_is_left_out_though_cargo_shows_its_feature_on() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "projected/swift/Projected.swift");
    // Its `uniffi` feature is on in the workspace's resolution, but the native crate's own build
    // left it off: the library has no module for it, and its Swift would name generated types
    // that do not exist.
    write(root.path(), "unprojected/swift/Unprojected.swift");

    let files = swift_files(&metadata(root.path()), &modules(&["projectedFFI"])).unwrap();

    assert_eq!(
        files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Projected.swift"]
    );
}

#[test]
fn two_crates_with_one_swift_file_name_are_refused() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "projected/swift/Live.swift");
    write(root.path(), "shared/swift/Live.swift");

    let error = swift_files(
        &metadata(root.path()),
        &modules(&["projectedFFI", "sharedFFI"]),
    )
    .unwrap_err();

    assert!(
        error.to_string().contains("are both named Live.swift"),
        "{error}"
    );
}

#[test]
fn the_module_map_has_one_c_module_per_header() {
    assert_eq!(
        module_map(&["a_crateFFI".to_owned(), "b_crateFFI".to_owned()]),
        "module a_crateFFI {\n    header \"a_crateFFI.h\"\n    export *\n}\n\
         module b_crateFFI {\n    header \"b_crateFFI.h\"\n    export *\n}\n"
    );
}

#[test]
fn a_generated_function_named_package_something_is_package_visible_and_no_other_is() {
    let generated = "public func packageProfile(fava: Fava, key: PublicKey) -> LiveProfile {\n\
                     \x20   return try! FfiConverter.lift(call())\n\
                     }\n\
                     public func packageFollows(fava: Fava) async throws -> Values {\n\
                     public func packages(count: Int) {\n\
                     public func profile(key: PublicKey) {\n\
                     \x20   public func packageNested() {\n";
    assert_eq!(
        package_visible(generated),
        "package func packageProfile(fava: Fava, key: PublicKey) -> LiveProfile {\n\
         \x20   return try! FfiConverter.lift(call())\n\
         }\n\
         package func packageFollows(fava: Fava) async throws -> Values {\n\
         public func packages(count: Int) {\n\
         public func profile(key: PublicKey) {\n\
         \x20   public func packageNested() {\n"
    );
}

#[test]
fn the_bindgen_config_names_every_crate_root_so_a_crates_uniffi_toml_applies() {
    let root = tempfile::tempdir().unwrap();
    let config = bindgen_config(&metadata(root.path())).unwrap();
    assert!(config.starts_with("[crate-roots]\n"));
    assert_eq!(config.lines().count(), 5);
    assert!(config.contains(&format!(
        "\"projected\" = \"{}\"",
        root.path().join("projected").display()
    )));
}

#[test]
fn the_package_checks_the_hand_written_swift_in_swift_6_mode_on_top_of_the_generated_swift_5_target()
 {
    let package = package_swift();

    assert!(package.contains(".iOS(.v17), .macOS(.v14)"), "{package}");
    assert!(
        package.contains("path: \"FavaFFI.xcframework\""),
        "{package}"
    );
    let generated = package
        .split(".target(")
        .find(|target| target.contains("name: \"FavaGenerated\""))
        .expect("a generated target");
    assert!(generated.contains(".swiftLanguageMode(.v5)"), "{package}");
    assert!(
        generated.contains("dependencies: [\"FavaFFI\"]"),
        "{package}"
    );
    let hand_written = package
        .rsplit(".target(")
        .next()
        .expect("a hand-written target");
    assert!(hand_written.contains("name: \"Fava\","), "{package}");
    assert!(
        hand_written.contains(".swiftLanguageMode(.v6)"),
        "{package}"
    );
    assert!(
        hand_written.contains("dependencies: [\"FavaGenerated\"]"),
        "{package}"
    );
    assert_eq!(
        exports_swift(),
        "// Written by fava-cli.\n@_exported import FavaGenerated\n"
    );
}

#[test]
fn a_command_runs_in_the_chosen_xcode_with_its_own_c_compiler() {
    let command = xcode_command(
        "cargo",
        Utf8Path::new("/Applications/Xcode.app/Contents/Developer"),
    );
    let envs: std::collections::BTreeMap<_, _> = command
        .get_envs()
        .map(|(name, value)| (name.to_string_lossy().into_owned(), value.is_some()))
        .collect();

    // Set: the developer directory. Removed: the C toolchain `tools/bazelw` exports for Bazel.
    assert!(envs["DEVELOPER_DIR"]);
    for name in ["CC", "CXX", "SDKROOT"] {
        assert!(!envs[name], "{name}");
    }
}

#[test]
fn the_developer_dir_skips_one_without_xcodebuild() {
    let root = tempfile::tempdir().unwrap();
    let root = Utf8Path::from_path(root.path()).unwrap();
    let tools = root.join("CommandLineTools");
    let xcode = root.join("Xcode");
    fs::create_dir_all(tools.join("usr/bin")).unwrap();
    fs::create_dir_all(xcode.join("usr/bin")).unwrap();
    fs::write(xcode.join("usr/bin/xcodebuild"), "").unwrap();

    // The environment's directory comes first when it can run `xcodebuild`.
    assert_eq!(
        choose_developer_dir([xcode.clone(), tools.clone()]),
        Some(xcode.clone())
    );
    // The Command Line Tools that `tools/bazelw` selects have none, so `xcode-select`'s is used.
    assert_eq!(
        choose_developer_dir([tools.clone(), xcode.clone()]),
        Some(xcode)
    );
    assert_eq!(choose_developer_dir([tools, root.join("missing")]), None);
}
