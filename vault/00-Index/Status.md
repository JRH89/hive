---
tags: [status]
updated: 2026-12-10
---
# Status

**Phase 6 complete; published 2026-10-30.** All six roadmap phases are merged to master. Public repo: https://github.com/JRH89/hive (MIT). CI is green on GitHub (fmt, clippy, tests, MSRV, static x86_64/aarch64 builds and smoke tests). Website: Vercel project `hive` (scope `jrh89s-projects`, root `website/`, deploys on push to master), domain `hive.codefrontlabs.com`. See [[Phase 6 - Testing and Distribution]].

**Released v0.1.0** (2026-10-30): https://github.com/JRH89/hive/releases/tag/v0.1.0. Static x86_64/aarch64 musl archives, checksums and `install.sh`. The website install section now shows Linux as available.

**Phase 8 done** ([[Phase 8 - Ease of use]]): herdr-style spaces/agents sidebar, Alt-arrow navigation, five optional integrations, `hive update`. **Phase 7 released as v0.2.0**: agent discovery, detection, status, controls, mouse, split panes and tabs are done (protocol v6). An optional Obsidian notes integration (off by default, [[ADR-0019 Optional integrations, off and invisible by default]]) is done too. See [[Phase 7 - herdr parity]].

**Phase 9 (macOS) done**: CI runs clippy, tests and smoke on macos-14; release builds aarch64/x86_64-apple-darwin ([[Phase 9 - macOS]]). **Phase 10 (Windows) done** ([[Phase 10 - Windows]]); **Released v0.4.0** (2026-10-31): Linux, macOS and Windows binaries, `install.ps1`.

**v0.6.2** (2026-12-10): agents keep working with the lid closed: `[daemon] keep_awake` ([[ADR-0030 Keep the machine awake while agents work]], [[2026-12-10]]).

**v0.6.1** (2026-11-26): packaging-only release (npm burned 0.6.0).

**v0.6.0** (2026-11-26): Phase 12 multi-agent orchestration — `[roles.*]` with `strengths` and `hive setup`, plain-markdown task board (`hive-tasks`, `hive task`), interactive `hive board` (`Ctrl+Space B`) with Live Agents swarm tree and Auto-Pipeline (`worker -> reviewer -> done`), delegation CLI (`hive spawn`/`msg`/`wait`/`roles`), `hive mcp` (9 tools), and protocol v8.

**v0.5.14** (2026-11-19): packaging-only release (npm burned 0.5.13). v0.5.13 (2026-11-19): drag to select and copy in panes; bare `hive` auto-updates ([[ADR-0029 Auto-update on launch]]). v0.5.12 (2026-11-19): shell choices for tabs and splits, a saved default shell, and parent-shell detection. See [[2026-11-19]].

**v0.5.11** (2026-11-17): terminal scrollback with the wheel or Shift+Page Up and Shift+Page Down, with available history restored on reattach. See [[2026-11-17]].

