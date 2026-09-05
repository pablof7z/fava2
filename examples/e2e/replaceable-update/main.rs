use fava::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let relay = RelayUrl::parse("wss://relay.example")?;
    let follow_lists =
        fava.subscribe(follows::follow_list(CurrentAccount::key()).from([relay.clone()]));

    let current = follow_lists.current().result[0].clone();
    let update = follows::add(current.record(), bob);
    let publication = fava
        .with_account(current.record().event().pubkey)
        .to([relay])
        .publish(update)
        .await?;

    receive_newer_follow_list().await?;
    render(follow_lists.current(), publication.current());
    Ok(())
}
