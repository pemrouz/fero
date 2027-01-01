#!/usr/bin/env node
// Prints the seed lines of the full-stack world (server/DESIGN.md 2.1), run in the
// WASM build: one line a seed, the line `sim-run full` prints, so the two can be
// compared byte for byte (full-compare.sh).
//
//   node crates/wasm/full.mjs <the .wasm> <configs> <from> <count> [seed|steps] [one|group]
//
// The last word is how a server's groups sit on its kernel threads (`full_threads`,
// spec/SHELL.md 2.15): `group`, the module's own, unless given. <configs> is a
// comma list of `base` and `solo`, run in that order in one instance. `seed` (the
// default) runs each seed whole inside the module with the Rust driver
// (`full_seed`). `steps` drives each seed from here, one outside step at a time,
// through the calls `world/run.ts` will use: a life's start opens the
// configuration's resources and a turn takes into 1 MiB until a take ends without
// kind 13, each through `full_line`; a client's step is the Rust stand-in's
// (`full_stand_in`); then the heal (`full_heal` until `full_settled`) and
// `finish`. In `steps` it also checks that the trap table stays at one address,
// across seeds and configurations, that each tape of each life, one a kernel
// thread, comes out whole since its last read, that each server's journal
// (`full_journal`) is the bytes the fourth word of each of its threads' rows of
// the trap table names, the rows of threads not made all zeros, and that its tapes,
// ids and journal read green through `full_trace`, that world time reads back as the
// world's (`full_now_*`) and that each life's seed is the one the world draws
// (`full_life_seed_*`). Both modes must print the same lines. A seed that panics
// prints a `FAIL` line with the panic's message and stops its configuration; the
// process then exits 1.
//
// In `steps`, when `solo` is among the configurations, the client calls
// are checked too, on a `solo` seed of their own whose line is not printed
// (`clientCheck` below); it prints `ok client calls` or a `FAIL` line. With `base`
// and `solo` both, the exports that a run by steps reaches alone are checked first
// (`exportCheck`): `rule_off`, `full_heal_ticks` and `full_acked`, each turning a
// seed of its own red by the monitor it reaches; `full_log`, each group's batches
// read whole; world time at a life's start (`full_now_*`, the executive's tick)
// with `full_reader_due`, on `base` seeds with readers whose lines must be the
// Rust driver's own; and `full_open_asks`. It prints `ok exports` or a `FAIL`
// line.
import { readFileSync } from 'node:fs'

const RESOURCES = { base: ['orders', 'totals'], solo: ['orders'] }
const SERVERS = { base: 3, solo: 1 }
const ALL = Object.keys(RESOURCES)
const THREADS = ['one', 'group']
const [wasm, configsArg, fromArg, countArg, modeArg, threadsArg] = process.argv.slice(2)
const threads = threadsArg ?? 'group'
const mode = modeArg ?? 'seed'
const names = (configsArg ?? '').split(',')
if (!wasm || !/^\d+$/.test(fromArg ?? '') || !/^\d+$/.test(countArg ?? '') || !['seed', 'steps'].includes(mode) ||
    !names.every((n) => ALL.includes(n)) || !THREADS.includes(threads)) {
  console.error('usage: node crates/wasm/full.mjs <the .wasm> <base|solo,...> <from> <count> [seed|steps] [one|group]')
  process.exit(2)
}
const module = new WebAssembly.Module(readFileSync(wasm))
const instance = () => {
  const made = new WebAssembly.Instance(module).exports
  made.full_threads(THREADS.indexOf(threads))
  return made
}

// SHAPES 10.4's kinds of the two calls made here, and the tape's bodies.
const OPEN = 14, TAKE = 11
const varint = (n) => {
  const out = []
  for (; n >= 0x80; n = Math.floor(n / 0x80)) out.push((n % 0x80) | 0x80)
  out.push(n)
  return out
}
const text = (s) => new TextEncoder().encode(s)
const openBody = (name) => {
  const b = text(name)
  // 1 an open, the name as text, the options `{ rows: 'grouped' }`, whose
  // rows the world's clients write.
  return [1, ...varint(b.length), ...b, 8, 1, 4, ...text('rows'), 7, 7, ...text('grouped')]
}
const TAKE_BODY = varint(1 << 20)

const lo = (s) => Number(s & 0xffffffffn)
const hi = (s) => Number(s >> 32n)
const hex = (x) => (x >>> 0).toString(16).padStart(8, '0')
const u64 = (lo, hi) => (BigInt(hi >>> 0) << 32n) | BigInt(lo >>> 0)

