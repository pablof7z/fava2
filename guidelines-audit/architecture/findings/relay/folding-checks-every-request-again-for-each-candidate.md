# Folding checks every request again for each candidate

**Confirmed repeated work.** When `fava-relay` considers combining several wire requests,
`start_folds` walks every request. It first copies every request's holder IDs into a temporary
vector to decide if there is one holder. For each eligible request, `foldable` then calls
`in_fold`, which walks every request again to find out if that candidate is already being
replaced. With many eligible requests and no replacement in progress, the outer and inner walks
each visit the full list. This work runs after placing and releasing demand as well as on relay
answers. The audit has no timing measurement for it.
[Eligibility lookup](../../../../crates/fava-relay/src/requests.rs#L423-L442) ·
[Candidate pass](../../../../crates/fava-relay/src/requests.rs#L514-L542) ·
[Demand-change and relay-answer callers](../../../../crates/fava-relay/src/requests.rs#L299-L319) ·
[Relay-answer caller](../../../../crates/fava-relay/src/requests.rs#L448-L477)

**Advice.** Let one pass read the existing replacement membership for that pass, and inspect
holder count without copying the IDs. Keep the existing sole-holder and completed-answer rules.
Use a measured sustained request workload before changing when folds run or introducing a
second persistent index.
