## ADDED Requirements

### Requirement: Work made under an explicit account constrains authentication
When a relay asks a connection to authenticate because of a REQ, count, or send made under an explicitly scoped account, the app's authentication policy SHALL receive that account as the required account. The connection SHALL authenticate as that account only if the policy agrees, and SHALL NOT silently substitute another account.

Work under another explicit account that the relay refuses with `auth-required:` SHALL move to that account's connection as a send by a second author does today. Work with no explicitly scoped account SHALL preserve the existing behavior in which the authentication policy chooses an account.

#### Scenario: Two scoped accounts on one relay
- **WHEN** a REQ under Alice and a REQ under Bob are both refused with `auth-required:` by R, and the policy agrees for both
- **THEN** R authenticates one connection as Alice for her work and another as Bob for his

#### Scenario: The policy declines the required account
- **WHEN** a REQ explicitly scoped to Bob meets an authentication challenge and the policy declines
- **THEN** the connection does not authenticate as Bob or another account
- **AND** the REQ observes the relay's refusal

#### Scenario: Unscoped work leaves the choice to policy
- **WHEN** unscoped REQ work meets an authentication challenge
- **THEN** the authentication policy selects the account according to the existing rules

### Requirement: Direct relay access enforces scoped network restrictions
Relay access obtained through `FavaHandle` SHALL carry the handle's resolved network, account, and cache policies. A direct REQ, count, or send SHALL fail before connection acquisition when the network policy is off or the target relay is outside an explicit relay set. A permitted direct operation SHALL carry the scoped account into authentication and its cache intent into acceptance.

The failure SHALL be a typed scoped-access error that distinguishes network-disabled from relay-outside-scope.

#### Scenario: Direct work with relays disabled
- **WHEN** code obtains relay access through `fava.no_relays()` and requests R
- **THEN** it receives the network-disabled error
- **AND** R is not acquired or contacted

#### Scenario: Direct work outside an explicit set
- **WHEN** code obtains relay access through `fava.via([r])` and requests S
- **THEN** it receives the relay-outside-scope error
- **AND** S is not acquired or contacted

#### Scenario: Permitted direct work uses the scoped account and cache policy
- **WHEN** code makes a REQ on R through `fava.account(bob).no_cache().via([r])`
- **THEN** authentication policy is constrained to Bob if R challenges the work
- **AND** events acquired solely for that work are not admitted to the cache

### Requirement: Wire sharing preserves replay and cache semantics
Logical relay work SHALL share a physical wire request only when filter, relay, connection identity, replay position, and cache compatibility allow every logical request to observe its specified behavior. In particular, a newly opened cache-off request SHALL NOT join progressed work that cannot replay all matching relay events to it.

Cache intent for an accepted batch SHALL be true only when that batch answers compatible cache-using logical work. Removing the last cache-using logical request SHALL cause later batches serving only cache-off work to be accepted without caching.

#### Scenario: Cache-off request starts after progressed work
- **WHEN** matching cache-using work on R has already received events and a cache-off request starts
- **THEN** the cache-off request gets fresh or replay-capable physical work
- **AND** it does not miss earlier matching relay events

#### Scenario: Last cache-using request leaves
- **WHEN** compatible shared work has cache-using and cache-off consumers and the last cache-using consumer closes
- **THEN** later batches serving only the cache-off consumers are accepted with caching disabled