// World time at tick 0 (server/DESIGN.md 2.2); a tick is one millisecond.
const START_MS = 1_700_000_000_000n
// sim's `mix`, splitmix64's output step, for a life's seed.
const M64 = (1n << 64n) - 1n
const mix = (v) => {
  let z = v & M64
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & M64
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & M64
  return z ^ (z >> 31n)
}

let x = instance()
/** Puts `bytes` in the input buffer; gives their length. */
const input = (bytes) => {
  // `full_in` may grow the memory, which detaches a view made before it.
  const at = x.full_in(bytes.length)
  new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes)
  return bytes.length
}
const line = (server, kind, body) => x.full_line(server, kind, input(body))

/** Kind 13, "more": a take that ends with it left items behind (SHAPES 10.3). */
const MORE = 13

/** Whether a take's `n` bytes of items end with kind 13. */
const more = (n) => {
  const b = new Uint8Array(x.memory.buffer, x.full_out_ptr(), n)
  let at = 0
  let last = -1
  while (at < n) {
    if (at + 5 > n) throw new Error(`a take's item at ${at} has no whole head`)
    last = b[at]
    at += 5 + (b[at + 1] | (b[at + 2] << 8) | (b[at + 3] << 16)) + b[at + 4] * 0x1000000
  }
  if (at !== n) throw new Error(`a take's last item runs past its ${n} bytes`)
  return last === MORE
}

/** A turn: takes into 1 MiB until a take ends without kind 13, as the Rust driver's stand-in does. */
const takeAll = (server) => {
  for (;;) {
    const n = line(server, TAKE, TAKE_BODY)
    if (n !== x.full_out_len()) throw new Error(`a take gave ${n} and filled ${x.full_out_len()}`)
    if (n === 0 || !more(n)) return
  }
}

/** World time, read back: never before tick 0 nor past tick 10,000, never back. */
let lastNow = 0n
const checkNow = () => {
  const now = u64(x.full_now_lo(), x.full_now_hi())
  if (now < START_MS || now > START_MS + 10000n || now < lastNow) {
    throw new Error(`world time reads ${now}, after ${lastNow}`)
  }
  lastNow = now
}

/** A life's seed: sim's `mix` of the run's seed, the server and the life. */
const checkLife = (seed, server) => {
  const life = BigInt(x.full_life(server))
  const got = u64(x.full_life_seed_lo(server), x.full_life_seed_hi(server))
  const want = mix(mix(seed ^ (BigInt(server) << 40n)) ^ life)
  if (life < 1n || got !== want) throw new Error(`server ${server} life ${life}: its seed reads ${got}, not ${want}`)
}

/** Steps to `End`, taking each outside step as `world/run.ts` will. */
const run = (name, seed) => {
  for (;;) {
    const s = x.full_step()
    const kind = s & 0xff, at = s >>> 8
    if (kind === 0) return
    checkNow()
    if (kind === 1) {
      checkLife(seed, at)
      for (const r of RESOURCES[name]) line(at, OPEN, openBody(r))
    } else if (kind === 2) {
      takeAll(at)
    } else {
      x.full_stand_in()
    }
  }
}

