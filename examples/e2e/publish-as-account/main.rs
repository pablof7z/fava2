use fava::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let relay = RelayUrl::parse("wss://relay.example")?;
    let alice_signer = LocalSigner::new("nsec1…")?;
    let bob_signer = LocalSigner::new("nsec1…")?;

    let fava = Fava::new(/* owners */);
    let alice = fava.log_in(alice_signer).await?;
    let bob = fava.log_in(bob_signer).await?;
    fava.switch_account(alice);

    let alice_note = fava
        .to([relay.clone()])
        .publish(EventBuilder::new(Kind::TextNote).content("gm"))
        .await?;

    let bob_note = fava
        .with_account(bob)
        .to([relay.clone()])
        .publish(EventBuilder::new(Kind::TextNote).content("gm from bob"))
        .await?;

    let signed = fava
        .with_account(bob)
        .sign(EventBuilder::new(Kind::TextNote).content("signed first"))
        .await?;

    let bob_signed_note = fava.to([relay.clone()]).publish(signed).await?;

    // Signed elsewhere; its author was never added to Accounts.
    let externally_signed: Event = receive_signed_event().await?;
    let foreign_note = fava.to([relay]).publish(externally_signed).await?;

    render(
        alice_note.current(),
        bob_note.current(),
        bob_signed_note.current(),
        foreign_note.current(),
    );
    Ok(())
}
