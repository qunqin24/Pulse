# CZstd: the vendored zstd decoder

The official decoder-only single-file build of [Zstandard](https://github.com/facebook/zstd)
**v1.5.7**, used under its BSD licence (zstd is dual-licensed BSD / GPLv2; `LICENSE`
here is the BSD text, and `THIRD_PARTY_NOTICES.md` repeats it). Nothing in this
directory is edited by hand. Why it is bundled: [Docs/decisions/bundled-zstd-decoder.md](../../Docs/decisions/bundled-zstd-decoder.md).

| File | What it is | SHA-256 |
|---|---|---|
| `zstddeclib.c` | generated (below); decompression only | `5eb38abe0a7eea13674b312a006df72002d4192f0f0b4d09e6f03fb927a1f3d0` |
| `include/zstd.h` | `lib/zstd.h`, unchanged | `9b4bc8245565c98ccfc61c07749928b57e7c0f6fddb0530c4f6aa1971893d88b` |
| `include/zstd_errors.h` | `lib/zstd_errors.h`, unchanged (`zstd.h` includes it) | `66a8c3f71d12ea6e797e4f622f31f3f8f81c41b36f48cad4f5de7d8bfb6aac0a` |
| `LICENSE` | the release's `LICENSE`, unchanged | `7055266497633c9025b777c78eb7235af13922117480ed5c674677adc381c9d8` |

## Source

- Release: <https://github.com/facebook/zstd/releases/tag/v1.5.7>
- Tarball: <https://github.com/facebook/zstd/releases/download/v1.5.7/zstd-1.5.7.tar.gz>
- Tarball SHA-256: `eb33e51f49a15e023950cd7825ca74a4a2b43db8354825ac24fc1b7ee09e6fa3`,
  checked against the `zstd-1.5.7.tar.gz.sha256` the release publishes.

## How `zstddeclib.c` was generated

With the release's own amalgamation script, the command its
`build/single_file_libs/create_single_file_decoder.sh` runs, from outside the
unpacked tree (2026-11-30, Python 3.14):

```bash
Z=/path/to/zstd-1.5.7
python3 -I "$Z/build/single_file_libs/combine.py" \
    -r "$Z/lib" -x legacy/zstd_legacy.h \
    -o zstddeclib.c "$Z/build/single_file_libs/zstddeclib-in.c"
```

`zstddeclib-in.c` bakes in the decoder's settings: no legacy formats, no
assembly (`ZSTD_DISABLE_ASM`), no tracing, and error strings stripped
(`ZSTD_STRIP_ERROR_STRINGS`), which is why `DSHZstdDecoder` names errors from
`ZSTD_getErrorCode` instead of `ZSTD_getErrorName`.

## Updating

Download the new release tarball into an empty directory outside the repo,
check it against the release's `.sha256`, rerun the command above, copy
`lib/zstd.h`, `lib/zstd_errors.h` and `LICENSE`, and update this table, the
version in `THIRD_PARTY_NOTICES.md` and the version the tests expect
(`BundledZstdTests`). Build settings for this target are in `Package.swift`.
