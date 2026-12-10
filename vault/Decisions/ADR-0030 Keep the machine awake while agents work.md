---
tags: [adr]
status: accepted
date: 2026-12-10
---
# ADR-0030: Keep the machine awake while agents work

**Context:** User: "when i close my laptop lid i want my agents in hive to keep working". On battery, closing the lid suspends the laptop (systemd-logind `HandleLidSwitch=suspend`), which freezes hived and every agent. (Omarchy already ignores the lid on external power.) Until now the answer was "use an always-on host over SSH" ([[2026-10-31]]).

**Decision:**
- `[daemon] keep_awake = "working"` (default) | `"running"` | `"off"`. The daemon decides; the TUI is not involved.
- `working`: held while any live session's presence is `Working`, and for `awake::GRACE` (120 s) after the last one. `Unknown` doesn't count, because Hive doesn't guess ([[ADR-0016 Agent detection from process and herdr manifests]]), and neither does `Blocked`, since the user is away. `running`: held while any agent is detected at all.
- Evaluated after every agent detection pass (500 ms) in `Daemon::detect_agents`, with state in `awake::KeepAwake`.
- Linux: `systemd-inhibit --what=handle-lid-switch --mode=block cat`, stdin piped from hived. **Only the lid**: no `sleep` lock (that would make an explicit Suspend fail with "operation inhibited"), and no `idle` lock (that would stop the screen from locking and blanking).
- macOS: `caffeinate -i -w <hived pid>`, which blocks idle sleep only. macOS sleeps on lid close regardless without root `pmset`, so that isn't attempted. Windows: not supported.
- The lock is a helper process, so no D-Bus dependency. It can't outlive hived, even after SIGKILL: on Linux the pipe closes, `cat` exits and the inhibitor goes with it; on macOS `-w` watches the pid. If the helper is missing, refused (polkit) or exits, there is one warning in `hived.log` and no further attempts in that daemon.

**Consequences:**
- A laptop closed on battery keeps running until the agents finish plus 2 minutes, then logind suspends it at once (it rechecks a still-closed lid when the inhibitor goes).
- Battery drains while agents work with the lid shut; `off` restores the old behaviour.
- `hive doctor` has an `awake` line. Test daemons set `keep_awake = Off` so the suite never takes the real machine's lock.
