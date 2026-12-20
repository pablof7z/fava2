use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use cucumber::{World, given, then, when};
use serde_json::{Value, json};
use tempfile::TempDir;

#[derive(Debug, Default)]
struct CrateSpec {
    name: String,
    swift_file: Option<String>,
    uniffi_toml: Option<String>,
    uniffi_feature_in_metadata: bool,
    linked_function: Option<String>,
}

#[derive(Debug, Default, World)]
struct W {
    root: Option<TempDir>,
    native_name: String,
    staticlib_name: Option<String>,
    virtual_workspace: bool,
    crates: Vec<CrateSpec>,
    clt_developer_dir: bool,
    missing_xcode: bool,
    set_bazel_c_env: bool,
    xcode_dir: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    log_path: Option<PathBuf>,
    modulemap_capture: Option<PathBuf>,
    output: Option<Output>,
}

fn fava_cli_bin() -> PathBuf {
    let raw = std::env::var("FAVA_CLI_BIN")
        .ok()
        .or_else(|| option_env!("CARGO_BIN_EXE_fava-cli").map(str::to_owned))
        .expect("FAVA_CLI_BIN or CARGO_BIN_EXE_fava-cli must be set");
    std::path::absolute(raw).expect("resolve fava-cli binary path")
}

fn ensure_root(w: &mut W) -> &Path {
    w.root
        .get_or_insert_with(|| tempfile::tempdir().expect("create temp workspace"))
        .path()
}

fn write_executable(path: &Path, body: &str) {
    fs::write(path, body).expect("write executable script");
    let mut perms = fs::metadata(path).expect("stat script").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod +x script");
}

fn push_uniffi_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = u8::try_from(bytes.len()).expect("UniFFI metadata string fits in u8");
    buf.push(len);
    buf.extend_from_slice(bytes);
}

fn encode_namespace(crate_name: &str) -> Vec<u8> {
    let mut buf = vec![6u8]; // uniffi_meta::codes::NAMESPACE
    push_uniffi_str(&mut buf, crate_name);
    push_uniffi_str(&mut buf, crate_name);
    buf
}

fn encode_func(crate_name: &str, fn_name: &str) -> Vec<u8> {
    let mut buf = vec![0u8]; // uniffi_meta::codes::FUNC
    push_uniffi_str(&mut buf, crate_name);
    push_uniffi_str(&mut buf, fn_name);
    buf.push(0); // orig_name: None
    buf.push(0); // is_async: false
    buf.push(1); // 1 input parameter
    push_uniffi_str(&mut buf, "value");
    buf.push(11); // codes::TYPE_STRING
    buf.push(0); // by_ref: false
    buf.push(0); // default: None
    buf.push(255); // codes::TYPE_UNIT
    buf.extend_from_slice(&0u16.to_le_bytes()); // empty docstring
    buf
}

