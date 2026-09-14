use std::sync::Arc;
use std::time::Duration;

use fava_transport_websocket::WebSocketTransport;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let options = event_samples::FetchOptions::parse(std::env::args().skip(1))?;
    let report = event_samples::fetch_events(
        Arc::new(WebSocketTransport::new()),
        event_samples::DEFAULT_RELAYS
            .iter()
            .map(|url| url.parse())
            .collect::<Result<Vec<_>, _>>()?,
        &options.out,
        options.limit,
        Duration::from_secs(15 * 60),
    )
    .await?;
    println!(
        "fetched events={} bytes={} timed_out={} out={}",
        report.total,
        report.bytes,
        report.timed_out,
        options.out.display()
    );
    for relay in report.relays {
        println!(
            "relay={} events={} outcome={}",
            relay.url, relay.events, relay.outcome
        );
    }
    Ok(())
}
