import FavaGenerated
import SwiftUI

private struct FavaKey: EnvironmentKey {
    static let defaultValue: Fava? = nil
}

extension EnvironmentValues {
    /// The app's `Fava`, set once at the root: `.environment(\.fava, fava)`.
    public var fava: Fava? {
        get { self[FavaKey.self] }
        set { self[FavaKey.self] = newValue }
    }
}

/// What a wrapper keeps for one view identity: the value its closure made, and the inputs it
/// was made for. A reference, so that SwiftUI's `@State` keeps the same slot while the view
/// struct is rebuilt by every parent evaluation.
@MainActor
final class Slot<Value> {
    var value: Value?
    var inputs: AnyHashable?
}

/// One projected object, such as a `Feed`, kept per view identity.
///
/// ```swift
/// @Held({ fava in Feed([fava.subscribe(filters: [filter])]) }) var feed
/// @Held(ObjectIdentifier(feed)) { _ in FeedRows(feed) } var rows
/// ```
///
/// The closure runs only when the view holds nothing yet or `inputs` differ from the ones the held
/// object was made for: never on a parent's body evaluation, so a re-rendered parent does not
/// resubscribe, and a reused view (a list row that now shows another key) is made again for its
/// new inputs. The previous object is released when the new one replaces it. Keeps no state but
/// the current object.
@MainActor
@propertyWrapper
public struct Held<Value: AnyObject>: @MainActor DynamicProperty {
    @Environment(\.fava) private var fava
    @State private var slot = Slot<Value>()
    private let inputs: AnyHashable
    private let make: (Fava) -> Value

    public init<Inputs: Hashable>(_ inputs: Inputs, _ make: @escaping (Fava) -> Value) {
        self.inputs = AnyHashable(inputs)
        self.make = make
    }

    public init(_ make: @escaping (Fava) -> Value) {
        self.init(0, make)
    }

    public var wrappedValue: Value {
        guard let value = slot.value else {
            preconditionFailure("@Held is read before SwiftUI updated it: read it in body, not in init")
        }
        return value
    }

    public func update() {
        guard slot.value == nil || slot.inputs != inputs else { return }
        guard let fava else {
            preconditionFailure("@Held needs the app's Fava: set .environment(\\.fava, fava) at the root")
        }
        slot.value = make(fava)
        slot.inputs = inputs
    }
}
