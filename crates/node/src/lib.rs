//! The addon (spec/SHELL.md 2.8, "As built at H8"): the boundary between a
//! server's JavaScript and its Rust. It gives four functions:
//!
//! - `start(settings, wake)`: the server, from one SHAPES 4 object of
//!   `project`, `hosts`, `me` and `dir`, and the function the kernel
//!   thread wakes the main thread with;
//! - `step(kind, input, buf)`: `LineStep`, one line call, its tape kind
//!   and its input in SHAPES 10.1's bytes, the buffer it fills or `null`;
//! - `room()`: one external `ArrayBuffer` over the take room, or `null`
//!   when V8 refuses it (7.1, risk 9), once a start;
//! - `stop()`: the server stopped cleanly, then the wake let go.
//!
//! This file is safe Rust: it keeps the process's one server between
//! calls and turns `io`'s answers into faults with a name. `napi.rs` is
//! the one file with `unsafe` (pick 8), built only outside this crate's
//! own unit tests, since Node gives its functions only when it loads the
//! addon. Linux only, as `io` is: off Linux the loader refuses
//! `no-server-here` before any load.
#![cfg(target_os = "linux")]
// Its own unit tests build this file without `napi.rs`, which alone calls
// the four functions it gives.
#![cfg_attr(test, allow(dead_code))]

#[cfg(not(test))]
mod napi;

use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use io::kthread::Wake;
use io::line::{Buf, Settings, Shell};
use io::server::Error;
use io::Refused;

/// The process's one server, while it runs.
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

#[derive(Debug)]
struct Live {
    shell: Shell,
    /// Whether `room()` gave its buffer in this start.
    room_given: bool,
}

/// What JavaScript is told when a call fails: an `Error` with `code` when
/// the fault has a SHAPES 11.7 name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) code: Option<&'static str>,
    pub(crate) message: String,
}

fn fault(message: impl Into<String>) -> Fault {
    Fault { code: None, message: message.into() }
}

fn refused(r: &Refused) -> Fault {
    Fault { code: Some(r.name), message: format!("fero: {r}") }
}

fn live() -> MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the process's server (picks 2, 5 and 6): the shell's panic hook
/// put in once, then the settings read and the server started, its wake
/// `wake`.
///
/// # Errors
/// A server already started; the settings' or the start's refusal, by
/// name; boot's refusal or the disk's error, with none.
pub(crate) fn start(settings: &[u8], wake: Wake) -> Result<(), Fault> {
    static HOOK: Once = Once::new();
    let mut live = live();
    if live.is_some() {
        return Err(fault("fero: this process's server is already started"));
    }
    let s = Settings::read(settings).map_err(|r| refused(&r))?;
    HOOK.call_once(io::server::panic_hook);
    let shell = Shell::start(s, wake).map_err(|e| match e {
        Error::Refused(r) => refused(&r),
        e => fault(format!("fero: the server did not start: {e}")),
    })?;
    *live = Some(Live { shell, room_given: false });
    Ok(())
}

/// Where the take room is and how long, while a server runs: a buffer
/// there is the room itself, and one that overlaps it is refused.
pub(crate) fn room_at() -> Option<(usize, usize)> {
    let mut live = live();
    let l = live.as_mut()?;
    let (at, len) = l.shell.take_room();
    Some((at.addr(), len))
}

/// The take room's first byte and its length, for its one external
/// buffer, once a start.
///
/// # Errors
/// No server runs, or its room's buffer was given already.
pub(crate) fn room() -> Result<(*mut u8, usize), Fault> {
    let mut live = live();
    let Some(l) = live.as_mut() else { return Err(fault("fero: room() before start()")) };
    if l.room_given {
        return Err(fault("fero: the take room's buffer is given once a start"));
    }
    l.room_given = true;
    Ok(l.shell.take_room())
}

/// Where a buffer the caller gave lies against the take room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The take room itself, whole.
    Room,
    /// Apart from it.
    Apart,
    /// Part of it, or over part of it: refused, since a slice of it would
    /// stand beside the room's own.
    Inside,
}

/// Where `len` bytes at `at` lie against the take room `room`.
pub(crate) fn place(at: usize, len: usize, room: Option<(usize, usize)>) -> Place {
    let Some((r, rlen)) = room else { return Place::Apart };
    if at == r && len == rlen {
        return Place::Room;
    }
    if len == 0 || rlen == 0 || at.saturating_add(len) <= r || r.saturating_add(rlen) <= at {
        Place::Apart
    } else {
        Place::Inside
    }
}

/// One line call (pick 3): `LineStep`.
///
/// # Errors
/// No server runs, or `io` refused the call before it was an input.
pub(crate) fn step(kind: u32, input: &[u8], buf: Buf<'_>) -> Result<u64, Fault> {
    let kind = u8::try_from(kind).map_err(|_| fault(format!("fero: a line call refused: kind {kind}")))?;
    let mut live = live();
    let Some(l) = live.as_mut() else { return Err(fault("fero: a line call before start()")) };
    let n = l.shell.step(kind, input, buf).map_err(|r| fault(format!("fero: a line call refused: {}", r.0)))?;
    if n >= 1 << 53 {
        return Err(fault(format!("fero: a line call's result {n} is past 2^53")));
    }
    Ok(n)
}

/// Stops the server cleanly (pick 6): whether the lock's release found
/// its own record. The caller lets the wake go after it.
///
/// # Errors
/// No server runs.
pub(crate) fn stop() -> Result<bool, Fault> {
    let l = live().take().ok_or_else(|| fault("fero: stop() before start()"))?;
    Ok(l.shell.stop())
}

#[cfg(test)]
mod tests {
    use super::{place, Place};

    #[test]
    fn a_buffer_is_the_room_apart_from_it_or_refused_inside_it() {
        let room = Some((1000, 100));
        assert_eq!(place(1000, 100, room), Place::Room);
        assert_eq!(place(0, 1000, room), Place::Apart);
        assert_eq!(place(1100, 50, room), Place::Apart);
        assert_eq!(place(1000, 0, room), Place::Apart);
        assert_eq!(place(1000, 99, room), Place::Inside);
        assert_eq!(place(1050, 10, room), Place::Inside);
        assert_eq!(place(990, 20, room), Place::Inside);
        assert_eq!(place(1099, 10, room), Place::Inside);
        assert_eq!(place(0, 5000, room), Place::Inside);
        assert_eq!(place(1000, 100, None), Place::Apart);
    }
}