/// Builds a minimal valid 64-bit little-endian ELF relocatable object containing `UNIFFI_META*`
/// symbols so `uniffi_bindgen::generate_swift_bindings` runs its real metadata extraction and
/// Swift/header codegen without compiling Rust or invoking Xcode.
fn build_uniffi_elf(symbols: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut rodata = Vec::new();
    let mut sym_entries = Vec::new();
    let mut strtab = vec![0u8];

    for (name, payload) in symbols {
        let ro_off = rodata.len() as u64;
        rodata.extend_from_slice(payload);
        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        sym_entries.push((name_off, ro_off, payload.len() as u64));
    }
    if rodata.is_empty() {
        rodata.resize(8, 0);
    }

    let mut symtab = vec![0u8; 24]; // STN_UNDEF
    for (name_off, value, size) in sym_entries {
        symtab.extend_from_slice(&name_off.to_le_bytes());
        symtab.push(0x11); // STB_GLOBAL | STT_OBJECT
        symtab.push(0); // STV_DEFAULT
        symtab.extend_from_slice(&1u16.to_le_bytes()); // shndx = .rodata
        symtab.extend_from_slice(&value.to_le_bytes());
        symtab.extend_from_slice(&size.to_le_bytes());
    }

    let mut shstrtab = vec![0u8];
    let sh_rodata_name = shstrtab.len() as u32;
    shstrtab.extend_from_slice(b".rodata\0");
    let sh_symtab_name = shstrtab.len() as u32;
    shstrtab.extend_from_slice(b".symtab\0");
    let sh_strtab_name = shstrtab.len() as u32;
    shstrtab.extend_from_slice(b".strtab\0");
    let sh_shstrtab_name = shstrtab.len() as u32;
    shstrtab.extend_from_slice(b".shstrtab\0");

    let align8 = |v: &mut Vec<u8>| {
        while !v.len().is_multiple_of(8) {
            v.push(0);
        }
    };

    let mut elf = vec![0u8; 64]; // ELF64 header placeholder
    let rodata_off = elf.len() as u64;
    elf.extend_from_slice(&rodata);
    align8(&mut elf);

    let symtab_off = elf.len() as u64;
    elf.extend_from_slice(&symtab);
    align8(&mut elf);

    let strtab_off = elf.len() as u64;
    elf.extend_from_slice(&strtab);
    align8(&mut elf);

    let shstrtab_off = elf.len() as u64;
    elf.extend_from_slice(&shstrtab);
    align8(&mut elf);

    let shoff = elf.len() as u64;

    #[allow(clippy::too_many_arguments)]
    fn push_shdr(
        out: &mut Vec<u8>,
        name: u32,
        sh_type: u32,
        flags: u64,
        offset: u64,
        size: u64,
        link: u32,
        info: u32,
        addralign: u64,
        entsize: u64,
    ) {
        out.extend_from_slice(&name.to_le_bytes());
        out.extend_from_slice(&sh_type.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes()); // sh_addr
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&link.to_le_bytes());
        out.extend_from_slice(&info.to_le_bytes());
        out.extend_from_slice(&addralign.to_le_bytes());
        out.extend_from_slice(&entsize.to_le_bytes());
    }

    // 0: SHT_NULL
    push_shdr(&mut elf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    // 1: .rodata
    push_shdr(
        &mut elf,
        sh_rodata_name,
        1,
        2,
        rodata_off,
        rodata.len() as u64,
        0,
        0,
        1,
        0,
    );
    // 2: .symtab
    push_shdr(
        &mut elf,
        sh_symtab_name,
        2,
        0,
        symtab_off,
        symtab.len() as u64,
        3,
        1,
        8,
        24,
    );
    // 3: .strtab
    push_shdr(
        &mut elf,
        sh_strtab_name,
        3,
        0,
        strtab_off,
        strtab.len() as u64,
        0,
        0,
        1,
        0,
    );
    // 4: .shstrtab
    push_shdr(
        &mut elf,
        sh_shstrtab_name,
        3,
        0,
        shstrtab_off,
        shstrtab.len() as u64,
        0,
        0,
        1,
        0,
    );

    // Fill ELF64 header
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2; // ELFCLASS64
    elf[5] = 1; // ELFDATA2LSB
    elf[6] = 1; // EV_CURRENT
    elf[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
    elf[18..20].copy_from_slice(&183u16.to_le_bytes()); // EM_AARCH64
    elf[20..24].copy_from_slice(&1u32.to_le_bytes()); // EV_CURRENT
    elf[40..48].copy_from_slice(&shoff.to_le_bytes());
    elf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
    elf[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
    elf[60..62].copy_from_slice(&5u16.to_le_bytes()); // e_shnum
    elf[62..64].copy_from_slice(&4u16.to_le_bytes()); // e_shstrndx
    elf
}

fn package_json(name: &str, manifest_path: &Path, targets: Value, features: Value) -> Value {
    json!({
        "name": name,
        "version": "0.1.0",
        "id": name,
        "source": null,
        "dependencies": [],
        "targets": targets,
        "features": features,
        "manifest_path": manifest_path,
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
}

fn resolve_node(name: &str, deps: &[String], features: &[&str]) -> Value {
    json!({
        "id": name,
        "dependencies": deps,
        "deps": deps.iter().map(|dep| json!({
            "name": dep.replace('-', "_"),
            "pkg": dep,
            "dep_kinds": [{"kind": null, "target": null}],
        })).collect::<Vec<_>>(),
        "features": features,
    })
}

fn prepare_and_run(w: &mut W, input: InputKind, out_rel: &str, targets: &[String]) {
    let root = ensure_root(w).to_path_buf();
    let out_dir = root.join(out_rel);
    let bin_dir = root.join("shim-bin");
    let target_dir = root.join("target");
    let log_path = root.join("tool-invocations.log");
    let modulemap_capture = root.join("captured.modulemap");
    let metadata_json_path = root.join("cargo-metadata.json");
    let fixture_lib_path = root.join("fixture-lib.a");

    fs::create_dir_all(&bin_dir).expect("create shim bin dir");

    // Create Xcode and Command Line Tools directories
    let xcode_dir = root.join("FakeXcode.app/Contents/Developer");
    let clt_dir = root.join("FakeCommandLineTools");
    fs::create_dir_all(xcode_dir.join("usr/bin")).expect("create fake xcode");
    fs::create_dir_all(clt_dir.join("usr/bin")).expect("create fake clt");
    write_executable(&xcode_dir.join("usr/bin/xcodebuild"), "#!/bin/sh\nexit 0\n");

    // Materialize native crate and dependency crates on disk + metadata JSON
    let crate_dir = root.join(&w.native_name);
    if !matches!(input, InputKind::Missing(_)) {
        fs::create_dir_all(&crate_dir).expect("create native crate dir");
        fs::write(crate_dir.join("Cargo.toml"), "# synthetic test manifest\n")
            .expect("write native Cargo.toml");
    }

    let mut packages = Vec::new();
    let mut nodes = Vec::new();
    let mut dep_names = Vec::new();
    let mut elf_symbols = Vec::new();

    for spec in &w.crates {
        let dir = root.join(&spec.name);
        fs::create_dir_all(&dir).expect("create crate dir");
        let manifest = dir.join("Cargo.toml");
        fs::write(&manifest, "# synthetic crate\n").expect("write crate Cargo.toml");
        if let Some(swift_file) = &spec.swift_file {
            let swift_dir = dir.join("swift");
            fs::create_dir_all(&swift_dir).expect("create crate swift/");
            fs::write(
                swift_dir.join(swift_file),
                format!("import FavaGenerated\n// {}\n", spec.name),
            )
            .expect("write swift file");
        }
        if let Some(toml) = &spec.uniffi_toml {
            fs::write(dir.join("uniffi.toml"), toml).expect("write uniffi.toml");
        }
        let features = if spec.uniffi_feature_in_metadata || spec.linked_function.is_some() {
            json!({"uniffi": []})
        } else {
            json!({})
        };
        let active_features: Vec<&str> =
            if spec.uniffi_feature_in_metadata || spec.linked_function.is_some() {
                vec!["uniffi"]
            } else {
                vec![]
            };
        packages.push(package_json(&spec.name, &manifest, json!([]), features));
        nodes.push(resolve_node(&spec.name, &[], &active_features));
        dep_names.push(spec.name.clone());

        if let Some(fn_name) = &spec.linked_function {
            let norm = spec.name.replace('-', "_");
            elf_symbols.push((
                format!("UNIFFI_META_NAMESPACE_{norm}"),
                encode_namespace(&norm),
            ));
            elf_symbols.push((
                format!("UNIFFI_META_FUNC_{norm}_{fn_name}"),
                encode_func(&norm, fn_name),
            ));
        }
    }

    let metadata_json = if w.virtual_workspace {
        json!({
            "packages": packages,
            "workspace_members": [],
            "workspace_default_members": [],
            "resolve": {
                "nodes": nodes,
                "root": null,
            },
            "target_directory": target_dir,
            "build_directory": null,
            "version": 1,
            "workspace_root": root,
            "metadata": null,
        })
    } else if !w.native_name.is_empty() {
        let native_manifest = crate_dir.join("Cargo.toml");
        let native_targets = match &w.staticlib_name {
            Some(lib_name) => json!([{
                "name": lib_name,
                "kind": ["staticlib"],
                "crate_types": ["staticlib"],
                "required-features": [],
                "src_path": crate_dir.join("src/lib.rs"),
                "edition": "2024",
                "doc": true,
                "doctest": false,
                "test": true,
            }]),
            None => json!([{
                "name": w.native_name.replace('-', "_"),
                "kind": ["lib"],
                "crate_types": ["lib"],
                "required-features": [],
                "src_path": crate_dir.join("src/lib.rs"),
                "edition": "2024",
                "doc": true,
                "doctest": true,
                "test": true,
            }]),
        };
        packages.insert(
            0,
            package_json(&w.native_name, &native_manifest, native_targets, json!({})),
        );
        nodes.insert(0, resolve_node(&w.native_name, &dep_names, &[]));
        json!({
            "packages": packages,
            "workspace_members": [&w.native_name],
            "workspace_default_members": [&w.native_name],
            "resolve": {
                "nodes": nodes,
                "root": &w.native_name,
            },
            "target_directory": target_dir,
            "build_directory": null,
            "version": 1,
            "workspace_root": root,
            "metadata": null,
        })
    } else {
        json!({})
    };

    fs::write(
        &metadata_json_path,
        serde_json::to_string(&metadata_json).expect("serialize metadata"),
    )
    .expect("write metadata json");
    fs::write(&fixture_lib_path, build_uniffi_elf(&elf_symbols)).expect("write fixture ELF");

    let lib_file = w
        .staticlib_name
        .as_deref()
        .map(|name| format!("lib{}.a", name.replace('-', "_")))
        .unwrap_or_default();

    write_executable(
        &bin_dir.join("cargo"),
        r#"#!/bin/sh
set -eu
if [ "${1:-}" = "metadata" ]; then
    cat "$BDD_METADATA_JSON"
    exit 0
fi
if [ "${1:-}" = "build" ]; then
    printf 'cargo\tDEVELOPER_DIR=%s\tCC=%s\tCXX=%s\tSDKROOT=%s\tPANIC=%s\tIOS=%s\tMACOS=%s\tARGS=%s\n' \
        "${DEVELOPER_DIR-__UNSET__}" \
        "${CC-__UNSET__}" \
        "${CXX-__UNSET__}" \
        "${SDKROOT-__UNSET__}" \
        "${CARGO_PROFILE_RELEASE_PANIC-__UNSET__}" \
        "${IPHONEOS_DEPLOYMENT_TARGET-__UNSET__}" \
        "${MACOSX_DEPLOYMENT_TARGET-__UNSET__}" \
        "$*" >> "$BDD_LOG"
    target=""
    prev=""
    for arg in "$@"; do
        if [ "$prev" = "--target" ]; then
            target="$arg"
            break
        fi
        prev="$arg"
    done
    mkdir -p "$BDD_TARGET_DIR/$target/release"
    cp "$BDD_FIXTURE_LIB" "$BDD_TARGET_DIR/$target/release/$BDD_LIB_FILE"
    exit 0
fi
echo "unexpected cargo invocation: $*" >&2
exit 1
"#,
    );

    write_executable(
        &bin_dir.join("xcodebuild"),
        r#"#!/bin/sh
set -eu
printf 'xcodebuild\tDEVELOPER_DIR=%s\tCC=%s\tCXX=%s\tSDKROOT=%s\tARGS=%s\n' \
    "${DEVELOPER_DIR-__UNSET__}" \
    "${CC-__UNSET__}" \
    "${CXX-__UNSET__}" \
    "${SDKROOT-__UNSET__}" \
    "$*" >> "$BDD_LOG"
prev=""
for arg in "$@"; do
    if [ "$prev" = "-headers" ] && [ -f "$arg/module.modulemap" ]; then
        cp "$arg/module.modulemap" "$BDD_CAPTURED_MODULEMAP"
    fi
    if [ "$prev" = "-output" ]; then
        mkdir -p "$arg"
        printf 'xcframework-stub\n' > "$arg/Info.plist"
    fi
    prev="$arg"
done
"#,
    );

    write_executable(
        &bin_dir.join("xcode-select"),
        r#"#!/bin/sh
if [ -n "${BDD_XCODE_SELECT_PATH:-}" ]; then
    printf '%s\n' "$BDD_XCODE_SELECT_PATH"
    exit 0
fi
exit 1
"#,
    );

    let input_path = match input {
        InputKind::Directory => crate_dir,
        InputKind::Manifest => crate_dir.join("Cargo.toml"),
        InputKind::Missing(rel) => root.join(rel),
    };

    let mut cmd = Command::new(fava_cli_bin());
    cmd.arg("swift").arg(&input_path).arg("--out").arg(&out_dir);
    for target in targets {
        cmd.arg("--target").arg(target);
    }

    let base_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned());
    cmd.env("PATH", format!("{}:{base_path}", bin_dir.display()))
        .env("CARGO", bin_dir.join("cargo"))
        .env("BDD_METADATA_JSON", &metadata_json_path)
        .env("BDD_TARGET_DIR", &target_dir)
        .env("BDD_FIXTURE_LIB", &fixture_lib_path)
        .env("BDD_LIB_FILE", &lib_file)
        .env("BDD_LOG", &log_path)
        .env("BDD_CAPTURED_MODULEMAP", &modulemap_capture);

    if w.missing_xcode {
        cmd.env("DEVELOPER_DIR", &clt_dir)
            .env("BDD_XCODE_SELECT_PATH", root.join("no-xcode-here"));
    } else if w.clt_developer_dir {
        cmd.env("DEVELOPER_DIR", &clt_dir)
            .env("BDD_XCODE_SELECT_PATH", &xcode_dir);
    } else {
        cmd.env("DEVELOPER_DIR", &xcode_dir)
            .env("BDD_XCODE_SELECT_PATH", &xcode_dir);
    }

    if w.set_bazel_c_env {
        cmd.env("CC", "/Library/Developer/CommandLineTools/usr/bin/clang")
            .env("CXX", "/Library/Developer/CommandLineTools/usr/bin/clang++")
            .env(
                "SDKROOT",
                "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
            );
    }

    let output = cmd.output().expect("execute fava-cli");
    w.xcode_dir = Some(xcode_dir);
    w.out_dir = Some(out_dir);
    w.log_path = Some(log_path);
    w.modulemap_capture = Some(modulemap_capture);
    w.output = Some(output);
}

enum InputKind {
    Directory,
    Manifest,
    Missing(String),
}

fn parse_log_entries(w: &W) -> Vec<(String, BTreeMap<String, String>)> {
    let text = fs::read_to_string(w.log_path.as_ref().expect("log path")).unwrap_or_default();
    text.lines()
        .map(|line| {
            let mut parts = line.split('\t');
            let tool = parts.next().unwrap_or_default().to_owned();
            let fields = parts
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            (tool, fields)
        })
        .collect()
}

fn find_crate_mut<'a>(w: &'a mut W, name: &str) -> &'a mut CrateSpec {
    if let Some(pos) = w.crates.iter().position(|c| c.name == name) {
        return &mut w.crates[pos];
    }
    w.crates.push(CrateSpec {
        name: name.to_owned(),
        ..Default::default()
    });
    w.crates.last_mut().expect("just pushed")
}

#[given(
    expr = "a consumer native crate {string} with staticlib {string} linking projected crate {string}"
)]
fn consumer_crate_with_projected(w: &mut W, native: String, staticlib: String, dep: String) {
    w.native_name = native;
    w.staticlib_name = Some(staticlib);
    w.virtual_workspace = false;
    let spec = find_crate_mut(w, &dep);
    spec.linked_function = Some("ping".to_owned());
}

