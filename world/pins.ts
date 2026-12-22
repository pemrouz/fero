// The recorder's counted pins on `still` (spec/RECORDER.md 5.4, as built at R6): RC1, bytes a
// record; RC2, events a record; and NOTES 52's count, what recording reads costs.
//
//   node world/pins.ts [--seeds a..b] [--sizes 100,10240] [--sets n] [--rows n] [--threads one|group|shared2|shared3|shared4] [--write]
//       runs `still` on each seed at each value size with `--listen none`, `early` and `late`, reads
//       each seed's tapes and journals as the runner holds them after `finish`, and prints the
//       count and the bars as the page fixed them before the first run (B1 to B4, and NOTES 52's
//       closing rule). `--threads` is how a server's groups sit on its kernel threads (`group`
//       unless given; spec/SHELL.md 2.15, HT3): a server's tapes are then its threads' together,
//       and a frame in part (kind 25) counts as a frame. With `--write` the text goes to
//       world/pins/r6.txt under `one` and to world/pins/ht3.txt under `group`, with the commit it
//       ran on. Ends `ok pins: ...`, a line that says how many bars were met; a missed bar is a
//       reading, not a failure of the tool. A seed that goes red ends `FAIL pins ...` (exit 1).
//       Counts are exact; a time is provisional, on this box.
// Exit 0 or 1; 2 for a command it cannot run.
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { ASK, HEAD, MESSAGE_HEAD } from '../client/src/codec/frame.ts'
import { Reader } from '../client/src/codec/num.ts'
import { Red, Runner, readArgs } from './run.ts'
import { CALLED, CALL_KINDS, type SeedTrace, type ServerTrace, calledOf, events, segments } from './tape.ts'
import { readCall } from './bytes.ts'
import { DEFAULT_THREADS, ROOT, THREADS, type Threads, loadModule, modulePath } from './wasm.ts'

/** A count of events and their bytes. */
export interface Tot { n: number, bytes: number }

/** One server's tapes and journal, counted. */
export interface ServerCount {
  /** The tapes' bytes, headers too, and the journal's. */
  tape: number
  journal: number
  /** The journal's rows. */
  rows: number
  /** Events that are inputs, and the digests (kind 17). */
  inputs: number
  digests: number
  /**
   * Events by kind; kind 1 is split in three: `1 ask` holds the frames that carry an `ASK`, `1 pointed`
   * the rest in their pointer form (since H4c), `1 other` the rest; and so is kind 25, a frame a
   * kernel thread takes in part (since HT3).
   */
  kinds: Map<string, Tot>
}

const add = (m: Map<string, Tot>, k: string, bytes: number): void => {
  const t = m.get(k) ?? { n: 0, bytes: 0 }
  t.n++
  t.bytes += bytes
  m.set(k, t)
}

/** Bit 31 of a frame event's link: the event is in its pointer form (SHAPES 10.4, kind 1; since H4c). */
const POINTED = 2 ** 31
/** `APPEND` (SHAPES 7.4) and its bytes before its entries' count. */
const APPEND = 0x12, APPEND_FIELDS = 66

/** Whether a frame event's body (a link `u32`, then a frame) is in its pointer form. */
export const isPointed = (body: Uint8Array): boolean => new DataView(body.buffer, body.byteOffset, body.length).getUint32(0, true) >= POINTED

/**
 * Whether a frame event's body (a link `u32`, then a frame) holds an `ASK` message. In the pointer
 * form the frame comes after the list of rows, and an `APPEND` is walked by its entries, its batches
 * left out.
 */
