import Fava
import Foundation
import Observation

// What one Swift to Rust crossing costs, per kind of value. Run it in release.

func nanoseconds(_ body: () -> Void) -> UInt64 {
    let start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
    body()
    return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - start
}

/// The median of `rounds` runs of `body`, each doing `perRound` operations, in ns per operation.
func perOperation(rounds: Int = 9, perRound: Int, _ body: () -> Void) -> Double {
    body()  // warm up
    let times = (0..<rounds).map { _ in nanoseconds(body) }.sorted()
    return Double(times[rounds / 2]) / Double(perRound)
}

func report(_ name: String, _ nsPerOperation: Double, per unit: String) {
    let padded = name.padding(toLength: 44, withPad: " ", startingAt: 0)
    print("\(padded) \(String(format: "%12.1f", nsPerOperation)) ns / \(unit)")
}

// Optimized-away results would measure nothing.
nonisolated(unsafe) var sink = 0

let calls = 200_000
let event = eventHandle()

report("object handle", perOperation(perRound: calls) {
    for _ in 0..<calls { _ = eventHandle(); sink &+= 1 }
}, per: "call")

report("u64 field", perOperation(perRound: calls) {
    for _ in 0..<calls { sink &+= Int(event.createdAt() & 1) }
}, per: "read")

report("280-byte content string", perOperation(perRound: calls) {
    for _ in 0..<calls { sink &+= event.content().utf8.count }
}, per: "read")

report("public key object", perOperation(perRound: calls) {
    for _ in 0..<calls { _ = event.pubkey(); sink &+= 1 }
}, per: "read")

let hex = String(repeating: "ab", count: 32)
report("public key from hex (parse)", perOperation(perRound: calls) {
    for _ in 0..<calls { _ = try! PublicKey.fromHex(text: hex); sink &+= 1 }
}, per: "call")

report("whole event as a record", perOperation(perRound: calls / 10) {
    for _ in 0..<calls / 10 { sink &+= eventRecord().content.utf8.count }
}, per: "event")

let listLength: UInt32 = 5_000

report("5,000 events as records", perOperation(rounds: 5, perRound: 1) {
    sink &+= eventRecords(count: listLength).count
}, per: "list")

report("5,000 event handles, nothing read", perOperation(rounds: 5, perRound: 1) {
    sink &+= eventHandles(count: listLength).count
}, per: "list")

report("5,000 event handles, one field each", perOperation(rounds: 5, perRound: 1) {
    sink &+= eventHandles(count: listLength).reduce(0) { $0 &+ Int($1.createdAt() & 1) }
}, per: "list")

report("Vec<u64> of 5,000", perOperation(rounds: 5, perRound: 1) {
    sink &+= numbers(count: listLength).count
}, per: "list")

// A Rust change reaching Swift observers: the time from `Ticker.tick()` until every `Observed`
// has read its new snapshot on the main actor, which is Rust's `set`, the wake task, the hop to
// the main actor and one snapshot crossing for each observer.

/// Counts the observers that have changed and resumes the round when all have.
@MainActor
final class Round {
    private var remaining = 0
    private var continuation: CheckedContinuation<Void, Never>?

    /// Starts a change that `observed` all see, and returns the nanoseconds until they have.
    func run(_ observed: [Observed<LiveTick>], _ ticker: Ticker) async -> UInt64 {
        remaining = observed.count
        var start: UInt64 = 0
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            self.continuation = continuation
            for one in observed {
                // Tracking is one-shot; it is registered before the clock starts.
                withObservationTracking { _ = one.value } onChange: {
                    MainActor.assumeIsolated { self.changed() }
                }
            }
            start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            ticker.tick()
        }
        return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - start
    }

    private func changed() {
        remaining -= 1
        if remaining == 0 { continuation?.resume(); continuation = nil }
    }
}

/// The sorted times, in ns, of `rounds` changes that reach `observers` observers.
@MainActor
func fanOut(observers: Int, rounds: Int) async -> [Double] {
    let ticker = Ticker()
    let observed = (0..<observers).map { _ in Observed(ticker.live()) }
    let round = Round()
    _ = await round.run(observed, ticker)  // warm up
    var times: [Double] = []
    for _ in 0..<rounds { times.append(Double(await round.run(observed, ticker))) }
    precondition(observed.allSatisfy { $0.value.number() == UInt64(rounds + 1) })
    return times.sorted()
}

