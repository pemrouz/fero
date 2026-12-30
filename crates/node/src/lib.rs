//! The addon (spec/SHELL.md 2.8): the boundary between a server's
//! JavaScript and its Rust. It gives five functions:
//!
//! - `start(settings, wake)`: the server, from one SHAPES 4 object of
//!   `project`, `hosts`, `me` and `dir`, and the function the kernel
//!   thread wakes the main thread with;
//! - `step(kind, input, buf)`: `LineStep`, one line call, its tape kind
//!   and its input in SHAPES 10.1's bytes, the buffer it fills or `null`;
//! - `room()`: one external `ArrayBuffer` over the take room, or `null`
//!   when V8 refuses it (7.1, risk 9) or it was given already: once a
//!   process;
//! - `why(name)`: why a table's open waits, in four lines, or `null`;
//! - `stop()`: the server stopped cleanly, then the wake let go.
//!
//! The server belongs to the Node environment that started it, the main
//! thread's or a worker's, named by its `napi_env`: a call from any other
//! is refused before it touches the server, and that environment's
//! cleanup hook stops the server and lets the wake go before Node tears
//! the environment down.
//!
//! This file is safe Rust: it keeps the process's one server between
//! calls and turns `io`'s answers into faults with a name. `napi.rs` is
//! the one file with `unsafe` (pick 8), built only outside this crate's
//! own unit tests, since Node gives its functions only when it loads the
//! addon. Linux only, as `io` is: off Linux the loader refuses
//! `no-server-here` before any load.
#![cfg(target_os = "linux")]
// Its own unit tests build this file without `napi.rs`, which alone calls
// the functions it gives.
#![cfg_attr(test, allow(dead_code))]

#[cfg(not(test))]
mod napi;

use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use io::kthread::Wake;
use io::line::{Buf, Settings, Shell};
use io::Refused;

/// What lets a server's wake go, called once, after the server has
/// stopped: the addon's release of its threadsafe function.
pub(crate) type LetGo = Box<dyn FnOnce() + Send>;

/// The process's one server, while it runs, and whether the take room's
/// one view was given.
#[derive(Debug)]
struct Process {
    live: Option<Live>,
    /// Whether `room()` gave the take room's view: once a process, so at
    /// most one JavaScript view of its bytes exists.
    view_given: bool,
}

static PROCESS: Mutex<Process> = Mutex::new(Process { live: None, view_given: false });

struct Live {
    shell: Shell,
    /// The Node environment that started it, by its `napi_env`'s address:
    /// the only one whose calls it takes.
    env: usize,
    /// Lets its wake go, after it stops; kept beside it under one lock, so
    /// no call sees the one without the other.
    let_go: LetGo,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").field("shell", &self.shell).field("env", &self.env).finish_non_exhaustive()
    }
}

impl Live {
    /// Stops the server, then lets its wake go: no kernel thread is left
    /// to call it. Whether the lock's release found its own record.
    fn stop(self) -> bool {
        let released = self.shell.stop();
        (self.let_go)();
        released
    }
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

fn process() -> MutexGuard<'static, Process> {
    PROCESS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The server, when one runs and `env` started it.
///
/// # Errors
/// No server runs, or another environment started it.
fn owned<'a>(p: &'a mut Process, env: usize, what: &str) -> Result<&'a mut Live, Fault> {
    match p.live.as_mut() {
        None => Err(fault(format!("fero: {what} before start()"))),
        Some(l) if l.env != env => Err(fault(format!(
            "fero: {what} refused: this process's server was started by another of its Node environments (the main \
             thread's or a worker's), and only that one may call it"
        ))),
        Some(l) => Ok(l),
    }
}

/// Starts the process's server for the environment `env` (picks 2, 5 and
/// 6): the shell's panic hook put in once, then the settings read and the
/// server started, its wake `wake` and `let_go` kept beside it.
///
/// # Errors
/// A server already started, by any environment; the settings' or the
/// start's refusal, by name; the disk's or the system's error, as
/// `config` (V5-61). Then `let_go` is dropped uncalled: no kernel thread began.
pub(crate) fn start(env: usize, settings: &[u8], wake: Wake, let_go: LetGo) -> Result<(), Fault> {
    static HOOK: Once = Once::new();
    let mut p = process();
    if p.live.is_some() {
        return Err(fault("fero: this process's server is already started"));
    }
    let s = Settings::read(settings).map_err(|r| refused(&r))?;
    HOOK.call_once(io::server::panic_hook);
    let shell = Shell::start(s, wake).map_err(|r| refused(&r))?;
    p.live = Some(Live { shell, env, let_go });
    Ok(())
}

