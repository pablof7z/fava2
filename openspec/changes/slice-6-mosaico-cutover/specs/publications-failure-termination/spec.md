## Purpose

Fix what the daemon does when its durable publication store fails, so a storage fault ends the process with an explicit error instead of hanging a caller or silently retrying against an unknown state.

## ADDED Requirements

### Requirement: The daemon observes the publication owner condition as a level
The daemon SHALL read the publication owner's current condition as a level rather than inferring it from an event. When that condition becomes failed, the daemon SHALL end with the exact storage error.

#### Scenario: The publication store fails during operation
- **WHEN** the durable publication store fails after a publication was accepted
- **THEN** the daemon ends and reports the exact storage error

#### Scenario: The daemon is asked to keep running after failure
- **WHEN** the publication owner condition is failed
- **THEN** the daemon does not accept new publications, does not repair the owner in place and does not retry the failed transition

### Requirement: A waiting request observes failure instead of hanging
A request waiting on a publication SHALL read the owner condition before it reads terminality. A failed owner SHALL wake every waiting request once with the failure visible.

#### Scenario: A request is waiting when the store fails
- **WHEN** the publication owner fails while a request waits for acknowledgement
- **THEN** that request returns the failure rather than waiting for a terminality that can no longer arrive

#### Scenario: A request begins after the owner has failed
- **WHEN** a request asks to publish while the owner condition is already failed
- **THEN** the request is refused with the failure and no new intent is accepted

### Requirement: Recovery is reconstruction from the reopened store
Recovery from a failed publication owner SHALL be reconstruction: the process ends, the store is reopened, and work resumes only from what is durable there. The product SHALL NOT offer an in-place retry, a repair operation or a traffic-driven reattempt.

#### Scenario: The daemon restarts after a storage failure
- **WHEN** the daemon restarts and reopens the durable publication store
- **THEN** it resumes exactly the publications that are durable and reconstructs no other state

#### Scenario: An acceptance outcome was indeterminate
- **WHEN** the store could not prove whether an acceptance committed
- **THEN** reopening plus lookup of the attempted publication decides it, and both the present and absent outcomes are handled
