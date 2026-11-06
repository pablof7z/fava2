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

print("sink \(sink)")
