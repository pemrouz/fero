//! The full-stack world's exports (server/DESIGN.md 2.1): what `world/run.ts`
//! drives the world through. Plain numbers, and two buffers in the module's
//! memory: one JavaScript writes (`full_in`) and one it reads
//! (`full_out_ptr`, `full_out_len`).
//!
//! - `full_begin(config, seed_lo, seed_hi)` begins a seed of the
//!   configuration of that index in `FullConfig::ALL`. One world a
//!   configuration is kept and reset in place.
//! - `full_step() -> kind | endpoint << 8`: the next outside step (0 `End`,
//!   1 `Start`, 2 `Turn`, 3 `Deliver`, 4 `ClientTick`).
//! - `full_stand_in()` runs the Rust driver on the last outside step.
//! - `full_life(server)`, `full_life_seed_lo/hi(server)`, `full_now_lo/hi()`
//!   (world time, in milliseconds).
//! - `full_line(server, kind, len) -> f64`: one line call, its tape event's
//!   kind and its body, the first `len` bytes of the input buffer. A take or
//!   a read leaves the bytes it filled in the output buffer. The result is a
//!   whole number below 2^53, or -1 when the server is down. Bytes that are
//!   not one line call trap.
//! - `full_next(client) -> len`: the client's next event in the output
//!   buffer (a kind byte, 1 up, 2 down, 3 a frame; the link as a `u32`;
//!   then a frame's bytes), 0 when there is none. `full_dial(client, link,
//!   len)` dials the address in the input buffer, `full_send(client, link,
//!   len)` sends the frame there, `full_close(client, link)` closes. A
//!   client is named by its endpoint, as `full_step` names it.
//! - `full_heal()`: its first call in a seed starts the heal (no new
//!   writes, every cut ended, each server down restarted); each later call
//!   adds one calm tick, and traps past the configuration's. JavaScript steps to
//!   `End` after each. `full_settled() -> 0 | 1`. `full_finish() ->
//!   events` runs `finish`. `full_hash_lo/hi()`, and `full_count(which)`:
//!   0 the heal's calm ticks, 1 crashes, 2 cuts, 3 messages lost, 4 leader
//!   gains, as the native seed line prints them; 11 the most bytes any
//!   link's queue held in `flow` this seed, over every life (CL5); 12 the
//!   pictures that waited for their link's room this seed; 13 the steps every
//!   Node took this seed. `full_voters() -> len`: `voters` (2), a seed's
//!   last check, 0 when green, else its red text in the output buffer.
//!   `full_directory() -> len`: `directory`'s (3), read at the calm, the
//!   same way.
//!   `full_gone(server) -> 0 | 1`: whether a machine is killed for good
//!   (spec/HEAL.md 5.1). `full_extra(server) -> tick`: in a directory
//!   world, when this life closes `extra`, else 0. `full_wake_owed(server)
//!   -> 0 | 1`: whether a wake of its main thread is owed.
//!   `full_holds(server, resource) -> 0 | 1`: whether a server holds a
//!   resource, by its place in the configuration's list, on a shared root
//!   (spec/DISK.md 5.1); 1 on any other. `full_open_asks() -> n`:
//!   the asks Node has taken and not yet answered.
//! - `full_seed(config, seed_lo, seed_hi) -> events` runs one seed whole
//!   with the Rust driver.
//! - `full_tape(server, life, thread) -> len`: the tape of a life's kernel
//!   thread since the last read, in the output buffer. `full_tapes() ->
//!   ptr`: the trap table, 16 rows a server, one a kernel thread
//!   (`TRAP_THREADS`), each four `u64` (its tape's address, its length
//!   before the step under way, the end of the room kept for that step, and
//!   the address of two `u64`s, the server's journal's address and length,
//!   kept up to date at each row), all zeros for a thread not made, at one
//!   address for the instance, read after a trap with no call.
//! - The kernel threads (spec/SHELL.md 2.15): `full_threads(setting)`, how a
//!   server's groups sit on its kernel threads in the seeds begun after, in
//!   every world of the instance: 0 `one`, 1 `group`, which is the module's
//!   own. `full_life_threads(server, life) -> n`: how many threads the life
//!   made. `full_refused(code) -> n` and `full_hand(form)
//!   -> n`: of the last seed, the answers a client link or a kind 9 item
//!   carried with a refusal code, and the hand-offs of a form a Node
//!   stepped.
//!
//! - The dials (server/DESIGN.md 2.1), each for every world of the instance,
//!   made now or later: `rule_off(len)` switches one rule off in the Rust
//!   half, its id the input buffer's UTF-8, armed before each Node step;
//!   `rule_off(0)` switches every rule on. `full_readers(on)` and
//!   `full_ring_cap(cap)`: the Rust driver's readers dial and `flow`'s ring
//!   cap, for the seeds begun after. `full_heal_ticks(n)`: the heal's calm
//!   ticks, for the seeds begun after. `full_owed(on)`: a shared root's
//!   servers give the two answers `io` owes (spec/DISK.md 5.1).
//!   `full_flow_dial(config, which) ->
//!   bytes`: a configuration's `flow` dial, 0 the ring cap, 1 the part cap, 2
//!   the link queue cap, 3 the frame budget. Under the setting of
//!   `full_threads`, which the queue cap follows (spec/SHELL.md 2.15).
//! - What a driver in JavaScript did, for the seed under way:
//!   `full_reader_due(server, tick)` tells `finish` what a driver in
//!   JavaScript did with a life's local readers: the tick they fall due, or
//!   `0xffffffff` once made. `full_acked(len)` hands `finish` writes a client
//!   in JavaScript was told are `done`, from the input buffer: each its
//!   resource's name (a text), its row key (SHAPES 5.1's list) and its
//!   version (a position), back to back; bytes that do not read so trap.
//!   `full_begin` forgets them.
//! - The deriver's turns (server/derive/DESIGN.md 5.1), for the seed under
//!   way: `full_due(server, tick)`, the tick a main thread in JavaScript asks
//!   to step at, or `0xffffffff` for none; phase 8 gives the server a turn
//!   then, as for a wake. `full_woke(server) -> 1 | 0`: whether Node woke the
//!   main thread for the turn just given, or it only fell due.
//!
//! - The recorder (spec/RECORDER.md 5.1): `full_journal(server) -> len` puts
//!   the server's stand-in journal whole in the output buffer, in SHAPES's
//!   bytes, one segment a life. `full_trace(server, lives, every, threads,
//!   len) -> len` runs `tape-read` on the input buffer's first `len` bytes,
//!   read as `lives` lives, each a `u32` count of tapes, one a kernel thread,
//!   then each tape's `u32` length and its bytes, then the `u32` length and
//!   the bytes of the life's ids (`full_ids`); then the journal, of a run
//!   under the setting `threads` (`full_threads`'s number): 0 when green,
//!   with the trace digest, the rows and the pointers checked, three `u64`s,
//!   in the output buffer; else the length of the red text it puts there. It
//!   reads no world. `full_every(n)`: `every` for the tapes begun after, in
//!   every world of the instance; 0 for a tape that records nothing.
//!
//! - The replay (spec/RECORDER.md 2.7), in `replay.rs` beside this file, on
//!   its buffers: `full_replay`, `full_replay_at` and `full_rot`.
//!
//! A panic traps as before, its text at `panic_ptr` and `panic_len`;
//! after a trap the instance is spent.

