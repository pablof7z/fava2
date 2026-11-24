# The Swift scenario runner accepts tables it never checks

**Reproduced with a temporary feature copy.** The parser collects a table on any scenario step.
Only the `their filters are:` step consumes those rows. Appending an unsupported table to the
last canonical step still produced `4/4 scenarios passed; 35 steps passed`. The extra rows did
not change any assertion or produce the documented unsupported-syntax error. The canonical
feature uses the supported table on its intended step and both runners passed it.
[Table parser](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L48-L79) ·
[Step dispatch and only table reader](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L118-L205) ·
[Runner promise](../../../../spikes/native-relay-contract/README.md#L48-L59)

The temporary feature added these rows immediately under `Then relay1 receives exactly one CLOSE
for each request`, without changing the step text:

```gherkin
      | expected_close_order |
      | bob-before-alice     |
```

**Keep or cut.** Keep the deliberately small runner. Require each supported step to consume the
kind of input it accepts and reject tables on other steps. This keeps a green run from hiding
unhandled additions to the shared text without creating a general Gherkin implementation.
