## Purpose

Defines Fava's process-lifetime account owner and the boundary through which applications reconstruct accounts without giving Fava responsibility for durable account storage.

## ADDED Requirements

### Requirement: Accounts owns live account state
Fava SHALL own the current process's known public keys, current selection, signer attachments, and signer availability as one revisioned account level. The account level SHALL NOT contain opaque application payloads.

#### Scenario: New account owner starts empty
- **WHEN** an application creates an account owner
- **THEN** it exposes no known accounts and no current selection

#### Scenario: Public-key-only account is live state
- **WHEN** an application adds a public key without attaching a signer
- **THEN** the account appears in the current account level and remains unable to sign

### Requirement: Applications reconstruct accounts explicitly
Fava SHALL let an application reconstruct live account state by adding public keys, selecting one known public key, and attaching signers independently. Fava SHALL NOT require or expose an account storage implementation for reconstruction.

#### Scenario: Application restores known accounts
- **WHEN** an application loads public keys from its chosen storage and adds them to a new account owner
- **THEN** those public keys appear as known accounts without requiring signer attachment

#### Scenario: Application restores current selection
- **WHEN** an application selects one reconstructed public key
- **THEN** that public key becomes the current account

#### Scenario: Application reattaches a signer
- **WHEN** an application attaches a signer for a reconstructed public key
- **THEN** the existing account becomes sign-capable according to that signer's availability

### Requirement: Account mutations have no durable side effects
Account mutation SHALL affect only the live account owner. Fava SHALL NOT read, write, migrate, retry, or choose storage for account membership, current selection, signer restoration, or application-owned values.

#### Scenario: Account mutation needs no store
- **WHEN** an application adds, selects, or removes an account
- **THEN** the operation completes without a configured storage backend

#### Scenario: New process does not infer old accounts
- **WHEN** an application creates a new account owner after a process restart and has not reconstructed it
- **THEN** the owner remains empty regardless of account state from the previous process

### Requirement: Applications can observe the complete live level
Fava SHALL expose a complete point-in-time account snapshot and a change notification that tells observers to reread that snapshot.

#### Scenario: Observer attaches after prior mutations
- **WHEN** an observer attaches after accounts or current selection already changed
- **THEN** it can immediately read the complete current account level without replaying notifications

#### Scenario: Notification wakes an observer
- **WHEN** the live account level changes after an observer subscribes
- **THEN** the observer is notified and can reread the complete current level
