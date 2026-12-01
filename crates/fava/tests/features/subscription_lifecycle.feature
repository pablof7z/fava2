Feature: Subscription lifecycle (close vs stop vs drop) and subscriptions_open
  Subscription::close releases relay demand immediately while keeping the local cache
  observation active and counted by subscriptions_open; Subscription::stop and dropping
  every handle release both relay demand and observation and decrement subscriptions_open.

  Scenario: close releases relay requests while local observation continues and subscriptions_open stays active
    Given a fresh Fava instance
    And alice logs in with a signer
    When a relay subscription starts for kind 1 on relay "r1" while holding requests
    Then relay "r1" has an active REQ and subscriptions_open is 1
    When the subscription is closed
    Then relay "r1" receives a wire CLOSE
    And the held requests handle is empty and closed
    And subscriptions_open is 1
    When alice publishes a kind 1 note "after-close" to relay "r1"
    Then the subscription holds notes "after-close"

  Scenario: stop releases relay requests, ends observation delivery, and decrements subscriptions_open
    Given a fresh Fava instance
    And alice logs in with a signer
    When a relay subscription starts for kind 1 on relay "r1" while holding requests
    Then relay "r1" has an active REQ and subscriptions_open is 1
    When the subscription is stopped
    Then relay "r1" receives a wire CLOSE
    And subscriptions_open is 0
    When alice publishes a kind 1 note "after-stop" to relay "r1"
    Then the subscription holds notes ""
    When the subscription is closed and stopped again
    Then subscriptions_open is 0

  Scenario: Dropping a subscription and its requests handle releases relay demand and decrements subscriptions_open
    Given a fresh Fava instance
    When a relay subscription starts for kind 1 on relay "r1" while holding requests
    Then relay "r1" has an active REQ and subscriptions_open is 1
    When the subscription and its requests handle are dropped
    Then relay "r1" receives a wire CLOSE
    And subscriptions_open is 0
