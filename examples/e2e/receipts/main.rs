use fava::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::Path::new("./receipts-example");
    let fava = Fava::open(dir)?;
    let saved = dir.join("last-receipt");

    // Second run: the first was SIGKILLed between publish and settlement.
    if let Ok(id) = std::fs::read_to_string(&saved) {
        let id: ReceiptId = id.trim().parse()?;
        let mut changes = fava.receipt_changes();
        let mut receipt = fava.receipt(id)?.expect("the write store kept it across the kill");

        while receipt.outcome == ReceiptOutcome::Open {
            match changes.recv().await {
                // Two receipts share this channel, so filter for ours.
                Ok((changed, Some(next))) if changed == id => receipt = next,
                Ok(_) => {}
                // Lagged or closed: the store is the truth, the channel only a prompt.
                Err(_) => receipt = fava.receipt(id)?.expect("still there"),
            }
        }

        println!("recovered {id:?} -> {:?}", receipt.outcome);
        return Ok(());
    }

    let write = fava.publish(EventBuilder::new(Kind::from_u16(1)).content("settled or not"))?;
    std::fs::write(&saved, write.receipt()?.receipt_id.to_string())?;

    // publish returned on durable acceptance; the connections open after.
    assert_eq!(write.receipt()?.outcome, ReceiptOutcome::Open);

    // Success means every destination said yes. ack=0/rejected=2 does not pass.
    let receipt = write.settled(all_acknowledged()).await?;
    println!(
        "acked {} of {}",
        receipt.acknowledged,
        receipt.desired_destinations.len()
    );

    // The other question: what happened, rejections and exhaustion included.
    let fate = write.settled(all_terminal()).await?;
    println!("{:?}", fate.outcome);

    std::fs::remove_file(&saved)?;
    Ok(())
}
