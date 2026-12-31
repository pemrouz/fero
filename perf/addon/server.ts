// One of the three servers of the rows on the addon (spec/SHELL.md 5.5, "The rows on the addon"):
// a real server through the package's entry, on the addon, for the runner beside it.
//
//   node --experimental-strip-types perf/addon/server.ts <n> <dir> <hosts> [--calls] [--sum] [--pass] [--takes] [--reads <rows>]
//
// n is this server's place in hosts (a comma list). It serves `orders`, with no methods, since a
// resource with methods takes no plain write (V5-109), and with --calls also `calls`, whose one
// method `m` sets its row to the value it is given (V5-113). The runner gives it the addon's test build
// (FERO_ADDON, built with the cargo feature `pins`) and its switches (FERO_PINS_LEAD,
// FERO_PINS_STEPS, FERO_PINS_REPORT): the addon's report then comes on the error stream at the
// stop. It reads its input a line at a time, as `bare` does:
//   time      the timed part starts: the windows, the takes and the notices are counted from now,
//             and with --pass the main thread passes over every row, again and again;
//   report    the timed part ends: its lines are printed (below);
//   reads     with --reads <rows>: the reads (below), once, nothing else running;
// and the end of its input stops it cleanly. It prints:
//   up <ms> pid <pid>                  the server started
//   open                               `orders` is open, and with --calls `calls`
//   leads <r>/<g> | not <r>/<g>        each resource's groups, when one changes (not while timed)
//   rows <n>                           the rows of `orders`, when the count changes (not while timed)
//   calls rows <n>                     with --calls: the same of `calls`
//   sum <v>                            with --sum: `data`'s own sum over `orders`, when it changes
//   timing                             at `time`
//   window <steps> <turned> <p50> <p99> <max>         each step that turns, from its start to its
//   window-buckets <i>:<c> ...                         end (ns; 0.5 us buckets, as the addon's)
//   wake <turned> <p50> <p99> <max>                    the window with the wake counted: plus the
//   wake-buckets <i>:<c> ...                           event loop's busy time since the step before
//                                                      ended, less the collection pauses in it
//   line takes <n> after-empty <k> notices <n> lean-bad <k> again <n> window-ns <t>
//   takes <n> ns <t> p50 <ns> p99 <ns> bytes <b>   with --takes: the time inside the line's take,
//                                      summed, a take's p50 and p99, and the bytes taken; a
//                                      bound on what a gather made ahead of the take saves
//                                      (with --sum the notices carry rows and are not read here)
//   pass <passes> <rows>               with --pass: the passes made and the rows they visited
//   reads <k> find <ns> number <ns> data <ns> plain <ns> missing <m>   (each a read's mean)
//   stopped                            after the stop, the addon's report already on the error stream
import { createInterface } from 'node:readline'
import { PerformanceObserver, performance } from 'node:perf_hooks'
import { fero, type ServerOpened } from '../../server/index.ts'
import { currentMain } from '../../server/main.ts'
import { line } from '../../server/line.ts'
import { health, settingsNow, stopShell, watchSteps } from '../../server/shell.ts'
import { Backing } from '../../server/backing.ts'
import { NOTICES, AGAIN, MORE } from '../../server/items.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { readPosition } from '../../client/src/codec/version.ts'
import { $, rowOf, type RowNumber, type RowRead } from 'data'

const args = process.argv.slice(2)
const n = Number(args[0])
const dir = args[1]
const hosts = (args[2] ?? '').split(',').filter((h) => h !== '')
const flag = (f: string): boolean => args.includes(f)
const after = (f: string): number | null => {
  const i = args.indexOf(f)
  return i < 0 ? null : Number(args[i + 1])
}
if (!Number.isInteger(n) || n < 0 || n >= hosts.length || dir === undefined) {
  console.error('usage: server.ts <n> <dir> <hosts> [--calls] [--sum] [--pass] [--takes] [--reads <rows>]')
  process.exit(2)
}
const callsOn = flag('--calls')
const sumOn = flag('--sum')
const passOn = flag('--pass')
// Only the line row times its takes, so no judged window holds these clock reads.
const takesOn = flag('--takes')
const readsRows = after('--reads')