use crate::replay::split;
use crate::{halves, hook_panics, whole};
use sim::exec::{Exec, Outcome, Outside};
use sim::full::{FullConfig, FullWorld, Refusal, Setting, START_MS};
use sim::full_client::{finish, heal_more, heal_start, run_full_seed, settled, voters_end, Driver};
use sim::full_root::Dials;
use std::cell::RefCell;

/// The setting a number names (`full_threads`).
pub(crate) fn setting(n: u32) -> Setting {
    match n {
        0 => Setting::One,
        1 => Setting::Group,
        2..=4 => Setting::Shared(n),
        _ => panic!("full: no setting of number {n}"),
    }
}

/// One configuration's world and its Rust driver.
#[derive(Debug)]
struct One {
    exec: Exec<FullWorld>,
    driver: Driver,
}

/// The state behind the exports.
#[derive(Debug)]
struct Full {
    /// One world a configuration, by its index in `FullConfig::ALL`, made
    /// when first begun.
    worlds: [Option<One>; FullConfig::ALL.len()],
    /// The configuration in use: the world that holds the trap table.
    current: usize,
    /// The last outside step, for `full_stand_in`.
    last: Option<Outside>,
    /// The heal's calm ticks so far; none before `full_heal`.
    healed: Option<u32>,
    /// The last seed's outcome.
    outcome: Outcome,
    input: Vec<u8>,
    output: Vec<u8>,
    /// The dials, for every world, made now or later: the rule switched off,
    /// the readers dial, `flow`'s ring cap, the heal's calm ticks.
    plant: Option<&'static str>,
    readers: bool,
    ring_cap: Option<u64>,
    heal_ticks: Option<u32>,
    owed: bool,
    /// `every` for each tape begun after, `None` for no tape.
    every: Option<u32>,
    /// How a server's groups sit on its kernel threads.
    threads: Setting,
}

