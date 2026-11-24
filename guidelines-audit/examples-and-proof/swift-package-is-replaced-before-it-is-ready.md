# A Swift package rebuild can discard the last usable package

The packaging command builds the native libraries first. It then deletes the current output
directory before generating Swift source, building the Apple library bundle and writing the
package description. An error in any of those later steps can leave a previously working example
with an incomplete package. The build command already owns the whole output, so the app cannot
tell the difference between a partial rebuild and a valid replacement from the directory's
presence alone.
[Output and generation order](../../crates/fava-cli/src/swift.rs#L25)
[Output contract](../../crates/fava-cli/README.md#L26)

**Advice.** Prepare the new output in a separate directory and replace the old one only after
generation and packaging succeed. Verify that a later packaging failure leaves the previous
package usable. This is a small failure-handling change in `fava-cli`, consistent with principle IV.