**v0.5.10** (2026-11-14): Ctrl+Space works on Windows, truecolor in Windows Terminal, TUI tested end to end on all three OSes (`tests/tui.rs`, [[2026-11-14]]). **v0.5.9** (2026-11-12): sidebar scrollbars take clicks and drags. v0.5.8 (2026-11-07): sidebar "+ new"/"menu" clickable again (0.5.7 regression). v0.5.7 (2026-11-04): sidebar scrollbars; the wheel scrolls the list under it. v0.5.6 (2026-11-04): reorder spaces by drag or Alt+Shift+↑/↓ ([[ADR-0028 Space order is client-side]]). v0.5.5 (2026-11-04): agents killed during power-off come back as ended. v0.5.4 (2026-11-04): Windows Arm64 binaries; installer works on Arm and in PowerShell 5.1. v0.5.3 (2026-11-03): Ctrl+C quits remove agents; twice-restored sessions get the fixed relaunch; hexagon has sides. v0.5.2 (2026-11-02): restored agents end their session when quit; the daemon re-checks known agents. v0.5.1: q closes the notes and review panes. **Phase 11 (Notes and Context) done, v0.5.0** (2026-11-02): `hive notes` app (Leader N, in a split), `hive context` for agents, `HIVE_VAULT` ([[Phase 11 - Notes and Context]], [[ADR-0027 Notes and context layer]]). **Released v0.4.18** (2026-11-02): optional tree sidebar (`[general] sidebar_tree`, [[ADR-0026 Optional tree sidebar]]). v0.4.17: agents and terminals you quit leave the sidebar; failures stay. v0.4.16 (2026-11-01): sessions survive a daemon stop/upgrade as ended; `Ctrl+Space R` restores them all and Claude Code/Codex resume ([[ADR-0025 Keep sessions across daemon restarts]]); `hive daemon stop` asks first. v0.4.15: confirm dialog centred with "always" (`[general] confirm_terminate`), outdated-daemon warning. v0.4.14: website docs at `/docs/` (9 pages; keys/CLI/config pages tested against the code), `show_tagline` works. v0.4.13: integrations toggle from the menu (`Ctrl+Space I`), saved to config.toml ([[ADR-0024 Integrations toggle from the TUI]]). v0.4.12 (2026-10-31; v0.4.11 tagged but its build failed, never released): closing a pane or tab ends its sessions; disabled keys explain themselves. v0.4.10: maintenance (restore_workspace ignored, CI on Node 24). v0.4.9: layouts (`[layouts.*]`, leader `L`, [[ADR-0023 Layouts are client-side]]). v0.4.8: right-click menus, git status + usage integrations, Why Hive page. v0.4.7: AGENTS lists every agent; website integrations section. v0.4.6: "+ new" opens a new space (protocol v7). v0.4.5: a space for every folder (not just repos). v0.4.4: spaces follow cd, worktree terminals (leader `C`), README screenshots, website changelog + RSS (`/changelog/rss.xml`).

**Open:** none. (`restore_workspace` is accepted and ignored so old configs load; removed from the spec.)

## Gate before every change
```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Known gaps carried forward
- Shift+Enter is not distinguishable (no kitty keyboard protocol).
- Processes don't survive a daemon crash (by design, spec §4). Only metadata does, as `Lost` sessions, after a crash or a stop, restorable with resume ([[ADR-0009 Persist session metadata, mark lost sessions]], [[ADR-0025 Keep sessions across daemon restarts]]).
- Killing an interactive shell session waits the full kill timeout (bash ignores SIGTERM).
- New terminals start in the focused pane's directory; `cd` moves them to the right space (not on Windows).
- Worktrees can't be listed from the TUI, and custom branch names are CLI-only (`hive new -b`).
- macOS: Alt chords need "Option as Meta" in the terminal (documented).
- Windows: no screen-based agent status (self-reports only); spaces don't follow `cd`.
- Sidebar/picker keys aren't configurable; theme is fixed at startup.
- ~~No activity indicator for background sessions~~: done in Phase 7 via daemon-side detection ([[ADR-0016 Agent detection from process and herdr manifests]]).

## Website
- Next.js static export in `website/`. **Vercel is no longer used** (2026-11-19, `vercel.json` removed); its GitHub check is noise until the Vercel app is uninstalled from the repo.
- SEO (2026-10-30): canonical, title/description/keywords, OG and Twitter large-image cards (generated 1200×630 PNG), robots.txt, sitemap.xml, manifest, apple icon, SoftwareApplication + FAQPage JSON-LD. Content updated to the finished roadmap. Verified by headless Chromium screenshots at 1440 and 390 px and by checking the exported head tags.
- DNS for codefrontlabs.com is on Cloudflare: `hive` was a CNAME to Vercel; check the current host before relying on this.
- Website UI refinement (2026-10-30, local): actual SVG agent marks, fixed header, mobile navigation menu, and explicit Codefront Labs product credit. TypeScript and production static export pass; browser QA unavailable in this session. See [[Website Design]].
