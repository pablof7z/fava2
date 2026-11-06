import FavaGenerated
import SwiftUI

/// What a `@Live` view holds: the observed live value, behind its reader.
@MainActor
final class LiveSlot<Value> {
    var read: (() -> Value)?
    var inputs: AnyHashable?
    /// The `Observed` that `read` reads. Dropping it drops the live value and its `Listening`.
    var observed: AnyObject?
}

/// One live value, read on the main actor and kept per view identity.
///
/// ```swift
/// @Live(key) { fava in profile(fava: fava, key: key) } var profile: Profile?
/// ```
///
/// `Observed` over the projected source the closure returns: the view redraws when Rust pushes a
/// change. The closure runs only when the view holds nothing yet or `inputs` differ from the ones
/// the value was made for (the key a row shows, for instance), never on a parent's body
/// evaluation, so a re-rendered parent does not resubscribe and a reused view does not keep a
/// stale key. The value of the previous inputs is released, which ends its subscription.
@MainActor
@propertyWrapper
public struct Live<Value>: @MainActor DynamicProperty {
    @Environment(\.fava) private var fava
    @State private var slot = LiveSlot<Value>()
    private let inputs: AnyHashable
    private let observe: (Fava, LiveSlot<Value>) -> Void

    public init<Inputs: Hashable, Source: LiveSource>(
        _ inputs: Inputs,
        _ make: @escaping (Fava) -> Source
    ) where Source.Value == Value {
        self.inputs = AnyHashable(inputs)
        self.observe = { fava, slot in
            let observed = Observed(make(fava))
            slot.observed = observed
            slot.read = { observed.value }
        }
    }

    public init<Source: LiveSource>(_ make: @escaping (Fava) -> Source) where Source.Value == Value {
        self.init(0, make)
    }

    public var wrappedValue: Value {
        guard let read = slot.read else {
            preconditionFailure("@Live is read before SwiftUI updated it: read it in body, not in init")
        }
        return read()
    }

    public func update() {
        guard slot.read == nil || slot.inputs != inputs else { return }
        guard let fava else {
            preconditionFailure("@Live needs the app's Fava: set .environment(\\.fava, fava) at the root")
        }
        observe(fava, slot)
        slot.inputs = inputs
    }
}
