//! The app-facing door of a projected feature is a Swift extension (`fava.profile(key)`); the
//! function behind it must be `package`, visible to the `Fava` target and to no app. UniFFI
//! writes `public func` for every top-level function, so the repository patches it
//! (`third_party/uniffi_bindgen`, swift-bindings A20). A UniFFI upgrade that drops the patch
//! would ignore the `package_functions` key and publish a second door; this test fails then.

use std::path::{Path, PathBuf};

use camino::Utf8PathBuf;
use uniffi_bindgen::bindings::{SwiftBindingsOptions, generate_swift_bindings};

fn env_path(name: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")));
    std::path::absolute(path).unwrap()
}

fn crate_root(uniffi_toml: &Path) -> String {
    uniffi_toml.parent().unwrap().to_str().unwrap().to_owned()
}

#[test]
fn generated_swift_hides_the_package_functions() {
    let out = tempfile::tempdir().unwrap();
    let config = out.path().join("bindgen.toml");
    std::fs::write(
        &config,
        format!(
            "[crate-roots]\n\"fava_blossom\" = \"{}\"\n\"fava_profile\" = \"{}\"\n\"fava_follows\" = \"{}\"\n\"fava_simple_groups\" = \"{}\"\n",
            crate_root(&env_path("FAVA_BLOSSOM_TOML")),
            crate_root(&env_path("FAVA_PROFILE_TOML")),
            crate_root(&env_path("FAVA_FOLLOWS_TOML")),
            crate_root(&env_path("FAVA_SIMPLE_GROUPS_TOML")),
        ),
    )
    .unwrap();
    generate_swift_bindings(SwiftBindingsOptions {
        generate_swift_sources: true,
        generate_headers: true,
        generate_modulemap: false,
        source: Utf8PathBuf::from_path_buf(env_path("SWIFT_FAVA_STATICLIB")).unwrap(),
        out_dir: Utf8PathBuf::from_path_buf(out.path().to_owned()).unwrap(),
        config: Some(Utf8PathBuf::from_path_buf(config).unwrap()),
        ..Default::default()
    })
    .unwrap();

    let swift =
        |module: &str| std::fs::read_to_string(out.path().join(format!("{module}.swift"))).unwrap();
    let blossom = swift("fava_blossom");
    for function in [
        "packageBlossomServers",
        "packageBlossomUploadBytes",
        "packageBlossomUploadFile",
        "packageBlossomDownloadStream",
        "packageBlossomDownloadBytes",
        "packageBlossomList",
        "packageBlossomDelete",
    ] {
        assert!(
            blossom.contains(&format!("package func {function}(")),
            "fava_blossom.swift must declare `package func {function}(`"
        );
    }
    assert!(swift("fava_profile").contains("package func packageProfile("));
    assert!(swift("fava_follows").contains("package func packageFollows("));
    let simple_groups = swift("fava_simple_groups");
    for function in [
        "packageSimpleGroupMetadataFromEvent",
        "packageSimpleGroupAdminsFromEvent",
        "packageSimpleGroupMembersFromEvent",
    ] {
        assert!(
            simple_groups.contains(&format!("package func {function}(")),
            "fava_simple_groups.swift must declare `package func {function}(`"
        );
    }

    for entry in std::fs::read_dir(out.path()).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "swift")
        {
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                !text.contains("public func package"),
                "{} declares a public package* function",
                path.display()
            );
        }
    }
}