func microseconds(_ nanoseconds: Double) -> String { String(format: "%10.1f", nanoseconds / 1000) }

let single = await fanOut(observers: 1, rounds: 500)
print("\("wake latency (1 observer)".padding(toLength: 44, withPad: " ", startingAt: 0)) "
    + "\(microseconds(single[single.count / 2])) us median, \(microseconds(single[single.count * 95 / 100])) us p95")

for (observers, rounds) in [(1, 500), (100, 200), (1_000, 50)] {
    let times = await fanOut(observers: observers, rounds: rounds)
    let median = times[times.count / 2]
    let name = "fan-out to \(observers) observer\(observers == 1 ? "" : "s")"
    print("\(name.padding(toLength: 44, withPad: " ", startingAt: 0)) "
        + "\(microseconds(median)) us median, \(microseconds(times[times.count * 95 / 100])) us p95, "
        + "\(microseconds(median / Double(observers))) us / observer")
}

// A feed reaching Swift. The rig keeps a `Feed` of 5,000 notes in an in-memory cache and makes more
// arrive at the head, as live arrivals do. `FeedRows` is the main actor's copy of the list.

/// Opens once, from the main actor, and resumes whoever waits.
@MainActor
final class Gate {
    private var opened = false
    private var waiting: CheckedContinuation<Void, Never>?

    func open() {
        opened = true
        waiting?.resume()
        waiting = nil
    }

    func wait() async {
        if opened { return }
        await withCheckedContinuation { waiting = $0 }
    }
}

/// Waits until `condition` holds, woken by the change of what it read.
@MainActor
func waitUntil(_ condition: @MainActor () -> Bool) async {
    while true {
        let gate = Gate()
        var satisfied = false
        withObservationTracking {
            satisfied = condition()
        } onChange: {
            MainActor.assumeIsolated { gate.open() }
        }
        if satisfied { return }
        await gate.wait()
    }
}

func now() -> UInt64 { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }

func summary(_ times: [Double], rows: Int) -> String {
    let sorted = times.sorted()
    let median = sorted[sorted.count / 2]
    return "\(microseconds(median)) us median, \(microseconds(sorted[sorted.count * 95 / 100])) us p95, "
        + "\(microseconds(median / Double(rows))) us / row"
}

func printRow(_ name: String, _ text: String) {
    print("\(name.padding(toLength: 44, withPad: " ", startingAt: 0)) \(text)")
}

/// Counts the rows a feed delivers and lets the benchmark wait for a total. It applies nothing,
/// so what it times is Rust's delivery: the queue, the lowering of the steps and the foreign call.
final class Tally: FeedListener, @unchecked Sendable {
    private let lock = NSLock()
    private var inserted = 0
    private var target = Int.max
    private var continuation: CheckedContinuation<Void, Never>?

    func changed(steps: [FeedChange]) async {
        let resume: CheckedContinuation<Void, Never>? = lock.withLock {
            inserted += steps.reduce(0) { $0 + $1.inserted.count }
            guard inserted >= target, let continuation else { return nil }
            self.continuation = nil
            return continuation
        }
        resume?.resume()
    }

    var total: Int { lock.withLock { inserted } }

    func wait(for count: Int) async {
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            let ready = lock.withLock { () -> Bool in
                if inserted >= count { return true }
                target = count
                self.continuation = continuation
                return false
            }
            if ready { continuation.resume() }
        }
    }
}

let loaded = 5_000

/// The first batch: from making the rows to holding all `loaded` of them.
@MainActor
func firstBatch(loaded: Int, rounds: Int) async -> [Double] {
    let rig = FeedRig()
    await rig.load(count: UInt32(loaded))
    var times: [Double] = []
    for _ in 0..<rounds + 1 {
        let feed = rig.feed(limit: UInt32(loaded))
        let start = now()
        let rows = FeedRows(feed)
        await waitUntil { rows.items.count == loaded }
        times.append(Double(now() - start))
        withExtendedLifetime(rows) {}
    }
    return Array(times.dropFirst())
}

