# Live reads cannot turn separate writes into one change

**Confirmed limit on a documented claim.** The live-value spec says a derived read never mixes
old and new inputs. The implementation checks the input revisions before and after computing and
retries if they changed during that read. If two independent producers change one after the
other, a read between those changes can see the first new value and the second old value, with
both stable during the read. The API's account example uses one shared producer and is consistent
with the actual behavior.
[General promise](../../docs/specs/live-values.md#L445) ·
[Read and retry](../../crates/fava-live/src/derived.rs#L163) ·
[Example with a common input](../../crates/fava-live/src/derived.rs#L305)

**Advice.** Describe the promise as one coherent read of the producer states available together,
including shared inputs. For facts that must change together, give their owner one value to
replace. A generic live view has no knowledge of independent business changes that should have
been grouped. This concerns principle II.
