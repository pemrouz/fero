#!/usr/bin/env node
// Prints the seed lines of one kind of the runs beside the plain model, run in
// the WASM build: the lines `sim-run beside <kind> <start> <count>` prints, so
// that the two can be compared byte for byte (compare.sh).
//
//   node crates/wasm/beside.mjs <the .wasm> <kind> <start> <count>
//
// A seed that panics prints a `FAIL` line with the panic's message, and the
// run stops there and exits 1, as the native one does.
import { readFileSync } from 'node:fs'

// The order of `sim::beside::KINDS`.
const KINDS = ['writes', 'many', 'calls', 'hands']
const [wasm, name, start, count] = process.argv.slice(2)
const kind = KINDS.indexOf(name)
if (kind < 0 || !/^\d+$/.test(start ?? '') || !/^\d+$/.test(count ?? '')) {
  console.error(`usage: node crates/wasm/beside.mjs <the .wasm> <${KINDS.join('|')}> <start> <count>`)
  process.exit(2)
}
const x = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(wasm))).exports
const hex = (half) => (half >>> 0).toString(16).padStart(8, '0')
for (let seed = BigInt(start); seed < BigInt(start) + BigInt(count); seed++) {
  let steps
  try {
    steps = x.beside_seed(kind, Number(seed & 0xffffffffn), Number(seed >> 32n))
  } catch (e) {
    const len = x.panic_len()
    const text = len > 0 ? new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.panic_ptr(), len)) : String(e)
    console.log(`FAIL beside ${name} seed ${seed}: ${text}`)
    process.exit(1)
  }
  console.log(`${name} ${seed} ${steps >>> 0} ${hex(x.beside_hash_hi())}${hex(x.beside_hash_lo())}`)
}
console.log(`ok beside ${name}: ${count} seeds`)
