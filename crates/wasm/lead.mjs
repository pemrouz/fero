#!/usr/bin/env node
// Prints the seed lines of the leader-path world's writes-only reading of
// kag-c0 on the kernel's path, run in the WASM build: one line a seed,
// `<config> <seed> <events> <hash> <heal>`, the same lines
// `sim-run lead-sweep --option kag-c0 --path kernel --writes-only` prints,
// so the two can be compared byte for byte (compare.sh).
//
//   node crates/wasm/lead.mjs <the .wasm> <from> <count> <i/n> [configs]
//
// Seeds from <from> to <from> + <count> - 1 whose distance from <from> is i
// modulo n, as lead-sweep's --shard picks them, for each configuration
// named (a comma list; default all 8, in the page's order). A seed that
// panics prints a `FAIL` line with the panic's message, as lead-sweep's does,
// and its configuration stops there, as there. The process then exits 1.
import { readFileSync } from 'node:fs'

const ALL = ['base', 'lag', 'tail', 'cut', 'links', 'calls', 'free', 'listen']
const [wasm, fromArg, countArg, shardArg, configsArg] = process.argv.slice(2)
const shard = /^(\d+)\/(\d+)$/.exec(shardArg ?? '')
if (!wasm || !/^\d+$/.test(fromArg ?? '') || !/^\d+$/.test(countArg ?? '') || !shard || +shard[1] >= +shard[2]) {
  console.error('usage: node crates/wasm/lead.mjs <the .wasm> <from> <count> <i/n> [configs]')
  process.exit(2)
}
const names = configsArg ? configsArg.split(',') : ALL
for (const n of names) {
  if (!ALL.includes(n)) {
    console.error(`lead.mjs: no configuration ${n}`)
    process.exit(2)
  }
}
const module = new WebAssembly.Module(readFileSync(wasm))
// The module imports `fero.batch` for probe P2's world. The leader-path
// world never calls it.
const instance = () => new WebAssembly.Instance(module, { fero: { batch() {} } }).exports

const from = BigInt(fromArg), count = BigInt(countArg)
const [i, n] = [BigInt(shard[1]), BigInt(shard[2])]
const lo = (s) => Number(s & 0xffffffffn)
const hi = (s) => Number(s >> 32n)
const hex = (x) => (x >>> 0).toString(16).padStart(8, '0')
let red = 0
let x = instance()
for (const name of names) {
  const c = ALL.indexOf(name)
  for (let seed = from + i; seed < from + count; seed += n) {
    let events
    try {
      events = x.lead_seed(c, lo(seed), hi(seed))
    } catch (e) {
      const len = x.p2_panic_len()
      const text = len > 0 ? new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.p2_panic_ptr(), len)) : String(e)
      console.log(`FAIL lead wasm kag-c0 ${name} seed ${seed}: ${text}`)
      red++
      // A trap leaves the instance spent.
      x = instance()
      break
    }
    console.log(`${name} ${seed} ${events >>> 0} ${hex(x.lead_hash_hi())}${hex(x.lead_hash_lo())} ${x.lead_heal() >>> 0}`)
  }
}
process.exit(red === 0 ? 0 : 1)
