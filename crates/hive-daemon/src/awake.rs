//! Keeps the machine awake while agents work (`[daemon] keep_awake`,
//! ADR-0030).
//!
//! Linux: a systemd-logind `handle-lid-switch` block inhibitor, so closing
//! the lid doesn't suspend. Only the lid: an explicit suspend still works,
//! and idle locking and screen blanking are untouched. macOS: `caffeinate
//! -i`, which stops idle sleep (closing the lid still sleeps). Windows: none.
//!
//! The lock is a helper process whose lifetime is the lock's. It ends with
//! hived even after a SIGKILL: on Linux its stdin is a pipe only hived
//! writes to, and on macOS `caffeinate -w` watches hived's pid.

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use hive_core::config::KeepAwake as Mode;
use hive_protocol::AgentStatus;

/// How long the lock outlives the last working agent. Covers status flicker
/// between tool calls and hand-offs between agents in a pipeline. Once it
/// is released, logind suspends a laptop whose lid is still shut.
pub(crate) const GRACE: Duration = Duration::from_secs(120);

/// Whether the machine should be kept awake now. `statuses` holds one entry
/// per running agent. `last_working` is updated when an agent is working.
pub(crate) fn wanted(
    mode: Mode,
    statuses: &[AgentStatus],
    last_working: &mut Option<Instant>,
    now: Instant,
) -> bool {
    match mode {
        Mode::Off => false,
        Mode::Running => !statuses.is_empty(),
        Mode::Working => {
            // Unknown doesn't count: Hive can't tell, so it doesn't guess
            // (ADR-0016). Blocked waits on the user, who is away.
            if statuses.contains(&AgentStatus::Working) {
                *last_working = Some(now);
            }
            last_working.is_some_and(|t| now.duration_since(t) < GRACE)
        }
    }
}

/// The daemon's keep-awake state. Updated after every agent detection pass.
pub(crate) struct KeepAwake {
    mode: Mode,
    last_working: Option<Instant>,
    lock: Option<Lock>,
    /// The helper is missing or was refused: stop trying (logged once).
    failed: bool,
}

impl KeepAwake {
    pub(crate) fn new(mode: Mode) -> KeepAwake {
        KeepAwake {
            mode,
            last_working: None,
            lock: None,
            failed: false,
        }
    }

    pub(crate) fn update(&mut self, statuses: &[AgentStatus], now: Instant) {
        if self.lock.as_mut().is_some_and(|l| !l.alive()) {
            tracing::warn!("keep-awake helper exited; the machine may sleep while agents work");
            self.lock = None;
            self.failed = true;
        }
        let want = wanted(self.mode, statuses, &mut self.last_working, now);
        match (want, self.lock.is_some()) {
            (true, false) if !self.failed => match Lock::take() {
                Ok(Some(lock)) => {
                    tracing::info!("agents are working: keeping the machine awake");
                    self.lock = Some(lock);
                }
                Ok(None) => self.failed = true, // not supported here
                Err(e) => {
                    tracing::warn!("can't keep the machine awake: {e}");
                    self.failed = true;
                }
            },
            (false, true) => {
                tracing::info!("agents are idle: the machine may sleep again");
                self.lock = None;
            }
            _ => {}
        }
    }
}

/// A held lock: dropping it releases it.
struct Lock {
    child: Child,
}

impl Lock {
    /// `Ok(None)` where the platform has no lock to take.
    fn take() -> std::io::Result<Option<Lock>> {
        let Some(argv) = helper() else {
            return Ok(None);
        };
        let child = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", argv[0])))?;
        Ok(Some(Lock { child }))
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing stdin ends `cat`; the kill covers the inhibitor itself.
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The helper that holds the lock while it runs, or `None` if unsupported.
fn helper() -> Option<Vec<String>> {
    let argv: &[&str] = if cfg!(target_os = "linux") {
        &[
            "systemd-inhibit",
            "--what=handle-lid-switch",
            "--who=Hive",
            "--why=Agents are working",
            "--mode=block",
            "cat",
        ]
    } else if cfg!(target_os = "macos") {
        &["caffeinate", "-i", "-w"]
    } else {
        return None;
    };
    let mut argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    if cfg!(target_os = "macos") {
        argv.push(std::process::id().to_string());
    }
    Some(argv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentStatus::*;

    #[test]
    fn off_never_keeps_awake() {
        let now = Instant::now();
        assert!(!wanted(Mode::Off, &[Working], &mut None, now));
    }

    #[test]
    fn running_keeps_awake_while_any_agent_runs() {
        let now = Instant::now();
        assert!(wanted(Mode::Running, &[Idle], &mut None, now));
        assert!(wanted(Mode::Running, &[Unknown], &mut None, now));
        assert!(!wanted(Mode::Running, &[], &mut None, now));
    }

    #[test]
    fn working_keeps_awake_through_the_grace_period_only() {
        let start = Instant::now();
        let mut last = None;
        assert!(!wanted(
            Mode::Working,
            &[Idle, Unknown, Blocked],
            &mut last,
            start
        ));
        assert!(wanted(Mode::Working, &[Idle, Working], &mut last, start));
        let later = start + GRACE - Duration::from_secs(1);
        assert!(wanted(Mode::Working, &[Idle], &mut last, later));
        assert!(!wanted(Mode::Working, &[Idle], &mut last, start + GRACE));
        // Work again restarts the grace period.
        assert!(wanted(Mode::Working, &[Working], &mut last, start + GRACE));
        assert!(wanted(
            Mode::Working,
            &[],
            &mut last,
            start + GRACE * 2 - Duration::from_secs(1)
        ));
    }

    #[test]
    fn helper_names_this_platform_lock() {
        let argv = helper();
        if cfg!(target_os = "linux") {
            let argv = argv.unwrap();
            assert_eq!(argv[0], "systemd-inhibit");
            assert!(argv.contains(&"--what=handle-lid-switch".to_string()));
            assert!(!argv.iter().any(|a| a.contains("sleep")));
        } else if cfg!(target_os = "macos") {
            assert_eq!(argv.unwrap().last(), Some(&std::process::id().to_string()));
        } else {
            assert!(argv.is_none());
        }
    }
}