#[given(expr = "a consumer native crate {string} with staticlib {string}")]
fn consumer_crate_with_staticlib(w: &mut W, native: String, staticlib: String) {
    w.native_name = native;
    w.staticlib_name = Some(staticlib);
    w.virtual_workspace = false;
}

#[given(
    expr = "a consumer native crate {string} with staticlib {string} linking no projected UniFFI crates"
)]
fn consumer_crate_without_projected(w: &mut W, native: String, staticlib: String) {
    w.native_name = native;
    w.staticlib_name = Some(staticlib);
    w.virtual_workspace = false;
}

#[given(expr = "an existing Swift package at {string}")]
fn existing_package(w: &mut W, relative: String) {
    let output = ensure_root(w).join(relative);
    fs::create_dir_all(&output).expect("create existing package");
    fs::write(output.join("Package.swift"), "previous package\n").expect("seed previous manifest");
}

#[given(expr = "a virtual workspace manifest {string}")]
fn virtual_workspace_manifest(w: &mut W, name: String) {
    w.native_name = name;
    w.virtual_workspace = true;
}

#[given(expr = "a consumer native crate {string} with no staticlib target")]
fn consumer_crate_without_staticlib(w: &mut W, native: String) {
    w.native_name = native;
    w.staticlib_name = None;
    w.virtual_workspace = false;
}