export const holdsAsk = (body: Uint8Array): boolean => {
  const v = new DataView(body.buffer, body.byteOffset, body.length)
  const pointed = isPointed(body)
  let at = 4 + HEAD
  if (pointed) {
    const r = new Reader(body, 4)
    const count = r.varint()
    r.take(8)
    for (let k = 1; k < count; k++) r.varint()
    at = r.at + HEAD
  }
  while (at + MESSAGE_HEAD <= body.length) {
    if (body[at] === ASK) return true
    if (pointed && body[at] === APPEND) {
      const r = new Reader(body, at + MESSAGE_HEAD + APPEND_FIELDS)
      for (let k = r.varint(); k > 0; k--) r.take(9)
      at = r.at
      continue
    }
    at += MESSAGE_HEAD + v.getUint32(at + 2, true)
  }
  return false
}

/** A frame taken in part (SHAPES 10.4, kind 25). */
const PART = 25
/** Such an event's body as a frame event's: its link and its frame, with the list of the messages taken left out. */
const unlisted = (body: Uint8Array): Uint8Array => {
  const r = new Reader(body, 4)
  for (let k = r.varint(); k > 0; k--) r.varint()
  const out = new Uint8Array(4 + body.length - r.at)
  out.set(body.subarray(0, 4))
  out.set(body.subarray(r.at), 4)
  return out
}

/** The journal's rows: each row's head is 40 bytes and the body's length is the `u32` at its byte 4 (SHAPES 6.3). */
const rowsOf = (journal: Uint8Array): number => {
  let rows = 0
  for (const s of segments(journal)) {
    const v = new DataView(s.bytes.buffer, s.bytes.byteOffset, s.bytes.length)
    for (let at = 45; at < s.bytes.length; at += 40 + v.getUint32(at + 4, true)) rows++
  }
  return rows
}

/** Counts one server's trace. */
export const countServer = (t: ServerTrace): ServerCount => {
  const kinds = new Map<string, Tot>()
  let inputs = 0, digests = 0, tape = 0
  for (const tp of t.tapes.flat()) {
    tape += tp.length
    for (const e of events(tp)) {
      if (e.kind === 17) digests++
      else inputs++
      const frame = e.kind === 1 ? e.body : e.kind === PART ? unlisted(e.body) : null
      add(kinds, frame === null ? String(e.kind) : `${e.kind} ${holdsAsk(frame) ? 'ask' : isPointed(frame) ? 'pointed' : 'other'}`, e.bytes.length)
    }
  }
  return { tape, journal: t.journal.length, rows: rowsOf(t.journal), inputs, digests, kinds }
}

const tot = (c: ServerCount, ...ks: string[]): Tot => ks.reduce((a, k) => { const t = c.kinds.get(k); return t === undefined ? a : { n: a.n + t.n, bytes: a.bytes + t.bytes } }, { n: 0, bytes: 0 })

/** Bytes of the ask frames (G), and the tape bytes that are not (R). */
export const askBytes = (c: ServerCount): number => tot(c, '1 ask', '25 ask').bytes
export const restBytes = (c: ServerCount): number => c.tape - askBytes(c)

/**
 * The kinds of the events that hold batches by reference (spec/SHELL.md 5.1, as built at H4c):
 * member frames in their pointer form (R12), boot pieces (6) and log reads (21), read-backs among
 * them, and since HT3 a frame in part in its pointer form. Raft facts (18) held them until H4c's
 * step 4 took `Outside` out.
 */
export const REF_KINDS = ['1 pointed', '25 pointed', '6', '21'] as const

/** The mean bytes of the events that hold batches by reference (`REF_KINDS`). NaN when a server has none. */
export const refMean = (c: readonly ServerCount[]): number => {
  const t = c.reduce((a, s) => { const x = tot(s, ...REF_KINDS); return { n: a.n + x.n, bytes: a.bytes + x.bytes } }, { n: 0, bytes: 0 })
  return t.n === 0 ? NaN : t.bytes / t.n
}
const refMeanOf = (s: ServerCount): number => refMean([s])

/** One bar read: its name, whether it was met, and what it read. */
export interface Bar { name: string, met: boolean, text: string }

const f1 = (x: number): string => x.toFixed(2)

