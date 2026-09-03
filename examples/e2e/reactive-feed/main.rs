use fava::*;

// "all chat messages of all groups the people I follow have in their 1009"

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fava = Fava::new();

    // Root: whoever is logged in right now. Changing account rerooots everything below.
    let mut mine = fava.observe(follow_list([$current.pubkey]))?;

    // HOLE: the corpus names the model (live ValueSet<PublicKey>) but no call that
    // produces one from an open observation. Decoding is FollowList::from_event(..)?.follows().
    let follows: ValueSet<PublicKey> = /* live set fed by `mine` */;

    // Their kind-10009 saved-group lists.
    let mut lists = fava.observe(
        Query::events()
            .kinds([Kind::from(10_009_u16)])?
            .authors(follows)
    )?;

    // HOLE: same shape as above, over the `h` values carried by those lists.
    let groups: ValueSet<String> = /* live set fed by `lists` */;

    let mut feed = fava.observe(
        Query::events()
            .kinds([Kind::from(9_u16)])?
            .tag_values('h', groups)
    )?;

    render(feed.current());
    while let Ok(snapshot) = feed.changed().await {
        render(snapshot);
    }

    Ok(())
}

fn render(snapshot: &QuerySnapshot) {
    for record in &snapshot.events {
        println!(
            "{} seen on {} relay(s)",
            record.event().id,
            record.relay_occurrences().len()
        );
    }
}
