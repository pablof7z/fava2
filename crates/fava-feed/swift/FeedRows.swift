import FavaGenerated
import Observation

extension LiveFeedEvents: LiveSource {}

/// The feed's list as an ordered array of rows the main actor reads.
///
/// It is a copy of `fava-feed`'s order, kept by applying the feed's own steps (`FeedChange`) at
/// the positions Rust computed: `remove(at:)`, `insert(_:at:)` and assignment. It never sorts,
/// deduplicates, filters or searches, so a batch of k changed rows costs k array operations and
/// k row crossings, never the number of rows loaded. A row is equal to another only with the same
/// id and the same `Event` handle, so an upgraded event redraws its row and no other does.
@MainActor @Observable
public final class FeedRows {
    public struct Row: Identifiable, Equatable {
        public let id: EventId
        public let event: Event

        public static func == (a: Row, b: Row) -> Bool { a.id == b.id && a.event === b.event }
    }

    public private(set) var rows: [Row] = []
    @ObservationIgnored private var listening: Listening?

    public init(_ feed: Feed) {
        let wake = FeedWake()
        // The feed's queue exists when `listen` returns, and its first batch is the whole list.
        listening = feed.listen(listener: wake)
        wake.rows = self
    }

    fileprivate func apply(_ steps: [FeedChange]) {
        for step in steps {
            for position in step.removed { rows.remove(at: Int(position)) }
            for placed in step.inserted {
                rows.insert(Row(id: placed.id, event: placed.event), at: Int(placed.index))
            }
            for placed in step.updated { rows[Int(placed.index)] = Row(id: placed.id, event: placed.event) }
        }
    }
}

extension FeedRows: @MainActor RandomAccessCollection {
    public var startIndex: Int { 0 }
    public var endIndex: Int { rows.count }
    public subscript(position: Int) -> Row { rows[position] }
}

/// The listener Rust calls from its own task. It is main-actor isolated, which also makes it
/// `Sendable`; the rows are held weakly so that a dropped `FeedRows` releases the listener.
@MainActor
private final class FeedWake: FeedListener {
    weak var rows: FeedRows?

    func changed(steps: [FeedChange]) async {
        rows?.apply(steps)
    }
}
