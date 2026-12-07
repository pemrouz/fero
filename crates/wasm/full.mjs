#!/usr/bin/env node
// Prints the seed lines of the full-stack world (server/DESIGN.md 2.1, as
// built at S4a), run in the WASM build: one line a seed, the line
// `sim-run full` prints, so the two can be compared byte for byte
// (full-compare.sh).
//
//   node crates/wasm/full.mjs <the .wasm> <configs> <from> <count> [seed|steps]
//
// <configs> is a comma list of `base` and `solo`, run in that order in one
// instance. `seed` (the default) runs each seed whole inside the module
// with the Rust driver (`full_seed`). `steps` drives each seed from here,
// one outside step at a time, through the calls `world/run.ts` will use: a
// life's start opens the configuration's resources and a turn takes into
// 1 MiB until a take gives 0, each through `full_line`; a client's step is
// the Rust stand-in's (`full_stand_in`); then the heal (`full_heal` until
// `full_settled`) and `finish`. In `steps` it also checks that the trap
// table stays at one address, across seeds and configurations, and that
// each life's tape since its last read comes out whole. Both modes must
// print the same lines. A seed that panics prints a `FAIL` line with the
// panic's message and stops its configuration; the process then exits 1.
import { readFileSync } from 'node:fs'

const RESOURCES = { base: ['orders', 'totals'], solo: ['orders'] }
const SERVERS = { base: 3, solo: 1 }
const ALL = Object.keys(RESOURCES)
const [wasm, configsArg, fromArg, countArg, modeArg] = process.argv.slice(2)
const mode = modeArg ?? 'seed'
const names = (configsArg ?? '').split(',')
if (!wasm || !/^\d+$/.test(fromArg ?? '') || !/^\d+$/.test(countArg ?? '') || !['seed', 'steps'].includes(mode) ||
    !names.every((n) => ALL.includes(n))) {
  console.error('usage: node crates/wasm/full.mjs <the .wasm> <base|solo,...> <from> <count> [seed|steps]')
  process.exit(2)
}
const module = new WebAssembly.Module(readFileSync(wasm))
// The module imports `fero.batch` for probe P2's world. This world never
// calls it.
const instance = () => new WebAssembly.Instance(module, { fero: { batch() {} } }).exports

// SHAPES 10.4's kinds of the two calls made here, and the tape's bodies.
const OPEN = 14, TAKE = 11
const varint = (n) => {
  const out = []
  for (; n >= 0x80; n = Math.floor(n / 0x80)) out.push((n % 0x80) | 0x80)
  out.push(n)
  return out
}
const openBody = (name) => {
  const b = new TextEncoder().encode(name)
  // 1 an open, the name as text, the options an empty object.
  return [1, ...varint(b.length), ...b, 8, 0]
}
const TAKE_BODY = varint(1 << 20)

const lo = (s) => Number(s & 0xffffffffn)
const hi = (s) => Number(s >> 32n)
const hex = (x) => (x >>> 0).toString(16).padStart(8, '0')

let x = instance()
const line = (server, kind, body) => {
  new Uint8Array(x.memory.buffer, x.full_in(body.length), body.length).set(body)
  return x.full_line(server, kind, body.length)
}

/** Steps to `End`, taking each outside step as `world/run.ts` will. */
const run = (name) => {
  for (;;) {
    const s = x.full_step()
    const kind = s & 0xff, at = s >>> 8
    if (kind === 0) return
    if (kind === 1) {
      for (const r of RESOURCES[name]) line(at, OPEN, openBody(r))
    } else if (kind === 2) {
      for (;;) {
        const n = line(at, TAKE, TAKE_BODY)
        if (n !== x.full_out_len()) throw new Error(`a take gave ${n} and filled ${x.full_out_len()}`)
        if (n === 0) break
      }
    } else {
      x.full_stand_in()
    }
  }
}

let trap = null
const steps = (name, c, seed) => {
  x.full_begin(c, lo(seed), hi(seed))
  run(name)
  x.full_heal()
  run(name)
  while (x.full_settled() === 0) {
    x.full_heal()
    run(name)
  }
  const events = x.full_finish()
  const at = x.full_tapes()
  if (trap === null) trap = at
  if (at !== trap) throw new Error(`the trap table moved from ${trap} to ${at}`)
  for (let s = 0; s < SERVERS[name]; s++) {
    const life = x.full_life(s)
    const len = x.full_tape(s, life)
    if (len === 0 || len !== x.full_out_len()) throw new Error(`server ${s} life ${life}: a tape of ${len} bytes`)
    if (x.full_tape(s, life) !== 0) throw new Error(`server ${s} life ${life}: a tape read twice`)
    const t = new BigUint64Array(x.memory.buffer, at + 24 * s, 3)
    if (!(t[1] <= t[2])) throw new Error(`server ${s}: a trap table row out of order`)
  }
  return events
}

let red = 0
for (const name of names) {
  const c = ALL.indexOf(name)
  for (let seed = BigInt(fromArg); seed < BigInt(fromArg) + BigInt(countArg); seed++) {
    let events
    try {
      events = mode === 'seed' ? x.full_seed(c, lo(seed), hi(seed)) : steps(name, c, seed)
    } catch (e) {
      const len = x.p2_panic_len()
      const text = len > 0 ? new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.p2_panic_ptr(), len)) : String(e)
      console.log(`FAIL full ${name} seed ${seed}: ${text}`)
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
process.exit(red === 0 ? 0 : 1)
