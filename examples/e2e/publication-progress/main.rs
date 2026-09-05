use fava::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let note = EventBuilder::new(1).content("exact progress");
    let publication = fava.publish(note).await?;
    let route = publication
        .route()
        .expect("implicit publication has a Route");

    render(publication.current(), route.current());

    loop {
        tokio::select! {
            _ = publication.changed() => {
                let state = publication.current();
                if let PublicationsCondition::Failed(failure) = &state.condition {
                    render_publications_failure(failure);
                    return Ok(());
                }
                // Routed work remains nonterminal even when every current
                // relay has an exact terminal outcome.
                render_publication(state);
            }
            _ = route.changed() => {
                // Settled is current routing knowledge, not a closed destination set.
                render_route(route.current());
            }
        }
    }
}

async fn watch_fixed(publication: &Publication) {
    loop {
        let state = publication.current();
        if let PublicationsCondition::Failed(failure) = &state.condition {
            render_publications_failure(failure);
            return;
        }
        if state.is_terminal() {
            // Terminal refusal or stop remains distinct from complete relay acceptance.
            render_fixed(state.all_destinations_accepted(), state);
            return;
        }
        publication.changed().await;
    }
}
