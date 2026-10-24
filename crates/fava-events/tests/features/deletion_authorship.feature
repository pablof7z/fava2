Feature: Deletion respects authorship in both arrival orders

  Scenario: An earlier deletion suppresses only its author's later event
    Given event 1 belongs to Alice and event 2 belongs to Bob
    And Alice's deletion naming both events has been processed
    When event 1 arrives
    And event 2 arrives
    Then event 2 is emitted
    And processing event 1 produces no output
    And Alice's deletion is stored

  Scenario: A later deletion retracts only its author's emitted event
    Given event 1 belongs to Alice and event 2 belongs to Bob
    When event 1 and event 2 arrive
    Then both events are emitted
    When Alice's deletion naming both events arrives
    Then a removal for event 1 is emitted
    And no removal for event 2 is emitted
    And Alice's deletion is stored
