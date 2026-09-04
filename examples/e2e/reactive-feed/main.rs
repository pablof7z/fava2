use fava::*;

// Architecture target only: the runtime query plan is not implemented yet.

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fava = Fava::new();

    let groups = simple_groups::bookmarked_by(follows::followed_by(CurrentAccount::key()));
    let states: Query<SimpleGroupState> = simple_groups::state_of(groups);
    let subscription = fava.subscribe(states);

    render(subscription.current());
    loop {
        subscription.changed().await;
        render(subscription.current());
    }
}

fn render(state: SubscriptionState<SimpleGroupState>) {
    for group in state.result.iter() {
        println!("{} at {}", group.id(), group.relay());
        if let Some(metadata) = group.metadata() {
            println!("{}", metadata.name().unwrap_or("unnamed"));
        }
    }
}
