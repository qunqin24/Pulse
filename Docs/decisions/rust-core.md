# A shared Rust core

**Status:** decided 2026-12-20; the first 50 providers pass parity (2026-12-20). On 2026-12-21 the maintainer simplified the plan to one parallel step and checking at the end, with the Mac switched as a whole rather than provider by provider. On 2027-01-02 the maintainer made the Rust core the Mac's default, with the switch back to Swift kept in Settings. **Evidence:** the maintainer's decision and a count of the code on `9f71b5b3`; nothing about Swift or Rust on Windows has been measured. The plan: [../rust-core/README.md](../rust-core/README.md).

Issue #98 asked for a Windows version. Pulse reads 85 providers, and most of that reading code (`Usage`, `Providers`, `Auth`, about 63,000 lines) imports only Foundation; the panel, settings and app shell (about 36,000 lines) are AppKit and SwiftUI and have no Windows counterpart. Whatever the route, the interface is written twice and the readers must exist once.

Three ways were weighed:

- **Split a `PulseCore` Swift target and compile it on Windows.** It keeps one language, but Swift's Foundation on Windows sends requests through libcurl, handles proxies and certificates differently, and has a small community. The riskiest part of the product would sit on the least tested toolchain.
- **Reimplement the readers for Windows.** Rejected: `Providers` took 174 commits in the 90 days before this, mostly following undocumented endpoints. A second copy drifts, and rules such as "Pulse does not invent percentages" and "spent only when the provider says so" would drift with it.
- **A Rust core used by both platforms (chosen).** Rust is first-class on Windows (HTTP, SQLite, DPAPI, Credential Manager), the readers stay single-sourced, and the Mac keeps its SwiftUI shell, calling the core through UniFFI.

What makes the rewrite safe is not the language but the check: Swift stays the source of truth until the Mac switches, and every scenario's expected result is produced by running the Swift reader, never written by hand ([../rust-core/parity.md](../rust-core/parity.md)). That is also what lets many implementers work in parallel.

The Windows shell is C# (Win32 for the window and input, Composition and Direct2D for drawing, WinUI 3 for settings), chosen over Tauri for a native look. It is prototyped and planned separately.

This replaces the "single executable target, no internal modules" stance in [../architecture.md](../architecture.md) once the first Rust code lands; that doc changes in the same commit.
