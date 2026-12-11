//! The daemon's authoritative terminal emulator, behind one interface.
//!
//! Every session feeds its PTY output to an [`Emulator`]. The daemon reads it
//! back for attach snapshots, agent detection (screen text, title, progress)
//! and replies to the child's terminal queries. Only this module knows which
//! emulator library is used. Today that is the `vt100` crate ([`Vt100`]).
//!
//! The same lock rules apply whatever the backend: callers hold the session's
//! `term` lock across `process` and the broadcast that follows it.

use std::num::NonZeroU16;

use hive_protocol::TermSize;

use crate::responder::Responder;

#[cfg(feature = "ghostty")]
mod ghostty;

/// A terminal emulator that owns a session's screen state.
pub(crate) trait Emulator: Send {
    /// Feeds bytes the child wrote to the PTY.
    fn process(&mut self, bytes: &[u8]);
    fn resize(&mut self, rows: NonZeroU16, cols: NonZeroU16);
    fn size(&self) -> TermSize;
    fn alternate_screen(&self) -> bool;
    /// Bytes that rebuild this screen (and as much scrollback as fits) in a
    /// fresh client-side emulator.
    fn snapshot(&self) -> Vec<u8>;
    /// Visible text, rows joined by newlines, for agent detection.
    fn contents(&self) -> String;
    /// Last window title (OSC 0/2).
    fn title(&self) -> &str;
    /// Last OSC 9;4 progress payload without the leading `9;`.
    fn progress(&self) -> &str;
    /// Replies to terminal queries (DSR, DA, OSC 10/11) since the last call,
    /// to be written back to the child.
    fn take_replies(&mut self) -> Vec<u8>;
}

/// The emulator for a new session. Builds with the `ghostty` feature use
/// libghostty-vt when `HIVE_EMULATOR=ghostty` (experimental, ADR-0031).
pub(crate) fn new(rows: NonZeroU16, cols: NonZeroU16, scrollback: usize) -> Box<dyn Emulator> {
    #[cfg(feature = "ghostty")]
    if std::env::var_os("HIVE_EMULATOR").is_some_and(|v| v == "ghostty") {
        tracing::debug!("session emulator: libghostty-vt");
        return Box::new(ghostty::Ghostty::new(rows, cols, scrollback));
    }
    Box::new(Vt100::new(rows, cols, scrollback))
}

/// The `vt100` crate, with [`Responder`] answering queries.
pub(crate) struct Vt100 {
    parser: vt100::Parser<Responder>,
}

impl Vt100 {
    pub(crate) fn new(rows: NonZeroU16, cols: NonZeroU16, scrollback: usize) -> Vt100 {
        Vt100 {
            parser: vt100::Parser::new_with_callbacks(rows, cols, scrollback, Responder::default()),
        }
    }
}

impl Emulator for Vt100 {
    fn process(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    fn resize(&mut self, rows: NonZeroU16, cols: NonZeroU16) {
        self.parser.set_size(rows, cols);
    }

    fn size(&self) -> TermSize {
        let (rows, cols) = self.parser.screen().size();
        TermSize {
            rows: rows.get(),
            cols: cols.get(),
        }
    }

    fn alternate_screen(&self) -> bool {
        self.parser.screen().alternate_screen()
    }

    fn snapshot(&self) -> Vec<u8> {
        snapshot(self.parser.screen())
    }

    fn contents(&self) -> String {
        self.parser.screen().contents()
    }

    fn title(&self) -> &str {
        &self.parser.callbacks().title
    }

    fn progress(&self) -> &str {
        &self.parser.callbacks().progress
    }

    fn take_replies(&mut self) -> Vec<u8> {
        self.parser.callbacks_mut().take()
    }
}

/// Bytes that rebuild `screen` in a fresh emulator, including whether the
/// alternate screen is active (`state_formatted` alone leaves it out).
///
/// vt100 can't expose the primary grid hidden behind the alternate one, so a
/// client attaching mid-app gets a blank primary. The reader publishes a
/// [`Chunk::Snapshot`] when the app leaves the alternate screen to fill it in.
fn snapshot(screen: &vt100::Screen) -> Vec<u8> {
    let live = screen.state_formatted();
    let mut out = Vec::new();
    if screen.alternate_screen() {
        out.extend_from_slice(b"\x1b[?1049h");
    } else if screen.scrollback_len() > 0 && live.len() < hive_protocol::MAX_FRAME_LEN / 4 {
        // Replay history and the visible rows to push the older rows into the
        // client's scrollback. Restore the exact live screen and modes below.
        let mut capture = SnapshotHistory::default();
        let mut state = vt100::capture::BasicFormattedCaptureState::default();
        if screen
            .write_contents_formatted_basic(
                &mut capture,
                vt100::capture::BasicFormattedCaptureRange::Full(&mut state),
            )
            .is_ok()
        {
            out = capture.0;
        }
    }
    out.extend_from_slice(live.as_bytes());
    out
}

/// Leave room in the IPC frame for the exact viewport and session metadata.
#[derive(Default)]
struct SnapshotHistory(Vec<u8>);

impl std::fmt::Write for SnapshotHistory {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let bytes = if text == "\n" {
            b"\r\n"
        } else {
            text.as_bytes()
        };
        if self.0.len() + bytes.len() > hive_protocol::MAX_FRAME_LEN / 2 {
            return Err(std::fmt::Error);
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nz(n: u16) -> NonZeroU16 {
        NonZeroU16::new(n).unwrap()
    }

    /// Every backend this build has, so each test runs against all of them.
    fn backends(rows: u16, cols: u16, scrollback: usize) -> Vec<(&'static str, Box<dyn Emulator>)> {
        #[allow(unused_mut)]
        let mut all: Vec<(&'static str, Box<dyn Emulator>)> = vec![(
            "vt100",
            Box::new(Vt100::new(nz(rows), nz(cols), scrollback)),
        )];
        #[cfg(feature = "ghostty")]
        all.push((
            "ghostty",
            Box::new(ghostty::Ghostty::new(nz(rows), nz(cols), scrollback)),
        ));
        all
    }

