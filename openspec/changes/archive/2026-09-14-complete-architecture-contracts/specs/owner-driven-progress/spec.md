## Purpose

Ensure accepted work progresses from public owner levels and exact effect completions without application polling, manual stepping or cross-owner control logic.

## ADDED Requirements

### Requirement: Recovery and signer availability wake their dependants
Assembled owners SHALL observe relevant current levels at attachment and react to subsequent signals. A recovered unsigned publication SHALL resume when its exact signer becomes available without another publish, subscribe or manual advance operation. Unavailability SHALL remain waiting and SHALL NOT become an irreversible refusal merely because availability is temporary.

#### Scenario: Idle recovered queue
- **WHEN** an owner is reconstructed with unsigned accepted work and its account later gains an available signer
- **THEN** that same publication signs, enters Events acceptance and exposes eligible demand using ordinary owner transitions alone

### Requirement: External effects do not hold owner transitions
Signing and policy effects SHALL run outside serialized state transitions. Slow work SHALL NOT prevent unrelated accounts, publications or connections from advancing or their current states from being read. Each completion SHALL apply only to its still-current work identity and phase.

#### Scenario: One signer waits
- **WHEN** Alice's signer is delayed while Bob has independently signable accepted work
- **THEN** Bob's work advances and both publication states remain readable before Alice completes
- **AND** a late completion for superseded or failed work changes nothing

### Requirement: Authentication waits for the exact chosen account
After a policy selects an account for a current challenge, temporary signer unavailability SHALL leave the exact authentication work waiting for that account's availability. The current challenge, connection and phase SHALL qualify the eventual signing result and AUTH acknowledgement. No authentication answer SHALL become a Publication or accepted Event.

#### Scenario: Account reattachment during authentication
- **WHEN** policy selects the required author while its signer is unavailable and that signer later attaches
- **THEN** only the current challenge advances through ordinary Accounts signing and its exact connection
- **AND** policy or signing results for a replaced challenge or socket cannot send or settle current work

### Requirement: Production assembly proves owner boundaries
The supported production assembly SHALL execute the architecture's reactive-query, staged-routing and authentication sequences using real protocol transport fixtures. The app SHALL only express intent, observe complete levels and supply external effects; it SHALL NOT reconstruct another owner's state from notifications or implement protocol retries.

#### Scenario: Concurrent authenticated accounts
- **WHEN** two authors publish through an authentication-required relay while a read-only connection has a pending unbound policy decision
- **THEN** their authored work remains account-compatible on distinct connections as needed, accepted authentication recreates only exact blocked work, and resets or stale completions cannot alter another account's work
