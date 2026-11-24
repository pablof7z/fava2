# The corrupt key test writes outside the path the app reads

**Confirmed source mismatch.** `freshDirectory()` returns a relative name. The corrupt-key test
creates a directory and writes bytes using that name directly on the test runner. The app resolves
the same name relative to its own Application Support directory. A relative test-runner write does
not put bytes in the app's file. The two processes can have different working directories and
containers. This test cannot currently establish from its setup that it exercises the intended
corrupt file. It was not rerun on an Apple device or simulator in this review.
[Test launcher and directory naming](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L11-L20) ·
[Corrupt fixture writer](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L153-L166) ·
[App path and read](../../../../examples/fava-showcase/ios/Sources/ShowcaseApp.swift#L13-L40)

**Keep or cut.** Make test setup actually write the corrupt fixture through the app's existing
directory owner. Use one known app directory across the preparation and launch. Keep the public
behavior under test: no saved key starts read-only without a failure message, while a corrupt
saved key gives an explanation. The test setup belongs to the showcase proof, not library key
loading.
