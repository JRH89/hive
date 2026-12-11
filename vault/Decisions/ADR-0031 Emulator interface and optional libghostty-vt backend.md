---
tags: [adr]
status: experimental
date: 2026-12-10
---
# ADR-0031: Emulator interface and optional libghostty-vt backend

**Context:** User asked whether Hive should use libghostty for "its own native terminal emulator". Answer: no native GUI app ([[ADR-0022 Terminal first]]). Swapping the daemon's emulator for libghostty-vt (Ghostty's parser and screen state, a C library) is worth trying, because the `vt100` crate is minimal. libghostty-vt has separate releases (`vt-1.1.0`), a C ABI that is stable from 1.0, signed source and dependency tarballs, a formatter that writes VT output, and callbacks for query replies, title and progress. It needs exactly Zig 0.17.

**Decision:**
- `hive-daemon/src/emulator.rs`: trait `Emulator` (`process`, `resize`, `size`, `alternate_screen`, `snapshot`, `contents`, `title`, `progress`, `take_replies`). `Term` holds a `Box<dyn Emulator>`. `vt100` is used only in that module and `responder.rs`.
- `Vt100` (default) wraps `vt100::Parser<Responder>`, with no behaviour change.
- `Ghostty` (`emulator/ghostty.rs`, cargo feature `ghostty`, off by default): hand-written FFI for 13 functions, checked against the 1.1.0 headers. `build.rs` links a prebuilt static `libghostty-vt.a` from `HIVE_GHOSTTY_VT_LIB`. Selected at run time with `HIVE_EMULATOR=ghostty`.
  - Snapshot: VT formatter, `TRIM=false`, `EXTRAS_ALL`, plus `?1049h` on the alternate screen.
  - Contents: plain formatter output minus `SCROLLBACK_ROWS` leading lines.
  - Replies: the `WRITE_PTY` callback. DA uses the library default (VT220), OSC 10/11 answer from the colours set (same as `responder.rs`).
  - Progress: rebuilt as `4;state;percent` so the herdr manifests still match.
- Clients still mirror with `vt100`. Tests check that every backend's snapshot rebuilds the same screen in a `vt100` client.

**Consequences:**
- Default builds, CI and releases are unchanged: no Zig needed.
- Shipping it would need: Zig 0.17 in CI, signature checks (minisign), libghostty-vt built for 6 targets (Windows has prebuilt zips), +2.9 MB to `hived`, and `unsafe` FFI to maintain.
- Not yet shown: a user-visible bug that vt100 has and libghostty-vt fixes. Without one, this stays experimental. The client mirror (`hive-tui`) is a separate, larger migration.
