## 1. Superseded codec cleanup

- [ ] 1.1 After `separate-relay-event-ownership` replaces the codec, verify retained
  publications contain only destination URLs and relay answers and no source,
  test, helper, or document accepts router-reason data.
- [ ] 1.2 Verify a former-layout fixture, including any reason-bearing variant, is
  refused without byte modification and without a legacy decoder.
- [ ] 1.3 Run publication Cargo/Bazel suites and strict OpenSpec validation, then
  archive in dependency order.
