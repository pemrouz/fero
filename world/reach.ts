// What one configuration's run adds up to: its sums on the error stream, a line each (run.ts names
// them), and what it must have met. A configuration is there to reach something, so a run that
// never did is red though each of its seeds is green.
import { codeName } from '../client/src/codec/code.ts'
import { type CallCounts, callsLine } from './calls.ts'
import type { Reach } from './derive.ts'
import { AGAIN, ANSWERS, CALL, CHECK } from './items.ts'
import { JUDGE_MUST, ROOMS_MUST, judgedOn } from './judge.ts'
import { PAST_MUST } from './past.ts'
import { ROOM_MUST } from './rooms.ts'
import { STOCK_MUST } from './drop.ts'
import type { Options } from './options.ts'
import type { Counts, Runner } from './runner.ts'
import { type TapeCounts, tapeLine } from './tape.ts'
import type { ClientReach } from './watch.ts'
import { type ConfigName, CONFIG, callsMethods, readsFresh, runsMethods, shares } from './wasm.ts'

/** The runner's counts, which go on from one configuration to the next. */
interface Counted { readonly counts: Counts, readonly tapes: TapeCounts, readonly calls: CallCounts }
const countsOf = (r: Runner): Counted => ({ counts: r.counts, tapes: r.tapes.counts, calls: r.calls.counts })

/** `now` less `was`, count by count; a count that `was` had not yet is 0 there. */
const since = <T>(now: T, was: T | undefined): T => {
  if (typeof now === 'number') return now - ((was as number | undefined) ?? 0) as T
  if (Array.isArray(now)) return now.map((n, k) => since(n, (was as unknown[] | undefined)?.[k])) as T
  return Object.fromEntries(Object.entries(now as object).map(([k, n]) => [k, since(n, (was as Record<string, unknown> | undefined)?.[k])])) as T
}

/** Adds a seed's reach counts to a run's. */
const add = <K extends string>(sum: Record<K, number> | null, got: Readonly<Record<K, number>> | null): void => {
  if (sum !== null && got !== null) for (const k of Object.keys(sum) as K[]) sum[k] += got[k]
}

/** One configuration's run: what its green seeds gave, and whether anything in it was red. */
export class Ran {
  readonly r: Runner
  readonly o: Options
  readonly config: ConfigName
  red = false
  green = 0
  readonly started = performance.now()
  /** The time each seed took, a run again of `--again` one of its own. */
  readonly times: number[] = []
  /** Each seed's most bytes in a link's queue, the largest row of a picture, the pictures that waited for room, and the largest kind 7 item. */
  readonly peaks: number[] = []
  rowMost = 0
  waited = 0
  largest7 = 0
  /** The TypeScript clients' reach counts (client DESIGN 5.5), and the derivers' (their page's 5.3) where the configuration has some. */
  readonly client: ClientReach | null = null
  readonly derive: Reach | null = null
  readonly #before: Counted

  constructor(r: Runner, o: Options, config: ConfigName) {
    this.r = r
    this.o = o
    this.config = config
    if (o.clients === 'typescript') {
      this.client = { a: 0, b: 0, c: 0, d: 0, e: 0 }
      if (CONFIG[config].derivers.length > 0) this.derive = { a: 0, b: 0, c: 0, d: 0, e: 0, f: 0, g: 0, h: 0, i: 0 }
    }
    this.#before = structuredClone(countsOf(r))
  }

  /** Counts in the seed the runner has just run green. */
  count(): void {
    const r = this.r
    this.green++
    add(this.client, r.clientReach)
    add(this.derive, r.reach)
    this.peaks.push(r.peak)
    this.waited += r.waited
    this.rowMost = Math.max(this.rowMost, r.rowMost)
    this.largest7 = Math.max(this.largest7, r.largest7)
  }