impl Full {
    /// The world of `config`, made if new, and made the one in use: the
    /// trap table moves to it, so its address stays the instance's.
    fn take_up(&mut self, config: u32) -> &mut One {
        let k = usize::try_from(config).expect("a configuration index fits");
        let cfg = *FullConfig::ALL.get(k).unwrap_or_else(|| panic!("full: no configuration of index {config}"));
        if self.worlds[k].is_none() {
            let mut one = One { exec: Exec::new(FullWorld::new(cfg)), driver: Driver::new(cfg) };
            self.dial(&mut one);
            self.worlds[k] = Some(one);
        }
        if k != self.current {
            // The trap table moves from the world in use to this one.
            let (lo, hi) = self.worlds.split_at_mut(k.max(self.current));
            if let (Some(a), Some(b)) = (&mut lo[k.min(self.current)], &mut hi[0]) {
                a.exec.world_mut().swap_trap(b.exec.world_mut());
            }
            self.current = k;
        }
        self.worlds[k].as_mut().expect("made above")
    }

    /// Puts the dials on one world.
    fn dial(&self, one: &mut One) {
        let w = one.exec.world_mut();
        w.set_plant(self.plant);
        if let Some(cap) = self.ring_cap {
            w.set_ring_cap(cap);
        }
        if let Some(n) = self.heal_ticks {
            w.set_heal_ticks(n);
        }
        w.set_root_dials(Dials { owed: self.owed, ..Dials::default() });
        w.set_every(self.every);
        w.set_threads(self.threads);
        one.driver.set_readers(self.readers);
    }

    /// Puts the dials on every world made.
    fn dial_all(&mut self) {
        let mut worlds = core::mem::take(&mut self.worlds);
        for one in worlds.iter_mut().flatten() {
            self.dial(one);
        }
        self.worlds = worlds;
    }

    /// The world in use.
    fn one(&mut self) -> &mut One {
        let k = self.current;
        self.worlds[k].as_mut().expect("full: no seed begun")
    }
}

thread_local! {
    static FULL: RefCell<Full> = const { RefCell::new(Full {
        worlds: [const { None }; FullConfig::ALL.len()],
        current: 0,
        last: None,
        healed: None,
        outcome: Outcome { events: 0, hash: 0 },
        input: Vec::new(),
        output: Vec::new(),
        plant: None,
        readers: false,
        ring_cap: None,
        heal_ticks: None,
        owed: false,
        every: Some(1),
        threads: Setting::Group,
    }) };
}

fn with<T>(f: impl FnOnce(&mut Full) -> T) -> T {
    hook_panics();
    FULL.with_borrow_mut(f)
}

/// The input buffer's first `len` bytes, the output buffer and the rule
/// switched off in the Rust half, for the exports in `replay.rs`
/// (spec/RECORDER.md 2.7).
pub(crate) fn with_io<T>(len: u32, g: impl FnOnce(&[u8], &mut Vec<u8>, Option<&'static str>) -> T) -> T {
    with(|f| {
        let bytes = f.input.get(..ix(len)).expect("full: the bytes are in the input buffer");
        g(bytes, &mut f.output, f.plant)
    })
}

/// The world of configuration `config`, made if new and made the one in use,
/// for the exports in `replay.rs`.
pub(crate) fn with_world<T>(config: u32, g: impl FnOnce(&mut FullWorld) -> T) -> T {
    with(|f| g(f.take_up(config).exec.world_mut()))
}

fn len32(n: usize) -> u32 {
    u32::try_from(n).expect("a length fits 32 bits")
}

fn ix(n: u32) -> usize {
    usize::try_from(n).expect("a u32 fits a usize")
}

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names here start with `full_`, and no other symbol of the
// module does. Each function takes and returns plain numbers only; a
// pointer it returns is an address JavaScript reads or writes through its
// view of the module's memory, never one this side reads through.

/// Makes the input buffer `len` bytes long and gives its address.
// SAFETY: the name `full_in` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_in(len: u32) -> *mut u8 {
    with(|f| {
        f.input.clear();
        f.input.resize(ix(len), 0);
        f.input.as_mut_ptr()
    })
}

