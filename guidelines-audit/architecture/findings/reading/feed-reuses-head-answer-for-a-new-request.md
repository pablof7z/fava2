# A feed can use a previous connection's last event for a new answer

**Confirmed from source.** The feed retains a head answer by head and relay URL. It resets it
only when the request's filters differ. When the connection ends, `fava-relay` resets request
progress and sends the request again. If the new answer is empty and reaches EOSE, the feed marks
it resolved and leaves the previous answer's last event in place because the filter set is
unchanged. A later page starts from that older answer even though the current request returned
none. A relay leaving the head's requests clears its pages and wants, but does not remove its
saved head answer. Returning with the same filters can reuse it and a live head's answer map can
retain entries for relays it no longer asks.
[Relay reset](../../../../crates/fava-relay/src/requests.rs#L621-L667) ·
[Head answer and EOSE](../../../../crates/fava-feed/src/lib.rs#L663-L721) ·
[Cursor](../../../../crates/fava-feed/src/lib.rs#L747-L777) ·
[Relay reconciliation](../../../../crates/fava-feed/src/lib.rs#L1113-L1133) ·
[What resets an answer](../../../../crates/fava-feed/src/lib.rs#L1294-L1315)

If a relay's first answer ended at time 90 and its next connection returns only EOSE, the
same filter can keep time 90 even though this request had no last event. The spec ties the
cursor to the event preceding the current EOSE. The audit did not find a focused reproduction
for this empty-reconnect case. [Current-answer rule](../../../../docs/specs/feed.md#L226-L249)

**Advice.** Keep the feed's interpretation of an answer in `fava-feed`. Tie the record to
the request and connection it belongs to, using the relay owner's existing facts or events if
possible. Clear the old head answer when the relay leaves. Specify explicitly which history
the feed should retain through reconnection before choosing any new interface.