/// `changed` notes arrive at the head of a feed holding about `loaded`: the time from the Rust
/// call until the main actor's rows hold them.
@MainActor
func rowsUpdate(loaded: Int, changed: Int, rounds: Int) async -> [Double] {
    let rig = FeedRig()
    await rig.load(count: UInt32(loaded))
    let rows = FeedRows(rig.feed(limit: UInt32(loaded)))
    await waitUntil { rows.items.count == loaded }
    var times: [Double] = []
    for _ in 0..<rounds + 1 {
        await rig.prepare(count: UInt32(changed))
        let target = rows.items.count + changed
        let start = now()
        rig.arrive()
        await waitUntil { rows.items.count == target }
        times.append(Double(now() - start))
    }
    return Array(times.dropFirst())
}

/// What a SwiftUI list does with the rows' ids when a note arrives at the head of `loaded` rows:
/// it hashes every old id into a table and looks every new id up in it (`lookups`), or diffs the
/// two id lists (`difference`). The ids are `EventId` objects, whose `Hashable` and `Equatable`
/// are Rust calls, so each hash and each comparison crosses.
@MainActor
func idDiff(loaded: Int, rounds: Int) async -> (lookups: [Double], difference: [Double]) {
    let rig = FeedRig()
    await rig.load(count: UInt32(loaded))
    let rows = FeedRows(rig.feed(limit: UInt32(loaded)))
    await waitUntil { rows.items.count == loaded }
    var lookups: [Double] = []
    var difference: [Double] = []
    for _ in 0..<rounds + 1 {
        await rig.prepare(count: 1)
        let before = rows.items.map(\.id)
        let target = before.count + 1
        rig.arrive()
        await waitUntil { rows.items.count == target }
        let after = rows.items.map(\.id)

        var start = now()
        var known: [EventId: Int] = [:]
        known.reserveCapacity(before.count)
        for (index, id) in before.enumerated() { known[id] = index }
        var added = 0
        for id in after where known[id] == nil { added += 1 }
        lookups.append(Double(now() - start))
        sink &+= added

        start = now()
        sink &+= after.difference(from: before).count
        difference.append(Double(now() - start))
    }
    return (Array(lookups.dropFirst()), Array(difference.dropFirst()))
}

/// The same arrival, until a listener that applies nothing has been handed the steps, and how long
/// the `arrive` call itself takes, which is Rust storing and merging the notes.
func delivery(loaded: Int, changed: Int, rounds: Int) async -> (delivered: [Double], arriving: [Double]) {
    let rig = FeedRig()
    await rig.load(count: UInt32(loaded))
    let tally = Tally()
    let listening = rig.feed(limit: UInt32(loaded)).listen(listener: tally)
    await tally.wait(for: loaded)
    var delivered: [Double] = []
    var arriving: [Double] = []
    for _ in 0..<rounds + 1 {
        await rig.prepare(count: UInt32(changed))
        let target = tally.total + changed
        let start = now()
        rig.arrive()
        arriving.append(Double(now() - start))
        await tally.wait(for: target)
        delivered.append(Double(now() - start))
    }
    withExtendedLifetime(listening) {}
    return (Array(delivered.dropFirst()), Array(arriving.dropFirst()))
}

printRow("FeedRows first batch (\(loaded) rows)", summary(await firstBatch(loaded: loaded, rounds: 5), rows: loaded))
for (count, changed, rounds) in [(loaded, 1, 100), (loaded, 10, 30), (loaded, 100, 8), (500, 10, 30), (50_000, 10, 30)] {
    printRow("FeedRows update, \(changed) of ~\(count)", summary(await rowsUpdate(loaded: count, changed: changed, rounds: rounds), rows: changed))
    let handed = await delivery(loaded: count, changed: changed, rounds: rounds)
    printRow("feed delivery, \(changed) of ~\(count)", summary(handed.delivered, rows: changed))
    printRow("  of it, the Rust arrive call", summary(handed.arriving, rows: changed))
}

let diffs = await idDiff(loaded: loaded, rounds: 30)
printRow("id diff, 1 new of \(loaded): hash + lookup", summary(diffs.lookups, rows: loaded))
printRow("id diff, 1 new of \(loaded): difference", summary(diffs.difference, rows: loaded))

print("sink \(sink)")