/// The output buffer's address.
// SAFETY: the name `full_out_ptr` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_out_ptr() -> *const u8 {
    with(|f| f.output.as_ptr())
}

/// The output buffer's length.
// SAFETY: the name `full_out_len` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_out_len() -> u32 {
    with(|f| len32(f.output.len()))
}

/// Begins a seed of configuration `config`.
// SAFETY: the name `full_begin` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_begin(config: u32, seed_lo: u32, seed_hi: u32) {
    with(|f| {
        f.last = None;
        f.healed = None;
        let one = f.take_up(config);
        let seed = whole(seed_lo, seed_hi);
        let chaos = one.exec.world().config().chaos;
        one.exec.begin(seed, chaos);
        one.driver.reset(seed);
    });
}

/// The next outside step: its kind, and its endpoint above the low byte.
// SAFETY: the name `full_step` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_step() -> u32 {
    with(|f| {
        let step = f.one().exec.step();
        f.last = Some(step);
        match step {
            Outside::End => 0,
            Outside::Start { server } => 1 | server << 8,
            Outside::Turn { server } => 2 | server << 8,
            Outside::Deliver { client } => 3 | client << 8,
            Outside::ClientTick { client } => 4 | client << 8,
        }
    })
}

/// Runs the Rust driver on the last outside step.
// SAFETY: the name `full_stand_in` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_stand_in() {
    with(|f| {
        let step = f.last.expect("full: no outside step to stand in for");
        let one = f.one();
        one.driver.on(&mut one.exec, step);
    });
}

/// A server's life.
// SAFETY: the name `full_life` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_life(server: u32) -> u32 {
    with(|f| f.one().exec.world().life(server))
}

/// The low half of a server's life's seed.
// SAFETY: the name `full_life_seed_lo` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_life_seed_lo(server: u32) -> u32 {
    with(|f| halves(f.one().exec.world().life_seed(server)).0)
}

/// The high half of a server's life's seed.
// SAFETY: the name `full_life_seed_hi` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_life_seed_hi(server: u32) -> u32 {
    with(|f| halves(f.one().exec.world().life_seed(server)).1)
}

/// World time in milliseconds: the executive's tick, which the Rust driver
/// reads. The world's own clock moves only when it runs a tick or a
/// delivery, so at a life's start after a crash it can still read the tick
/// before.
fn now_ms(f: &mut Full) -> u64 {
    START_MS + u64::from(f.one().exec.now())
}

/// The low half of world time, in milliseconds.
// SAFETY: the name `full_now_lo` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_now_lo() -> u32 {
    with(|f| halves(now_ms(f)).0)
}

/// The high half of world time, in milliseconds.
// SAFETY: the name `full_now_hi` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_now_hi() -> u32 {
    with(|f| halves(now_ms(f)).1)
}

/// One line call: its kind, and its body in the input buffer.
// SAFETY: the name `full_line` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_line(server: u32, kind: u32, len: u32) -> f64 {
    with(|f| {
        let kind = u8::try_from(kind).expect("full: a line call's kind is a byte");
        let body = f.input.get(..ix(len)).expect("full: the body is in the input buffer").to_vec();
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        let r = one.exec.act(|w, out| w.line_call(server, kind, &body, output, out));
        match r {
            Ok(n) => {
                assert!(n < 1 << 53, "full: a line call's result {n} is past 2^53");
                // Below 2^53, the conversion is exact.
                #[allow(clippy::cast_precision_loss, clippy::as_conversions)]
                let n = n as f64;
                n
            }
            Err(Refusal::Down) => {
                output.clear();
                -1.0
            }
            Err(Refusal::Bytes(why)) => panic!("full: the line refuses the call: {why}"),
        }
    })
}

/// The client's next event, in the output buffer; its length, 0 for none.
// SAFETY: the name `full_next` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_next(client: u32) -> u32 {
    with(|f| {
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        if one.exec.world_mut().client_next_bytes(client, output) {
            len32(output.len())
        } else {
            0
        }
    })
}

/// A client dials the address in the input buffer as its link `link`.
// SAFETY: the name `full_dial` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_dial(client: u32, link: u32, len: u32) {
    with(|f| {
        let address = f.input.get(..ix(len)).expect("full: the address is in the input buffer").to_vec();
        f.one().exec.act(|w, out| w.client_dial(client, link, &address, out));
    });
}

/// A client sends the frame in the input buffer on its link `link`.
// SAFETY: the name `full_send` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_send(client: u32, link: u32, len: u32) {
    with(|f| {
        let frame = f.input.get(..ix(len)).expect("full: the frame is in the input buffer").to_vec();
        f.one().exec.act(|w, out| w.client_send(client, link, &frame, out));
    });
}

