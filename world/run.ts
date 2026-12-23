// The full-stack world's runner (server/DESIGN.md 2.1, 2.10): seeds of its configurations, each
// run by runner.ts, and what a run of them must show.
//
//   node world/run.ts [--config base[,solo]] [--seeds a..b] [--shard i/n] [--clients typescript|rust] [--readers]
//                     [--threads one|group|shared2|shared3|shared4] [--every <n|off>] [--again] [--keep <dir>] [--digests]
//                     [--history <dir>] [--reach]
//       each seed's line, then `ok world: <config> seeds <a>..<b>, <n> green, <clients> clients`;
//       a red seed stops its configuration: `FAIL world <config> seed <s> tick <t>: <text>`.
//       `--clients rust` runs the Rust driver's scripted clients, whose seed lines must equal
//           `sim-run full`'s.
//       `--threads` is how a server's groups sit on its kernel threads (spec/SHELL.md 2.15):
//           `group`, the default, a Node a group and the front; `one`, one Node.
//       `--every` is the tapes' digest spacing, 1 unless given; `off` records nothing and reads no
//           trace. Else each seed's tapes and journals are read after `finish` by `tape-read` and
//           `tape-calls` (tape.ts; spec/RECORDER.md 5.1).
//       `--again` is TEST-02's check (again.ts): each seed run twice with another between, and a
//           second process whose lines and trace digests must be the same; it ends `..., again`.
//       `--keep` writes every seed's trace there; a red seed's is written there or else in
//           target/world/. `--digests` prints `trace <config> <seed> <digest>` after each line.
//       `--history` writes each seed's history there, `<config>-<seed>.jsonl`.
//       `--reach` fails a run whose counts show it never met what its configuration is for.
//   RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config> [--seeds a..b] [...]
//       each seed with every rule on, then with the rule off, to the first red; a planted seed
//       that stays green runs again planted, and its two lines must be equal (`same-bytes`).
//       Ends `ok plant <id>: red on <config> seed <s>, <text>`, or `FAIL plant <id>: no seed of <n> red`.
//
// With the TypeScript clients each seed's end runs the client's monitors (client DESIGN 5.1) over
// its history, each client's frames and each group's committed log; Porcupine on its writes
// (porcupine.ts; client DESIGN 5.5); the counts CL1 to CL7 (client DESIGN 5.5); on `methods` each
// method call replayed alone (calls.ts; spec/RECORDER.md 2.8); and on `text-key` the views read
// through `data` (outputs.ts; server/DESIGN.md 2.8).
//
// The error stream has a configuration's sums, a line each, named by its first word: `drain` (the
// time a seed, its p99 and largest, and what a seed did), `queue` (the most a link's queue held,
// beside its cap), `refused` and `handoffs` (each refusal code answered, each form of a hand-off
// between kernel threads), `tape`, `lapse`, `lease`, and where the configuration has them
// `client reach`, `reach` (the deriver page's 5.3), `call-replay`, `outputs` and `fresh`.
//
// Exit 0 green, 1 red, 2 a command it cannot run.

import path from 'node:path'
import { codeName } from '../client/src/codec/code.ts'
import { offHits } from '../client/src/rule.ts'
import { type First, Again, Second, againOrder, partedText, third } from './again.ts'
import { callsLine } from './calls.ts'
import type { Reach } from './derive.ts'
import { AGAIN, ANSWERS, CALL } from './items.ts'
import type { LapseCounts, LeaseCounts } from './lapse.ts'
import { type Options, Usage, readArgs } from './options.ts'
import { type Counts, Red, Runner } from './runner.ts'
import { type SeedTrace, keepTrace, tapeLine, writeTrace } from './tape.ts'
import { type ConfigName, CONFIG, ROOT, loadModule, modulePath } from './wasm.ts'
import type { ClientReach } from './watch.ts'

