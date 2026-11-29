// Way 1: P4's whole path at another batch size.
//
// The judge, the two crossings, the decoder, the fold and the writers are
// P4's own code, imported from probes/p4/p4.mjs unchanged. Only the number
// of writes a batch changes: 32, 64, 128 or 256 (P4's reading fixed 256).
// The addon commits each hand-in as one batch, since none is over 256.
//
//   node batch.mjs <addon.node> rate  <rows> <batch> [run]   records a second, flat out
//   node batch.mjs <addon.node> paced <rows> <batch> [run]   main-thread time per batch at 50,000 writes a second
//   node batch.mjs <addon.node> profile <rows> <batch>        flat out, the counted 10 s marked for a profiler (prof.mjs)
//
// Each prints one JSON line. DATA_DIR names the data checkout, as for P4.
// P4_WARM, P4_COUNT and P4_SECONDS shorten the runs for a smoke test.

import { performance } from 'node:perf_hooks'
import { setup } from '../p4/p4.mjs'
import { rate, paced, mem, round } from './measure.mjs'
import { profiled } from './prof.mjs'

const [addonPath, mode, rowsArg, batchArg, runArg] = process.argv.slice(2)
const rows = Number(rowsArg)
const batch = Number(batchArg)
if (!addonPath || !['rate', 'paced', 'profile'].includes(mode) || !(rows > 0) || !(batch > 0 && batch <= 256)) {
  console.error('usage: node batch.mjs <addon.node> rate|paced <rows> <batch> [run]')
  process.exit(2)
}

const tLoad = performance.now()
const { leader, writers } = await setup(addonPath, rows)
const loadS = round((performance.now() - tLoad) / 1000, 2)

const work = {
  make: () => writers.make(batch),
  run: () => {
    const r0 = leader.records
    leader.cycle(writers.writes, batch)
    return leader.records - r0
  },
  after: () => writers.answer(leader.ans, batch),
}

const head = { probe: 'p4-ways', way: 'batch', mode, rows, batch, node: process.version, loadS, run: mode === 'profile' ? 0 : Number(runArg ?? 0) }
const r =
  mode === 'rate'
    ? await rate(work, batch, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
    : mode === 'paced'
      ? await paced(work, batch, Number(process.env.P4_SECONDS ?? 60))
      : await profiled(work, batch, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
console.log(JSON.stringify({ ...head, ...r, refused: leader.refused, ...mem() }))
