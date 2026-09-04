use fava::*;

struct AskUser {
    account: PublicKey,
}

impl AuthenticationPolicy for AskUser {
    async fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecision {
        let account = challenge.required_account.unwrap_or(self.account);
        if ask_user(challenge.relay, challenge.text, account).await {
            AuthenticationDecision::Authenticate { account }
        } else {
            AuthenticationDecision::Decline
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let relay = RelayUrl::parse("wss://relay.example")?;
    let bob_signer = LocalSigner::new("nsec1…")?;
    let bob = bob_signer.public_key().await?;

    let fava = Fava::new(/* owners */)
        .router(AppRelays::new([relay.clone()]))
        .authentication_policy(AskUser { account: bob });
    fava.log_in(bob_signer).await?;

    let notes = fava.subscribe(
        Query::events()
            .kinds([1])
            .from([relay.clone()]),
    );
    let publication = fava
        .with_account(bob)
        .publish(EventBuilder::new(1).content("gm"))
        .await?;
    let relay_state = fava.relay(relay);

    render(
        notes.current(),
        publication.current(),
        relay_state.current(),
    );

    loop {
        tokio::select! {
            _ = notes.changed() => render_notes(notes.current()),
            _ = publication.changed() => render_publication(publication.current()),
            _ = relay_state.changed() => render_relay(relay_state.current()),
        }
    }
}
