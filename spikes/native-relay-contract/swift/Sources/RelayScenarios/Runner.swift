import Foundation
import NativeRelay

actor ManualClock: RelayClock {
    var milliseconds = 0
    private var sleepers: [(Int, CheckedContinuation<Void, Never>)] = []

    func sleep(until deadline: Int) async {
        if milliseconds >= deadline { return }
        await withCheckedContinuation { sleepers.append((deadline, $0)) }
    }

    func advance(to instant: Int) {
        precondition(instant >= milliseconds)
        milliseconds = instant
        let ready = sleepers.filter { $0.0 <= instant }
        sleepers.removeAll { $0.0 <= instant }
        for (_, continuation) in ready { continuation.resume() }
    }
}

actor RecordingTransport: RelayTransport {
    private(set) var messages: [ClientMessage] = []
    func send(_ message: ClientMessage) { messages.append(message) }
}

struct Step {
    let text: String
    var rows: [[String]] = []
}

struct Scenario {
    let name: String
    var steps: [Step]
}

enum Failure: Error, CustomStringConvertible {
    case message(String)
    var description: String {
        switch self { case .message(let message): return message }
    }
}

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw Failure.message(message) }
}

/// Supports the Gherkin subset used by this contract; any other syntax fails.
func parse(_ source: String) throws -> [Scenario] {
    var background: [Step] = []
    var scenarios: [Scenario] = []
    var inBackground = false
    for raw in source.components(separatedBy: .newlines) {
        let line = raw.trimmingCharacters(in: .whitespaces)
        if line.isEmpty || line.hasPrefix("#") || line.hasPrefix("Feature:") { continue }
        if line == "Background:" { inBackground = true; continue }
        if line.hasPrefix("Scenario:") {
            inBackground = false
            scenarios.append(Scenario(name: String(line.dropFirst("Scenario:".count)).trimmingCharacters(in: .whitespaces), steps: background))
            continue
        }
        if line.hasPrefix("|") {
            let cells = line.split(separator: "|", omittingEmptySubsequences: true).map { $0.trimmingCharacters(in: .whitespaces) }
            guard !inBackground, let last = scenarios.indices.last, !scenarios[last].steps.isEmpty else {
                throw Failure.message("table without scenario step")
            }
            scenarios[last].steps[scenarios[last].steps.count - 1].rows.append(cells)
            continue
        }
        guard let prefix = ["Given ", "When ", "Then ", "And ", "But "].first(where: line.hasPrefix) else {
            throw Failure.message("unsupported Gherkin: \(line)")
        }
        let step = Step(text: String(line.dropFirst(prefix.count)))
        if inBackground { background.append(step) }
        else if let last = scenarios.indices.last { scenarios[last].steps.append(step) }
        else { throw Failure.message("step outside scenario: \(line)") }
    }
    try require(!scenarios.isEmpty, "feature contains no scenarios")
    return scenarios
}

final class World {
    let clock = ManualClock()
    let transport = RecordingTransport()
    var relay: RelayRequests?
    var requests: [String: Request] = [:]
    var sharedID: String?
    var separateIDs: Set<String> = []
    var origin = 0

    func reqs() async -> [(String, Filter)] {
        await transport.messages.compactMap {
            if case .request(let id, let filter) = $0 { return (id, filter) }
            return nil
        }
    }

    func closeCount(_ id: String) async -> Int {
        await transport.messages.filter { $0 == .close(id: id) }.count
    }

    func advance(to instant: Int) async {
        await clock.advance(to: instant)
        await relay!.settle()
    }

    func advanceWindow() async {
        let now = await clock.milliseconds
        await advance(to: now + 5)
    }

    func request(_ name: String, author: String, at instant: Int, limit: Int? = nil, groupable: Bool = true) async throws {
        await advance(to: origin + instant)
        try require(await reqs().isEmpty, "REQ was sent before the debounce deadline")
        requests[name] = await relay!.request(Filter(kinds: [1], authors: [author], limit: limit), groupable: groupable)
    }