/// Where the take room is and how long, once made: a buffer there is the
/// room itself, and one that overlaps it is refused. One room for the
/// process, so where it lies never changes.
pub(crate) fn room_at() -> Option<(usize, usize)> {
    io::line::take_room_place()
}

/// The take room's first byte and its length, for its one external
/// buffer: the first time the process asks; `None` after, when the caller
/// copies every take.
///
/// # Errors
/// No server runs, or another environment started it.
pub(crate) fn room(env: usize) -> Result<Option<(*mut u8, usize)>, Fault> {
    let mut p = process();
    let given = p.view_given;
    let l = owned(&mut p, env, "room()")?;
    if given {
        return Ok(None);
    }
    let at = l.shell.take_room();
    p.view_given = true;
    Ok(Some(at))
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

/// A line call's kind from the number JavaScript gave (spec/SHELL.md 2.8,
/// fix 5): a whole number from 0 to 255, read from its bits, so nothing
/// is rounded or cut. A fraction, a number past 255, a negative one, an
/// infinity and NaN give none; -0 is 0.
pub(crate) fn kind_of(n: f64) -> Option<u8> {
    let bits = n.to_bits();
    let (negative, exp, frac) = (bits >> 63 == 1, (bits >> 52) & 0x7ff, bits & ((1 << 52) - 1));
    if exp == 0 && frac == 0 {
        return Some(0);
    }
    if negative {
        return None;
    }
    // 1 to 255 is at least 2^0 and less than 2^8: a biased exponent from
    // 1023 to 1030. Below it are fractions; above, numbers past 255,
    // infinities and NaN.
    let e = exp.checked_sub(1023).filter(|e| *e <= 7)?;
    let whole = frac | 1 << 52;
    let cut = 52 - e;
    if whole & ((1 << cut) - 1) != 0 {
        return None;
    }
    u8::try_from(whole >> cut).ok()
}

/// One line call from the environment `env`: `LineStep`.
///
/// # Errors
/// No server runs, another environment started it, or `io` refused the
/// call before it was an input.
pub(crate) fn step(env: usize, kind: u8, input: &[u8], buf: Buf<'_>) -> Result<u64, Fault> {
    let mut p = process();
    let l = owned(&mut p, env, "a line call")?;
    let n = l.shell.step(kind, input, buf).map_err(|r| fault(format!("fero: a line call refused: {}", r.0)))?;
    if n >= 1 << 53 {
        return Err(fault(format!("fero: a line call's result {n} is past 2^53")));
    }
    Ok(n)
}

/// Why the table `name`'s open waits, for the server's log and health
/// (server/DESIGN.md 2.10), as `io` words it.
///
/// # Errors
/// No server runs, or another environment started it.
pub(crate) fn why(env: usize, name: &[u8]) -> Result<Option<String>, Fault> {
    let mut p = process();
    let l = owned(&mut p, env, "why()")?;
    Ok(std::str::from_utf8(name).ok().and_then(|n| l.shell.why(n)))
}

/// Stops the server cleanly for the environment that started it, then
/// lets its wake go: whether the lock's release found its own record.
///
/// # Errors
/// No server runs, or another environment started it.
pub(crate) fn stop(env: usize) -> Result<bool, Fault> {
    let mut p = process();
    owned(&mut p, env, "stop()")?;
    let l = p.live.take().ok_or_else(|| fault("fero: stop() before start()"))?;
    Ok(l.stop())
}

/// The environment `env` is being torn down (its cleanup hook): its
/// server, if it runs one, stopped and its wake let go, before Node frees
/// the wake. Anything else is left as it is.
pub(crate) fn gone(env: usize) {
    if let Some(l) = process().live.take_if(|l| l.env == env) {
        l.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::{kind_of, place, Place};

    #[test]
    fn a_kind_is_a_whole_number_from_0_to_255_never_cut() {
        for k in 0..=255u8 {
            assert_eq!(kind_of(f64::from(k)), Some(k));
        }
        assert_eq!(kind_of(-0.0), Some(0));
        for n in [
            11.7,
            4_294_967_307.0,
            -1.0,
            256.0,
            255.5,
            0.5,
            1e300,
            f64::MIN_POSITIVE,
            5e-324,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ] {
            assert_eq!(kind_of(n), None, "{n}");
        }
    }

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