/// A client closes its link `link`.
// SAFETY: the name `full_close` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_close(client: u32, link: u32) {
    with(|f| f.one().exec.act(|w, out| w.client_close(client, link, out)));
}

/// Starts the heal, or adds one calm tick to it.
// SAFETY: the name `full_heal` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_heal() {
    with(|f| {
        let healed = f.healed;
        let one = f.one();
        let n = match healed {
            None => {
                heal_start(&mut one.exec, &mut one.driver);
                0
            }
            Some(n) => {
                heal_more(&mut one.exec, &one.driver, n + 1);
                n + 1
            }
        };
        f.healed = Some(n);
    });
}

/// Whether the seed settled: 1 or 0.
// SAFETY: the name `full_settled` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_settled() -> u32 {
    with(|f| {
        let one = f.one();
        u32::from(settled(&one.exec, &one.driver))
    })
}

/// How many asks Node has taken and not yet answered, in every server's
/// life: what `finish`'s `node-asks` check reads. `world/run.ts` waits for 0
/// in the heal with the TypeScript clients, whose copies carry a deadline of
/// a second or two.
// SAFETY: the name `full_open_asks` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_open_asks() -> u32 {
    with(|f| len32(f.one().exec.world().open_asks().len()))
}

/// Ends the seed with `finish`. Returns the number of events.
// SAFETY: the name `full_finish` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_finish() -> u32 {
    with(|f| {
        let one = f.one();
        let o = finish(&mut one.exec, &one.driver);
        f.outcome = o;
        u32::try_from(o.events).expect("the event count fits 32 bits")
    })
}

/// `voters` (2), after every other check of the seed: 0 when green, else
/// the length of its red text in the output buffer.
// SAFETY: the name `full_voters` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_voters() -> u32 {
    with(|f| {
        let red = voters_end(f.one().exec.world()).unwrap_or_default();
        f.output.clear();
        f.output.extend_from_slice(red.as_bytes());
        len32(f.output.len())
    })
}

/// `directory`'s (3), read once the seed is calm, before the end's other
/// checks (spec/HEAL.md 5.1): 0 when green, else the length of its red
/// text in the output buffer.
// SAFETY: the name `full_directory` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_directory() -> u32 {
    with(|f| {
        let red = f.one().exec.world().directory_end().unwrap_or_default();
        f.output.clear();
        f.output.extend_from_slice(red.as_bytes());
        len32(f.output.len())
    })
}

/// Whether a machine is killed for good: 1, else 0.
// SAFETY: the name `full_gone` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_gone(server: u32) -> u32 {
    with(|f| u32::from(f.one().exec.world().machines.is_gone(server)))
}

/// Whether a server holds a resource of the configuration's list: 1, else 0.
// SAFETY: the name `full_holds` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_holds(server: u32, resource: u32) -> u32 {
    with(|f| u32::from(f.one().exec.world().holds(server, resource)))
}

/// In a directory world, the tick at which this life of a server closes
/// `extra`; 0 elsewhere.
// SAFETY: the name `full_extra` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_extra(server: u32) -> u32 {
    with(|f| f.one().exec.world().extra_close(server).unwrap_or(0))
}

/// Whether a wake of a server's main thread is owed: 1, else 0.
// SAFETY: the name `full_wake_owed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_wake_owed(server: u32) -> u32 {
    with(|f| u32::from(f.one().exec.world().wake_owed(server)))
}

/// Runs one seed whole with the Rust driver. Returns the number of events.
// SAFETY: the name `full_seed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_seed(config: u32, seed_lo: u32, seed_hi: u32) -> u32 {
    with(|f| {
        f.last = None;
        f.healed = None;
        let one = f.take_up(config);
        let o = run_full_seed(&mut one.exec, &mut one.driver, whole(seed_lo, seed_hi));
        f.outcome = o;
        u32::try_from(o.events).expect("the event count fits 32 bits")
    })
}

/// The low half of the last seed's trace hash.
// SAFETY: the name `full_hash_lo` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_hash_lo() -> u32 {
    with(|f| halves(f.outcome.hash).0)
}

/// The high half of the last seed's trace hash.
// SAFETY: the name `full_hash_hi` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_hash_hi() -> u32 {
    with(|f| halves(f.outcome.hash).1)
}

