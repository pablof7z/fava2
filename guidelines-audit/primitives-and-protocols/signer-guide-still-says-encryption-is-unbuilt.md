# The signer guide still says encryption is missing

**Confirmed documentation conflict.** A “not met by master” section says the signers have neither
encryption capabilities nor the capability check, and reports that a search found only a private
key backup codec. The public signer has both content encryption capabilities, the installed local
signer supplies them, and `fava` delegates decrypting to it when an answer is absent from the
optional store. The guide can lead a contributor to propose building an operation that already
exists.
[Current-status claim](../../docs/specs/signer.md#L465) ·
[Signer capability methods](../../crates/fava-signer/src/lib.rs#L35) ·
[Local signer implementations](../../crates/fava-signer-local/src/lib.rs#L130) ·
[App-facing decrypt](../../crates/fava/src/lib.rs#L381)

**Advice.** Keep the dated request in its history and update the current status and examples.
Keep the distinction between encrypting event content and protecting exported private keys.
This concerns principles I and III.
