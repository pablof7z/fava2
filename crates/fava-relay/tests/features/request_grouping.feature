Feature: Relay request sharing
  Background:
    Given relay1 is connected
    And the request debounce is 5 milliseconds

  Scenario: Pending requests aggregate their authors
    When Alice requests kinds [1] and authors [alice] from relay1
    And 1 millisecond later Bob requests kinds [1] and authors [bob] from relay1
    And 5 milliseconds have elapsed since Alice's request
    Then relay1 receives exactly one REQ for these requests
    And its filter is kinds [1] and authors [alice, bob]

  Scenario: A shared subscription stays open until its final request is released
    Given Alice holds a request for kinds [1] and authors [alice]
    And Bob holds a request for kinds [1] and authors [bob]
    And relay1 has received their shared REQ with ID "shared"
    And its filter is kinds [1] and authors [alice, bob]
    When Alice releases her request
    Then relay1 receives no CLOSE for "shared"
    And relay1 receives no replacement REQ
    When Bob releases his request
    Then relay1 receives exactly one CLOSE for "shared"

  Scenario: Different author filters containing limits do not aggregate
    When Alice requests kinds [1], authors [alice], and limit 10 from relay1
    And 1 millisecond later Bob requests kinds [1], authors [bob], and limit 10 from relay1
    And 5 milliseconds have elapsed since Alice's request
    Then relay1 receives exactly two REQs for these requests
    And their filters are:
      | kinds | authors | limit |
      | [1]   | [alice] | 10    |
      | [1]   | [bob]   | 10    |

  Scenario: A request opting out of sharing keeps an independent lifetime
    Given Alice holds a request for kinds [1] and authors [alice]
    And Bob holds a non-groupable request for kinds [1] and authors [alice]
    And relay1 has received their separate REQs
    When Alice releases her request
    Then relay1 receives exactly one CLOSE for these requests
    And relay1 still has one of these requests open
    When Bob releases his request
    Then relay1 receives exactly one CLOSE for each request
