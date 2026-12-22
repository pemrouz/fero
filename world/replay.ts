// Replay of a seed's trace (spec/RECORDER.md 2.7, as built at R5): each server's tapes fed to a
// fresh Node through the WASM build's `full_replay`, its own tape held to the recorded one input
// by input.
//
//   node world/replay.ts [<folder>...]
//       replays each trace folder, as the runner's `--keep` writes one (with its `run.txt`), and
//       with none every kept trace under world/seeds/. One line a trace. A folder that holds
//       `want.txt` must give that line, else the kept seed is out of date with the code, and the
//       failure says how to make it again. Ends `ok replay: <n> traces`, or `FAIL replay ...`.
//   node world/replay.ts --fault [--keep <dir>]
//       makes the fault seed again in this tree (`base` seed 1, one batch gone bad on server 1's
//       disk) and holds 2.5's test: the run is red by a trap naming `batch-checksum.1`; exactly
//       one server's replay faults, with the run's text, at its last tape's last input, a boot
//       piece (a Raft fact until H4c's step 4) with no digest after it; every other replay is the
//       same. Ends `ok replay fault: ...`, or `FAIL replay fault: ...`. With `--keep` the trace is
//       written there, with `want.txt`.
//   RULE_OFF=<id>:rust node world/replay.ts --fault --plant
//       the same with a rule off in the Rust half: ends `ok plant <id>: red, ...` when the check
//       is red, `FAIL plant <id>: ...` when it stays green.
//   node world/replay.ts --calls <folder>...
//       replays each method call of each kept trace (spec/RECORDER.md 2.8, as built at R9): its
//       handler alone, fed by the replayed kernel, held to what the run handed down. One line a
//       trace; ends `ok calls: <n> traces, <c> calls`, or `FAIL calls <folder>: <the first
//       difference>`. A trace of a run with a TypeScript rule off replays so only with the same
//       RULE_OFF.
// Exit 0 or 1; 2 for a command it cannot run.
import { mkdtempSync, readFileSync, readdirSync, existsSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Red, Runner, readArgs } from './run.ts'
import { type SeedTrace, type ServerTrace, events, layout, panicText, readTrace, replayServer, writeTrace, HEADER, faultText } from './tape.ts'
import { type ConfigName, PROJECT, ROOT, Sim, type WasmModule, loadModule, modulePath } from './wasm.ts'
import { type Draws, replayCalls, worldTables } from './calls.ts'
import { install, worldOn } from '../client/src/world.ts'

/** Where the kept traces live. */
export const SEEDS = path.join(ROOT, 'world', 'seeds')
/** The fault seed: its configuration, its seed and the server whose disk goes bad. */
export const FAULT = { config: 'base', seed: 1, server: 1 } as const
/** A digest's tape kind, and a boot piece's (SHAPES 11.10): a restore's batches come in boot pieces (spec/SHELL.md 5.1, as built at H4c). */
const DIGEST = 17, BOOT = 6

/** One trace's replay line: each server's result, in server order. */
export const replayTrace = (module: WasmModule, trace: SeedTrace): string => {
  const run = trace.run
  if (run === undefined) throw new Error('the trace has no run.txt: a replay cannot make its Node')
  const sim = new Sim(module)
  sim.ruleOff(run.ruleOff)
  return trace.map((t, s) => {
    if (t.tapes.length === 0) return `server ${s} no tape`
    return `server ${s} ${replayServer(sim, run, s, t).text}`
  }).join('; ')
}

/** The trace folders under `dir`: each folder that holds a `seed.txt`, in name order. */
export const traceFolders = (dir: string): string[] => {
  if (!existsSync(dir)) return []
  if (existsSync(path.join(dir, 'seed.txt'))) return [dir]
  return readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).sort().flatMap((n) => traceFolders(path.join(dir, n)))
}