const say = (s: string): void => { process.stdout.write(`${s}\n`) }

// ---- the server ----
const started = performance.now()
// The server starts within the call, and the open resolves once its groups are led.
const opened = fero('orders', { server: true, project: 'shop', hosts, me: n, dir })
const main = currentMain()
if (main === null) { await opened; throw new Error('perf: no main thread after the server started') }
say(`up ${Math.round(performance.now() - started)} ms pid ${process.pid}`)
const orders = await opened as ServerOpened
interface At { set(v: unknown): unknown }
const m = { at: 'row', run: (v: unknown, ctx: { at: unknown }) => { (ctx.at as At).set(v) } } as const
if (callsOn) await fero('calls', { server: true, project: 'shop', hosts, me: n, dir, methods: { m } })
say('open')

// ---- 0.5 us buckets, as the addon's Hop ----
const WIDTH = 500
const BUCKETS = 20_001
const bucket = (ns: number): number => Math.min(Math.max(0, Math.floor(ns / WIDTH)), BUCKETS - 1)
const quantile = (b: Uint32Array, per: number): number => {
  let all = 0
  for (const c of b) all += c
  const want = Math.max(1, Math.ceil(all * per / 1_000_000))
  let seen = 0
  for (let i = 0; i < b.length; i++) {
    seen += b[i] as number
    if (seen >= want) return (i + 1) * WIDTH
  }
  return 0
}
const add = (b: Uint32Array, ns: number): void => {
  const i = bucket(ns)
  b[i] = (b[i] ?? 0) + 1
}
const bucketsLine = (name: string, b: Uint32Array): string => {
  let s = name
  for (let i = 0; i < b.length; i++) if ((b[i] as number) > 0) s += ` ${i}:${b[i]}`
  return s
}

// ---- the timed part's state ----
let timing = false
let steps = 0
// Each turning step: its start and the end of the step before (ms, performance's clock), the event
// loop's busy time between them (ms) and its window (ms); kept until the report, when the
// collection pauses, which come late, are all in.
let rec = new Float64Array(4 * 65_536)
let turned = 0
const gcs: number[] = []
let stepStart = 0
let stepTurns = false
let lastEnd = performance.now()
let eluAtEnd = performance.eventLoopUtilization()
let busyBefore = 0
// The line, counted.
let takes = 0, afterEmpty = 0, notices = 0, leanBad = 0, again = 0, leftNothing = false
// With --takes: each take's time, and the bytes taken.
const takeTimes = new Uint32Array(BUCKETS)
let takeNs = 0, takeBytes = 0

new PerformanceObserver((list) => {
  if (!timing) return
  for (const e of list.getEntries()) gcs.push(e.startTime, e.duration)
}).observe({ entryTypes: ['gc'] })

watchSteps({
  start: (turns) => {
    stepTurns = turns
    leftNothing = false
    if (!timing) return
    stepStart = performance.now()
    busyBefore = turns ? performance.eventLoopUtilization(eluAtEnd).active : 0
  },
  end: () => {
    const now = performance.now()
    if (timing) {
      steps++
      if (stepTurns) {
        if (4 * turned + 4 > rec.length) {
          const more = new Float64Array(rec.length * 2)
          more.set(rec)
          rec = more
        }
        const at = 4 * turned++
        rec[at] = lastEnd
        rec[at + 1] = stepStart
        rec[at + 2] = busyBefore
        rec[at + 3] = now - stepStart
      }
    }
    lastEnd = now
    eluAtEnd = performance.eventLoopUtilization()
  },
})