#[given(
    expr = "workspace crate {string} has Swift file {string} and is linked with UniFFI function {string}"
)]
fn workspace_crate_linked_swift(w: &mut W, name: String, swift_file: String, function: String) {
    let spec = find_crate_mut(w, &name);
    spec.swift_file = Some(swift_file);
    spec.linked_function = Some(function);
}

#[given(
    expr = "workspace crate {string} has uniffi.toml hiding {string} as a package function and omitting argument labels"
)]
fn workspace_crate_uniffi_toml(w: &mut W, name: String, function: String) {
    let spec = find_crate_mut(w, &name);
    spec.uniffi_toml = Some(format!(
        "[bindings.swift]\nomit_argument_labels = true\npackage_functions = [\"{function}\"]\n"
    ));
}

#[given(
    expr = "workspace crate {string} has Swift file {string} with its uniffi feature enabled in workspace metadata but is not linked"
)]
fn workspace_crate_unlinked_swift(w: &mut W, name: String, swift_file: String) {
    let spec = find_crate_mut(w, &name);
    spec.swift_file = Some(swift_file);
    spec.uniffi_feature_in_metadata = true;
    spec.linked_function = None;
}

#[given(
    "DEVELOPER_DIR points to Command Line Tools without xcodebuild while xcode-select points to Xcode"
)]
fn developer_dir_is_clt(w: &mut W) {
    w.clt_developer_dir = true;
}