/**
 * The page's bars, from one seed at the small size (`a`) and at the big (`b`), per server (5.4,
 * "How a run is counted"). B1 and B2 compare the sizes; B3 is judged over the three servers at each
 * size, on the bytes that grow with the values (V5-61): the ask frames on the tapes and the journal
 * together at most twice the journal; B4 on each server.
 */
export const bars = (a: readonly ServerCount[], b: readonly ServerCount[]): Bar[] => {
  const out: Bar[] = []
  const less = (x: number, y: number): boolean => Math.abs(x - y) < 1
  const d1 = [...a.keys()].map((k) => [refMeanOf(a[k] as ServerCount), refMeanOf(b[k] as ServerCount)] as const)
  const all = [refMean(a), refMean(b)] as const
  out.push({
    name: 'B1',
    met: less(all[0], all[1]) && d1.every(([x, y]) => Number.isNaN(x) || Number.isNaN(y) || less(x, y)),
    text: `mean bytes of a kind ${REF_KINDS.join(', ')} event: ${f1(all[0])} then ${f1(all[1])}; by server ${d1.map(([x, y]) => `${f1(x)} then ${f1(y)}`).join(', ')}`,
  })
  const r = [...a.keys()].map((k) => [restBytes(a[k] as ServerCount) / (a[k] as ServerCount).inputs, restBytes(b[k] as ServerCount) / (b[k] as ServerCount).inputs] as const)
  out.push({ name: 'B2', met: r.every(([x, y]) => less(x, y)), text: `tape bytes outside the ask frames, an input: ${r.map(([x, y]) => `${f1(x)} then ${f1(y)}`).join(', ')}` })
  for (const [label, c] of [['small', a], ['big', b]] as const) {
    const t = c.reduce((n, s) => n + s.tape, 0), j = c.reduce((n, s) => n + s.journal, 0), g = c.reduce((n, s) => n + askBytes(s), 0)
    out.push({
      name: `B3 ${label}`,
      met: g + j <= 2 * j,
      text: `ask frames ${g} and journal ${j} bytes, the bytes that grow with the values ${f1((g + j) / j)} times the journal (bar 2); recorded, not judged: the whole tape ${t} bytes, tape plus journal ${f1((t + j) / j)} times the journal, the tape ${f1(100 * t / (t + j))} % of the two, by server ${c.map((s) => f1((s.tape + s.journal) / s.journal)).join(', ')}`,
    })
  }
  for (const [label, c] of [['small', a], ['big', b]] as const) {
    out.push({ name: `B4 ${label}`, met: c.every((s) => s.digests === s.inputs), text: `inputs ${c.map((s) => s.inputs).join(', ')}, digests ${c.map((s) => s.digests).join(', ')}` })
  }
  return out
}

/**
 * NOTES 52's closing rule (5.4): every bar of B1 to B3 that `none` meets must be met by `early` and
 * by `late`. Gives the bars lost, by name.
 */
export const lost = (none: readonly Bar[], other: readonly Bar[]): string[] =>
  none.filter((x, k) => !x.name.startsWith('B4') && x.met && !(other[k] as Bar).met).map((x) => x.name)

/** A phase of server 0's calls (the late listener's two views): its calls, their events with the digest after each, and bytes. */
export interface Phase { calls: number, byKind: Map<string, Tot>, events: number, bytes: number, asked: number, other: number }

/**
 * Calls `from` to `to` (exclusive), counted from 0 in server 0's life 1: each call event and the
 * digest after it; of several kernel threads, the front's records of them (kind 24).
 */
