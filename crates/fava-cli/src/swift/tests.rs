use std::fs;

use cargo_metadata::Metadata;
use serde_json::json;

use super::*;

/// A resolved graph `native -> {projected, plain, shared}`: `projected` declares a `uniffi`
/// feature that is on, `plain` declares it and it is off, `shared` declares none. Each has a
/// `swift/` directory under `root`.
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
            package("plain", json!({"uniffi": []})),
            package("shared", json!({})),
        ],
        "workspace_members": ["native"],
        "workspace_default_members": ["native"],
        "resolve": {
            "nodes": [
                node("native", &["projected", "plain", "shared"], &[]),
                node("projected", &[], &["uniffi"]),
                node("plain", &[], &[]),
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

#[test]
fn a_crates_swift_files_are_linked_unless_its_uniffi_feature_is_off() {
    let root = tempfile::tempdir().unwrap();
    for file in [
        "native/swift/Native.swift",
        "projected/swift/Projected.swift",
        "plain/swift/Plain.swift",
        "shared/swift/Shared.swift",
        "projected/swift/Tests/Nested.swift",
        "projected/swift/notes.txt",
    ] {
        write(root.path(), file);
    }

    let files = linked_swift_files(&metadata(root.path())).unwrap();

    assert_eq!(
        files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Native.swift", "Projected.swift", "Shared.swift"]
    );
}

#[test]
fn two_crates_with_one_swift_file_name_are_refused() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "projected/swift/Live.swift");
    write(root.path(), "shared/swift/Live.swift");

    let error = linked_swift_files(&metadata(root.path())).unwrap_err();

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
fn the_package_builds_the_generated_code_in_swift_5_mode_for_the_platforms_the_libraries_target() {
    let package = package_swift();

    assert!(package.contains(".iOS(.v17), .macOS(.v14)"), "{package}");
    assert!(package.contains(".swiftLanguageMode(.v5)"), "{package}");
    assert!(
        package.contains("path: \"FavaFFI.xcframework\""),
        "{package}"
    );
}
