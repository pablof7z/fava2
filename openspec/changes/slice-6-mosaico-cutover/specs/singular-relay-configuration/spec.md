## Purpose

Establish that one configured relay serves every read and every publication the product makes, so there is no implicit relay path, no indexer role and no multi-relay product surface to reason about.

## ADDED Requirements

### Requirement: Configuration names exactly one relay
The daemon SHALL read one singular relay from its configuration and use that same relay for group content, group state, profiles, every other read and every publication. It SHALL NOT accept a relay collection, a separate indexer relay, or any other configured relay role.

#### Scenario: Configuration names one relay
- **WHEN** the daemon starts against configuration that names one relay
- **THEN** group, profile and publication work all address that relay and no other

#### Scenario: Configuration carries the retired plural or indexer field
- **WHEN** the daemon starts against configuration that still carries a relay collection or an indexer relay field
- **THEN** startup fails with an explicit configuration error and the daemon does not fall back to any retired field

### Requirement: Existing configuration is rewritten once before the new daemon starts
The product SHALL provide a one-time setup path that rewrites an existing installation's relay configuration to the singular field. That rewrite SHALL happen before the new daemon runs, and the running daemon SHALL NOT perform it.

#### Scenario: Operator migrates an existing installation
- **WHEN** an operator runs the setup path against configuration carrying the retired fields
- **THEN** the configuration is rewritten to name one relay and the retired fields are gone from the written file

#### Scenario: Setup runs against already-migrated configuration
- **WHEN** the setup path runs against configuration that already names one relay
- **THEN** the configured relay is unchanged

### Requirement: No implicit or derived relay path exists
Every read and every publication SHALL name its relay scope explicitly. The product SHALL assemble no router and SHALL derive no destination or source from event content, author, hints or any other implicit rule.

#### Scenario: A read is issued
- **WHEN** the product opens any read
- **THEN** that read names the configured relay as its explicit source scope

#### Scenario: A publication is accepted
- **WHEN** the product accepts any publication
- **THEN** that publication names the configured relay as its explicit fixed destination and acquires no further destination
