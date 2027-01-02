import FavaGenerated
import Observation

extension LiveFeedRelays: LiveSource {
    public func listen(_ listener: any LiveListener) -> Listening {
        listen(listener: listener)
    }
}

/// The feed's list as an ordered array of rows the main actor reads, and the feed itself.
///
/// It is a copy of `fava-feed`'s order, kept by applying the feed's own steps (`FeedChange`) at
/// the positions Rust computed: `remove(at:)`, `insert(_:at:)` and assignment. It never sorts,
/// deduplicates, filters or searches, so a batch of k changed rows costs k array operations and
/// k row crossings, never the number of rows loaded. A row is equal to another only with the same
/// id and the same `Event` handle, so an upgraded event redraws its row and no other does.
///
/// A screen holds one value, `@Held var rows: FeedRows`: the rows to draw are `rows.items`, and
/// `rows.feed` is the feed. A row's `onAppear` calls `rows.appeared(row, pageSize:)`, which is all
/// the view does to page. Holding it holds the feed's
/// subscriptions open.
///
/// It is not a `Collection` on purpose. SwiftUI reads the elements of a collection it is given
/// after `body` returns, where Observation does not see the read, so a `List(rows)` over an
/// `@Observable` collection draws the rows it had at first and never redraws. `List(rows.items)`
/// reads the array inside `body`, and the view redraws when a batch of steps changes it.
@MainActor @Observable
public final class FeedRows {
    public struct Row: Identifiable, Equatable {
        public let id: EventId
        public let event: Event
        /// The event's `created_at`, read once by Rust.
        let createdAt: Timestamp

        public static func == (a: Row, b: Row) -> Bool { a.id == b.id && a.event === b.event }
    }

    /// The feed these rows follow.
    @ObservationIgnored public let feed: Feed
    public private(set) var items: [Row] = []
    @ObservationIgnored private var listening: Listening?

    public init(_ feed: Feed) {
        self.feed = feed
        let wake = FeedWake()
        // The feed's queue exists when `listen` returns, and its first batch is the whole list.
        listening = feed.listen(listener: wake)
        wake.rows = self
    }

    /// Tells the feed `row` appeared on screen; the feed decides whether to page, and asks for
    /// `pageSize` events when it does. This is the one call a view makes for paging, from the
    /// row's `onAppear`: the comparison with the boundary, and a row that appeared before any relay
    /// could page, are `fava-feed`'s.
    public func appeared(_ row: Row, pageSize: UInt64) {
        feed.rowAppeared(createdAt: row.createdAt, pageSize: pageSize)
    }

    fileprivate func apply(_ steps: [FeedChange]) {
        // k is the rows the batch changed: it calls nothing in Rust, so its cost is k, not `items.count`.
        let changed = steps.reduce(0) { $0 + $1.removed.count + $1.inserted.count + $1.updated.count }
        let interval = signposter.beginInterval("FeedRows.apply", "k=\(changed)")
        defer { signposter.endInterval("FeedRows.apply", interval) }
        for step in steps {
            for position in step.removed { items.remove(at: Int(position)) }
            for placed in step.inserted {
                items.insert(Row(id: placed.id, event: placed.event, createdAt: placed.createdAt), at: Int(placed.index))
            }
            for placed in step.updated { items[Int(placed.index)] = Row(id: placed.id, event: placed.event, createdAt: placed.createdAt) }
        }
    }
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
