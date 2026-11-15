public struct Filter: Equatable, Sendable {
    public var kinds: Set<Int>
    public var authors: Set<String>
    public var limit: Int?

    public init(kinds: Set<Int>, authors: Set<String>, limit: Int? = nil) {
        self.kinds = kinds
        self.authors = authors
        self.limit = limit
    }

    func covers(_ other: Filter) -> Bool {
        if limit != nil || other.limit != nil { return self == other }
        return kinds.isSuperset(of: other.kinds) && authors.isSuperset(of: other.authors)
    }

    func merged(with other: Filter) -> Filter? {
        if limit != nil || other.limit != nil { return self == other ? self : nil }
        if kinds == other.kinds {
            return Filter(kinds: kinds, authors: authors.union(other.authors))
        }
        if authors == other.authors {
            return Filter(kinds: kinds.union(other.kinds), authors: authors)
        }
        return nil
    }
}

public enum ClientMessage: Equatable, Sendable {
    case request(id: String, filter: Filter)
    case close(id: String)
}

public protocol RelayTransport: Sendable {
    func send(_ message: ClientMessage) async
}

public protocol RelayClock: Sendable {
    var milliseconds: Int { get async }
    func sleep(until deadline: Int) async
}

/// A request's explicit cancellation releases its demand. Copies refer to the same demand.
public struct Request: Sendable {
    private let release: @Sendable () async -> Void

    init(release: @escaping @Sendable () async -> Void) {
        self.release = release
    }

    public func cancel() async { await release() }
}

/// Request sharing for one connected relay; connection management belongs outside this slice.
public actor RelayRequests {
    private struct Subscription {
        var filter: Filter
        var holders: Set<Int>
        let groupable: Bool
        var sent = false
    }

    private let clock: any RelayClock
    private let transport: any RelayTransport
    private let debounce: Int
    private var nextHolder = 0
    private var nextSubscription = 0
    private var subscriptions: [Int: Subscription] = [:]
    private var deadline: Int?
    private var timerDeadline: Int?
    private var timer: Task<Void, Never>?

    public init(clock: any RelayClock, transport: any RelayTransport, debounce: Int) {
        self.clock = clock
        self.transport = transport
        self.debounce = debounce
    }

    public func request(_ filter: Filter, groupable: Bool = true) async -> Request {
        let now = await clock.milliseconds
        nextHolder += 1
        let holder = nextHolder
        for id in subscriptions.keys.sorted() {
            guard groupable, var subscription = subscriptions[id], subscription.groupable,
                  !subscription.holders.isEmpty else { continue }
            if subscription.filter.covers(filter) {
                subscription.holders.insert(holder)
                subscriptions[id] = subscription
                return Request { await self.release(holder) }
            }
            if !subscription.sent, let merged = subscription.filter.merged(with: filter) {
                subscription.filter = merged
                subscription.holders.insert(holder)
                subscriptions[id] = subscription
                return Request { await self.release(holder) }
            }
        }
        nextSubscription += 1
        subscriptions[nextSubscription] = Subscription(filter: filter, holders: [holder], groupable: groupable)
        schedule(at: now)
        return Request { await self.release(holder) }
    }

    private func release(_ holder: Int) async {
        let now = await clock.milliseconds
        var needsWrite = false
        for id in subscriptions.keys.sorted() {
            guard var subscription = subscriptions[id], subscription.holders.remove(holder) != nil else { continue }
            subscriptions[id] = subscription
            needsWrite = needsWrite || subscription.holders.isEmpty
        }
        if needsWrite { schedule(at: now) }
    }

    private func schedule(at now: Int) {
        guard deadline == nil else { return }
        let due = now + debounce
        deadline = due
        timerDeadline = due
        timer = Task {
            await clock.sleep(until: due)
            await self.writePending()
        }
    }

    private func writePending() async {
        deadline = nil
        var requests: [ClientMessage] = []
        var closes: [ClientMessage] = []
        for id in subscriptions.keys.sorted() {
            guard var subscription = subscriptions[id] else { continue }
            let wireID = "swift-\(id)"
            if subscription.holders.isEmpty {
                subscriptions.removeValue(forKey: id)
                if subscription.sent { closes.append(.close(id: wireID)) }
            } else if !subscription.sent {
                subscription.sent = true
                subscriptions[id] = subscription
                requests.append(.request(id: wireID, filter: subscription.filter))
            }
        }
        for message in requests + closes { await transport.send(message) }
    }

    /// Completes the timer's write pass when its deadline has arrived.
    public func settle() async {
        let currentTimer = timer
        if let timerDeadline, await clock.milliseconds >= timerDeadline {
            await currentTimer?.value
        }
    }
}