/** The seeds a run takes: the range, or its shard. */
const seedsOf = (o: Options): number[] => {
  const all: number[] = []
  for (let s = o.from; s <= o.to; s++) if (o.shard === null || (s - o.from) % o.shard.n === o.shard.i) all.push(s)
  return all
}
/** The `q` quantile of `xs`, the nearest rank: p99 of 200 is the 198th. */
const quantile = (xs: readonly number[], q: number): number => {
  if (xs.length === 0) return 0
  const sorted = [...xs].sort((a, b) => a - b)
  return sorted[Math.min(sorted.length - 1, Math.ceil(q * sorted.length) - 1)] as number
}
/** The drain measure of one configuration's run, on the error stream. */
const measure = (config: ConfigName, times: readonly number[], ms: number, c: Counts, before: Counts): void => {
  const n = times.length
  const per = (k: number): string => (n === 0 ? '0' : (k / n).toFixed(1))
  const t = c.tally
  process.stderr.write(
    `drain ${config}: ${n} seeds in ${ms.toFixed(0)} ms, ${per(ms)} ms a seed, p99 ${quantile(times, 0.99).toFixed(1)} ms, ` +
    `largest ${(n === 0 ? 0 : Math.max(...times)).toFixed(1)} ms (provisional); a seed: ` +
    `outside steps ${per(c.steps - before.steps)}, line calls ${per(c.lines - before.lines)}, macrotasks ${per(c.waits - before.waits)}, ` +
    `writes ${per(t.writes - before.tally.writes)} (done ${per(t.done - before.tally.done)}, refused ${per(t.refused - before.tally.refused)}), ` +
    `scripted frames ${per(c.scripted - before.scripted)}, take items ${per(c.items - before.items)} (${per(c.takeBytes - before.takeBytes)} bytes), ` +
    `turns ${per(c.turns - before.turns)}, takes ${per(c.takes - before.takes)}, hand-ins ${per(c.handIns - before.handIns)}, ` +
    `kind 9 items ${per((c.kinds[ANSWERS] ?? 0) - (before.kinds[ANSWERS] ?? 0))}, own writes done ${per(c.ownDone - before.ownDone)}, fault lines ${per(c.faults - before.faults)}, ` +
    (config === 'methods'
      ? `kind 2 items ${per((c.kinds[CALL] ?? 0) - (before.kinds[CALL] ?? 0))}, run entries ${per(c.runEntries - before.runEntries)}, run kind 9 items ${per(c.runAnswers - before.runAnswers)}, ` +
        `calls ended ${per(c.calls - before.calls)}, run writes done ${per(c.runDone - before.runDone)}, ` +
        `CL7: calls on the frames ${per(c.trips - before.trips)}, still ${per(c.still - before.still)}, their copies ${per(c.stillCopies - before.stillCopies)}, `
      : '') +
    `the client's monitors ${per(c.monitors - before.monitors)} ms, porcupine ${per(c.porcupine - before.porcupine)} ms\n`)
}
/** HT3's two lines (its pick 13): the refusals by code, those no answer carried left out, and the hand-offs by form, every form named. */
const threadLines = (config: ConfigName, c: Counts, before: Counts): string => {
  const refused = c.refused.map((n, k) => ({ k, n: n - (before.refused[k] ?? 0) })).filter((x) => x.n > 0)
  const hands = c.hands.map((n, k) => ({ k, n: n - (before.hands[k] ?? 0) })).slice(1)
  return `refused ${config}: ${refused.length === 0 ? 'none' : refused.map((x) => `${codeName(x.k) ?? x.k} ${x.n}`).join(', ')}\n` +
    `handoffs ${config}: ${hands.map((x) => `${x.k} ${x.n}`).join(', ')}\n`
}
/** R4c's pick 8: the rows 5.3 names, each with its own count beside (a) to (e). */
const REACH_ROWS: Readonly<Partial<Record<ConfigName, keyof Reach | null>>> = { crash: 'f', two: null, behind: 'i', cut: 'g', 'cut-one': 'h' }
/**
 * The client's reach counts of a run (its page's 5.5), on the error stream; with `--reach`, on
 * `churn`, a count at 0 fails it, but (e), which waits on a link that holds back. Gives whether it
 * holds.
 */
