# OWN-09: connection authentication is embedded in operation loops

Status: closed across `380716b` and `04df027`, including the resumption-ordering
fix and actual pooled default-decline interaction. See
[final evidence](../resource-demand-plan.md#final-integrated-acceptance).
The original concern was the duplicated
lifecycle shape in [OWN-05](connection-demand-ownership.md), not two owners of one
physical baseline connection.

Contract: [resource ownership](../resource-demand.md#ownership-follows-the-resource)
and [compatibility constraints](../resource-demand.md#sharing-and-lifetime-constraints).

## Reviewed baseline flow and evidence

This section describes `bdc0d1e`, before the shared-owner candidate.

In `fava-relays`, [run_read](../../../crates/fava-relays/src/autonomous.rs#L996)
keeps authentication futures, AUTH write progress, awaited AUTH event identity,
and an authenticated flag inside its read attempt. It separately tracks the
suspended REQ and its resumption.

[run_send](../../../crates/fava-relays/src/autonomous.rs#L1281) keeps the analogous
authentication lifecycle inside its send attempt, alongside suspended-event
and resumption state. The common `prepare_authentication` helper already
shares preparation policy; this is not a claim that all AUTH code is duplicated.

Both paths correctly record the expected AUTH event identity before permitting
the AUTH frame write: [read path](../../../crates/fava-relays/src/autonomous.rs#L1014)
and [send path](../../../crates/fava-relays/src/autonomous.rs#L1312).
Preserve that causal ordering.

## Why this matters for shared ownership

With one connection per operation, these separate locals describe separate
connections and can be internally correct. Once REQs and sends share a
connection, independently retaining those same connection-level facts in each
operation would create multiple authorities for one session.

Connection authentication progress and the eligibility of a particular REQ or
send are also different facts. A shared connection can change authentication
state without authorizing every dependent operation to replay its payload.
Combining the existing loops mechanically would blur that distinction.

## Responsibility correction

The connection owner retains connection identity, challenge progress, expected
AUTH reply identity, and established authentication state. Operation owners
retain their own waiting/resumption/completion state and compatibility needs.
They observe connection changes and decide only their own next transition.

Account availability and signing still belong to Accounts and its signer
boundary. A pool must not select an arbitrary current account and silently
change another consumer's identity. The shared-resource compatibility contract
must state when claims may use the same authenticated session.

This is a responsibility separation inside Relays, not a proposal for another
app-facing authentication manager or a second copy of account state.

An arbitrary injected `AuthenticationPolicy` must not become shareable by relay
URL or `required_account: None`. Start sharing only where non-authentication or
compatible consent is explicitly known; otherwise isolate the session while still
using the one connection-owner implementation. General authenticated pooling
requires a concrete pre-sharing consent contract. This is a safety boundary,
not permission to retain duplicate operation-local AUTH authorities indefinitely.

Execution: [milestone 1](../resource-demand-plan.md#first-executable-slice).
Preserve operation-specific eligibility and terminal outcomes when session
readiness wakes several dependents; connection readiness is never a global replay.

## Closure criteria

- Read and send claims on a shared compatible connection observe one
  authoritative connection authentication lifecycle.
- Late signer completions and AUTH replies from an old connection attempt
  cannot authenticate its replacement or resume obsolete work.
- Expected AUTH identity is installed before transmission can receive a reply.
- Repeated authentication/readiness wakes cannot replay completed operations;
  only eligible waiting work resumes under its own operation policy.
- Incompatible identity requirements do not silently share or switch a session
  in a way that changes another consumer's behavior.
- An opaque/custom policy is not treated as a non-authenticating one. Read/send
  compatibility is determined before one consumer's identity can affect another.
- Existing isolated read/send authentication tests remain valid, and shared
  connection tests exercise their interaction rather than only a common helper.

## Peer finding and verified correction

The connection owner now contains one AUTH exchange; operations retain only their
own eligibility. Review reproduced this lost-resumption interleaving:

```text
original REQ/EVENT write completion held
  -> auth-required response suspends operation
  -> AUTH succeeds while original write remains pending
  -> original write completes and clears suspension
  -> required post-AUTH REQ/EVENT is never written
```

Read incorrectly appeared Receiving; send waited for a reply until timeout.
The initial 31 passing relay tests did not exercise this success ordering.
`OperationWrite` now carries the suspension generation it can resolve. Completion
of an older write cannot discharge a newer resumption requirement. Controlled
public transport/signing regressions failed before and pass after the correction
for both read and send, including a second rejection during replay. AUTH identity
still installs before writing; no second authentication owner was added.
The committed slice passes 35 relay tests and focused gates recorded in the
[plan](../resource-demand-plan.md#shared-connections-verified-first-slice).