#[given("CC, CXX, and SDKROOT are set in the environment")]
fn set_bazel_c_env(w: &mut W) {
    w.set_bazel_c_env = true;
}

#[given("neither DEVELOPER_DIR nor xcode-select contains xcodebuild")]
fn no_xcode(w: &mut W) {
    w.missing_xcode = true;
}

#[when(expr = "fava-cli swift packages the crate directory to {string} with default targets")]
fn run_dir_default_targets(w: &mut W, out_rel: String) {
    prepare_and_run(w, InputKind::Directory, &out_rel, &[]);
}

#[when(expr = "fava-cli swift packages the crate directory to {string} for target {string}")]
fn run_dir_one_target(w: &mut W, out_rel: String, target: String) {
    prepare_and_run(w, InputKind::Directory, &out_rel, &[target]);
}

#[when(expr = "fava-cli swift packages the crate manifest to {string} for target {string}")]
fn run_manifest_one_target(w: &mut W, out_rel: String, target: String) {
    prepare_and_run(w, InputKind::Manifest, &out_rel, &[target]);
}

#[when(expr = "fava-cli swift packages a missing path {string} to {string}")]
fn run_missing_path(w: &mut W, missing: String, out_rel: String) {
    prepare_and_run(w, InputKind::Missing(missing), &out_rel, &[]);
}

