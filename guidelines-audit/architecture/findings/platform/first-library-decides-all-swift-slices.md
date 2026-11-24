# The first native library decides the Swift interface for all targets

**Confirmed unchecked assumption.** `fava-cli swift` accepts multiple target triples. It builds a
static library for each target, generates Swift and C declarations from the first library, and
attaches that one set of C headers to each library in the framework. A target-dependent projected
function or native dependency could therefore be present in one slice and missing from another.
Changing target order would change the generated interface. A successful packaging command does
not establish that the resulting Swift package links everywhere it claims to. No such difference
was established in either current example manifest.
[Public target option](../../../../crates/fava-cli/src/main.rs#L24-L35) ·
[First-library selection](../../../../crates/fava-cli/src/swift.rs#L25-L65) ·
[Framework assembly](../../../../crates/fava-cli/src/swift.rs#L255-L277) ·
[Package contract](../../../../crates/fava-cli/README.md#L25-L43)

**Keep or cut.** One package should still have one Swift interface. Put responsibility for
confirming it with the packager before it publishes the output. If the project only intends to
package target sets with an identical projection, state that constraint and check the
corresponding facts. Keep platform selection and product behavior out of the projection itself.
