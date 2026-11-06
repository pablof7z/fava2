import FavaGenerated
import SwiftUI

private struct FavaKey: EnvironmentKey {
    // SwiftUI reads the default while installing a value, so it cannot trap: there is no `Fava`
    // to make, and the readers below fail with the fix when it is still `nil`.
    static let defaultValue: Fava? = nil
}

extension EnvironmentValues {
    /// The app's `Fava`, set once at the root with `.environment(\.fava, fava)`.
    ///
    /// This is the one way a view gets it. `@Held` and `@Live` read it for their closures, and an
    /// action reads the same value in its handler: `@Environment(\.fava) private var fava`, then
    /// `fava?.publish(...)`. An app keeps no other reference to it for its views, such as a global
    /// or a `let` passed down.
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

/// One projected object, such as a `FeedRows`, kept per view identity.
///
/// The inputs are what the object depends on: the keys of a feed, the key a row shows. Pass every
/// one, so that a view reused with other inputs makes its object again.
///
/// ```swift
/// struct FeedScreen: View {
///     @Held var rows: FeedRows
///
///     init(authors: [PublicKey]) {
///         _rows = Held(authors) { fava in
///             FeedRows(Feed(subscriptions: [
///                 fava.subscribe([Filter().kinds([1]).authors(.keys(authors))])
///             ]))
///         }
///     }
///
///     var body: some View { List(rows) { row in Text(row.event.content()) } }
/// }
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
