// TEST-02's check, `same-bytes` with `--again` (spec/RECORDER.md 2.9 and 5.1, as built at R4).
//
// Check 2, A, B, A in one process: `againOrder` runs each seed twice with another seed between,
// and `Again` holds each second run to its first, by its line and by its tapes and journals,
// byte for byte. Check 1, two processes: `Second` starts the runner again at once, with the same
// options, `--again` and `--keep` off and `--digests` on, and at the end its lines and trace
// digests must be this process's first runs'. On a mismatch the seed runs again here, and a
// third process runs it alone with `--keep` into a fresh folder of the system's temporary
// folder, so the two traces can be compared and their first difference named.
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { type SeedTrace, firstDifference, readTrace } from './tape.ts'
import { ROOT } from './wasm.ts'

const RUN = path.join(ROOT, 'world', 'run.ts')
/** What `firstDifference` says of two traces alike. */
const ALIKE = 'the tapes and journals are alike'

/** One run of a seed: its first, its second (`again`), or a filler B whose line is not printed. */
export interface Run { seed: number, again: boolean, filler: boolean }

/**
 * `--again`'s order: a, a + 1, a again, a + 2, a + 1 again, and so on to b, then b - 1 again and
 * b again. A range of one seed takes a + 1 as its B, run but not printed.
 */
export const againOrder = (seeds: readonly number[]): Run[] => {
  const first = (seed: number): Run => ({ seed, again: false, filler: false })
  const again = (seed: number): Run => ({ seed, again: true, filler: false })
  const [a] = seeds
  if (a === undefined) return []
  if (seeds.length === 1) return [first(a), { seed: a + 1, again: false, filler: true }, again(a)]
  const out = [first(a)]
  for (let k = 1; k < seeds.length; k++) out.push(first(seeds[k] as number), again(seeds[k - 1] as number))
  out.push(again(seeds[seeds.length - 1] as number))
  return out
}

/** Check 2 for one configuration: each first run kept until its second. */
export class Again {
  readonly #config: string
  readonly #firsts = new Map<number, { line: string, trace: SeedTrace | null }>()
  constructor(config: string) { this.#config = config }

  /** A run ended green: a first run is kept, a second is held to it. Gives the red text, or null. */
  ran(run: Run, line: string, trace: SeedTrace | null): string | null {
    if (run.filler) return null
    if (!run.again) {
      this.#firsts.set(run.seed, { line, trace })
      return null
    }
    const a = this.#firsts.get(run.seed)
    if (a === undefined) throw new Error(`world: seed ${run.seed} ran again with no first run`)
    this.#firsts.delete(run.seed)
    const diff = firstDifference(a.trace ?? [], trace ?? [])
    if (a.line === line && diff === ALIKE) return null
    return `monitor: same-bytes: ${this.#config} seed ${run.seed} ran A, B, A: ${a.line} / ${line}; ${diff}`
  }
}

/** The command's options without those named, each with the value after it when it takes one. */
const without = (argv: readonly string[], flags: readonly string[], valued: readonly string[]): string[] => {
  const out: string[] = []
  for (let k = 0; k < argv.length; k++) {
    const a = argv[k] as string
    if (valued.includes(a)) k++
    else if (!flags.includes(a)) out.push(a)
  }
  return out
}

/** A seed's line and its trace digest, as a process printed them. */
export interface First { line: string, digest: string }

/** Where the two processes part: the seed and both its lines. */
export interface Parted { config: string, seed: number, here: string, there: string }

/** Check 1's second process. */
export class Second {
  readonly #child: ChildProcess
  readonly #done: Promise<{ code: number | null, out: string, err: string }>

  /** Starts it at once: the same options, `--again` and `--keep` off, `--digests` on. */
  constructor(argv: readonly string[], env: Readonly<Record<string, string | undefined>>, wasm: string) {
    const args = [...without(argv, ['--again', '--digests'], ['--keep']), '--digests']
    this.#child = spawn(process.execPath, [RUN, ...args], { env: { ...env, FERO_WASM: wasm }, stdio: ['ignore', 'pipe', 'pipe'] })
    let out = '', err = ''
    this.#child.stdout?.setEncoding('utf8').on('data', (s: string) => { out += s })
    this.#child.stderr?.setEncoding('utf8').on('data', (s: string) => { err += s })
    this.#done = new Promise((ok) => { this.#child.on('close', (code) => { ok({ code, out, err }) }) })
  }

  /** Stops it, when this process is red first. */
  kill(): void { this.#child.kill() }

  /** Its lines and digests against this process's first runs, in their order: the first that differs, or null. */
  async parted(firsts: ReadonlyMap<string, First>): Promise<Parted | null> {
    const { out } = await this.#done
    const lines = new Map<string, string>(), digests = new Map<string, string>()
    for (const l of out.split('\n')) {
      const t = /^trace (\S+) (\d+) ([0-9a-f]{16})$/.exec(l)
      if (t !== null) { digests.set(`${t[1]} ${t[2]}`, t[3] as string); continue }
      const s = /^(\S+) (\d+) \d+ [0-9a-f]{16} /.exec(l) ?? /^FAIL world (\S+) seed (\d+) /.exec(l)
      if (s !== null) lines.set(`${s[1]} ${s[2]}`, l)
    }
    for (const [key, f] of firsts) {
      const line = lines.get(key) ?? 'no line', digest = digests.get(key)
      if (line !== f.line || digest !== f.digest) {
        const [config = '', seed = '0'] = key.split(' ')
        return { config, seed: Number(seed), here: `${f.line} (trace ${f.digest})`, there: `${line} (trace ${digest ?? 'none'})` }
      }
    }
    return null
  }
}

/**
 * The third process: the seed alone, with `--keep` into a fresh folder of the system's temporary
 * folder. Gives that folder and the trace it kept.
 */
export const third = (argv: readonly string[], env: Readonly<Record<string, string | undefined>>, wasm: string, config: string, seed: number): { at: string, trace: SeedTrace } => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'fero-world-'))
  const args = [...without(argv, ['--again', '--digests'], ['--keep', '--config', '--seeds', '--shard']), '--config', config, '--seeds', `${seed}..${seed}`, '--keep', dir]
  spawnSync(process.execPath, [RUN, ...args], { env: { ...env, FERO_WASM: wasm }, stdio: 'ignore' })
  const at = path.join(dir, `${config}-${seed}`)
  return { at, trace: readTrace(at).trace }
}

/** Check 1's red text: both lines, and where the trace kept here and the third process's part. */
export const partedText = (p: Parted, here: SeedTrace | null, there: SeedTrace): string =>
  `monitor: same-bytes: ${p.config} seed ${p.seed} ran in two processes: ${p.here} / ${p.there}; ${firstDifference(here ?? [], there)}`
