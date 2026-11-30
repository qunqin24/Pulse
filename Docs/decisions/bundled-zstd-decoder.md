# Bundle a zstd decoder

**Status:** in force since 2026-11-30 (maintainer's decision). **Evidence:** historical, one Mac, plus what macOS ships.

Pulse used to vendor no zstd code. `DSHZstdDecoder` `dlopen`ed a `libzstd` already on the Mac, by explicit path (`/usr/lib`, then `/opt/homebrew/lib`, then `/usr/local/lib`), and a Mac without one reported its compressed history through a note.

That stopped being an edge case once Pulse read Codex's archived rollouts. Codex compresses every rollout it has finished to `rollout-….jsonl.zst` and later deletes the plain file, so most of a Codex user's history is zstd: on one Mac, 80 archives beside 11 plain rollouts (2026-11-30). Zed's `zstd` threads and DeepSeek Harness's `.jsonl.zstd` sessions need the same decoder.

macOS ships no `libzstd`: macOS 26 has no `/usr/lib/libzstd.1.dylib`. Only Macs with Homebrew's zstd, or another copy in `/usr/local/lib`, could read those files, so the same history counted on one Mac and not on the next.

Loading whatever was installed was also less controlled than a fixed copy. The version, its build options and whether it was present at all changed with each Mac, and a library from the user's package manager ran inside Pulse on untrusted local files.

So Pulse now compiles zstd's official decoder-only single-file build, v1.5.7, from a release tarball checked against the SHA-256 the release publishes (`Sources/CZstd`, used under BSD). It has no compression code. Every bound the readers had is kept: the raw and decoded ceilings, torn-frame handling, the 4 GiB total and the 64 MiB line limit.

Current behaviour: [../token-spend-sources.md](../token-spend-sources.md#compression), [../token-spend.md](../token-spend.md#codexs-archived-rollouts). How the file was made and how to update it: [../../Sources/CZstd/README.md](../../Sources/CZstd/README.md).
