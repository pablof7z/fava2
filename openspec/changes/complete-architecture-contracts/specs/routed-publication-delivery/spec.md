## Purpose

Let an implicit publication deliver through progressively discovered relays while preserving its immutable event and durable obligations across failures and restart.

## ADDED Requirements

### Requirement: Publication acceptance fixes route work
Acceptance SHALL fix the author, recipients, references and hints from the complete builder or signed input. An implicit publication SHALL retain an inspectable Route for that immutable description, including before signing completes. Explicit publications SHALL retain exactly their chosen relay set and no Route. A newer replaceable winner SHALL change neither accepted input nor route identity.

#### Scenario: Unsigned offline acceptance
- **WHEN** an implicit builder is accepted durably while its signer is unavailable
- **THEN** it can acquire route choices without requiring or inventing an event id
- **AND** it produces no send demand before Events acceptance

### Requirement: Destination acquisition commits the complete union
Publications SHALL durably union each consumed Route revision's destinations and all reasons before the new facts produce send demand. Repeated consumption SHALL be idempotent. A new reason for an existing relay SHALL be retained without duplicating its delivery. Every send SHALL use the publication's one Events-accepted immutable event and a committed destination.

#### Scenario: Staged delivery
- **WHEN** app relay r1, cached author write relay r2 and cached recipient read relay r3 are available while another recipient's discovery is pending
- **THEN** the publication acquires r1, r2 and r3 immediately and can deliver its accepted event there
- **AND WHEN** the later accepted list contributes r4
- **THEN** the same publication acquires r4 durably and sends the same event without waiting to rebuild or republish the intention

#### Scenario: Store failure during acquisition
- **WHEN** committing new destinations or reasons returns a post-acceptance store failure
- **THEN** the owner follows its existing failed-instance contract and exposes no send from unconfirmed acquisition state

### Requirement: Recovery preserves obligations and rebuilds discovery
After reopening durable state, Publications SHALL retain acquired destinations, reasons and exact event-qualified outcomes, resume only unfinished eligible delivery, and rebuild implicit discovery through ordinary Routes. Removed route choices SHALL NOT remove durable obligations. Routed work SHALL remain nonterminal while future destinations remain possible.

#### Scenario: Restart after fallback delivery
- **WHEN** a publication restarts after acquiring fallback and recording some delivery outcomes
- **THEN** those facts survive even if rebuilt routing now chooses ordinary relays
- **AND** additional choices extend the ledger while completed outcomes are not treated as unfinished delivery
- **AND** current settlement is not permission to delete the publication
