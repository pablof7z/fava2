"""How a crate's `uniffi` Cargo feature follows the `--//:uniffi` flag.

A crate that projects itself for Swift (docs/specs/swift-bindings.md) lists these in its `:lib`
target, and in every target that compiles its sources again:

    rust_library(
        name = "lib",
        crate_features = uniffi_features(),
        deps = without_uniffi(all_crate_deps(normal = True)) + uniffi_deps(["//crates/fava-uniffi:lib"]),
        ...
    )
"""

_UNIFFI = "@crates//:uniffi"

def uniffi_features():
    """The crate's Cargo features: `uniffi` when the flag is on."""
    return select({
        "//:uniffi_enabled": ["uniffi"],
        "//conditions:default": [],
    })

def without_uniffi(deps):
    """`all_crate_deps(...)` without the `uniffi` crate, which crate_universe lists as an ordinary dependency though it is optional."""
    return [dep for dep in deps if dep != _UNIFFI]

def uniffi_deps(local = []):
    """The dependencies that exist only with the feature: the `uniffi` crate and the given local crates."""
    return select({
        "//:uniffi_enabled": [_UNIFFI] + local,
        "//conditions:default": [],
    })