/** Replays each folder; gives the exit code. */
const replayFolders = (module: WasmModule, folders: readonly string[]): number => {
  let n = 0
  for (const at of folders) {
    let line: string
    try {
      line = replayTrace(module, readTrace(at).trace)
    } catch (e) {
      console.log(`FAIL replay ${at}: ${e instanceof Error ? e.message : String(e)}`)
      return 1
    }
    const wantFile = path.join(at, 'want.txt')
    const want = existsSync(wantFile) ? readFileSync(wantFile, 'utf8').trimEnd() : null
    if (want !== null && want !== line) {
      const name = path.relative(ROOT, at)
      const again = path.relative(SEEDS, at).startsWith(`fault${path.sep}`) ? 'node world/replay.ts --fault --keep world/seeds/fault' : 'make the trace and its want.txt again, as they were first made'
      console.log(`FAIL replay ${name}: the kept seed is out of date with the code: it replays to ${line}, and its want.txt says ${want}. Make it again: ${again}, and say why in the commit.`)
      return 1
    }
    console.log(`replay ${path.relative(ROOT, at)}: ${line}`)
    n++
  }
  console.log(`ok replay: ${n} traces`)
  return 0
}

/** What the fault seed's check found: its red text, or null when it holds; the trace and its replay line. */
export interface FaultCheck { red: string | null, text: string, trace: SeedTrace | null, line: string }

/** Where a fault seed is made: its configuration, its seed and the server whose disk goes bad. */
export interface FaultAt { readonly config: ConfigName, readonly seed: number, readonly server: number }

/**
 * Makes the fault seed in this tree and holds 2.5's test (see the head of this file). With `off`,
 * that rule is switched off in the run, as a plant. `at` is the fault seed's, unless a test names
 * another (under `Inside`, spec/SHELL.md 5.1, as built at H4c, the first batch a restore on its
 * server applies goes bad).
 */
export const faultSeed = async (module: WasmModule, off: string | null, at: FaultAt = FAULT): Promise<FaultCheck> => {
  const env = off === null ? {} : { RULE_OFF: off }
  const args = off === null ? ['--config', at.config, '--seeds', `${at.seed}..${at.seed}`] : ['--plant', at.config, '--seeds', `${at.seed}..${at.seed}`]
  const r = new Runner(module, readArgs(args, env))
  let red: Red
  try {
    await r.load()
    r.sim.rot(at.config, at.server)
    if (off !== null) r.plant(true)
    try {
      await r.seed(at.config, at.seed)
      return { red: 'the seed did not fault', text: '', trace: null, line: '' }
    } catch (e) {
      if (!(e instanceof Red)) throw e
      red = e
    }
  } finally {
    r.plant(false)
    r.close()
  }
  const text = red.message
  const trace = red.trace
  const no = (why: string, line = ''): FaultCheck => ({ red: why, text, trace: typeof trace === 'object' ? trace : null, line })
  if (!text.startsWith('batch-checksum.1: ')) return no(`the run is not red by batch-checksum.1: ${text}`)
  if (trace === null || typeof trace === 'string') return no(`the run left no trace: ${trace ?? 'none'}`)
  const run = trace.run
  if (run === undefined) return no('the trace has no run')
  const sim = new Sim(module)
  sim.ruleOff(run.ruleOff)
  const parts: string[] = []
  const faults: { s: number, text: string }[] = []
  for (const [s, t] of trace.entries()) {
    if (t.tapes.length === 0) {
      parts.push(`server ${s} no tape`)
      continue
    }
    const res = replayServer(sim, run, s, t)
    parts.push(`server ${s} ${res.text}`)
    if (!res.same) faults.push({ s, text: res.text })
  }
  const line = parts.join('; ')
  const out = (why: string | null): FaultCheck => ({ red: why, text, trace, line })
  if (faults.length === 0) return out('the trace replays with no fault')
  if (faults.length > 1) return out(`more than one server's replay is not the same: ${line}`)
  const f = faults[0] as { s: number, text: string }
  const tapes = (trace[f.s] as ServerTrace).tapes
  // The kernel thread whose step faulted: its tape alone ends in an event with no digest after it.
  const ends = (tapes[tapes.length - 1] as Uint8Array[]).map((tape) => events(tape))
  const cut = ends.flatMap((e, t) => (e[e.length - 1]?.kind === DIGEST ? [] : [t]))
  const thread = cut[0] ?? 0
  const ev = ends[thread] ?? []
  const kind = ev[ev.length - 1]?.kind ?? 0
  if (cut.length !== 1 || kind !== BOOT) return out(`server ${f.s}'s last life has not one tape that ends in a boot piece with no digest after it`)
  const inputs = ev.filter((e) => e.kind !== DIGEST).length
  const want = faultText({ life: tapes.length, thread, input: inputs, event: ev.length - 1, kind }, text)
  if (f.text !== want) return out(`server ${f.s}'s replay is not the fault at its last input: ${f.text} / want ${want}`)
  return out(null)
}