  /** The run's sums, and its `FAIL` line for the first thing it should have met and did not. */
  end(): void {
    const d = since(countsOf(this.r), this.#before)
    for (const row of ROWS) {
      if (row.when?.(this) === false) continue
      if (row.line !== undefined) process.stderr.write(row.line(this, d))
      const missed = this.red ? null : (row.miss?.(this, d) ?? (this.o.reach ? row.reach?.(this, d) : null) ?? null)
      if (missed === null) continue
      console.log(`FAIL ${missed}`)
      this.red = true
    }
  }
}

/** A sum of a run: its words, and what the run must have met. */
interface Row {
  /** The runs that have it: every one when not given. */
  readonly when?: (x: Ran) => boolean
  readonly line?: (x: Ran, d: Counted) => string
  /** What the run never met, or null: `miss` is judged in every run, `reach` with `--reach` alone. */
  readonly miss?: (x: Ran, d: Counted) => string | null
  readonly reach?: (x: Ran, d: Counted) => string | null
}

/** A run of green seeds in which `count` stayed at 0. */
const never = (x: Ran, word: string, count: number, what: string): string | null =>
  (x.green > 0 && count === 0 ? `${word} ${x.config}: ${what} in ${x.green} seeds` : null)
/** A page's reach counts, by their letters. */
const letters = (word: string, x: Ran, sum: object): string => `${word} ${x.config}: ${Object.entries(sum).map(([k, n]) => `${k} ${n}`).join(', ')}\n`
/** Those of `must` that stayed at 0. */
const zero = <K extends string>(word: string, x: Ran, sum: Readonly<Record<K, number>>, must: readonly K[]): string | null => {
  const at0 = must.filter((k) => (sum[k] ?? 0) === 0)
  return at0.length === 0 ? null : `${word} ${x.config}: ${at0.map((k) => `(${k})`).join(', ')} at 0`
}

/** The derivers' reach a configuration of 5.3's table must show, beside (a) to (e). */
const DERIVE_MUST: Readonly<Partial<Record<ConfigName, readonly (keyof Reach)[]>>> = { crash: ['f'], two: [], behind: ['i'], cut: ['g'], 'cut-one': ['h'], 'derive-rows': ['i'] }

/** The `q` quantile of `xs`, the nearest rank: p99 of 200 is the 198th. */
const quantile = (xs: readonly number[], q: number): number => {
  if (xs.length === 0) return 0
  const sorted = [...xs].sort((a, b) => a - b)
  return sorted[Math.min(sorted.length - 1, Math.ceil(q * sorted.length) - 1)] as number
}

/** The drain measure: the time a seed, and what a seed did. */
const drain = (x: Ran, { counts: c }: Counted): string => {
  const n = x.times.length
  const ms = performance.now() - x.started
  const per = (k: number): string => (n === 0 ? '0' : (k / n).toFixed(1))
  const kind = (k: number): string => per(c.kinds[k] ?? 0)
  return `drain ${x.config}: ${n} seeds in ${ms.toFixed(0)} ms, ${per(ms)} ms a seed, p99 ${quantile(x.times, 0.99).toFixed(1)} ms, ` +
    `largest ${(n === 0 ? 0 : Math.max(...x.times)).toFixed(1)} ms (provisional); a seed: ` +
    `outside steps ${per(c.steps)}, line calls ${per(c.lines)}, macrotasks ${per(c.waits)}, ` +
    `writes ${per(c.tally.writes)} (done ${per(c.tally.done)}, refused ${per(c.tally.refused)}), ` +
    `scripted frames ${per(c.scripted)}, take items ${per(c.items)} (${per(c.takeBytes)} bytes), ` +
    `turns ${per(c.turns)}, takes ${per(c.takes)}, hand-ins ${per(c.handIns)}, ` +
    `kind 9 items ${kind(ANSWERS)}, own writes done ${per(c.ownDone)}, fault lines ${per(c.faults)}, ` +
    (callsMethods(x.config)
      ? `kind 2 items ${kind(CALL)}, root ends ${per(c.runEntries)}, steps' questions ${per(c.said.reduce((a, b) => a + b))} (stood, refused, clash, skipped, late, short: ${c.said.join(', ')} in all), ` +
        `calls ended ${per(c.calls)}, run writes done ${per(c.runDone)}, read back ${per(c.runReads)}, ` +
        `CL7: calls on the frames ${per(c.trips)}, still ${per(c.still)}, their copies ${per(c.stillCopies)}, `
      : '') +
    `the client's monitors ${per(c.monitors)} ms, porcupine ${per(c.porcupine)} ms\n`
}

/** The refusals by code, those no answer carried left out, and the hand-offs between kernel threads by form, every form named. */
const threads = (x: Ran, { counts: c }: Counted): string => {
  const refused = c.refused.flatMap((n, k) => (n > 0 ? [`${codeName(k) ?? k} ${n}`] : []))
  return `refused ${x.config}: ${refused.length === 0 ? 'none' : refused.join(', ')}\n` +
    `handoffs ${x.config}: ${c.hands.map((n, k) => `${k} ${n}`).slice(1).join(', ')}\n`
}

/** A run's sums, in the order they are written and judged. */
const ROWS: readonly Row[] = [
  { line: drain },
  // CL5's count beside its cap: the most any link's queue held, its seeds' most and median.
  { line: (x) => `queue ${x.config}: peak ${Math.max(0, ...x.peaks)} bytes, median ${quantile(x.peaks, 0.5)}, cap ${x.r.sim.flowDial(x.config, 2)}; ` +
      `a picture's row up to ${x.rowMost} bytes, part cap ${x.r.sim.flowDial(x.config, 1)}; pictures that waited for room ${x.waited}\n` },
  // A picture across steps (client DESIGN 2.10): `churn`'s cap holds a whole's second picture back,
  // so its run counts one that waited.
  { when: (x) => x.config === 'churn' && x.green >= 200, miss: (x) => never(x, 'world', x.waited, 'no picture waited for its link\'s room') },
  // CL7 cannot pass by reading nothing: a `methods` run counts a still call.
  { when: (x) => runsMethods(x.config) && x.client !== null, miss: (x, { counts }) => never(x, 'world', counts.still, 'CL7 counts no still call') },
  { when: (x) => x.derive !== null && !x.red, line: (x) => letters('reach', x, x.derive as Reach),
    reach: (x) => (x.config in DERIVE_MUST ? zero('reach', x, x.derive as Reach, ['a', 'b', 'c', 'd', 'e', ...(DERIVE_MUST[x.config] ?? [])]) : null) },
  // Not (e), which waits on a link that holds back.
  { when: (x) => x.client !== null && !x.red, line: (x) => letters('client reach', x, x.client as ClientReach),
    reach: (x) => (x.config === 'churn' ? zero('client reach', x, x.client as ClientReach, ['a', 'b', 'c', 'd']) : null) },
  { line: threads },
  { line: (x, { tapes }) => (x.o.every === null ? `tape ${x.config}: off, tape-read and tape-calls do not run\n` : tapeLine(x.config, tapes)) },
  { when: (x) => runsMethods(x.config) && x.client !== null && x.o.every !== null, line: (x, { calls }) => callsLine(x.config, calls) },
  { when: (x) => x.client !== null, line: (x, { counts: { lapse, lease } }) =>
      `lapse ${x.config}: removed ${lapse.removed}, ended ${lapse.ended}, told lapsed ${lapse.told}\n` +
      `lease ${x.config}: lapsed ${lease.lapsed}, stopped ${lease.stopped}, renewed late ${lease.renewed}, answered late ${lease.answered}, renews told conflict ${lease.conflicts}\n` },
  { when: (x) => x.config === 'lapse' && x.client !== null, reach: (x, { counts: { lapse, lease } }) =>
      never(x, 'lease', lease.conflicts, 'no renew told conflict') ?? never(x, 'lapse', lapse.removed, 'no lease removed') ?? never(x, 'lapse', lapse.ended, 'no session ended') },
  { when: (x) => x.config === 'text-key' && x.client !== null,
    line: (x, { counts: { outputs, kinds } }) => `outputs ${x.config}: captures ${outputs.captures}, states compared across servers ${outputs.compared}, takes told ${outputs.told}, kind 8 items ${kinds[AGAIN] ?? 0}, the largest kind 7 item ${x.largest7} bytes\n`,
    reach: (x, { counts: { outputs, kinds } }) => never(x, 'outputs', outputs.compared, 'no state compared across servers') ?? never(x, 'outputs', kinds[AGAIN] ?? 0, 'no kind 8 item') },
  { when: (x) => CONFIG[x.config].points === true && x.client !== null,
    line: (x, { counts: { fresh } }) => `fresh ${x.config}: asked ${fresh[0] ?? 0}, reached ${fresh[1] ?? 0}, not ${fresh[2] ?? 0}, another life's ${fresh[3] ?? 0}\n`,
    reach: (x, { counts: { fresh } }) => never(x, 'fresh', fresh[1] ?? 0, 'no point reached') },
  { when: (x) => x.config === 'checked' && x.client !== null,
    line: (x, { counts: { checked: c, kinds } }) => `checked ${x.config}: ${kinds[CHECK] ?? 0} looks, ${c.changes} changes in the log held to the check, ${c.writes} writes and ${c.calls} calls turned down\n`,
    reach: (x, { counts: { checked: c } }) => never(x, 'checked', c.changes, 'no change held') ?? never(x, 'checked', c.writes, 'no write turned down') ?? never(x, 'checked', c.calls, 'no call turned down') },
  { when: (x) => judgedOn(x.config) !== null && x.client !== null, line: (x, { counts: { judged } }) => letters('judged', x, judged),
    reach: (x, { counts: { judged } }) => zero('judged', x, judged, x.config === 'judge' ? JUDGE_MUST : [...ROOMS_MUST, ...ROOM_MUST, ...(x.config === 'past' ? PAST_MUST : [])]) },
  { when: (x) => x.config === 'drop' && x.client !== null, line: (x, { counts: { stock } }) => letters('dropped', x, stock),
    reach: (x, { counts: { stock } }) => zero('dropped', x, stock, STOCK_MUST) },
  { when: (x) => shares(x.config) && x.client !== null, line: (x, { counts: { peeked } }) => `peek ${x.config}: ${peeked} fresh reads answered inside a handler\n`,
    reach: (x, { counts: { peeked } }) => never(x, 'peek', peeked, 'no fresh read answered inside a handler') },
  { when: (x) => readsFresh(x.config) && x.client !== null, line: (x, { counts: { reads } }) => letters('got', x, reads),
    reach: (x, { counts: { reads } }) => zero('got', x, reads, Object.keys(reads) as (keyof typeof reads)[]) },
]
