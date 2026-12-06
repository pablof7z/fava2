# Swift & UniFFI Public API Contract

**Feature**: `022-simple-groups-state-reads`  
**Date**: 2026-12-06  
**Spec**: [spec.md](../spec.md)  
**Architecture Reference**: [docs/specs/swift-bindings.md](../../../docs/specs/swift-bindings.md)

Every projected type lives in its owning Rust crate behind that crate's `uniffi` Cargo feature. `fava-cli swift` packages all linked crates into one `Fava` Swift module (re-exporting `FavaGenerated`). Every live value pushes wakes through `fava-uniffi`'s `LiveListener` into `Observed<Source>` on the main actor with zero polling.

---

## 1. `fava-uniffi` Shared Macro Extension (`crates/fava-uniffi/src/lib.rs`)

Add a `clone` arm to `fava_uniffi::live!` for `Clone` UniFFI value types (records/enums) that cross by value rather than behind `Arc`:

```rust
($(#[$meta:meta])* $vis:vis $name:ident, clone $value:ty) => {
    $crate::live!(
        @declare [$(#[$meta])*] $vis $name,
        $value,
        $value,
        live => (*live.snapshot()).clone()
    );
};
```

---

## 2. `fava-relay` UniFFI & Swift Surface (`crates/fava-relay/`)

- **Crate feature**: existing `uniffi` feature (`crates/fava-relay/Cargo.toml`, `BUILD.bazel`).
- **Config**: `crates/fava-relay/uniffi.toml` sets `omit_argument_labels = true`.
- **Swift file**: `crates/fava-relay/swift/LiveRelay.swift`.

### Generated Swift Types (`FavaGenerated`)

```swift
public enum Connection: Equatable, Hashable {
    case disconnected
    case connecting
    case connected
    case retrying
}

public enum ReqState: Equatable, Hashable {
    case pending
    case active
    case closed(String)
}

public struct ReqProgress: Equatable, Hashable {
    public var state: ReqState
    public var eose: Bool
}

public final class TransportError {
    public func description() -> String
}

public final class Relay {
    public func url() -> RelayUrl
    public func connection() -> LiveConnection
    public func connectError() -> LiveConnectError
}

public final class LiveConnection {
    public func snapshot() -> Connection
    public func listen(_ listener: LiveListener) -> Listening
}

public final class LiveConnectError {
    public func snapshot() -> TransportError?
    public func listen(_ listener: LiveListener) -> Listening
}

public final class LiveReqProgress {
    public func snapshot() -> ReqProgress
    public func listen(_ listener: LiveListener) -> Listening
}
```

### Hand-Written Swift (`crates/fava-relay/swift/LiveRelay.swift`)

```swift
import FavaGenerated

extension LiveConnection: LiveSource {}
extension LiveConnectError: LiveSource {}
extension LiveReqProgress: LiveSource {}
```

---

## 3. `fava-subscriptions` UniFFI & Swift Surface (`crates/fava-subscriptions/`)

- **Crate feature**: new `uniffi = ["dep:fava-uniffi", "dep:uniffi", "fava-primitives/uniffi", "fava-relay/uniffi"]` (`crates/fava-subscriptions/Cargo.toml`, `BUILD.bazel`).
- **Config**: `crates/fava-subscriptions/uniffi.toml` sets `omit_argument_labels = true`.
- **Swift file**: `crates/fava-subscriptions/swift/LiveRelayRequests.swift`.
- **Wiring in `fava`**: `crates/fava/Cargo.toml` adds `"fava-relay/uniffi"` and `"fava-subscriptions/uniffi"` to `fava`'s `uniffi` feature; `crates/fava/src/uniffi.rs` re-exports `pub use fava_subscriptions::uniffi::{LiveBackfill, LiveRelayRequests};`.

### Generated Swift Types (`FavaGenerated`)

```swift
public enum Backfill: Equatable, Hashable {
    case pending
    case noRelays
    case complete
}

public final class RelayRequest {
    public func relay() -> Relay
    public func progress() -> LiveReqProgress
}

public final class LiveBackfill {
    public func snapshot() -> Backfill
    public func listen(_ listener: LiveListener) -> Listening
}

public final class LiveRelayRequests {
    public func snapshot() -> [RelayRequest]
    public func listen(_ listener: LiveListener) -> Listening
}
```

### Hand-Written Swift (`crates/fava-subscriptions/swift/LiveRelayRequests.swift`)

```swift
import FavaGenerated

extension LiveBackfill: LiveSource {}
extension LiveRelayRequests: LiveSource {}
```

---

## 4. `fava-simple-groups` UniFFI & Swift Surface (`crates/fava-simple-groups/`)

- **Crate feature**: existing `uniffi` feature (inherits `fava-subscriptions/uniffi` and `fava-relay/uniffi` via `fava/uniffi`).
- **Config**: existing `crates/fava-simple-groups/uniffi.toml` (`omit_argument_labels = true`).
- **Swift file**: replace `crates/fava-simple-groups/swift/LiveSimpleGroupMetadata.swift` with `crates/fava-simple-groups/swift/LiveSimpleGroupState.swift`.

### Generated Swift Types (`FavaGenerated`)