    func run(_ step: Step) async throws {
        switch step.text {
        case "relay1 is connected":
            relay = RelayRequests(clock: clock, transport: transport, debounce: 5)
            origin = await clock.milliseconds
        case "the request debounce is 5 milliseconds":
            try require(await reqs().isEmpty, "initial transport is not empty")
        case "Alice requests kinds [1] and authors [alice] from relay1",
             "Alice holds a request for kinds [1] and authors [alice]":
            try await request("Alice", author: "alice", at: 0)
        case "1 millisecond later Bob requests kinds [1] and authors [bob] from relay1",
             "Bob holds a request for kinds [1] and authors [bob]":
            try await request("Bob", author: "bob", at: 1)
        case "Bob holds a non-groupable request for kinds [1] and authors [alice]":
            try await request("Bob", author: "alice", at: 1, groupable: false)
        case "Alice requests kinds [1], authors [alice], and limit 10 from relay1":
            try await request("Alice", author: "alice", at: 0, limit: 10)
        case "1 millisecond later Bob requests kinds [1], authors [bob], and limit 10 from relay1":
            try await request("Bob", author: "bob", at: 1, limit: 10)
        case "5 milliseconds have elapsed since Alice's request":
            await advance(to: origin + 5)
        case "relay1 has received their shared REQ with ID \"shared\"":
            await advance(to: origin + 5)
            let messages = await reqs()
            try require(messages.count == 1, "expected shared REQ; got \(messages)")
            sharedID = messages[0].0
        case "relay1 has received their separate REQs":
            await advance(to: origin + 5)
            let messages = await reqs()
            separateIDs = Set(messages.map { $0.0 })
            try require(messages.count == 2 && separateIDs.count == 2, "expected two independent REQs; got \(messages.count)")
            let expected = Filter(kinds: [1], authors: ["alice"])
            try require(messages.allSatisfy { $0.1 == expected }, "independent REQs changed the requested filter")
        case "relay1 receives exactly one REQ for these requests":
            try require(await reqs().count == 1, "expected one REQ; got \(await reqs())")
        case "its filter is kinds [1] and authors [alice, bob]":
            let messages = await reqs()
            try require(messages.count == 1 && messages[0].1 == Filter(kinds: [1], authors: ["alice", "bob"]), "unexpected union: \(messages)")
        case "Alice releases her request":
            try require(requests["Alice"] != nil, "Alice has no request")
            await requests.removeValue(forKey: "Alice")!.cancel()
        case "Bob releases his request":
            try require(requests["Bob"] != nil, "Bob has no request")
            await requests.removeValue(forKey: "Bob")!.cancel()
        case "relay1 receives no CLOSE for \"shared\"":
            await advanceWindow()
            try require(await closeCount(sharedID!) == 0, "shared REQ closed before final release")
        case "relay1 receives no replacement REQ":
            let messages = await reqs()
            try require(messages.count == 1 && messages[0].0 == sharedID, "shared REQ was replaced")
        case "relay1 receives exactly one CLOSE for \"shared\"":
            await advanceWindow()
            try require(await closeCount(sharedID!) == 1, "expected one CLOSE after final release")
        case "relay1 receives exactly one CLOSE for these requests":
            await advanceWindow()
            let closes = await transport.messages.filter {
                if case .close(let id) = $0 { return separateIDs.contains(id) }
                return false
            }
            try require(closes.count == 1, "expected one CLOSE after Alice's release; got \(closes.count)")
        case "relay1 still has one of these requests open":
            let messages = await transport.messages
            let closed = Set(messages.compactMap { message -> String? in
                if case .close(let id) = message { return id }
                return nil
            })
            try require(separateIDs.subtracting(closed).count == 1, "expected one remaining relay request")
        case "relay1 receives exactly one CLOSE for each request":
            await advanceWindow()
            for id in separateIDs {
                try require(await closeCount(id) == 1, "expected exactly one CLOSE for \(id)")
            }
        case "relay1 receives exactly two REQs for these requests":
            let messages = await reqs()
            try require(messages.count == 2 && messages[0].0 != messages[1].0, "expected two distinct REQs; got \(messages)")
        case "their filters are:":
            try require(step.rows.first == ["kinds", "authors", "limit"], "unexpected table columns")
            let messages = await reqs()
            try require(messages.count == step.rows.count - 1, "wrong filter count")
            for row in step.rows.dropFirst() {
                try require(row.count == 3 && row[0] == "[1]", "unsupported filter row")
                let author = row[1].trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
                guard let limit = Int(row[2]) else { throw Failure.message("invalid limit") }
                try require(messages.filter { $0.1 == Filter(kinds: [1], authors: [author], limit: limit) }.count == 1, "missing filter \(row)")
            }
        default:
            throw Failure.message("undefined step: \(step.text)")
        }
    }
}

@main
struct Main {
    static func main() async {
        do { try await execute() }
        catch {
            print("ERROR \(error)")
            exit(1)
        }
    }

    static func execute() async throws {
        guard CommandLine.arguments.count == 2 else {
            throw Failure.message("usage: relay-scenarios /absolute/path/request_grouping.feature")
        }
        let path = CommandLine.arguments[1]
        let scenarios = try parse(String(contentsOfFile: path, encoding: .utf8))
        print("Feature: \(path)")
        var failures = 0
        var steps = 0
        for scenario in scenarios {
            let world = World()
            do {
                for step in scenario.steps {
                    try await world.run(step)
                    steps += 1
                }
                print("PASS \(scenario.name)")
            } catch {
                failures += 1
                print("FAIL \(scenario.name): \(error)")
            }
        }
        print("\(scenarios.count - failures)/\(scenarios.count) scenarios passed; \(steps) steps passed")
        try require(failures == 0, "\(failures) scenario(s) failed")
    }
}
