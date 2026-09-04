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
                // Every delivery is qualified by relay and exact event id.
                // Their current terminality never implies global completion.
                render_publication(publication.current());
            }
            _ = route.changed() => {
                // Settled is current routing knowledge, not a closed destination set.
                render_route(route.current());
            }
        }
    }
}