/** The trap table's rows a server, one a kernel thread (crates/sim's `TRAP_THREADS`). */
const TRAP_THREADS = 16
let trap = null
const steps = (name, c, seed) => {
  x.full_begin(c, lo(seed), hi(seed))
  lastNow = 0n
  run(name, seed)
  x.full_heal()
  run(name, seed)
  while (x.full_settled() === 0) {
    x.full_heal()
    run(name, seed)
  }
  const events = x.full_finish()
  const at = x.full_tapes()
  if (trap === null) trap = at
  if (at !== trap) throw new Error(`the trap table moved from ${trap} to ${at}`)
  for (let s = 0; s < SERVERS[name]; s++) {
    const life = x.full_life(s)
    // Each life's tapes, one a kernel thread, each whole since its last read.
    const parts = []
    for (let l = 1; l <= life; l++) {
      const made = x.full_life_threads(s, l)
      if (made < 1 || made > TRAP_THREADS || (threads === 'one' && made !== 1)) throw new Error(`server ${s} life ${l}: ${made} kernel threads under ${threads}`)
      parts.push(u32le(made))
      for (let t = 0; t < made; t++) {
        const len = x.full_tape(s, l, t)
        if (len === 0 || len !== x.full_out_len()) throw new Error(`server ${s} life ${l} thread ${t}: a tape of ${len} bytes`)
        parts.push(u32le(len), new Uint8Array(x.memory.buffer, x.full_out_ptr(), len).slice())
        if (x.full_tape(s, l, t) !== 0) throw new Error(`server ${s} life ${l} thread ${t}: a tape read twice`)
      }
      // The id files the life made its front with, beside its tapes (`full_ids`).
      const ids = x.full_ids(s, l)
      parts.push(u32le(ids), new Uint8Array(x.memory.buffer, x.full_out_ptr(), ids).slice())
    }
    // The journal, whole, and the fourth word of each thread's row of the trap table naming it as it stands.
    const jlen = x.full_journal(s)
    const journal = new Uint8Array(x.memory.buffer, x.full_out_ptr(), jlen).slice()
    const made = x.full_life_threads(s, life)
    for (let t = 0; t < TRAP_THREADS; t++) {
      const row = new BigUint64Array(x.memory.buffer, at + 32 * (TRAP_THREADS * s + t), 4)
      if (t >= made) {
        if (row.some((w) => w !== 0n)) throw new Error(`server ${s}: a trap table row for thread ${t}, which the life has not`)
        continue
      }
      if (!(row[1] <= row[2])) throw new Error(`server ${s} thread ${t}: a trap table row out of order`)
      const cell = new BigUint64Array(x.memory.buffer, Number(row[3]), 2)
      const named = new Uint8Array(x.memory.buffer, Number(cell[0]), Number(cell[1]))
      if (named.length !== jlen || named.some((b, k) => b !== journal[k])) throw new Error(`server ${s} thread ${t}: the journal cell names other bytes than full_journal gives`)
    }
    // tape-read, through the export, on what was read: green, with a row for each batch.
    const all = new Uint8Array(parts.reduce((a, p) => a + p.length, jlen))
    let k = 0
    for (const p of [...parts, journal]) {
      all.set(p, k)
      k += p.length
    }
    const n = x.full_trace(s, life, 1, THREADS.indexOf(threads), input(all))
    if (n !== 0) throw new Error(`server ${s}: tape-read: ${new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.full_out_ptr(), n))}`)
  }
  return events
}

// The bytes of a frame (SHAPES 7.1): CRC-32/IEEE, a frame's header and
// messages, and a strict enough read of one to check its form.
const CRC = (() => {
  const t = new Uint32Array(256)
  for (let n = 0; n < 256; n++) {
    let c = n
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    t[n] = c >>> 0
  }
  return t
})()
const crc32 = (bytes) => {
  let c = 0xffffffff
  for (const b of bytes) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}
const u32le = (n) => [n & 0xff, (n >>> 8) & 0xff, (n >>> 16) & 0xff, (n >>> 24) & 0xff]
const u32at = (b, at) => (b[at] | (b[at + 1] << 8) | (b[at + 2] << 16) | (b[at + 3] << 24)) >>> 0
const HELLO = 1, PING = 3
const message = (verb, body) => [verb, 0, ...u32le(body.length), ...body]
const frameOf = (messages) => {
  const body = messages.flat()
  const head = [0xf5, 1, 0, 0, ...u32le(body.length)]
  return Uint8Array.from([...head, ...u32le(crc32(Uint8Array.from([...head, ...body]))), ...body])
}
/** A frame's verbs, its header, length and checksum checked. */
const verbsOf = (b) => {
  if (b.length < 12 || b[0] !== 0xf5 || b[1] !== 1 || b[2] !== 0 || b[3] !== 0) throw new Error('not a frame of version 1')
  if (u32at(b, 4) !== b.length - 12) throw new Error(`a frame of ${b.length} bytes says ${u32at(b, 4)} of body`)
  if (crc32(Uint8Array.from([...b.subarray(0, 8), ...b.subarray(12)])) !== u32at(b, 8)) throw new Error('a frame whose checksum fails')
  const verbs = []
  let at = 12
  while (at + 6 <= b.length) {
    verbs.push(b[at])
    at += 6 + u32at(b, at + 2)
  }
  if (at !== b.length) throw new Error('a frame whose messages do not end at its end')
  return verbs
}
// A client's `HELLO` of project `shop` (SHAPES 7.3: version 1, lowest 1,
// role 2, member and disk zero, a nonce, no code hash and no fold
// version), and a `PING` at world time 0.
const CLIENT_HELLO = message(HELLO, [4, ...new TextEncoder().encode('shop'), 1, 1, 2, ...new Array(32).fill(0), ...new Array(16).fill(5), 0, 0])
const A_PING = message(PING, [0x00, 0x68, 0xe5, 0xcf, 0x8b, 0x01, 0x00, 0x00])