export const phase = (t: ServerTrace, from: number, to: number): Phase => {
  const [front, ...more] = t.tapes[0] as Uint8Array[]
  const evs = events(front as Uint8Array)
  const p: Phase = { calls: 0, byKind: new Map(), events: 0, bytes: 0, asked: 0, other: 0 }
  let c = 0
  for (let i = 0; i < evs.length; i++) {
    const e = evs[i] as (typeof evs)[number]
    if (more.length === 0 ? !CALL_KINDS.has(e.kind) : e.kind !== CALLED) continue
    const call = more.length === 0 ? e : calledOf(e.body)
    if (call === null) throw new Error(`pins: event ${i} holds no line call`)
    if (c >= from && c < to) {
      const d = evs[i + 1]
      if (d === undefined || d.kind !== 17) throw new Error(`pins: call ${c} has no digest after it`)
      p.calls++
      p.events += 2
      p.bytes += e.bytes.length + d.bytes.length
      add(p.byKind, String(call.kind), e.bytes.length)
      if (call.kind === 13) p.asked += Number(readCall(13, call.body)['room'])
    }
    c++
  }
  return p
}

/** One run's kept numbers: a seed at a size with a listener. */
interface Run { seed: number, bytes: number, listen: string, line: string, ms: number, servers: ServerCount[], late: { first: Phase, second: Phase } | null }

const KINDS: Record<string, string> = { '1 ask': 'frames with an ASK', '1 other': 'other frames', '3': 'ticks', '4': 'durable marks', '6': 'boot pieces', '8': 'hand-ins', '9': 'link up', '10': 'link down', '11': 'takes', '12': 'listens', '13': 'reads', '14': 'opens', '15': 'drains', '17': 'digests', '19': 'local subs', '20': 'bytes sent', '21': 'log reads', '22': 'fresh points', '23': 'hand-offs', '24': 'line calls', '25 ask': 'parts with an ASK', '25 pointed': 'parts by reference', '25 other': 'other parts' }

const share = (x: number, of: number): string => `${f1(100 * x / of)} %`

/** The count of one run, for the text: by kind, per set, and the journal. */
const table = (r: Run, sets: number): string[] => {
  const kinds = new Map<string, Tot>()
  for (const s of r.servers) for (const [k, v] of s.kinds) add(kinds, k, 0), (kinds.get(k) as Tot).bytes += v.bytes, (kinds.get(k) as Tot).n += v.n - 1
  const events_ = [...kinds.values()].reduce((n, t) => n + t.n, 0)
  const bytes_ = r.servers.reduce((n, s) => n + s.tape, 0)
  const j = r.servers.reduce((n, s) => n + s.journal, 0)
  const rows = r.servers.reduce((n, s) => n + s.rows, 0)
  const out = [`  ${r.line}`, `  tape ${events_} events, ${bytes_} bytes (${f1(events_ / sets)} events, ${f1(bytes_ / sets)} bytes a set); journal ${rows} rows, ${j} bytes (${f1(j / sets)} a set)`]
  for (const k of [...kinds.keys()].sort((a, b) => parseInt(a) - parseInt(b) || a.localeCompare(b))) {
    const t = kinds.get(k) as Tot
    out.push(`    ${(KINDS[k] ?? `kind ${k}`).padEnd(20)} ${String(t.n).padStart(8)} events ${String(t.bytes).padStart(11)} bytes   ${share(t.n, events_).padStart(8)} of events ${share(t.bytes, bytes_).padStart(8)} of bytes`)
  }
  for (const [k, s] of r.servers.entries()) out.push(`    server ${k}: ${s.inputs} inputs, ${s.digests} digests, tape ${s.tape} bytes (ask frames ${askBytes(s)}), journal ${s.journal} bytes in ${s.rows} rows`)
  const rd = ['13', '15'].map((k) => kinds.get(k) ?? { n: 0, bytes: 0 })
  out.push(`  reads and drains: ${rd[0]?.n} reads and ${rd[1]?.n} drains, ${(rd[0]?.bytes ?? 0) + (rd[1]?.bytes ?? 0)} bytes; ${share((rd[0]?.n ?? 0) + (rd[1]?.n ?? 0), events_)} of events, ${share((rd[0]?.bytes ?? 0) + (rd[1]?.bytes ?? 0), bytes_)} of bytes`)
  return out
}