#[then("fava-cli succeeds")]
fn cli_succeeds(w: &mut W) {
    let output = w.output.as_ref().expect("run fava-cli first");
    assert!(
        output.status.success(),
        "expected fava-cli success, got {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[then(expr = "fava-cli fails with message containing {string}")]
fn cli_fails_containing(w: &mut W, needle: String) {
    let output = w.output.as_ref().expect("run fava-cli first");
    assert!(
        !output.status.success(),
        "expected fava-cli failure containing {needle:?}, but it succeeded",
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains(&needle),
        "expected error containing {needle:?}, got:\n{combined}",
    );
}

#[then(expr = "Cargo built the targets {string} and {string} in release mode with panic abort")]
fn cargo_built_two_targets(w: &mut W, first: String, second: String) {
    let entries = parse_log_entries(w);
    let cargo_calls: Vec<_> = entries.iter().filter(|(t, _)| t == "cargo").collect();
    assert_eq!(
        cargo_calls.len(),
        2,
        "expected 2 cargo build calls, got {cargo_calls:?}"
    );
    for (call, expected_target) in cargo_calls.iter().zip([first, second]) {
        let args = &call.1["ARGS"];
        assert!(args.contains("build --release"), "args: {args}");
        assert!(
            args.contains(&format!("--target {expected_target}")),
            "expected target {expected_target} in {args}"
        );
        assert_eq!(call.1["PANIC"], "abort");
        assert_eq!(call.1["IOS"], "17");
        assert_eq!(call.1["MACOS"], "14");
    }
}

#[then(expr = "Cargo built only the target {string} in release mode with panic abort")]
fn cargo_built_one_target(w: &mut W, expected_target: String) {
    let entries = parse_log_entries(w);
    let cargo_calls: Vec<_> = entries.iter().filter(|(t, _)| t == "cargo").collect();
    assert_eq!(
        cargo_calls.len(),
        1,
        "expected 1 cargo build call, got {cargo_calls:?}"
    );
    let args = &cargo_calls[0].1["ARGS"];
    assert!(args.contains("build --release"), "args: {args}");
    assert!(
        args.contains(&format!("--target {expected_target}")),
        "expected target {expected_target} in {args}"
    );
    assert_eq!(cargo_calls[0].1["PANIC"], "abort");
}

#[then(
    expr = "xcodebuild received both target static libraries and a module map declaring {string}"
)]
fn xcodebuild_received_two_libs_and_modulemap(w: &mut W, module_name: String) {
    let entries = parse_log_entries(w);
    let xb_calls: Vec<_> = entries.iter().filter(|(t, _)| t == "xcodebuild").collect();
    assert_eq!(xb_calls.len(), 1, "expected 1 xcodebuild call");
    let args = &xb_calls[0].1["ARGS"];
    assert!(args.contains("-create-xcframework"), "args: {args}");
    assert!(
        args.contains("aarch64-apple-ios/release/libapp_native.a"),
        "args: {args}"
    );
    assert!(
        args.contains("aarch64-apple-ios-sim/release/libapp_native.a"),
        "args: {args}"
    );
    let modulemap = fs::read_to_string(
        w.modulemap_capture
            .as_ref()
            .expect("captured modulemap path"),
    )
    .expect("read captured module.modulemap");
    assert!(
        modulemap.contains(&format!(
            "module {module_name} {{\n    header \"{module_name}.h\"\n    export *\n}}"
        )),
        "module.modulemap:\n{modulemap}"
    );
}