/**
 * The client calls, on a `solo` seed with a crash, its client driven from
 * here, not by the stand-in, and the seed's line not printed. The client
 * dials `s0` as link 7 (`full_dial`) and reads the up and the server's
 * `HELLO` through `full_next`, each event's length the output's and its
 * link the one dialed, the frame's header, length and checksum whole. It
 * sends a first frame of its `HELLO` and a `PING` (`full_send`), which the
 * server's end takes apart and answers with a `PING` (`link-pings.5`), and the
 * link must stay up five ticks. It closes the link (`full_close`) and dials
 * again on the same number, which only a close frees, so the next event must
 * be an up. At each of its steps it takes on the server: while the server is
 * down `full_line` gives -1 and fills nothing. A link down while the server
 * crashed starts the dial again. Gives the seed.
 */
const clientCheck = () => {
  const c = ALL.indexOf('solo'), client = SERVERS.solo, L = 7
  const s0 = new TextEncoder().encode('s0')
  const dial = () => {
    x.full_dial(client, L, input(s0))
  }
  const send = (f) => {
    x.full_send(client, L, input(f))
  }
  for (let seed = 1n; seed <= 40n; seed++) {
    const fail = (why) => {
      throw new Error(`the client calls, solo seed ${seed}: ${why}`)
    }
    x.full_begin(c, lo(seed), hi(seed))
    lastNow = 0n
    let phase = 'idle', crashes = 0, quiet = 0, answered = false, down = false
    for (;;) {
      const s = x.full_step()
      const kind = s & 0xff, at = s >>> 8
      if (kind === 0) break
      checkNow()
      if (kind === 1) {
        checkLife(seed, at)
        for (const r of RESOURCES.solo) line(at, OPEN, openBody(r))
        continue
      }
      if (kind === 2) {
        takeAll(at)
        continue
      }
      if (at !== client) fail(`a step of endpoint ${at}, not the client`)
      for (;;) {
        const n = x.full_next(client)
        if (n === 0) break
        if (n !== x.full_out_len()) fail(`an event of ${n} bytes in an output of ${x.full_out_len()}`)
        const b = new Uint8Array(x.memory.buffer, x.full_out_ptr(), n).slice()
        if (u32at(b, 1) !== L) fail(`an event on link ${u32at(b, 1)}, not ${L}`)
        if (b[0] === 1 && (phase === 'dialing' || phase === 'again')) {
          phase = phase === 'dialing' ? 'up' : 'up again'
        } else if (b[0] === 3 && (phase === 'up' || phase === 'up again')) {
          if (verbsOf(b.subarray(5))[0] !== HELLO) fail('the server\'s first frame holds no `HELLO`')
          if (phase === 'up') {
            send(frameOf([CLIENT_HELLO, A_PING]))
            phase = 'sent'
            quiet = 0
            answered = false
          } else {
            x.full_close(client, L)
            phase = 'closed'
          }
        } else if (b[0] === 3 && phase === 'sent' && !answered) {
          const verbs = verbsOf(b.subarray(5))
          if (verbs.length !== 1 || verbs[0] !== PING) fail(`the client's PING answered by verbs ${verbs}`)
          answered = true
        } else if (b[0] === 2 && phase !== 'closed') {
          if (x.full_count(1) === crashes) fail(`link ${L} went down in phase ${phase} with no crash`)
          phase = 'idle'
        } else {
          fail(`an event of kind ${b[0]} in phase ${phase}`)
        }
      }
      const r = line(0, TAKE, TAKE_BODY)
      if (r === -1) {
        if (x.full_out_len() !== 0) fail('a take on a server down filled bytes')
        down = true
        continue
      }
      if (r !== x.full_out_len()) fail(`a take gave ${r} and filled ${x.full_out_len()}`)
      if (phase === 'idle') {
        crashes = x.full_count(1)
        dial()
        phase = 'dialing'
      } else if (phase === 'sent' && kind === 4 && ++quiet >= 5) {
        if (!answered) fail('no answer to the client\'s PING')
        x.full_close(client, L)
        dial()
        phase = 'again'
      }
      if (phase === 'closed' && down) return seed
    }
    if (x.full_count(1) > 0 && !down) fail('a server crashed, and no take while it was down gave -1')
  }
  throw new Error('the client calls: no solo seed of 40 closed its links and met a crash')
}

