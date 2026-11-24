# The warm scroll test depends on another test's process memory

**Confirmed proof dependency.** The first scroll test chooses a directory and leaves its name in a
static variable in the XCTest process. The second test reads that variable and skips if it is
empty. Running the warm case alone or in a fresh runner cannot recreate its starting point. Even
in the same process, the cold test can report that it failed to reach the required row count and
leave a directory the second test still treats as the warm input. The targeted screen interactions
measure valid app behavior only to the extent their warm starting state exists.
[Cold and warm test entry points](../../../../examples/fava-showcase/ios/UITests/ScrollUITests.swift#L111-L126) ·
[Paging shortfall handling](../../../../examples/fava-showcase/ios/UITests/ScrollUITests.swift#L50-L77) ·
[Documented warm run](../../../../docs/specs/swift-bindings.md#L1263-L1282)

**Keep or cut.** Have the proof setup explicitly own the warm directory and record how much it
contains. An independently selected warm run can then prepare its own data or use an explicit
successful cold run. Keep the cold and warm measurement reports separate without relying on
test ordering or adding app behavior for the harness.
