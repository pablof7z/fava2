"""Select and expose the fixture relay's isolated Rust 1.91 configuration."""


def _rust_toolchain_flag_impl(ctx):
    return [config_common.FeatureFlagInfo(value = ctx.build_setting_value)]


rust_toolchain_flag = rule(
    implementation = _rust_toolchain_flag_impl,
    build_setting = config.string(flag = True),
)


def _relay_191_transition_impl(_settings, _attr):
    return {
        "//:fava_rust_toolchain": "1.91",
    }


_relay_191_transition = transition(
    implementation = _relay_191_transition_impl,
    inputs = [],
    outputs = ["//:fava_rust_toolchain"],
)


def _relay_wrapper_impl(ctx):
    relay = ctx.attr.relay[0][DefaultInfo]
    return [
        DefaultInfo(
            files = depset([relay.files_to_run.executable]),
            runfiles = relay.default_runfiles,
        ),
    ]


verse_groups_relay_binary = rule(
    implementation = _relay_wrapper_impl,
    attrs = {
        "relay": attr.label(
            cfg = _relay_191_transition,
            executable = True,
            allow_files = True,
        ),
    },
)