/**
 * The exports that a run by steps here can reach alone, each on a seed of its own
 * whose line is not printed, each in a fresh instance since each check ends in a
 * trap: `rule_off` with `cluster-version.1` turns a `base` seed red by `frames` on
 * a frame of version 0; `full_heal_ticks(0)` turns the first `base` seed whose
 * heal needs a calm tick red by `finish` (or `node-asks`) after 0 calm ticks;
 * `full_acked` with a write the world never took turns a `solo` seed red by
 * `finish`, and with none leaves it green. The readers dial, the ring cap and
 * `full_reader_due` are checked by the runner's lines against `sim-run full
 * --readers` (full-compare.sh). Gives what it checked.
 */
const exportCheck = () => {
  const panic = () => new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.panic_ptr(), x.panic_len()))
  const fresh = () => {
    x = instance()
    trap = null
  }
  const mustTrap = (what, go, want) => {
    fresh()
    try {
      go()
    } catch (e) {
      const text = x.panic_len() > 0 ? panic() : String(e)
      fresh()
      if (!want.some((w) => text.includes(w))) throw new Error(`${what}: red by another check: ${text}`)
      return
    }
    throw new Error(`${what}: no trap`)
  }
  mustTrap('rule_off', () => {
    x.rule_off(input(new TextEncoder().encode('cluster-version.1')))
    steps('base', 0, 1n)
  }, ['monitor: frames:'])
  mustTrap('full_heal_ticks', () => {
    x.full_heal_ticks(0)
    for (let seed = 1n; seed <= 20n; seed++) steps('base', 0, seed)
  }, ['after 0 calm ticks'])
  // `solo`'s `orders`, row `p0` (a list of one text step), at a version no
  // write reaches.
  const name = new TextEncoder().encode('orders')
  const acked = [name.length, ...name, 1, 1, 2, 0x70, 0x30, 0, ...varint(2 ** 40)]
  fresh()
  stepsAcked('solo', 1, 1n, [])
  mustTrap('full_acked', () => stepsAcked('solo', 1, 1n, acked), ['monitor: finish: a write told `done`'])
  // `full_log` gives each group's committed entries, one after another, a
  // length of 0 alone for one of Raft's own with no batch. The batches:
  // each reads whole (its length, its checksum over the rest, its group,
  // one resource's id), their offsets run on with no gap, and there are
  // records; a name not open traps `monitor: log:`. That every write told
  // `done` has its record there is the client's F-02, on every seed of
  // gate 16 (world/run.ts).
  fresh()
  stepsAcked('solo', 1, 1n, [])
  let records = 0
  for (const group of [0, 1]) {
    const n = x.full_log(input(name), group)
    if (n !== x.full_out_len()) throw new Error(`full_log: gave ${n} and filled ${x.full_out_len()}`)
    const b = new Uint8Array(x.memory.buffer, x.full_out_ptr(), n).slice()
    let at = 0, next = null, id = null
    while (at < n) {
      const len = u32at(b, at)
      if (len === 0) {
        at += 4
        continue
      }
      if (len < 55 || at + len > n) throw new Error(`full_log: group ${group}: a batch of ${len} bytes at ${at} of ${n}`)
      if (crc32(b.subarray(at, at + len - 4)) !== u32at(b, at + len - 4)) throw new Error(`full_log: group ${group}: a batch at ${at} whose checksum fails`)
      const rid = Array.from(b.subarray(at + 4, at + 20)).join()
      if ((id ??= rid) !== rid || (b[at + 20] | (b[at + 21] << 8)) !== group) throw new Error(`full_log: group ${group}: a batch at ${at} of another group`)
      const base = u64(u32at(b, at + 30), u32at(b, at + 34)), count = u32at(b, at + 47)
      if (next !== null && base !== next) throw new Error(`full_log: group ${group}: a batch at offset ${base}, after one that ends at ${next}`)
      next = base + BigInt(count)
      records += count
      at += len
    }
  }
  if (records === 0) throw new Error('full_log: no record in solo seed 1')
  mustTrap('full_log', () => {
    stepsAcked('solo', 1, 1n, [])
    x.full_log(input(new TextEncoder().encode('totals')), 0)
  }, ['monitor: log: totals is not open on server 0'])
  // World time at a life's start is the executive's tick, as the Rust
  // driver reads it: readers due 20 ticks after the time read here, and
  // made by the driver at its turn, give the driver's own lines. Asks are
  // open in Node at some step of a seed, and none after its `finish`.
  const lineOf = (events) => `${events >>> 0} ${hex(x.full_hash_hi())}${hex(x.full_hash_lo())}`
  const readers = () => {
    fresh()
    x.full_readers(1)
    x.full_ring_cap(1)
  }
  readers()
  const want = [1n, 2n, 3n].map((seed) => lineOf(x.full_seed(0, lo(seed), hi(seed))))
  readers()
  let open = 0
  const runDue = () => {
    for (;;) {
      const s = x.full_step()
      const kind = s & 0xff, at = s >>> 8
      if (kind === 0) return
      if (kind === 1) {
        // Read first, as a runner reads it once a step: a line call can move the world's own clock.
        const tick = Number(u64(x.full_now_lo(), x.full_now_hi()) - START_MS)
        for (const r of RESOURCES.base) line(at, OPEN, openBody(r))
        x.full_reader_due(at, tick + 20)
      } else {
        x.full_stand_in()
      }
      open = Math.max(open, x.full_open_asks())
    }
  }
  for (const [k, seed] of [1n, 2n, 3n].entries()) {
    x.full_begin(0, lo(seed), hi(seed))
    runDue()
    x.full_heal()
    runDue()
    while (x.full_settled() === 0) {
      x.full_heal()
      runDue()
    }
    const got = lineOf(x.full_finish())
    if (got !== want[k]) throw new Error(`full_now: base seed ${seed} with readers due from world time reads ${got}, not ${want[k]}`)
    if (x.full_open_asks() !== 0) throw new Error(`full_open_asks: ${x.full_open_asks()} after base seed ${seed}'s finish`)
  }
  if (open === 0) throw new Error('full_open_asks: no ask open at any step of three base seeds')
  fresh()
  return 'rule_off, full_heal_ticks, full_acked, full_log, full_now, full_reader_due, full_open_asks'
}

