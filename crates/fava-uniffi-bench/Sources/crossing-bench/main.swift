import Fava
import Foundation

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

print("sink \(sink)")