/** RP9's swap: a tape with its inputs `k` and `k + 1` swapped, its digests where they were. */
export const swapped = (tape: Uint8Array, k: number): Uint8Array => {
  const ev = events(tape)
  const inputs = ev.filter((e) => e.kind !== DIGEST)
  const a = inputs[k], b = inputs[k + 1]
  if (a === undefined || b === undefined) throw new Error(`no inputs ${k} and ${k + 1} to swap`)
  const parts = [tape.subarray(0, HEADER), ...ev.map((e) => (e === a ? b.bytes : e === b ? a.bytes : e.bytes))]
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) {
    out.set(p, at)
    at += p.length
  }
  return out
}

/** The place RP9 swaps at in tape `i` of `n` inputs: drawn from the tape's number. */
const place = (i: number, n: number): number => Number((BigInt(i) * 0x9e3779b97f4a7c15n >> 11n) % BigInt(n - 1))

/** RP9's floor: tapes that must differ by `its effects` with no fault (the reading is 20 of 100). */
export const RP9_EFFECTS = 10

/** RP9 (RECORDER 2.7, as built at R5, and 5.3's stricter reading): 100 tapes of `base`, each with two neighbouring inputs swapped and replayed. */
export const rp9 = async (module: WasmModule): Promise<{ tapes: number, differ: number, faults: number, effects: number, seeds: number }> => {
  const r = new Runner(module, readArgs(['--config', 'base'], {}))
  const sim = new Sim(module)
  let tapes = 0, differ = 0, faults = 0, effects = 0, seed = 0
  try {
    await r.load()
    while (tapes < 100) {
      seed++
      await r.seed('base', seed)
      const trace = r.tapes.trace
      const run = trace?.run
      if (trace === null || run === undefined) throw new Error('a green seed left no trace')
      for (const [s, t] of trace.entries()) {
        for (const [l, life, k, tape] of t.tapes.flatMap((life, l) => life.map((tape, k) => [l, life, k, tape] as const))) {
          const n = events(tape).filter((e) => e.kind !== DIGEST).length
          if (tapes === 100 || n < 2) continue
          tapes++
          const one: ServerTrace = { tapes: [life.map((x, j) => (j === k ? swapped(tape, place(tapes, n)) : x))], journal: t.journal }
          const cell = sim.replayCell()
          try {
            const said = sim.replay(run, s, l + 1, 1, layout(one))
            if (typeof said === 'string') {
              differ++
              if (said.endsWith(': its effects')) effects++
            }
          } catch (e) {
            if (panicText(sim) === '') throw e
            void sim.replayAt(cell)
            sim.fresh()
            differ++
            faults++
          }
        }
      }
    }
  } finally {
    r.close()
  }
  return { tapes, differ, faults, effects, seeds: seed }
}

/**
 * The calls of each kept trace, replayed in this process: a world put in place for the calls'
 * clients, whose bytes the replay gives.
 */
