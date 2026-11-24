# The packager can lose a declaring crate's Swift configuration

**Confirmed from source.** `fava-cli` writes a lookup from Cargo package names to directories,
replacing hyphens with underscores. The actual compiled crate can have a different library
target name. It also excludes every Git or registry package from the lookup, even though the
design lets third-party crates declare their own projection. The generator looks for
`uniffi.toml` by the compiled crate name. A missing lookup quietly omits the crate's options.
The companion Swift-file collection repeats the name guess when associating generated C modules
with authored Swift files. Both rules can disagree with the library actually built.
[Lookup](../../../../crates/fava-cli/src/swift.rs#L176-L200) ·
[Companion Swift selection](../../../../crates/fava-cli/src/swift.rs#L314-L347) ·
[Bindgen lookup](../../../../third_party/uniffi_bindgen/src/global_config.rs#L97-L118) ·
[Third-party projection decision](../../../../docs/specs/swift-bindings.md#L318-L337)

**Keep or cut.** Resolve linked projection identities to their declaring Cargo library targets
once. Use that mapping both to read the owner's settings and to collect its companion Swift.
Continue using compiled metadata to determine which projections actually linked. Current local
examples use matching names, so this is a packaging gap for the documented extension contract,
not a reproduced failure of those examples.
