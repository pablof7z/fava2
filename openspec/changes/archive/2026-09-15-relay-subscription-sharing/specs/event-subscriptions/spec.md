## MODIFIED Requirements

### Requirement: Search is answered by relays, not by subscriptions
Subscribing with a filter that carries NIP-50 search text SHALL be refused with an error naming search.

#### Scenario: Subscribing with search
- **WHEN** an app subscribes with a filter whose search text is `nostr`
- **THEN** the subscription is refused with an error naming search