#[then("Cargo and xcodebuild ran with DEVELOPER_DIR set to Xcode and without CC, CXX, or SDKROOT")]
fn tools_ran_with_clean_xcode_env(w: &mut W) {
    let entries = parse_log_entries(w);
    let xcode = w.xcode_dir.as_ref().expect("xcode dir").to_string_lossy();
    let mut saw_cargo = false;
    let mut saw_xcodebuild = false;
    for (tool, fields) in &entries {
        if tool == "cargo" {
            saw_cargo = true;
        } else if tool == "xcodebuild" {
            saw_xcodebuild = true;
        }
        assert_eq!(
            fields["DEVELOPER_DIR"], xcode,
            "{tool} DEVELOPER_DIR mismatch"
        );
        assert_eq!(fields["CC"], "__UNSET__", "{tool} leaked CC");
        assert_eq!(fields["CXX"], "__UNSET__", "{tool} leaked CXX");
        assert_eq!(fields["SDKROOT"], "__UNSET__", "{tool} leaked SDKROOT");
    }
    assert!(saw_cargo, "expected cargo invocation");
    assert!(saw_xcodebuild, "expected xcodebuild invocation");
}

#[then(
    expr = "output {string} defines package {string} with Swift 5 {string}, Swift 6 {string}, and binary target {string}"
)]
fn package_swift_contents(
    w: &mut W,
    rel: String,
    package_name: String,
    generated_target: String,
    swift6_target: String,
    xcframework: String,
) {
    let text = fs::read_to_string(w.out_dir.as_ref().expect("out dir").join(rel))
        .expect("read Package.swift");
    assert!(
        text.contains(&format!("name: \"{package_name}\"")),
        "{text}"
    );
    assert!(text.contains(&format!("path: \"{xcframework}\"")), "{text}");
    let generated = text
        .split(".target(")
        .skip(1)
        .find(|block| block.contains(&format!("name: \"{generated_target}\"")))
        .expect("generated target block");
    assert!(generated.contains(".swiftLanguageMode(.v5)"), "{text}");
    let hand_written = text
        .split(".target(")
        .skip(1)
        .find(|block| block.contains(&format!("name: \"{swift6_target}\",")))
        .expect("swift 6 target block");
    assert!(hand_written.contains(".swiftLanguageMode(.v6)"), "{text}");
    assert!(
        hand_written.contains(&format!("dependencies: [\"{generated_target}\"]")),
        "{text}"
    );
}