/** `steps`, with writes handed to `full_acked` before `finish`. */
const stepsAcked = (name, c, seed, acked) => {
  x.full_begin(c, lo(seed), hi(seed))
  lastNow = 0n
  run(name, seed)
  x.full_heal()
  run(name, seed)
  while (x.full_settled() === 0) {
    x.full_heal()
    run(name, seed)
  }
  x.full_acked(input(acked))
  return x.full_finish()
}

let red = 0
for (const name of names) {
  const c = ALL.indexOf(name)
  for (let seed = BigInt(fromArg); seed < BigInt(fromArg) + BigInt(countArg); seed++) {
    let events
    try {
      events = mode === 'seed' ? x.full_seed(c, lo(seed), hi(seed)) : steps(name, c, seed)
    } catch (e) {
      const len = x.panic_len()
      const text = len > 0 ? new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.panic_ptr(), len)) : String(e)
      // By steps, world time was read at each outside step: the seed failed
      // at that step's tick or in the next, before its next outside step.
      const after = mode === 'steps' && lastNow > 0n ? ` after tick ${lastNow - START_MS}` : ''
      console.log(`FAIL full ${name} seed ${seed}${after}: ${text}`)
      red++
      // A trap leaves the instance spent.
      x = instance()
      trap = null
      break
    }
    const n = (k) => x.full_count(k) >>> 0
    console.log(`${name} ${seed} ${events >>> 0} ${hex(x.full_hash_hi())}${hex(x.full_hash_lo())} heal ${n(0)} crashes ${n(1)} cuts ${n(2)} lost ${n(3)} gains ${n(4)}`)
  }
}
if (mode === 'steps' && names.includes('solo') && names.includes('base')) {
  try {
    console.log(`ok exports: ${exportCheck()}`)
  } catch (e) {
    console.log(`FAIL exports: ${String(e.message ?? e)}`)
    red++
    x = instance()
    trap = null
  }
}
if (mode === 'steps' && names.includes('solo')) {
  try {
    const seed = clientCheck()
    console.log(`ok client calls: solo seed ${seed}`)
  } catch (e) {
    const len = x.panic_len()
    const text = len > 0 ? new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.panic_ptr(), len)) : String(e)
    console.log(`FAIL client calls: ${text}`)
    red++
  }
}
process.exit(red === 0 ? 0 : 1)
