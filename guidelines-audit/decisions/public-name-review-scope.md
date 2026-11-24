# The public-name tools omit parts of the library

Pablo asked for a public-name list he can sign without blocking merges. The verification spec
says the configuration is kept in sync with current workspace roots. Its list omits app-facing
crates such as `fava-primitives`, `fava-event-builder` and `fava-simple-groups`, all listed in the
current workspace. The older capability note additionally says the tool's request was withdrawn.
That refers to a predecessor checker. The ledger records the later and separate request to keep
a signable list in fava2. The audit checked the lists and did not run symbol extraction.
[Current roots](../../.symbol-gate/policy.toml) · [Workspace](../../Cargo.toml) ·
[Verification assumption A14](../../docs/specs/verification.md#assumptions) ·
[Capability summary](../../docs/notes/wanted-capabilities.md#summary) ·
[User decisions](../../docs/EXPLICIT_REQUIREMENTS.md#verification)

**Advice.** Decide one practical definition of app-facing names to include and compare the
actual list against it. Run the existing tool once before claiming coverage. Keep review of
public wording available to Pablo and preserve the decision that unsigned names can land.