/// One count of the last seed, as the native seed line prints them: 0 the
/// heal's calm ticks, 1 crashes, 2 cuts, 3 messages lost, 4 leader gains; the
/// deriver's reach counts, 5 crashes of a `totals` leader with a marked
/// record past its commit, 6 `Past`s of `orders` given to local readers; the
/// fresh points, 7 asked, 8 reached, 9 not reached, and 10 read states
/// dropped as another life's; 11, the most bytes any link's queue held in
/// `flow` (CL5); and since V5-63 question 3, 12, the pictures that waited for
/// their link's room (the client's page 2.10, "A picture across steps").
// SAFETY: the name `full_count` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_count(which: u32) -> u32 {
    with(|f| {
        let c = f.one().exec.world().counters;
        let n = match which {
            0 => c.heal,
            1 => c.crashes,
            2 => c.cuts,
            3 => c.lost,
            4 => c.gains,
            5 => c.marked_tail_kills,
            6 => c.pasts,
            7 => c.fresh_asked,
            8 => c.fresh_reached,
            9 => c.fresh_not,
            10 => c.fresh_stale,
            11 => f.one().exec.world().flow_peak(),
            12 => f.one().exec.world().flow_waited(),
            13 => c.node_steps,
            _ => panic!("full: no count {which}"),
        };
        u32::try_from(n).expect("a count fits 32 bits")
    })
}

/// The tape of a life's kernel thread since its last read, in the output
/// buffer; its length.
// SAFETY: the name `full_tape` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_tape(server: u32, life: u32, thread: u32) -> u32 {
    with(|f| {
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        output.clear();
        output.extend_from_slice(one.exec.world_mut().tape_since(server, life, thread));
        len32(output.len())
    })
}

/// The id files a server's life made its front with, as text
/// (`sim::full_found::ids_text`), in the output buffer; its length. A
/// trace keeps it beside the life's tapes, for a replay.
// SAFETY: the name `full_ids` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_ids(server: u32, life: u32) -> u32 {
    with(|f| {
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        let ids = one.exec.world().ids(server);
        let text = ids.get(ix(life) - 1).expect("full: a life the server ran");
        output.clear();
        output.extend_from_slice(text.as_bytes());
        len32(output.len())
    })
}

/// The id the world's store holds for the name in the input buffer's first
/// `len` bytes (UTF-8), its 16 bytes in the output buffer; 0 bytes before
/// one is created. Gives the output's length.
// SAFETY: the name `full_id` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_id(len: u32) -> u32 {
    with(|f| {
        let name = f.input.get(..ix(len)).expect("full: the name is in the input buffer").to_vec();
        let name = core::str::from_utf8(&name).expect("full: a resource's name is UTF-8");
        let id = f.one().exec.world().id(name);
        f.output.clear();
        if id != [0; 16] {
            f.output.extend_from_slice(&id);
        }
        len32(f.output.len())
    })
}

/// How many kernel threads a server's life made.
// SAFETY: the name `full_life_threads` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_life_threads(server: u32, life: u32) -> u32 {
    with(|f| f.one().exec.world().threads(server, life))
}

/// How a server's groups sit on its kernel threads, in the seeds begun
/// after: 0 `one`, 1 `group`, 2 to 4 that many threads the groups share.
// SAFETY: the name `full_threads` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_threads(threads: u32) {
    with(|f| {
        f.threads = setting(threads);
        f.dial_all();
    });
}

/// How many answers a client link or a kind 9 item carried with refusal
/// code `code` in the last seed.
// SAFETY: the name `full_refused` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_refused(code: u32) -> u32 {
    with(|f| {
        let code = u8::try_from(code).expect("full: a refusal's code is a byte");
        let n = f.one().exec.world().refused().get(&code).copied().unwrap_or(0);
        u32::try_from(n).expect("a count fits 32 bits")
    })
}

/// How many hand-offs of form `form` a Node stepped in the last seed.
// SAFETY: the name `full_hand` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_hand(form: u32) -> u32 {
    with(|f| {
        let n = f.one().exec.world().counters.hands.get(ix(form)).copied().expect("full: a form of kind 23");
        u32::try_from(n).expect("a count fits 32 bits")
    })
}

/// The trap table's address, one for the instance.
// SAFETY: the name `full_tapes` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_tapes() -> *const u64 {
    with(|f| {
        let k = u32::try_from(f.current).expect("an index fits");
        f.take_up(k).exec.world().trap_table().as_ptr()
    })
}

// The dials (server/DESIGN.md 2.1). `rule_off` keeps the name the server
// page's 4.1 gives it, the one export here that does not start with `full_`;
// no other symbol of the module has it.