```swift
public final class SimpleGroup {
    public convenience init(_ id: String, _ relays: [String]) throws // ParseError
    public func id() -> String
    public func relays() -> [RelayUrl]

    /// Lazy per-relay state reads in the group's supplied relay order.
    public func metadata(_ fava: Fava) -> [SimpleGroupMetadataQuery]
    public func admins(_ fava: Fava) -> [SimpleGroupAdminsQuery]
    public func members(_ fava: Fava) -> [SimpleGroupMembersQuery]

    // Existing unchanged methods:
    public func contentSubscribe(_ fava: Fava, _ kinds: [UInt16], _ limit: UInt64) -> SubscribeBuilder
    public func publish(_ fava: Fava, _ draft: EventBuilder) -> PublishBuilder
    public func joinRequest(_ code: String?) -> EventBuilder
}

public struct SimpleGroupAdmin: Equatable, Hashable {
    public var pubkey: PublicKey
    public var roles: [String]
}

public final class SimpleGroupMetadata {
    public static func fromEvent(_ event: Event) -> SimpleGroupMetadata?
    public func eventId() -> EventId
    public func relayPubkey() -> PublicKey
    public func id() -> String
    public func name() -> String?
    public func picture() -> String?
    public func banner() -> String?
    public func about() -> String?
    public func isPrivate() -> Bool
    public func isRestricted() -> Bool
    public func isHidden() -> Bool
    public func isClosed() -> Bool
    public func isLivekit() -> Bool
    public func supportedKinds() -> [UInt16]?
    public func parent() -> String?
    public func children() -> [String]
    public func tags() -> [[String]]
}

public final class SimpleGroupAdmins {
    public static func fromEvent(_ event: Event) -> SimpleGroupAdmins?
    public func eventId() -> EventId
    public func relayPubkey() -> PublicKey
    public func admins() -> [SimpleGroupAdmin]
}

public final class SimpleGroupMembers {
    public static func fromEvent(_ event: Event) -> SimpleGroupMembers?
    public func eventId() -> EventId
    public func relayPubkey() -> PublicKey
    public func members() -> [PublicKey]
}

/// Generated identically for Metadata, Admins, and Members:
public final class SimpleGroupMetadataQuery { // also SimpleGroupAdminsQuery, SimpleGroupMembersQuery
    public func relay() -> RelayUrl
    public func skipCache() -> SimpleGroupMetadataQuery
    public func closeOnEose() -> SimpleGroupMetadataQuery
    public func useRelays(_ useRelays: Bool) -> SimpleGroupMetadataQuery
    public func withSession(_ session: Session) -> SimpleGroupMetadataQuery
    public func acceptedStaleness(_ staleness: TimeInterval) -> SimpleGroupMetadataQuery
    public func withoutAcceptedStaleness() -> SimpleGroupMetadataQuery
    public func groupable(_ groupable: Bool) -> SimpleGroupMetadataQuery
    public func start() -> SimpleGroupMetadataSubscription
}

public final class SimpleGroupMetadataSubscription { // also SimpleGroupAdminsSubscription, SimpleGroupMembersSubscription
    public func relay() -> RelayUrl
    public func live() -> LiveSimpleGroupMetadata // LiveSimpleGroupAdmins / LiveSimpleGroupMembers
    public func requests() -> LiveRelayRequests
    public func backfill() -> LiveBackfill
    public func close()
    public func stop()
}

public final class LiveSimpleGroupMetadata { // also LiveSimpleGroupAdmins, LiveSimpleGroupMembers
    public func snapshot() -> SimpleGroupMetadata? // SimpleGroupAdmins? / SimpleGroupMembers?
    public func listen(_ listener: LiveListener) -> Listening
}
```

### Hand-Written Swift (`crates/fava-simple-groups/swift/LiveSimpleGroupState.swift`)

```swift
import FavaGenerated

extension LiveSimpleGroupMetadata: LiveSource {}
extension LiveSimpleGroupAdmins: LiveSource {}
extension LiveSimpleGroupMembers: LiveSource {}
```

### Lifetime & Reactivity Guarantees in Swift

1. **Lazy before `start()`**: Creating `[SimpleGroup*Query]` and chaining options opens zero relay connections, `REQ`s, or local cache observations until `start()` is called. Every option setter returns a cloned copy and leaves the original query unchanged.
2. **Simple `@Live` usage** (e.g., `examples/fava-groups/ios/Sources/GroupScreen.swift`):
   ```swift
   _metadata = Live(source) { fava in group.metadata(fava)[0].start().live() }
   ```
   `live()` retains the underlying subscription via `Live::keep_alive`, so dropping the temporary `SimpleGroupMetadataSubscription` keeps the read active until `Observed` / `@Live` is released.
3. **Full lifecycle & availability observation** (e.g., `infra-monitor`):
   Hold the `SimpleGroup*Subscription` (for example in `@Held` or a `@MainActor` model) alongside:
   - `Observed(sub.live())` — optional snapshot (`nil` vs. present empty vs. populated, with `eventId()` and `relayPubkey()`)
   - `Observed(sub.requests())` — `[RelayRequest]` (populated synchronously on `start()` when `useRelays` is true); observe `Observed(req.progress())`, `Observed(req.relay().connection())`, and `Observed(req.relay().connectError())`
   - `Observed(sub.backfill())` — `.pending`, `.noRelays`, or `.complete` (when started with `closeOnEose()`)
   Call `sub.stop()` (or drop `sub` and all `live()` clones) when finished to immediately close relay demand and cache observation.
4. **Zero polling**: Every reactive type (`LiveSimpleGroup*`, `LiveRelayRequests`, `LiveBackfill`, `LiveReqProgress`, `LiveConnection`, `LiveConnectError`) conforms to `LiveSource` and pushes main-actor updates through `Observed`.

### Removed Swift Signature (Clean Break — FR-002 / US4-AS4)

- Removed: `SimpleGroup.metadata(_ fava: Fava) -> LiveSimpleGroupMetadata` (eager group-wide metadata read).
- Updated in-repository caller: `examples/fava-groups/ios/Sources/GroupScreen.swift` switches to `group.metadata(fava)[0].start().live()`.