    /// The client side still mirrors with vt100, so a snapshot from any
    /// backend must rebuild the same screen there.
    fn mirror(snapshot: &[u8], rows: u16, cols: u16) -> vt100::Parser {
        let mut m = vt100::Parser::new(nz(rows), nz(cols), 100);
        m.process(snapshot);
        m
    }

    #[test]
    fn snapshot_rebuilds_scrollback_and_live_screen() {
        for (name, mut e) in backends(3, 12, 10) {
            e.process(b"older\r\nsecond\r\nthird\r\nlive");
            let mut m = mirror(&e.snapshot(), 3, 12);
            assert_eq!(m.screen().contents(), "second\nthird\nlive", "{name}");
            m.screen_mut().set_scrollback(1);
            assert_eq!(m.screen().cell(0, 0).unwrap().contents(), "o", "{name}");
        }
    }

    #[test]
    fn snapshot_keeps_colours_cursor_and_alternate_screen() {
        for (name, mut e) in backends(4, 20, 10) {
            e.process(b"\x1b[31mred\x1b[0m plain\r\n\x1b[1mbold");
            let m = mirror(&e.snapshot(), 4, 20);
            let red = m.screen().cell(0, 0).unwrap();
            assert_eq!(red.fgcolor(), vt100::Color::Idx(1), "{name}");
            assert!(m.screen().cell(1, 0).unwrap().bold(), "{name}");
            assert_eq!(m.screen().cursor_position(), (1, 4), "{name}");
            e.process(b"\x1b[?1049h\x1b[2;3Hfull");
            let m = mirror(&e.snapshot(), 4, 20);
            assert!(m.screen().alternate_screen(), "{name}");
            assert_eq!(m.screen().contents(), "\n  full", "{name}");
        }
    }

    #[test]
    fn reports_size_alternate_screen_and_replies() {
        for (name, mut e) in backends(24, 80, 0) {
            assert_eq!(e.size(), TermSize { rows: 24, cols: 80 }, "{name}");
            e.resize(nz(10), nz(40));
            assert_eq!(e.size(), TermSize { rows: 10, cols: 40 }, "{name}");
            e.process(b"\x1b[?1049h\x1b]2;title\x07\x1b[6n");
            assert!(e.alternate_screen(), "{name}");
            assert_eq!(e.title(), "title", "{name}");
            assert_eq!(e.take_replies(), b"\x1b[1;1R", "{name}");
            assert!(e.take_replies().is_empty(), "{name}");
            e.process(b"\x1b[?1049l");
            assert!(!e.alternate_screen(), "{name}");
        }
    }

    #[test]
    fn answers_colour_queries_and_records_progress() {
        for (name, mut e) in backends(24, 80, 0) {
            e.process(b"\x1b]11;?\x07");
            let reply = String::from_utf8(e.take_replies()).unwrap();
            assert!(reply.starts_with("\x1b]11;rgb:"), "{name}: {reply:?}");
            assert!(
                reply.contains("11/13/18") || reply.contains("1111/1313/1818"),
                "{name}: {reply:?}"
            );
            e.process(b"\x1b]9;4;3;\x1b\\");
            assert_eq!(e.progress(), "4;3;", "{name}");
            e.process(b"\x1b[c");
            assert!(e.take_replies().starts_with(b"\x1b[?"), "{name}");
        }
    }

    #[test]
    fn contents_is_the_visible_screen() {
        for (name, mut e) in backends(2, 10, 10) {
            e.process(b"gone\r\nshown\r\nlast");
            assert_eq!(e.contents(), "shown\nlast", "{name}");
        }
    }
}