const phaseText = (what: string, p: Phase): string =>
  `    ${what}: ${p.calls} calls, ${p.events} events with their digests, ${p.bytes} bytes; by kind ${[...p.byKind].map(([k, t]) => `${KINDS[k] ?? k} ${t.n}`).join(', ')}; buffers asked for ${p.asked} bytes`

export interface Args { from: number, to: number, sizes: number[], sets: number, rows: number, threads: Threads, write: boolean }

export const readArgv = (argv: readonly string[]): Args => {
  const a: Args = { from: 1, to: 3, sizes: [100, 10240], sets: 10_000, rows: 100, threads: DEFAULT_THREADS, write: false }
  for (let k = 0; k < argv.length; k++) {
    const x = argv[k], v = argv[k + 1]
    if (x === '--seeds') {
      const m = /^(\d+)\.\.(\d+)$/.exec(v ?? '')
      if (m === null) throw new Error('--seeds is a..b')
      a.from = Number(m[1]), a.to = Number(m[2]), k++
    } else if (x === '--sizes') {
      a.sizes = (v ?? '').split(',').map(Number)
      if (a.sizes.length !== 2 || a.sizes.some((n) => !Number.isSafeInteger(n) || n < 1)) throw new Error('--sizes is two sizes, as 100,10240')
      k++
    } else if (x === '--sets' || x === '--rows') {
      const n = Number(v)
      if (!Number.isSafeInteger(n) || n < 1) throw new Error(`${x} is a number above 0`)
      a[x === '--sets' ? 'sets' : 'rows'] = n
      k++
    } else if (x === '--threads') {
      if (!(THREADS as readonly string[]).includes(v ?? '')) throw new Error(`--threads is ${THREADS.join(' or ')}`)
      a.threads = v as Threads
      k++
    } else if (x === '--write') a.write = true
    else throw new Error(`no option ${x ?? ''}`)
  }
  // The kept readings are two: `one`'s and `group`'s.
  if (a.write && a.threads !== 'one' && a.threads !== 'group') throw new Error(`--write keeps a reading under one or group, not ${a.threads}`)
  return a
}

/** The commit the tool ran on, and whether the tree had changes: the kept reading says which. */
const commit = (): string => {
  const git = (...a: string[]): string => execFileSync('git', ['-C', ROOT, ...a], { encoding: 'utf8' }).trim()
  return `${git('rev-parse', 'HEAD')}${git('status', '--porcelain', '--', 'crates', 'server', 'client', 'world', 'spec') === '' ? '' : ' (with changes in the tree)'}`
}