/// Switches one rule off in the Rust half, by its id in the input buffer's
/// first `len` bytes, or every rule on when `len` is 0.
// SAFETY: the name `rule_off` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn rule_off(len: u32) {
    with(|f| {
        let plant = if len == 0 {
            None
        } else {
            let id = f.input.get(..ix(len)).expect("rule_off: the id is in the input buffer");
            let id = std::str::from_utf8(id).expect("rule_off: an id is UTF-8");
            // One id a call, and a run makes few: each is kept for the
            // instance's life, as the switch reads it before each Node step.
            let id: &'static str = Box::leak(String::from(id).into_boxed_str());
            Some(id)
        };
        f.plant = plant;
        f.dial_all();
    });
}

/// The readers dial, for the seeds begun after: 1 on, 0 off.
// SAFETY: the name `full_readers` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_readers(on: u32) {
    with(|f| {
        f.readers = on != 0;
        f.dial_all();
    });
}

/// `flow`'s ring cap in bytes, for the seeds begun after.
// SAFETY: the name `full_ring_cap` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_ring_cap(cap: u32) {
    with(|f| {
        f.ring_cap = Some(u64::from(cap));
        f.dial_all();
    });
}

/// One of `flow`'s dials as configuration `config` (its index in
/// `FullConfig::ALL`) sets it, in bytes: 0 the ring cap, 1 the part cap, 2
/// the link queue cap, 3 the frame budget. The world's checks read them here,
/// not from a copy of their own.
// SAFETY: the name `full_flow_dial` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_flow_dial(config: u32, which: u32) -> u32 {
    let k = usize::try_from(config).expect("a u32 fits a usize");
    let cfg = FullConfig::ALL.get(k).unwrap_or_else(|| panic!("full: no configuration of index {config}"));
    let d = cfg.dials(with(|f| f.threads));
    let n = match which {
        0 => d.ring_cap,
        1 => d.part_cap,
        2 => d.queue_cap,
        3 => d.frame_budget,
        _ => panic!("full: no dial {which}"),
    };
    u32::try_from(n).expect("a dial fits 32 bits")
}

/// The heal's calm ticks, for the seeds begun after.
// SAFETY: the name `full_heal_ticks` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_heal_ticks(n: u32) {
    with(|f| {
        f.heal_ticks = Some(n);
        f.dial_all();
    });
}

/// Whether a shared root's servers give the answers `io` owes.
// SAFETY: the name `full_owed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_owed(on: u32) {
    with(|f| {
        f.owed = on != 0;
        f.dial_all();
    });
}

/// What a driver in JavaScript did with a server's local readers in the
/// seed under way: the tick they fall due, or `0xffffffff` once made.
// SAFETY: the name `full_reader_due` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_reader_due(server: u32, tick: u32) {
    with(|f| {
        let due = (tick != u32::MAX).then_some(tick);
        f.one().driver.set_reader_due(server, due);
    });
}

/// The tick a server's main thread in JavaScript asks to step at, or
/// `0xffffffff` for none: phase 8 gives it a turn then (the deriver's page
/// 5.1).
// SAFETY: the name `full_due` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_due(server: u32, tick: u32) {
    with(|f| {
        let due = (tick != u32::MAX).then_some(tick);
        f.one().exec.world_mut().set_due(server, due);
    });
}

/// Whether Node woke the main thread of `server` for the turn phase 8 just
/// gave it: 1, or 0 for a turn that only fell due.
// SAFETY: the name `full_woke` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_woke(server: u32) -> u32 {
    with(|f| u32::from(f.one().exec.world().turn_woke(server)))
}

/// Writes a client in JavaScript was told are `done`, for `finish`, from
/// the input buffer's first `len` bytes: each a name, a row key and a
/// version.
// SAFETY: the name `full_acked` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_acked(len: u32) {
    with(|f| {
        let bytes = f.input.get(..ix(len)).expect("full: the acked writes are in the input buffer").to_vec();
        f.one().driver.add_acked_bytes(&bytes);
    });
}

// The recorder's exports (spec/RECORDER.md 5.1).

/// A server's stand-in journal whole, in the output buffer; its length.
// SAFETY: the name `full_journal` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_journal(server: u32) -> u32 {
    with(|f| {
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        output.clear();
        output.extend_from_slice(one.exec.world().journal(server).bytes());
        len32(output.len())
    })
}

