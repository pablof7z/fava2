use fava::*;

fn main() {
    // The `use` above is not enough: naming the crate is what links it, and this line is what
    // registers the kind-10009 applier the saved-list writes below need.
    let fava = Fava::builder().with_simple_groups().build().unwrap();

    let group_a = SimpleGroup::new("group1", ["wss://relay1"]).unwrap();
    let group_b = SimpleGroup::new("group2", ["wss://relay2"]).unwrap();

    // Chat messages in one group. Opens synchronously; only changed() waits.
    let chat = fava
        .observe(
            group_a
                .events(Query::events().kinds([Kind::from(9_u16)]).unwrap())
                .unwrap(),
        )
        .unwrap();

    // Relay-authored group state, same group, separate query.
    let meta = fava
        .observe(
            group_a
                .meta_events([SimpleGroupStateEventKind::Metadata])
                .unwrap(),
        )
        .unwrap();

    // One event that exists in both groups. Each .simple_group() adds that group's h tag and
    // appends its relays to the builder's route, so no .to() is needed.
    fava.publish(
        EventBuilder::new(Kind::from(9_u16))
            .content("hello")
            .simple_group(&group_a)
            .unwrap()
            .simple_group(&group_b)
            .unwrap(),
    )
    .unwrap();

    // Lifecycle. No kind numbers, no h tags written by hand, no author argument.
    fava.to(group_a.relays())
        .unwrap()
        .publish(fava_simple_groups::create_group(&group_a).unwrap())
        .unwrap();
    fava.to(group_a.relays())
        .unwrap()
        .publish(fava_simple_groups::invite(&group_a, bob).unwrap())
        .unwrap();
    fava.to(group_a.relays())
        .unwrap()
        .publish(fava_simple_groups::put_user(&group_a, bob).unwrap())
        .unwrap();

    // The user's own kind-10009 list, read and written.
    let saved = fava.observe(saved_group_lists([me])).unwrap();
    fava.publish(fava_simple_groups::save_simple_group(&group_a).unwrap())
        .unwrap();
    fava.publish(fava_simple_groups::rename_saved_simple_group(&group_a, "Engineering").unwrap())
        .unwrap();
    fava.publish(fava_simple_groups::save_relay(relay2).unwrap())
        .unwrap();
    fava.publish(fava_simple_groups::remove_saved_simple_group(&group_b).unwrap())
        .unwrap();

    // Which groups this key already runs or belongs to, off kinds 39001/39002.
    let admin_of = fava
        .observe(simple_groups_where_admin([me]).unwrap())
        .unwrap();
    let member_of = fava
        .observe(simple_groups_where_member([me]).unwrap())
        .unwrap();

    render(chat.current(), meta.current(), saved.current(), admin_of.current(), member_of.current());
}