const main = async (argv: readonly string[]): Promise<number> => {
  let a: Args
  try {
    a = readArgv(argv)
  } catch (e) {
    process.stderr.write(`world/pins.ts: ${e instanceof Error ? e.message : String(e)}\nusage: node world/pins.ts [--seeds a..b] [--sizes small,big] [--sets n] [--rows n] [--threads one|group|shared2|shared3|shared4] [--write]\n`)
    return 2
  }
  const module = loadModule(modulePath())
  const runs = new Map<string, Run[]>()
  for (const listen of ['none', 'early', 'late']) {
    for (const bytes of a.sizes) {
      const r = new Runner(module, readArgs(['--config', 'still', '--sets', String(a.sets), '--rows', String(a.rows), '--bytes', String(bytes), '--listen', listen, '--threads', a.threads], {}))
      try {
        await r.load()
        for (let seed = a.from; seed <= a.to; seed++) {
          const t0 = performance.now()
          let line: string
          try {
            line = await r.seed('still', seed)
          } catch (e) {
            console.log(`FAIL pins still seed ${seed} bytes ${bytes} listen ${listen}: ${e instanceof Red ? `${e.tick}: ${e.message}` : String(e)}`)
            return 1
          }
          const ms = performance.now() - t0
          const trace = r.tapes.trace as SeedTrace
          const pins = r.pins
          const late = listen === 'late' && pins !== null && pins.first !== null && pins.second !== null
            ? { first: phase(trace[0] as ServerTrace, pins.before, pins.first), second: phase(trace[0] as ServerTrace, pins.first, pins.second) }
            : null
          if (listen === 'late' && late === null) throw new Error('pins: a late run with no marks')
          const k = `${listen} ${bytes}`
          runs.set(k, [...(runs.get(k) ?? []), { seed, bytes, listen, line, ms, servers: trace.map(countServer), late }])
        }
      } finally {
        r.close()
      }
    }
  }
  const [small, big] = a.sizes as [number, number]
  const text: string[] = []
  text.push(`pins: still, seeds ${a.from} to ${a.to}, ${a.sets} sets over ${a.rows} rows, values of ${small} and ${big} bytes, --threads ${a.threads}`)
  text.push(`ran on commit ${commit()}`)
  text.push('Counts are exact. A time is provisional (V5-41): this box.', '')
  let met = 0, total = 0
  const lostAny: string[] = []
  for (const listen of ['none', 'early', 'late']) {
    text.push(`== --listen ${listen}`)
    for (const bytes of a.sizes) {
      const rs = runs.get(`${listen} ${bytes}`) as Run[]
      text.push(`-- values of ${bytes} bytes, seed ${rs[0]?.seed} in full (${rs.map((r) => `seed ${r.seed} ${r.ms.toFixed(0)} ms`).join(', ')}, provisional)`)
      text.push(...table(rs[0] as Run, a.sets))
      const l = rs[0]?.late
      if (l != null) {
        text.push('  a listener that comes late, server 0 (NOTES 52):')
        text.push(phaseText('first picture', l.first), phaseText('a full pass', l.second))
        const bytesAll = a.rows * bytes
        text.push(`    the resource holds ${a.rows} rows of ${bytes} bytes, ${bytesAll} bytes of values, so a pass in buffers of 65536 bytes takes at least ${Math.ceil(bytesAll / 65536)} reads`)
      }
    }
    text.push('')
    for (let k = 0; k < a.to - a.from + 1; k++) {
      const x = runs.get(`${listen} ${small}`)?.[k] as Run, y = runs.get(`${listen} ${big}`)?.[k] as Run
      const bs = bars(x.servers, y.servers)
      const none = bars((runs.get(`none ${small}`)?.[k] as Run).servers, (runs.get(`none ${big}`)?.[k] as Run).servers)
      for (const b of bs) {
        total++
        if (b.met) met++
        text.push(`  seed ${x.seed} ${b.name}: ${b.met ? 'met' : 'MISSED'}; ${b.text}`)
      }
      if (listen !== 'none') {
        const l = lost(none, bs)
        text.push(`  seed ${x.seed} against none: ${l.length === 0 ? 'no bar lost' : `LOST ${l.join(', ')}`}`)
        lostAny.push(...l)
      }
    }
    text.push('')
  }
  text.push(lostAny.length === 0 ? 'NOTES 52: no bar met with no listener is lost with one, so by the page\'s rule it closes with input-recorder.6 as written.' : `NOTES 52: bars lost with a listener: ${[...new Set(lostAny)].join(', ')}; the count goes to the owner.`)
  text.push(`ok pins: ${met} of ${total} bar readings met`)
  const out = text.join('\n') + '\n'
  process.stdout.write(out)
  if (a.write) {
    const file = path.join(ROOT, 'world', 'pins', a.threads === 'one' ? 'r6.txt' : 'ht3.txt')
    mkdirSync(path.dirname(file), { recursive: true })
    writeFileSync(file, out)
  }
  return 0
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'pins.ts')) process.exitCode = await main(process.argv.slice(2))
