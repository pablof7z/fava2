#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn relays_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("relays");
    support::against_the_fixture(
        "ordinary",
        "relays",
        "relays.txt",
        &["relay={relay}", &cache],
    );
}

#[test]
fn traffic_shows_incremental_backfill_and_folding_in_callback_order() {
    let setup = support::script("relays", "traffic.fava");
    let steps = support::script("relays", "traffic.txt");
    let run = support::against_the_fixture_text(
        "ordinary",
        "raw traffic",
        &format!("{setup}\n{steps}"),
        &["relay={relay}"],
    );
    assert_traffic(&run.stdout);
}

/// The retained JSON transcript is the evidence; the independently printed sequence numbers
/// prove that the console showed every retained callback in the same order.
fn assert_traffic(stdout: &str) {
    use serde_json::{Value, json};

    let transcript = stdout
        .lines()
        .find(|line| line.starts_with("[{") && line.contains("\"sequence\""))
        .expect("the script prints its complete traffic entries");
    let entries: Vec<Value> = serde_json::from_str(transcript).unwrap();
    assert!(!entries.is_empty());
    let expected: Vec<_> = (1..=entries.len()).collect();
    let retained: Vec<_> = entries
        .iter()
        .map(|entry| entry["sequence"].as_u64().unwrap() as usize)
        .collect();
    assert_eq!(retained, expected);
    let printed: Vec<_> = stdout
        .lines()
        .filter_map(|line| {
            let (number, rest) = line.split_once(' ')?;
            (rest.starts_with(['→', '←', '✓', '✕']))
                .then(|| number.parse::<usize>().ok())
                .flatten()
        })
        .collect();
    assert_eq!(
        printed, expected,
        "every callback prints once, in capture order"
    );

    let frames: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let raw = entry["raw"].as_str()?;
            Some((
                entry["sequence"].as_u64().unwrap(),
                entry["direction"].as_str().unwrap(),
                serde_json::from_str::<Value>(raw).unwrap(),
            ))
        })
        .collect();
    let requests: Vec<_> = frames
        .iter()
        .filter(|(_, direction, frame)| {
            *direction == "sending" && frame[0] == "REQ" && frame[2]["kinds"] == json!([1])
        })
        .collect();
    assert_eq!(
        requests.len(),
        3,
        "initial, delta backfill, then union: {transcript}"
    );
    let [initial, delta, union] = requests.as_slice() else {
        unreachable!()
    };
    assert_eq!(initial.2[2]["#e"].as_array().unwrap().len(), 1);
    assert_eq!(delta.2[2]["#e"].as_array().unwrap().len(), 1);
    assert_ne!(initial.2[2]["#e"], delta.2[2]["#e"]);
    assert_eq!(union.2[2]["#e"].as_array().unwrap().len(), 2);
    assert!(initial.2[2].get("limit").is_none());
    assert!(delta.2[2].get("limit").is_none());
    assert_eq!(union.2[2]["limit"], 1);
    assert_ne!(initial.2[1], union.2[1]);
    assert_ne!(delta.2[1], union.2[1]);

    let eose = |id: &Value| {
        frames
            .iter()
            .find(|(_, direction, frame)| {
                *direction == "received" && frame[0] == "EOSE" && frame[1] == *id
            })
            .map(|frame| frame.0)
            .expect("every backfill and the union receive EOSE")
    };
    assert!(eose(&initial.2[1]) < delta.0);
    assert!(eose(&delta.2[1]) < union.0);
    let union_eose = eose(&union.2[1]);
    for old in [initial, delta] {
        let closed = frames
            .iter()
            .find(|(_, direction, frame)| {
                *direction == "sending" && frame[0] == "CLOSE" && frame[1] == old.2[1]
            })
            .expect("both old subscriptions close");
        assert!(closed.0 > union_eose, "old REQs stay until union EOSE");
    }
    for content in ["A: stored before subscribing", "B: backfill me when added"] {
        assert!(
            frames.iter().any(|(_, direction, frame)| {
                *direction == "received" && frame[0] == "EVENT" && frame[2]["content"] == content
            }),
            "stored note must actually arrive from the relay: {content}"
        );
    }
}
