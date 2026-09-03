use fava::*;

fn main() {
    let fava = Fava::new();

    fava.session().select_account(alice).unwrap();

    // Signs with alice, goes out on alice's connection. Nothing names her.
    fava.publish(EventBuilder::new(Kind::TextNote).content("gm"))
        .unwrap();

    // Same note, but bob signs it and it rides bob's connection.
    fava.with_account(bob)
        .publish(EventBuilder::new(Kind::TextNote).content("gm from bob"))
        .unwrap();

    // Bob's event, alice's connection: the acting account and the author split.
    let evt = fava
        .with_account(bob)
        .sign(EventBuilder::new(Kind::TextNote).content("bob speaking, alice carrying"))
        .unwrap();
    fava.publish(evt).unwrap();

    // A reply, tagged from the observed event itself.
    let record = fava.observe(Query::events().kinds([Kind::TextNote])).unwrap();
    let parent = record.first();
    fava.publish(
        EventBuilder::new(Kind::TextNote)
            .content("agreed")
            .tag(&parent.event, "reply")
            .tag(parent.event.author)
            .tag(["client", "publish-as-account"]),
    )
    .unwrap();

    // Explicit destination for one call.
    fava.with_account(alice)
        .to([relay1])
        .unwrap()
        .publish(EventBuilder::new(Kind::TextNote).content("only here"))
        .unwrap();

    // A builder that already carries its route needs no .to().
    fava.publish(
        EventBuilder::new(Kind::TextNote)
            .content("routed by the builder")
            .publish_to(relay1),
    )
    .unwrap();

    // Protocol crates hand back builders; fava is the only door out.
    fava.publish(fava_nip02::follow(alice).unwrap()).unwrap();
    fava.publish(fava_bookmarks::add(&parent.event).unwrap())
        .unwrap();

    // Logged out, a publish is refused rather than unsigned.
    fava.session().clear_current_account().unwrap();
    assert!(matches!(
        fava.publish(EventBuilder::new(Kind::TextNote).content("gm")),
        Err(PublishError::MissingAuthor)
    ));
}
