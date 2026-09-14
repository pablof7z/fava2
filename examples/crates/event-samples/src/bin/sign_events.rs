fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let options = event_samples::SignOptions::parse(std::env::args().skip(1))?;
    let report = event_samples::sign_events(&options)?;
    println!(
        "signed events={} authors={} bytes={} out={}",
        report.events,
        report.authors,
        report.bytes,
        options.out.display()
    );
    Ok(())
}
