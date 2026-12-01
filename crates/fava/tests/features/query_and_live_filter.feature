Feature: One-shot cache queries, mutable live Filters, and reactive nested LiveQuery
  Fava supports one-shot local cache reads via query().get() without relay work,
  in-place mutation of shared Filter handles on active subscriptions, and reactive
  nested LiveQuery fields with outer-to-inner relay setting inheritance.

  Scenario: One-shot query reads cached events without relay work and honors only_on_relays
    Given a fresh Fava instance
    And cached kind 1 note "from-r1" by alice seen on relay "r1"
    And cached kind 1 note "from-r2" by alice seen on relay "r2"
    When a one-shot query runs for kind 1
    Then the query result contains notes "from-r1,from-r2"
    When a one-shot query runs for kind 1 restricted to relay "r1"
    Then the query result contains notes "from-r1"
    And relays "r1,r2" received zero REQs

  Scenario: One-shot query evaluates nested LiveQuery fields locally without opening relay REQs
    Given a fresh Fava instance
    And cached kind 10000 list by alice tagging pubkeys "bob"
    And cached kind 1 note "by-bob" by bob seen on relay "r1"
    When a one-shot query runs for kind 1 authored by alice's kind 10000 list with use_relays enabled
    Then the query result contains notes "by-bob"
    And relays "r1" received zero REQs

  Scenario: Mutating a shared Filter updates an active subscription live
    Given a fresh Fava instance
    And cached kind 1 note "short-note" by alice seen on relay "r1"
    And cached kind 30023 note "long-article" by alice seen on relay "r1"
    When a local subscription starts on a mutable Filter for kind 1
    Then the subscription holds notes "short-note"
    When the mutable Filter kinds are changed to "1,30023"
    Then the subscription holds notes "short-note,long-article"

  Scenario: A reactive nested LiveQuery follows current_pubkey switches
    Given a fresh Fava instance
    And cached kind 10000 list by alice tagging pubkeys "bob"
    And cached kind 10000 list by bob tagging pubkeys "carol"
    And cached kind 1 note "bob-post" by bob seen on relay "r1"
    And cached kind 1 note "carol-post" by carol seen on relay "r1"
    When a local subscription starts for kind 1 authored by current_pubkey's kind 10000 list
    And alice logs in read-only
    Then the subscription holds notes "bob-post"
    When bob logs in read-only
    Then the subscription holds notes "carol-post"

  Scenario: Nested LiveQuery inherits outer only_on_relays unless overridden
    Given a fresh Fava instance with silent relays "r1,r2"
    When an outer subscription on only relay "r1" uses an unpinned nested kind 10000 LiveQuery
    Then relay "r1" has a kind 10000 REQ and relay "r2" has zero kind 10000 REQs
    When an outer subscription on only relay "r1" uses a nested kind 10000 LiveQuery pinned to relay "r2"
    Then relay "r2" has a kind 10000 REQ
