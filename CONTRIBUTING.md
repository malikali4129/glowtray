# Contributing

Use the Windows MSVC toolchain and the locked dependencies. Run `cargo fmt --check` and `cargo test --locked --release` before opening a pull request. Include a screenshot for visible UI changes. State which hardware you tested and use synthetic devices or sample addresses in fixtures.

Keep credentials and device identifiers out of changes. When changing the voice runtime, update its notices, verify the checksums, and test a clean package with the new dependencies.