const replayCallsOf = async (module: WasmModule, folders: readonly string[]): Promise<number> => {
  let bytes: ((into: Uint8Array) => void) | null = null
  if (!worldOn()) {
    install({
      now: () => 0,
      fill: (into) => {
        if (bytes === null) throw new Error('replay: seeded bytes drawn outside a call\'s client')
        bytes(into)
      },
      binds: () => true,
    })
  }
  const draws: Draws = (fill, make) => {
    bytes = fill
    try {
      return make()
    } finally {
      bytes = null
    }
  }
  const { Client } = await import('../client/src/client.ts')
  const sim = new Sim(module)
  let calls = 0
  for (const at of folders) {
    const trace = readTrace(at).trace
    sim.ruleOff(trace.run?.ruleOff ?? null)
    let r
    try {
      r = await replayCalls({ sim, draws, tables: worldTables, makeClient: (o) => new Client({ ...o, project: PROJECT }) }, trace)
    } catch (e) {
      console.log(`FAIL calls ${at}: ${e instanceof Error ? e.message : String(e)}`)
      return 1
    }
    if (r.red !== null) {
      console.log(`FAIL calls ${at}: ${r.red}`)
      return 1
    }
    console.log(`calls ${path.relative(ROOT, at).startsWith('..') ? at : path.relative(ROOT, at)}: ${r.calls} calls same (${r.entries} hand-ins, ${r.asks} own asks)`)
    calls += r.calls
  }
  if (calls === 0) {
    console.log(`FAIL calls: ${folders.length} traces, no call in them`)
    return 1
  }
  console.log(`ok calls: ${folders.length} traces, ${calls} calls`)
  return 0
}

export const main = async (argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Promise<number> => {
  if (argv[0] === '--calls') {
    const folders = argv.slice(1)
    if (folders.length === 0 || folders.some((f) => f.startsWith('--'))) {
      process.stderr.write('usage: node world/replay.ts --calls <folder>...\n')
      return 2
    }
    return replayCallsOf(loadModule(modulePath()), folders.flatMap((f) => traceFolders(path.resolve(f))))
  }
  const fault = argv.includes('--fault'), plant = argv.includes('--plant')
  const k = argv.indexOf('--keep')
  const keep = k < 0 ? null : argv[k + 1] ?? ''
  const rest = argv.filter((a, i) => a !== '--fault' && a !== '--plant' && (k < 0 || (i !== k && i !== k + 1)))
  const off = env['RULE_OFF'] ?? ''
  if (keep === '' || (plant && (!fault || off === '' || !off.endsWith(':rust'))) || (!plant && off !== '') || (fault && rest.length > 0) || (!fault && keep !== null)) {
    process.stderr.write('usage: node world/replay.ts [<folder>...] | --fault [--keep <dir>] | RULE_OFF=<id>:rust ... --fault --plant\n')
    return 2
  }
  const module = loadModule(modulePath())
  if (!fault) return replayFolders(module, rest.length === 0 ? traceFolders(SEEDS) : rest.map((f) => path.resolve(f)))
  const id = plant ? off.slice(0, -':rust'.length) : null
  const c = await faultSeed(module, id)
  if (keep !== null && c.trace !== null) {
    const at = writeTrace(keep, FAULT.config, FAULT.seed, c.text, c.trace)
    if (c.red === null) writeFileSync(path.join(at, 'want.txt'), `${c.line}\n`)
    process.stderr.write(`trace: ${at}\n`)
  }
  if (id !== null) {
    if (c.red === null) {
      console.log(`FAIL plant ${id}: the fault seed's check stayed green: ${c.line}`)
      return 1
    }
    console.log(`ok plant ${id}: red, ${c.red}`)
    return 0
  }
  if (c.red !== null) {
    const kept = c.trace === null || keep !== null ? '' : `; trace: ${writeTrace(mkdtempSync(path.join(os.tmpdir(), 'fero-fault-')), FAULT.config, FAULT.seed, c.text, c.trace)}`
    console.log(`FAIL replay fault: ${c.red}${kept}`)
    return 1
  }
  console.log(`ok replay fault: ${FAULT.config} seed ${FAULT.seed}, ${c.text}; ${c.line}`)
  return 0
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'replay.ts')) {
  process.exitCode = await main(process.argv.slice(2), process.env)
}
