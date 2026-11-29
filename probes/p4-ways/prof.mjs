// Way 2's driver: the same flat-out loop as the rate measure, with its
// counted seconds marked, so the profile can be read over those seconds only
// and loading the rows stays out of it.
//
// Run it under one of Node's profilers, never both at once:
// - the CPU profiler (--cpu-prof): it must run from the start, or V8 does not
//   keep the source positions that put a sample on its own line inside
//   inlined code. The counted seconds are returned on the profile's own clock
//   (the monotonic clock, in µs), and ticks.mjs keeps only those samples.
// - the tick profiler (--prof): two marks go into its log at the same
//   moments, as a small script compiled with a name the reader looks for.

import { performance } from 'node:perf_hooks'

const tick = () => new Promise((r) => setImmediate(r))
const us = () => Number(process.hrtime.bigint() / 1000n)

function mark(name) {
  // A new script, compiled now: the tick log records its code with this name.
  ;(0, eval)(`(function ${name}() { return 1 })()\n//# sourceURL=${name}.js`)
}

export async function profiled(work, batch, warmS = 2, countS = 10) {
  const per = Math.max(1, Math.round((64 * 256) / batch))
  let records = 0
  let busy = 0
  const go = async (ms) => {
    const t0 = performance.now()
    while (performance.now() - t0 < ms) {
      for (let k = 0; k < per; k++) {
        work.make()
        const a = performance.now()
        records += work.run()
        busy += performance.now() - a
        work.after()
      }
      await tick()
    }
    return performance.now() - t0
  }
  await go(warmS * 1000)
  mark('p4waysWindowStart')
  const w0 = us()
  const r0 = records
  const b0 = busy
  const ms = await go(countS * 1000)
  const w1 = us()
  mark('p4waysWindowEnd')
  const n = records - r0
  return { batch, seconds: +(ms / 1000).toFixed(3), records: n, recordsPerSecond: Math.round(n / (ms / 1000)), recordsPerWindowSecond: Math.round(n / ((busy - b0) / 1000)), windowUs: [w0, w1] }
}
