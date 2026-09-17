# derived-values Specification

## Purpose
Let any crate build live values from other live values in ordinary code, so that reading one always gives a result computed from the current inputs and never a mix of old and new.

## Requirements

### Requirement: Derived values are computed when read
A value derived from other live values SHALL be computed when it is read and SHALL be reused for later reads until one of its inputs changes. A change to an input SHALL only tell the derived value's readers that it changed; it SHALL NOT compute the new value until someone reads it.

#### Scenario: Unread value does no work
- **WHEN** the input of a derived value changes three times and nobody reads the derived value
- **THEN** its function has not run for those changes
- **AND** reading it afterwards runs the function once, with the latest input

#### Scenario: Repeated reads
- **WHEN** a derived value is read twice with no input change between the reads
- **THEN** its function runs once

### Requirement: A derived value never mixes old and new inputs
Reading a derived value SHALL give the result of its function applied to the current value of every input at the time of the read, including inputs that are themselves derived from a shared source.

#### Scenario: Follows minus mutes after an account switch
- **WHEN** `follows` and `mutes` are both derived from the current account, `visible` is `follows` minus `mutes`, and the current account switches from Alice to Bob
- **THEN** any read of `visible` gives either Alice's follows minus Alice's mutes or Bob's follows minus Bob's mutes, never Bob's follows minus Alice's mutes

### Requirement: Derived values signal every change of their inputs
A derived value SHALL signal its readers whenever any of its inputs signals, including inputs chosen from the value of another input. When the set of inputs changes, the derived value SHALL signal for the new inputs and no longer for the removed ones.

#### Scenario: Inputs chosen from another value
- **WHEN** a derived value reads the NIP-11 document of each relay in a live set of relays, and relay C is added to the set and then its document arrives
- **THEN** the derived value signals when C is added and again when C's document arrives

### Requirement: Values can be fixed, mapped, combined and collected
Live values SHALL be creatable from a fixed value, mapped by a function, combined pairwise, and collected from a live list of live values into a live list of their current values.

#### Scenario: A fixed set used where a live set is expected
- **WHEN** an app passes a fixed set of public keys where a live set is expected
- **THEN** it behaves as a live set that never changes

### Requirement: Holding a derived value keeps its inputs alive
A derived value SHALL keep its inputs, and whatever they hold, alive while it is held, and SHALL release them when the last holder drops it.

#### Scenario: Dropping a feed
- **WHEN** an app drops the only live value derived from a subscription
- **THEN** the subscription is released, with its routes and REQs
