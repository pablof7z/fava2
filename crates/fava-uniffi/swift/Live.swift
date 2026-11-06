import FavaGenerated
import Observation

/// A projected live value: `snapshot()` is its current value and `listen(_:)` wakes the listener
/// after each change until the returned `Listening` is released.
///
/// The crates that declare live values leave their argument labels off (`uniffi.toml`), so their
/// generated objects conform with no code. A crate that keeps labels conforms with a forwarding
/// `listen(_:)`.
public protocol LiveSource: AnyObject, Sendable {
    associatedtype Value
    func snapshot() -> Value
    func listen(_ listener: LiveListener) -> Listening
}

/// A live value the main actor reads: `value` is the source's snapshot, read again after each
/// wake. It keeps no state other than the current handle.
@MainActor @Observable
public final class Observed<Source: LiveSource> {
    public private(set) var value: Source.Value
    @ObservationIgnored private let source: Source
    @ObservationIgnored private var listening: Listening?

    public init(_ source: Source) {
        let wake = Wake<Source>()
        // Listening first, so a change between here and the snapshot is a redundant wake and
        // never a lost one.
        let listening = source.listen(wake)
        self.source = source
        self.value = source.snapshot()
        self.listening = listening
        wake.observed = self
    }

    fileprivate func reread() {
        value = source.snapshot()
    }
}

/// The listener Rust calls from its own thread. It is main-actor isolated, which also makes it
/// `Sendable`, and `changed()` runs on the main actor, so the read happens where the view reads.
@MainActor
private final class Wake<Source: LiveSource>: LiveListener {
    weak var observed: Observed<Source>?

    func changed() async {
        observed?.reread()
    }
}