#[then(expr = "output {string} re-exports {string}")]
fn exports_swift_contents(w: &mut W, rel: String, generated_target: String) {
    let text = fs::read_to_string(w.out_dir.as_ref().expect("out dir").join(rel))
        .expect("read Exports.swift");
    assert!(
        text.contains(&format!("@_exported import {generated_target}")),
        "{text}"
    );
}

#[then(expr = "output {string} contains {string} and excludes {string}")]
fn output_dir_contains_and_excludes(w: &mut W, rel: String, included: String, excluded: String) {
    let dir = w.out_dir.as_ref().expect("out dir").join(rel);
    assert!(
        dir.join(&included).is_file(),
        "expected {included} in {}",
        dir.display()
    );
    assert!(
        !dir.join(&excluded).exists(),
        "did not expect {excluded} in {}",
        dir.display()
    );
}

#[then(expr = "generated {string} declares {string} and not {string}")]
fn generated_swift_declares(w: &mut W, rel: String, expected: String, forbidden: String) {
    let text = fs::read_to_string(w.out_dir.as_ref().expect("out dir").join(rel))
        .expect("read generated Swift");
    assert!(
        text.contains(&expected),
        "expected {expected:?} in:\n{text}"
    );
    assert!(
        !text.contains(&forbidden),
        "did not expect {forbidden:?} in:\n{text}"
    );
}

#[then(expr = "output temporary {string} directory was cleaned up")]
fn temp_dir_cleaned_up(w: &mut W, rel: String) {
    let path = w.out_dir.as_ref().expect("out dir").join(rel);
    assert!(
        !path.exists(),
        "expected temporary directory {} to be removed",
        path.display()
    );
}

#[then("the previous Swift package is still present")]
fn previous_package_present(w: &mut W) {
    let manifest = w.out_dir.as_ref().expect("out dir").join("Package.swift");
    assert_eq!(
        fs::read_to_string(manifest).expect("read previous package"),
        "previous package\n"
    );
}

#[tokio::main]
async fn main() {
    let dir = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
