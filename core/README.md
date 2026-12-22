# Pulse core

Run `cargo fmt --check`, `cargo build --locked`, `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked` here with stable Rust (edition 2024). Commit the workspace lockfile.
The Swift package and release scripts do not depend on Cargo.

Build checks the workspace on Linux, Windows and macOS. For a temporary branch,
use `gh workflow run ci.yml --ref <branch> -f core_only=true` to run just the core checks.

`pulse-model` mirrors Swift's `ProviderUsage` and `UsageWindow`. Pass the clock
and the local day function explicitly. Serialize dates at UTC millisecond precision.
Keep formatted balance text in the shell: `hasBalance` preserves the presence of
Swift's display value, independently of the optional numeric amounts.

`pulse-platform` defines the platform interfaces and their offline implementations.
Create one `MemoryMemo` per scenario. Always call `finish()` on both replay
tapes after a fetch, even on a failed reading. A mismatch is sticky and is
reported by position and field only; never print a request or response.

`cargo run --locked --bin pulse-core -- parity` runs the same offline scenarios as
`cargo test`. Run `PULSE_PARITY=check swift test --filter ParityExport` from
the repository root on macOS to check their Swift origin. Only the Swift test
with `PULSE_PARITY=export` may write results. The Rust runner refuses missing
expectations, unknown providers and registered providers without scenarios.

## Integration coverage

All 85 providers have offline scenarios. `parity` checks the provider scenarios;
`cargo test --locked` also checks the engine and spend samples. Run
`rustfmt --edition 2024 --check crates/pulse-spend/src/readers/*.rs` separately
for modules registered through the reader macro. See the
[integration review](../Docs/rust-core/integration.md) for counts, known
differences and the routes that still need a platform implementation.

On macOS, `pulse-core --json` reads the saved Pulse preferences and last readings
from disk. It never polls providers, runs extensions or opens a credential store.
Use a temporary `HOME` with synthetic files for testing. See the
[JSON contract](../Docs/json-output.md). The Mac app still uses Swift.

For a separate Mac probe, run `./Scripts/rust-smoke.sh --self-test` from the
repository root. This builds the two binaries and exercises 12 providers with
synthetic logins, intercepted HTTP and temporary CLI tools. Only the account
owner should run the [live checks](../Docs/rust-core/smoke.md).

## Reference scenarios

| Provider | Swift coverage | Additional checks |
| --- | --- | --- |
| `moonshot` | All eight `MoonshotTests` methods | Redirects, outages, region changes, remembering a host before decoding |
| `liteLLM` | All nine `LiteLLMTests` methods, `DurationOverflowTests.liteLLM`, `ProviderProfileContractTests.stampsSourceScope` | Two-stage HTTP errors, absent identity, mixed valid and invalid budgets |

`swiftTests` maps each test to its inputs, including individual arguments spread
over several steps. Empty lists mark additional coverage. Gateway address and
billing rules also have Rust tests. Settings persistence, balance rings and cache
reconciliation are outside these provider reads.

The two providers share `profile_http` for bearer requests, status mapping and
key fingerprints. `gateway` checks typed addresses and scopes readings to the
server and key. The replay command does not have a live transport.