// The take, wrapped: each take's item heads walked as items.ts reads them, the kind 7 notices
// checked lean while nothing listens (SHAPES 10.6: flags, place and version only).
const l = line()
const take = l.take.bind(l)
const lean = !sumOn
l.take = (buf: Uint8Array): number => {
  if (timing && leftNothing) afterEmpty++
  const t0 = takesOn && timing ? performance.now() : 0
  const got = take(buf)
  if (!timing) return got
  if (takesOn) {
    const ns = (performance.now() - t0) * 1e6
    takeNs += ns
    takeBytes += got
    add(takeTimes, ns)
  }
  takes++
  let last = -1
  const all = new Reader(buf, 0, got)
  while (!all.done()) {
    const kind = all.u8()
    const len = all.u32()
    const start = all.at
    all.at += len
    last = kind
    if (kind === AGAIN) again++
    if (kind !== NOTICES) continue
    if (!lean) continue
    const r = new Reader(buf, start + 18, start + len)
    while (!r.done()) {
      notices++
      try {
        const flags = r.u8()
        if ((flags & 0b1_0100) !== 0 || (flags & 3) === 3 || flags > 0b11_1111) leanBad++
        r.varint()
        readPosition(r)
      } catch {
        leanBad++
        break
      }
    }
  }
  leftNothing = last !== MORE
  return got
}

// ---- --sum: data's own sum over orders, connected before the timed part ----
const sumBox: { v: number } = { v: Number.NaN }
if (sumOn) orders.data.sum().connect(sumBox, 'v')

// ---- --pass: the main thread passes over every row, again and again, while timed ----
const backingOf = (name: string): Backing => {
  const k = main.number(name)
  if (k === undefined) throw new Error(`perf: ${name} has no number`)
  return new Backing(`${name} (perf)`, { read: (q, buf) => line().read(k, q, buf), listen: () => {} })
}
const backing = backingOf('orders')
const callsBacking = callsOn ? backingOf('calls') : null
const out: RowRead = { num: 0 as RowNumber, key: '', part: '', ver: Number.NaN, buf: new Uint8Array(0), at: 0, len: 0 }
let passes = 0, passed = 0
const passOnce = (): void => {
  if (!timing) return
  backing.pass(out, () => { passed++ })
  passes++
  setImmediate(passOnce)
}

// ---- what it sees, said while not timed ----
const seen = new Map<string, string>()
let rowsSaid = -1
let callsSaid = -1
let sumSaid = Number.NaN
setInterval(() => {
  if (timing) return
  for (const g of health().groups) {
    if (g.name !== 'orders' && g.name !== 'calls') continue
    const s = `${g.role === 'leads' ? 'leads' : 'not'} ${g.name}/${g.group}`
    if (seen.get(`${g.name}/${g.group}`) !== s) {
      seen.set(`${g.name}/${g.group}`, s)
      say(s)
    }
  }
  const rows = backing.size()
  if (rows !== rowsSaid) {
    rowsSaid = rows
    say(`rows ${rows}`)
  }
  const callRows = callsBacking?.size() ?? -1
  if (callRows !== callsSaid) {
    callsSaid = callRows
    say(`calls rows ${callRows}`)
  }
  if (sumOn && sumBox.v !== sumSaid) {
    sumSaid = sumBox.v
    say(`sum ${sumBox.v}`)
  }
}, 100)

