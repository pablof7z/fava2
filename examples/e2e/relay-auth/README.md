# NIP-42: policy, deferred approval, and a parked publish

The app hands fava one authentication policy at build time. A relay asks who the client is;
fava calls the policy; the policy says "ask the person" and returns `Defer`. The app renders
its own prompt, the human says yes, the app answers. The publish that hit `auth-required`
never retried and never gave up — it was parked on that connection's authentication state, and
it resumes the moment the state moves. `observe` and `publish` know nothing about NIP-42.

## The API

```rust
// One policy for the whole client. Two equivalent spellings — he asked whether they were the
// same thing (41179) and kept both.
let fava = Fava::builder()
    .transport(transport.clone())
    .authentication_policy(Arc::new(ApprovedRelays { approved }))
    .build()?;

let fava = Fava::builder()
    .transport(transport.clone())
    .authentication_policy(policy_fn(|d| d.connection.relay.host() == Some("relay.damus.io")))
    .build()?;

pub trait AuthenticationPolicy: Send + Sync {
    fn decide(&self, demand: &AuthenticationDemand) -> AuthenticationDecision;
}

pub struct AuthenticationDemand {
    pub connection: RelaySessionIdentity,
    pub challenge: Challenge,
}

pub enum AuthenticationDecision {
    Authenticate { as_of: PublicKey },   // policy names the account
    Decline,
    Defer,                               // the app will answer later
}

// The transport announces the connection that is asking. No poll, no mailbox to drain.
fn authentication_requests(&self) -> broadcast::Receiver<Arc<dyn RelaySession>>;

// Answering a deferred demand names the connection, not a minted id.
authenticator.answer(connection, AuthenticationDecision::Authenticate { as_of: alice })

// Two plain axes, per connection, on a watch channel.
pub struct Connection {
    pub identity: RelaySessionIdentity,
    pub connectivity: Connectivity,   // Disconnected | Connecting | Connected
    pub authentication: Authentication,
}
pub enum Authentication {
    None,
    Requested      { challenge: String },
    Authenticating { as_of: PublicKey },
    Authenticated  { as_of: PublicKey },
    Declined,
    Failed         { reason: BoundedText },
}
fn connection(&self) -> watch::Receiver<Connection>;

// The publish outcome carries no authentication facts.
pub enum PublishingStatus { Pending, Attempting, Accepted, Rejected, Failed }
```

## Why it looks like this

The policy is the prompt. "About rendering the prompt; that's what the auth policy should do,
isn't it? Fava….auth_policy( some callback the app registers that gets called when a decision
is made)" (48009).

Nothing times out a parked publish. "The retry must NOT complete until there is a finality on
the decision; so the publish on that relay shouldn't advance unti there's either a reject or an
accept. There's no giving up because there's no retry because there's no decision." (48007)

It resumes on a signal, not a timer. "OH my fucking god!!! this should be SIGNALS! the
connection moved from a state where the authentication was requested to a point where the
authentication is either rejected by the policy or accepted by the policy […] the publishing
resumes because the connection moved on to the state it wanted" (48265). And on the poll that
was there before: "why on fucking eatth is there a poll involved????!" (50186). He named the
transport method himself: "authentication_requests 👍" (50354).

Two axes, his own list: "actually perhaps this should just be two different states at the relay
level: connectivity status: DISCONNECTED / CONNECTING / CONNECTED […] authentication status:
requested / rejected / authenticating / authenticated" (49374), under his matching rule that a
publish "would try to go and find a relay1.com with state equal or below authenticated(bob) and,
because none is found […] would create a new connection" (49363).

Publishing and authentication are different facts. "Authentication denied is not a valid state
of relay delivery outcome […] Retryable is not a state, it's the lack of finality" (48031), and
"observe/publish shouldn't need to know anything about authentication, they just need to know i
they tried to do something and it was stopped/limited by authentication" (50847).

No guard on a stale answer: "what if we send auth to a wrong relay? who cares? this should
simply not have any protection whatsoever" (55946).

Two namings resolved against the brief, later winning: `PublishingStatus`, not
`PublishingResult` — 48031 floats `PublishingResult`, 48550 overrides it ("why is it not just
PublishingStatus or something like that?"). And `authenticator.subscribe()`, a `watch<u64>`
revision counter, is dead — "so it can be deleted?" (52490), after he rejected the reasons for
keeping it.

## Open

- **How the app gets the authenticator.** Every `answer` call in the dump is on a bare
  `authenticator` binding (47942, 49604). No utterance says where an application obtains it —
  `fava.authenticator()` in `main.rs` is a placeholder, not a recovered shape.
- **`authenticator.pending()`.** His accepted collapse deletes it outright (49610, in the block
  he answered "is this a lot cleaner" / "I'm ready to move forward" to, 49645, 49698). It
  reappears later as a thin wrapper over the transport (52394). The corpus does not settle
  whether an app can ask "what is asking right now" or only subscribe to
  `authentication_requests` and miss anything that asked before it subscribed.
- **Sync vs async.** `observe` is sync-open (only `changed().await` waits), while every sketch
  of `answer` is `async fn`. He never reconciled the two.
- **`Declined` / `Failed` reaching the app.** He says a parked publish goes to `Failed` when
  authentication does not happen (48265), but no utterance shows how the app reads *which* of
  the two happened off a `PublishingStatus::Failed`.
- **`Connection.identity` / `RelaySessionIdentity` shape.** Agent-written throughout; he pushed
  back on `generation`/`cone` vocabulary (46473) but never wrote this struct himself.
- **Multiple relays deferring at once.** Every sketch, his and the agent's, is one relay.
