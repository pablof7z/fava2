use fava::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let group_a = SimpleGroup::new("group1", relay1);
    let group_b = SimpleGroup::new("group2", relay2);

    let chat = fava.subscribe(simple_groups::events_in(
        [group_a.clone()],
        Query::events().kinds([9]),
    ));
    let state = fava.subscribe(simple_groups::state_of([group_a.clone()]));

    fava.publish(
        EventBuilder::note("hello")
            .simple_group(&group_a)
            .simple_group(&group_b),
    )
    .await?;

    fava.publish(simple_groups::create_invite(&group_a, "invite-code"))
        .await?;
    fava.publish(simple_groups::put_users(
        &group_a,
        [GroupUser::new(bob, ["member"])],
    ))
    .await?;

    let saved = fava.subscribe(simple_groups::saved_by(CurrentAccount::key()));

    render(chat.current(), state.current(), saved.current());

    loop {
        tokio::select! {
            _ = chat.changed() => render_chat(chat.current()),
            _ = state.changed() => render_state(state.current()),
            _ = saved.changed() => render_saved(saved.current()),
        }
    }
}