const clientReached = (config: ConfigName, sum: ClientReach, judge: boolean): boolean => {
  process.stderr.write(`client reach ${config}: ${(Object.keys(sum) as (keyof ClientReach)[]).map((k) => `${k} ${sum[k]}`).join(', ')}\n`)
  if (!judge || config !== 'churn') return true
  const zero = (['a', 'b', 'c', 'd'] as const).filter((k) => sum[k] === 0)
  if (zero.length === 0) return true
  console.log(`FAIL client reach ${config}: ${zero.map((k) => `(${k})`).join(', ')} at 0`)
  return false
}
/** 5.3's counts of a run, on the error stream; with `--reach`, a count of its row at 0 fails it. Gives whether it holds. */
const reached = (config: ConfigName, sum: Reach, judge: boolean): boolean => {
  process.stderr.write(`reach ${config}: ${(Object.keys(sum) as (keyof Reach)[]).map((k) => `${k} ${sum[k]}`).join(', ')}\n`)
  if (!judge || !(config in REACH_ROWS)) return true
  const own = REACH_ROWS[config] ?? null
  const zero = (['a', 'b', 'c', 'd', 'e', ...(own === null ? [] : [own])] as (keyof Reach)[]).filter((k) => sum[k] === 0)
  if (zero.length === 0) return true
  console.log(`FAIL reach ${config}: ${zero.map((k) => `(${k})`).join(', ')} at 0`)
  return false
}
const snapshot = (c: Counts): Counts => ({ ...c, tally: { ...c.tally }, kinds: [...c.kinds], fresh: [...c.fresh], lapse: { ...c.lapse }, lease: { ...c.lease }, outputs: { ...c.outputs }, refused: [...c.refused], hands: [...c.hands] })
/** The command: gate 16's run, or a plant's. Gives the exit code. */
export const main = async (argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Promise<number> => {
  let o: Options
  try {
    o = readArgs(argv, env)
  } catch (e) {
    if (!(e instanceof Usage)) throw e
    process.stderr.write(`world/run.ts: ${e.message}\n`)
    return 2
  }
  const wasm = modulePath()
  const r = new Runner(loadModule(wasm), o)
  await r.load()
  const seeds = seedsOf(o)
  const range = `${o.from}..${o.to}`
  if (o.plant !== null && o.off !== null) {
    const config = o.plant
    for (const seed of seeds) {
      r.plant(false)
      try {
        await r.seed(config, seed)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        console.log(`FAIL plant ${o.off.id}: ${config} seed ${seed} is red with every rule on, ${e.tick}: ${e.message}`)
        process.stderr.write(keepTrace(o.keep, config, seed, e.message, e.trace))
        return 1
      }
      r.plant(true)
      try {
        const once = await r.seed(config, seed)
        // The same seed planted again must give the same line (`same-bytes`, TEST-02's check 1).
        const twice = await r.seed(config, seed)
        if (twice !== once) throw new Red('at its end', `monitor: same-bytes: the seed gave two lines: ${once} / ${twice}`)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        r.plant(false)
        if (o.off.ts) process.stderr.write(`plant ${o.off.id}: its TypeScript marker was reached ${offHits()} times\n`)
        process.stderr.write(keepTrace(o.keep, config, seed, e.message, e.trace))
        console.log(`ok plant ${o.off.id}: red on ${config} seed ${seed}, ${e.message}`)
        return 0
      }
    }
    r.plant(false)
    if (o.off.ts) process.stderr.write(`plant ${o.off.id}: its TypeScript marker was reached ${offHits()} times\n`)
    console.log(`FAIL plant ${o.off.id}: no seed of ${seeds.length} red`)
    return 1
  }
  let code = 0
  // TEST-02's check 1: a second process, started at once (again.ts).
  const second = o.again ? new Second(argv, env, wasm) : null
  const firsts = new Map<string, First>()
  const oks: string[] = []
  for (const config of o.configs) {
    const before = snapshot(r.counts)
    const tapes = { ...r.tapes.counts }
    const calls = { ...r.calls.counts }
    const started = performance.now()
    const times: number[] = []
    const again = o.again ? new Again(config) : null
    let red = false, green = 0
    const sum: Reach | null = CONFIG[config].derivers.length > 0 && o.clients === 'typescript' ? { a: 0, b: 0, c: 0, d: 0, e: 0, f: 0, g: 0, h: 0, i: 0 } : null
    const clientSum: ClientReach | null = o.clients === 'typescript' ? { a: 0, b: 0, c: 0, d: 0, e: 0 } : null
    const peaks: number[] = []
    let rowMost = 0, largest7 = 0, waited = 0
    for (const run of o.again ? againOrder(seeds) : seeds.map((seed) => ({ seed, again: false, filler: false }))) {
      const seed = run.seed
      try {
        const t0 = performance.now()
        const line = await r.seed(config, seed)
        times.push(performance.now() - t0)
        // TEST-02's check 2: a seed run again, with another between, gives the same bytes.
        const same = again?.ran(run, line, r.tapes.trace) ?? null
        if (same !== null) throw new Red('at its end', same)
        if (run.again || run.filler) continue
        green++
        const got = r.reach
        if (sum !== null && got !== null) for (const k of Object.keys(sum) as (keyof Reach)[]) sum[k] += got[k]
        const cr = r.clientReach
        if (clientSum !== null && cr !== null) for (const k of Object.keys(clientSum) as (keyof ClientReach)[]) clientSum[k] += cr[k]
        peaks.push(r.peak)
        waited += r.waited
        rowMost = Math.max(rowMost, r.rowMost)
        largest7 = Math.max(largest7, r.largest7)
        console.log(line)
        if (o.digests) console.log(`trace ${config} ${seed} ${r.tapes.digest}`)
        firsts.set(`${config} ${seed}`, { line, digest: r.tapes.digest })
        if (o.keep !== null) writeTrace(o.keep, config, seed, line, r.tapes.trace)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        const fail = `FAIL world ${config} seed ${seed} ${e.tick}: ${e.message}`
        console.log(fail)
        process.stderr.write(keepTrace(o.keep, config, seed, fail, e.trace))
        red = true
        code = 1
        break
      }
    }
    measure(config, times, performance.now() - started, r.counts, before)
    // CL5's count beside its cap: the most any link's queue held, its seeds' most and median.
    process.stderr.write(`queue ${config}: peak ${Math.max(0, ...peaks)} bytes, median ${quantile(peaks, 0.5)}, cap ${r.sim.flowDial(config, 2)}; a picture's row up to ${rowMost} bytes, part cap ${r.sim.flowDial(config, 1)}; pictures that waited for room ${waited}\n`)
    // A picture across steps (client DESIGN 2.10): `churn`'s cap holds a whole's second picture
    // back, so its run counts one that waited.
    if (config === 'churn' && !red && green >= 200 && waited === 0) {
      console.log(`FAIL world churn: no picture waited for its link's room in ${green} seeds`)
      red = true
      code = 1
    }
    // CL7 cannot pass by reading nothing: a `methods` run counts a still call.
    if (config === 'methods' && o.clients === 'typescript' && !red && green > 0 && r.counts.still === before.still) {
      console.log(`FAIL world methods: CL7 counts no still call in ${green} seeds`)
      red = true
      code = 1
    }
    if (sum !== null && !red && !reached(config, sum, o.reach)) {
      red = true
      code = 1
    }
    if (clientSum !== null && !red && !clientReached(config, clientSum, o.reach)) {
      red = true
      code = 1
    }
    process.stderr.write(threadLines(config, r.counts, before))
    process.stderr.write(o.every === null ? `tape ${config}: off, tape-read and tape-calls do not run\n` : tapeLine(config, r.tapes.counts, tapes))
    if (config === 'methods' && o.every !== null && o.clients === 'typescript') process.stderr.write(callsLine(config, r.calls.counts, calls))
    if (o.clients === 'typescript') {
      const l = (k: keyof LapseCounts): number => r.counts.lapse[k] - before.lapse[k]
      process.stderr.write(`lapse ${config}: removed ${l('removed')}, ended ${l('ended')}, told lapsed ${l('told')}\n`)
      const m = (k: keyof LeaseCounts): number => r.counts.lease[k] - before.lease[k]
      process.stderr.write(`lease ${config}: lapsed ${m('lapsed')}, stopped ${m('stopped')}, renewed late ${m('renewed')}, answered late ${m('answered')}, renews told conflict ${m('conflicts')}\n`)
      // C9b's pick 5: the client's reach (f), a renew told `conflict`, fails `lapse` at 0 with `--reach`.
      if (config === 'lapse' && o.reach && !red && green > 0 && m('conflicts') === 0) {
        console.log(`FAIL lease ${config}: no renew told conflict in ${green} seeds`)
        red = true
        code = 1
      }
      // S5b's pick 13: with `--reach`, `lapse` fails when it removed no lease or ended no session.
      if (config === 'lapse' && o.reach && !red && green > 0 && (l('removed') === 0 || l('ended') === 0)) {
        console.log(`FAIL lapse ${config}: ${l('removed') === 0 ? 'no lease removed' : 'no session ended'} in ${green} seeds`)
        red = true
        code = 1
      }
    }
    // S6's pick 20: `outputs`' reach line; with `--reach`, states compared or kind 8 items at 0 fail it.
    if (config === 'text-key' && o.clients === 'typescript') {
      const u = (k: keyof Counts['outputs']): number => r.counts.outputs[k] - before.outputs[k]
      const again8 = (r.counts.kinds[AGAIN] ?? 0) - (before.kinds[AGAIN] ?? 0)
      process.stderr.write(`outputs ${config}: captures ${u('captures')}, states compared across servers ${u('compared')}, takes told ${u('told')}, kind 8 items ${again8}, the largest kind 7 item ${largest7} bytes\n`)
      if (o.reach && !red && green > 0 && (u('compared') === 0 || again8 === 0)) {
        console.log(`FAIL outputs ${config}: ${u('compared') === 0 ? 'no state compared across servers' : 'no kind 8 item'} in ${green} seeds`)
        red = true
        code = 1
      }
    }
    if (CONFIG[config].points === true && o.clients === 'typescript') {
      const f = (k: number): number => (r.counts.fresh[k] ?? 0) - (before.fresh[k] ?? 0)
      process.stderr.write(`fresh ${config}: asked ${f(0)}, reached ${f(1)}, not ${f(2)}, another life's ${f(3)}\n`)
      // The page's "reached on each" as a check: with `--reach`, a run that reached no point fails.
      if (o.reach && !red && green > 0 && f(1) === 0) {
        console.log(`FAIL fresh ${config}: no point reached in ${green} seeds`)
        red = true
        code = 1
      }
    }
    const ok = `ok world: ${config} seeds ${range}, ${green} green, ${o.clients} clients${o.readers ? ', readers' : ''}${o.again ? ', again' : ''}`
    // With `--again` the ok lines wait for the second process.
    if (!red && second === null) console.log(ok)
    else if (!red) oks.push(ok)
  }
  if (second !== null && code !== 0) second.kill()
  const parted = second !== null && code === 0 ? await second.parted(firsts) : null
  if (parted !== null) {
    // The seed again here, its trace kept, and a third process on it alone.
    const config = parted.config as ConfigName
    let here: SeedTrace | string | null = null
    try {
      await r.seed(config, parted.seed)
      here = r.tapes.trace
    } catch (e) {
      if (!(e instanceof Red)) throw e
      here = e.trace
    }
    const there = third(argv, env, wasm, config, parted.seed)
    const fail = `FAIL world ${config} seed ${parted.seed} at its end: ${partedText(parted, typeof here === 'string' ? null : here, there.trace)}`
    console.log(fail)
    process.stderr.write(keepTrace(o.keep, config, parted.seed, fail, here))
    process.stderr.write(`trace of the third process: ${there.at}\n`)
    return 1
  }
  for (const ok of oks) console.log(ok)
  return code
}
if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'run.ts')) {
  process.exitCode = await main(process.argv.slice(2), process.env)
}