// ---- the report of the timed part ----
const report = (): void => {
  timing = false
  // The collection pauses in each step's busy time before it, taken out.
  const pause = gcs.slice()
  const idx = Array.from({ length: pause.length / 2 }, (_, i) => i).sort((a, b) => (pause[2 * a] as number) - (pause[2 * b] as number))
  const win = new Uint32Array(BUCKETS)
  const wake = new Uint32Array(BUCKETS)
  let windowNs = 0
  let g = 0
  for (let i = 0; i < turned; i++) {
    const from = rec[4 * i] as number, to = rec[4 * i + 1] as number, busy = rec[4 * i + 2] as number, w = rec[4 * i + 3] as number
    while (g < idx.length && (pause[2 * (idx[g] as number)] as number) + (pause[2 * (idx[g] as number) + 1] as number) <= from) g++
    let inGap = 0
    for (let k = g; k < idx.length; k++) {
      const s = pause[2 * (idx[k] as number)] as number
      if (s >= to) break
      const e = s + (pause[2 * (idx[k] as number) + 1] as number)
      inGap += Math.max(0, Math.min(e, to) - Math.max(s, from))
    }
    const wNs = w * 1e6
    windowNs += wNs
    add(win, wNs)
    add(wake, wNs + Math.max(0, busy - inGap) * 1e6)
  }
  say(`window ${steps} ${turned} ${quantile(win, 500_000)} ${quantile(win, 990_000)} ${quantile(win, 1_000_000)}`)
  say(bucketsLine('window-buckets', win))
  say(`wake ${turned} ${quantile(wake, 500_000)} ${quantile(wake, 990_000)} ${quantile(wake, 1_000_000)}`)
  say(bucketsLine('wake-buckets', wake))
  say(`line takes ${takes} after-empty ${afterEmpty} notices ${lean ? notices : 'unread'} lean-bad ${lean ? leanBad : 'unread'} again ${again} window-ns ${Math.round(windowNs)}`)
  if (takesOn) say(`takes ${takes} ns ${Math.round(takeNs)} p50 ${quantile(takeTimes, 500_000)} p99 ${quantile(takeTimes, 990_000)} bytes ${takeBytes}`)
  if (passOn) say(`pass ${passes} ${passed}`)
}

// ---- the reads: after the fill, nothing else running ----
const reads = (rows: number): void => {
  const k = 100_000
  // A seeded draw, so each run reads the same rows.
  let x = 0x9e3779b9
  const draw = (): number => {
    x ^= x << 13; x >>>= 0
    x ^= x >>> 17
    x ^= x << 5; x >>>= 0
    return x % rows
  }
  const pick = (m: number): string[] => Array.from({ length: m }, () => `p${draw()}`)
  const warm = pick(10_000)
  const keys = pick(k)
  const nums: number[] = []
  let missing = 0
  for (const key of warm) backing.find(key, out)
  let t = performance.now()
  for (const key of keys) {
    if (backing.find(key, out)) nums.push(out.num)
    else missing++
  }
  const find = (performance.now() - t) * 1e6 / k
  for (const key of warm) { if (backing.find(key, out)) backing.read(out.num, out) }
  t = performance.now()
  for (const v of nums) backing.read(v as RowNumber, out)
  const number = (performance.now() - t) * 1e6 / Math.max(1, nums.length)
  const d = orders.data
  for (const key of warm) rowOf(d, key)
  const values: unknown[] = []
  t = performance.now()
  for (const key of keys) values.push(rowOf(d, key))
  const data = (performance.now() - t) * 1e6 / k
  const plain = $(Object.fromEntries(keys.map((key, i) => [key, values[i]])))
  for (const key of warm) rowOf(plain, key)
  t = performance.now()
  for (const key of keys) rowOf(plain, key)
  const plainNs = (performance.now() - t) * 1e6 / k
  say(`reads ${k} find ${Math.round(find)} number ${Math.round(number)} data ${Math.round(data)} plain ${Math.round(plainNs)} missing ${missing}`)
}

// ---- its input ----
let stopping = false
const stop = (): void => {
  if (stopping) return
  stopping = true
  timing = false
  watchSteps(null)
  // On a signal the server has stopped already (server/signals.ts).
  if (settingsNow() !== null) stopShell()
  say('stopped')
  process.exit(0)
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)
createInterface({ input: process.stdin }).on('line', (s) => {
  const c = s.trim()
  if (c === 'time') {
    steps = 0; turned = 0; gcs.length = 0
    takes = 0; afterEmpty = 0; notices = 0; leanBad = 0; again = 0
    takeTimes.fill(0); takeNs = 0; takeBytes = 0
    passes = 0; passed = 0
    timing = true
    say('timing')
    if (passOn) setImmediate(passOnce)
  } else if (c === 'report') {
    report()
  } else if (c === 'reads' && readsRows !== null) {
    reads(readsRows)
  }
}).on('close', stop)