/// `tape-read` on the input buffer's first `len` bytes, in the layout
/// `full_replay` reads (`replay::split`); the lives' ids are not read. 0
/// when green, the trace digest, the rows and the pointers checked in the
/// output buffer; else the length of the red text there. Bytes not so laid
/// out trap.
// SAFETY: the name `full_trace` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_trace(server: u32, lives: u32, every: u32, threads: u32, len: u32) -> u32 {
    with(|f| {
        let bytes = f.input.get(..ix(len)).expect("full_trace: the trace is in the input buffer");
        let (tapes, _, journal) = split(bytes, lives);
        let shared = f.worlds[f.current].as_ref().is_some_and(|one| one.exec.world().shares());
        let out = sim::full_trace::read_server(server, (every, setting(threads), shared), &tapes, journal);
        f.output.clear();
        match out {
            Ok(r) => {
                for v in [r.digest, r.rows, r.pointers] {
                    f.output.extend_from_slice(&v.to_le_bytes());
                }
                0
            }
            Err(text) => {
                f.output.extend_from_slice(text.as_bytes());
                len32(f.output.len())
            }
        }
    })
}

/// `every` for the tapes begun after, in every world: 0 for a tape that
/// records nothing.
// SAFETY: the name `full_every` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_every(n: u32) {
    with(|f| {
        f.every = (n != 0).then_some(n);
        f.dial_all();
    });
}

/// The committed log of one group of a resource, its name the input
/// buffer's first `len` bytes (UTF-8), in the output buffer: the bytes of
/// each entry of server 0's copy that holds a batch, from index 1 to its
/// applied index, one after another (client DESIGN 5.1). Gives the output's
/// length. Read after `full_finish`; it changes nothing.
// SAFETY: the name `full_log` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_log(len: u32, group: u32) -> u32 {
    with(|f| {
        let name = f.input.get(..ix(len)).expect("full: the name is in the input buffer").to_vec();
        let name = core::str::from_utf8(&name).expect("full: a resource's name is UTF-8");
        let group = u16::try_from(group).expect("full: a group number fits 16 bits");
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        if let Err(why) = one.exec.world().log(name, group, output) {
            panic!("monitor: log: {why}");
        }
        len32(output.len())
    })
}

/// The world cuts the log of each group of a resource as a reader below the
/// ring sees it, its name the input buffer's first `len` bytes (UTF-8). The
/// output buffer gives each group cut: its number (`u16`), its cut index
/// (`u64`), its count of positions (`u32`), then each position's slot (`u16`)
/// and sequence (`u64`), all little-endian. Gives the output's length.
// SAFETY: the name `full_cut` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_cut(len: u32) -> u32 {
    with(|f| {
        let name = f.input.get(..ix(len)).expect("full: the name is in the input buffer").to_vec();
        let name = core::str::from_utf8(&name).expect("full: a resource's name is UTF-8");
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        let made = one.exec.world_mut().cut_log(name).unwrap_or_else(|why| panic!("monitor: cut: {why}"));
        output.clear();
        for c in made {
            output.extend_from_slice(&c.group.to_le_bytes());
            output.extend_from_slice(&c.index.to_le_bytes());
            output.extend_from_slice(&len32(c.at.len()).to_le_bytes());
            for (slot, seq) in c.at {
                output.extend_from_slice(&slot.to_le_bytes());
                output.extend_from_slice(&seq.to_le_bytes());
            }
        }
        len32(output.len())
    })
}

/// The committed entries of one group of a resource from index `from`, as
/// the copy whose disk holds the highest commit index has them, the name the
/// input buffer's first `len` bytes: in the output buffer, that commit index
/// (`u64`, little-endian), then each batch's bytes, each starting with its
/// length. Gives the output's length. It changes nothing.
// SAFETY: the name `full_committed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_committed(len: u32, group: u32, from: u32) -> u32 {
    with(|f| {
        let name = f.input.get(..ix(len)).expect("full: the name is in the input buffer").to_vec();
        let name = core::str::from_utf8(&name).expect("full: a resource's name is UTF-8");
        let group = u16::try_from(group).expect("full: a group number fits 16 bits");
        let k = f.current;
        let (one, output) = (f.worlds[k].as_mut().expect("full: no seed begun"), &mut f.output);
        let mut batches = Vec::new();
        let commit = one
            .exec
            .world()
            .committed(name, group, u64::from(from), &mut batches)
            .unwrap_or_else(|why| panic!("monitor: committed: {why}"));
        output.clear();
        output.extend_from_slice(&commit.to_le_bytes());
        output.extend_from_slice(&batches);
        len32(output.len())
    })
}
