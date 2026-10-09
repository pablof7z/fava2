//! Which source produced a result.
//!
//! Every report carries the content hash of each file that makes up the
//! measured path, including the two taken from the product crate, plus
//! the commit the run was made from. Two reports with the same hashes
//! came from the same code; two with different hashes did not, and the
//! difference is findable.

/// FNV-1a over the file's bytes. Not a cryptographic hash: it only has
/// to tell two versions of a file apart and be reproducible anywhere.
fn hash(text: &str) -> String {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        value ^= u64::from(*byte);
        value = value.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{value:016x}")
}

const SOURCES: [(&str, &str); 5] = [
    ("src/main.rs", include_str!("main.rs")),
    ("src/run.rs", include_str!("run.rs")),
    ("src/metrics.rs", include_str!("metrics.rs")),
    (
        "crates/fava-events/src/matcher.rs",
        include_str!("../../../crates/fava-events/src/matcher.rs"),
    ),
    (
        "crates/fava-events/tests/support/workload.rs",
        include_str!("../../../crates/fava-events/tests/support/workload.rs"),
    ),
];

fn git(arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(arguments)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())
        .flatten()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

pub fn source() -> serde_json::Value {
    let files: serde_json::Map<String, serde_json::Value> = SOURCES
        .iter()
        .map(|(path, text)| ((*path).to_owned(), serde_json::Value::from(hash(text))))
        .collect();
    let combined = hash(
        &SOURCES
            .iter()
            .map(|(_, text)| hash(text))
            .collect::<Vec<_>>()
            .join(""),
    );
    serde_json::json!({
        "measured_path_hash": combined,
        "files": files,
        "git_commit": git(&["rev-parse", "HEAD"]),
        "git_branch": git(&["rev-parse", "--abbrev-ref", "HEAD"]),
        "git_dirty": git(&["status", "--porcelain"]).is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_changes_the_measured_path_hash() {
        assert_ne!(hash("a"), hash("b"));
        assert_eq!(hash("a"), hash("a"));
        let value = source();
        assert_eq!(value["files"].as_object().unwrap().len(), SOURCES.len());
        assert_eq!(value["measured_path_hash"].as_str().unwrap().len(), 16);
    }
}
