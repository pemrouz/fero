// The full-stack world's runner (server/DESIGN.md 2.1, 2.10): seeds of its configurations, each
// run by runner.ts, and what a run of them must show.
//
//   node world/run.ts [--config base[,solo]] [--seeds a..b] [--shard i/n] [--clients typescript|rust] [--readers]
//                     [--threads one|group|shared2|shared3|shared4] [--every <n|off>] [--again] [--keep <dir>] [--digests]
//                     [--history <dir>] [--reach] [--owed]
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
//       `--owed` gives a shared root the answers `io` owes (spec/DISK.md 5.1).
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
import { offHits } from '../client/src/rule.ts'
import { type First, Again, Second, againOrder, partedText, third } from './again.ts'
import { type Options, Usage, readArgs } from './options.ts'
import { Ran } from './reach.ts'
import { Red, Runner } from './runner.ts'
import { type SeedTrace, keepTrace, writeTrace } from './tape.ts'
import { type ConfigName, ROOT, loadModule, modulePath } from './wasm.ts'

/** The seeds a run takes: the range, or its shard. */
const seedsOf = (o: Options): number[] => {
  const all: number[] = []
  for (let s = o.from; s <= o.to; s++) if (o.shard === null || (s - o.from) % o.shard.n === o.shard.i) all.push(s)
  return all
}

/** A plant: each seed with every rule on, then with the rule off, to the first red. Gives the exit code. */
const plantRun = async (r: Runner, o: Options, config: ConfigName, off: NonNullable<Options['off']>): Promise<number> => {
  const seeds = seedsOf(o)
  const reached = (): void => {
    if (off.ts) process.stderr.write(`plant ${off.id}: its TypeScript marker was reached ${offHits()} times\n`)
  }
  for (const seed of seeds) {
    r.plant(false)
    try {
      await r.seed(config, seed)
    } catch (e) {
      if (!(e instanceof Red)) throw e
      console.log(`FAIL plant ${off.id}: ${config} seed ${seed} is red with every rule on, ${e.tick}: ${e.message}`)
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
      reached()
      process.stderr.write(keepTrace(o.keep, config, seed, e.message, e.trace))
      console.log(`ok plant ${off.id}: red on ${config} seed ${seed}, ${e.message}`)
      return 0
    }
  }
  r.plant(false)
  reached()
  console.log(`FAIL plant ${off.id}: no seed of ${seeds.length} red`)
  return 1
}

/**
 * One configuration's seeds, each green one's line kept in `firsts`, then its sums and what it
 * must have met (reach.ts). Gives its `ok world` line, or null when it is red.
 */
const runConfig = async (r: Runner, o: Options, config: ConfigName, firsts: Map<string, First>): Promise<string | null> => {
  const seeds = seedsOf(o)
  const again = o.again ? new Again(config) : null
  const x = new Ran(r, o, config)
  for (const run of o.again ? againOrder(seeds) : seeds.map((seed) => ({ seed, again: false, filler: false }))) {
    const seed = run.seed
    try {
      const t0 = performance.now()
      const line = await r.seed(config, seed)
      x.times.push(performance.now() - t0)
      // TEST-02's check 2: a seed run again, with another between, gives the same bytes.
      const same = again?.ran(run, line, r.tapes.trace) ?? null
      if (same !== null) throw new Red('at its end', same)
      if (run.again || run.filler) continue
      x.count()
      console.log(line)
      if (o.digests) console.log(`trace ${config} ${seed} ${r.tapes.digest}`)
      firsts.set(`${config} ${seed}`, { line, digest: r.tapes.digest })
      if (o.keep !== null) writeTrace(o.keep, config, seed, line, r.tapes.trace)
    } catch (e) {
      if (!(e instanceof Red)) throw e
      const fail = `FAIL world ${config} seed ${seed} ${e.tick}: ${e.message}`
      console.log(fail)
      process.stderr.write(keepTrace(o.keep, config, seed, fail, e.trace))
      x.red = true
      break
    }
  }
  x.end()
  return x.red ? null : `ok world: ${config} seeds ${o.from}..${o.to}, ${x.green} green, ${o.clients} clients${o.readers ? ', readers' : ''}${o.again ? ', again' : ''}`
}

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
  if (o.plant !== null && o.off !== null) return await plantRun(r, o, o.plant, o.off)
  let code = 0
  // TEST-02's check 1: a second process, started at once (again.ts).
  const second = o.again ? new Second(argv, env, wasm) : null
  const firsts = new Map<string, First>()
  const oks: string[] = []
  for (const config of o.configs) {
    const ok = await runConfig(r, o, config, firsts)
    if (ok === null) code = 1
    // With `--again` the ok lines wait for the second process.
    else if (second === null) console.log(ok)
    else oks.push(ok)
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
