// The codec guard (spec/SHELL.md 5.6, step HC; `fold-all.1`; NOTES 50): the same committed records
// through the kernel's apply, into bytes, and through the client's fold and `data`'s lane, into
// objects, and the rows compared after each batch.
//
// The Rust half, `crates/codec-guard`, draws each seed's asks, has a leader judge them and apply
// each sealed batch from its tail rows and a follower apply the same batch from its bytes, and
// prints each batch's bytes and every row the leader holds after it, with its own reds of checks 1
// and 2. This half reads each batch strictly with the client's codec, takes its change records
// with their versions as `select.ts` takes a run's, folds them through `fold.ts` onto one store a
// seed, one `lane()` call a batch, and holds each row to the kernel's: check 3 (every batch and
// every row's value reads strictly), check 4 (the same keys, and each row the same value: kind,
// own keys in order, lengths, scalars by `Object.is`, bytes item by item) and check 5 (the same
// version). A row that fails 4 or 5 is split until both hold again; each split gets its class from
// the records on its row in the batch where it began (5.6, "A split and its class").
//
//   node world/guard.ts [--seeds a..b] [--off <id>:rust|<id>:ts] [--show <n>]
//       the frame's draw, seeds 1..200; ends `ok codec guard: ...` or `FAILED codec guard: ...`
//   node world/guard.ts --plants
//       the frame's two plants, `fold-all.1` off on each side, each against the run without it;
//       ends `ok codec guard plants: 2 of 2 caught` or `FAILED codec guard plants: ...`
//
// The binary is built by cargo (`-p codec-guard`, release) unless FERO_GUARD names one. `data`
// must be linked (`node tools/data.mjs`).
import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { ROOT } from './wasm.ts'
import { store, runtime } from '../client/src/data.ts'
import { fold, runWrite, type Folder, type Taken } from '../client/src/fold.ts'
import { readBatch } from '../client/src/codec/batch.ts'
import { type LogRecord } from '../client/src/codec/record.ts'
import { readValue } from '../client/src/codec/value.ts'
import { Reader } from '../client/src/codec/num.ts'
import { versionNumber } from '../client/src/codec/version.ts'
import { switchAllOn, switchOff } from '../client/src/rule.ts'

/** The frame's seeds. */
export const SEEDS: readonly [number, number] = [1, 200]

/** A split's class (5.6). */
export type Class = 'array' | 'proto' | 'other'

/** One split as the guard shows it. */
export interface Split { seed: number, batch: number, row: string, cls: Class, why: string, records: string[], server: string, client: string }

/** What one run found. */
export interface Found {
  seeds: number
  batches: number
  records: number
  /** Reds of checks 1 and 2 (the Rust half's) and 3 (the codec's). */
  reds: string[]
  splits: Record<Class, Split[]>
  /** Each (row, batch) where 4 or 5 failed. */
  differing: number
  /** What `data` refused, by its message's start. */
  rejects: Map<string, number>
  /** The Rust half's end line. */
  end: unknown
}

/** A value as text, telling apart what JSON does not: undefined, -0, NaN, bytes, an array's named fields and holes. */
export const show = (v: unknown): string => {
  if (v === undefined) return 'undefined'
  if (typeof v === 'number') return Object.is(v, -0) ? '-0' : String(v)
  if (typeof v === 'string') return JSON.stringify(v)
  if (v === null || typeof v !== 'object') return String(v)
  if (v instanceof Uint8Array) return `bytes[${Array.from(v).join(',')}]`
  if (Array.isArray(v)) {
    // A client's array can be long and nearly all holes (a write of `length`), so past 16 items
    // only the items it holds are shown, with its length.
    const items: string[] = []
    if (v.length <= 16) for (let i = 0; i < v.length; i++) items.push(Object.hasOwn(v, i) ? show(v[i]) : '<hole>')
    else {
      for (const k of Object.keys(v).filter((k) => /^(?:0|[1-9][0-9]*)$/.test(k)).slice(0, 16)) items.push(`${k}: ${show(v[Number(k)])}`)
      items.push(`length ${v.length}`)
    }
    const named = Object.keys(v).filter((k) => !/^(?:0|[1-9][0-9]*)$/.test(k))
    const more = named.map((k) => `${JSON.stringify(k)}: ${show((v as unknown as Record<string, unknown>)[k])}`)
    return `[${items.join(', ')}${more.length > 0 ? ` | ${more.join(', ')}` : ''}]`
  }
  const o = v as Record<string, unknown>
  return `{${Object.keys(o).map((k) => `${JSON.stringify(k)}: ${show(o[k])}`).join(', ')}}`
}

/**
 * Where `a`, the kernel's row, and `b`, the client's, first differ, or null when they are the same
 * value (check 4): the same kind at every level, the same own keys in the same order, the same
 * length for an array or bytes, scalars the same by `Object.is`, bytes item by item.
 */
export const differ = (a: unknown, b: unknown, at = 'row'): string | null => {
  if (Object.is(a, b)) return null
  const bytesA = a instanceof Uint8Array, bytesB = b instanceof Uint8Array
  if (bytesA || bytesB) {
    if (!(bytesA && bytesB)) return `${at}: bytes on one side only`
    if (a.length !== b.length) return `${at}: bytes of ${a.length} and ${b.length}`
    for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return `${at}[${i}]: ${a[i]} and ${b[i]}`
    return null
  }
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return `${at}: ${show(a)} and ${show(b)}`
  if (Array.isArray(a) !== Array.isArray(b)) return `${at}: ${Array.isArray(a) ? 'an array and an object' : 'an object and an array'}`
  if (Array.isArray(a) && Array.isArray(b) && a.length !== b.length) return `${at}: arrays of length ${a.length} and ${b.length}`
  const ka = Object.keys(a), kb = Object.keys(b)
  if (ka.length !== kb.length || ka.some((k, i) => k !== kb[i])) return `${at}: keys ${JSON.stringify(ka)} and ${JSON.stringify(kb)}`
  for (const k of ka) {
    const d = differ((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k], `${at}.${k}`)
    if (d !== null) return d
  }
  return null
}

const bytesOf = (hex: string): Uint8Array => Uint8Array.from(Buffer.from(hex, 'hex'))

/** A value read strictly from its bytes, or a red. */
const valueOf = (bytes: Uint8Array): { v: unknown } | { red: string } => {
  try {
    const r = new Reader(bytes)
    const v = readValue(r)
    if (!r.done()) return { red: 'trailing bytes after the value' }
    return { v }
  } catch (e) {
    return { red: String(e) }
  }
}

/** One ask as the Rust half prints it: its number, kind, the judge's code (0 taken) and tags. */
type Ask = [number, string, number, string[]]

/** A batch line: its bytes, its asks and the leader's rows after it, each name, version and bytes. */
interface Line { b: number, entry: string, asks: Ask[], rows: [string, number, string][] }

/** The class of a split begun in a batch, from the records on its row there and their asks' tags. */
export const classOf = (recs: readonly { kind: string, tags: readonly string[] }[]): Class => {
  if (recs.some((r) => r.kind === 'write' && r.tags.includes('array'))) return 'array'
  if (recs.some((r) => r.tags.includes('proto'))) return 'proto'
  return 'other'
}

/** The Rust half's binary: FERO_GUARD, or the release build, made or brought up to date by cargo. */
export const binary = (): string => {
  const given = process.env['FERO_GUARD']
  if (given !== undefined && given !== '') return given
  const target = process.env['CARGO_TARGET_DIR'] ?? path.join(ROOT, 'target')
  const args = ['build', '-q', '--release', '--manifest-path', path.join(ROOT, 'Cargo.toml'), '--target-dir', target, '-p', 'codec-guard']
  const r = spawnSync('cargo', args, { stdio: ['ignore', 'inherit', 'inherit'] })
  if (r.status !== 0) throw new Error('codec guard: the build failed (cargo build -p codec-guard)')
  return path.join(target, 'release', 'codec-guard')
}

/** Runs seeds `from` to `to`, with `off` switched off on its side, and gives what it found. */
export const run = (bin: string, from: number, to: number, off: string | null = null): Found => {
  const args = [String(from), String(to - from + 1)]
  if (off !== null && off.endsWith(':rust')) args.push('--off', off.slice(0, -5))
  const r = spawnSync(bin, args, { encoding: 'utf8', maxBuffer: 1 << 30 })
  if (r.status !== 0) throw new Error(`codec guard: the Rust half failed: ${r.stderr}`)
  if (off !== null && off.endsWith(':ts')) switchOff(off.slice(0, -3))
  try {
    return read(r.stdout.split('\n'))
  } finally {
    switchAllOn()
  }
}

/** Reads the Rust half's lines, folds each batch on the client's side and compares the rows. */
export const read = (lines: readonly string[]): Found => {
  const found: Found = { seeds: 0, batches: 0, records: 0, reds: [], splits: { array: [], proto: [], other: [] }, differing: 0, rejects: new Map(), end: null }
  const reject = (e: unknown): void => {
    const m = String(e instanceof Error ? e.message : e).slice(0, 72)
    found.rejects.set(m, (found.rejects.get(m) ?? 0) + 1)
  }
  let seed = 0
  let folder: Folder | null = null
  let split = new Map<string, Split>()
  for (const text of lines) {
    if (text === '') continue
    const o = JSON.parse(text) as Record<string, unknown>
    if ('seed' in o) {
      seed = o['seed'] as number
      found.seeds++
      folder = { store: store(runtime(), reject), tally: { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0 }, fault: reject }
      split = new Map()
      continue
    }
    if ('red' in o) {
      found.reds.push(String(o['red']))
      continue
    }
    if ('end' in o) {
      found.end = o['end']
      continue
    }
    if (folder === null) throw new Error('codec guard: a batch before its seed')
    const line = o as unknown as Line
    found.batches++
    const asks = new Map(line.asks.map((a) => [a[0], a]))
    let records: LogRecord[] = []
    if (line.entry !== '') {
      try {
        records = readBatch(bytesOf(line.entry)).records
      } catch (e) {
        found.reds.push(`seed ${seed} batch ${line.b}: check 3, the batch does not read: ${String(e)}`)
        continue
      }
    }
    const taken: Taken[] = []
    const byRow = new Map<string, { kind: string, tags: string[], text: string }[]>()
    for (const rec of records) {
      if (rec.body.kind !== 'change') continue
      const c = rec.body.change
      taken.push({ change: c, version: { epoch: 0, seq: rec.seq } })
      const ask = asks.get(Number(rec.body.numbers.number))
      const row = String(c.rows[0])
      const list = byRow.get(row) ?? []
      const text = `${c.type} ${JSON.stringify(c.path)}${c.type === 'remove' ? '' : ` = ${show(c.value)}`}${ask === undefined ? '' : ` [${ask[3].join(' ')}]`}`
      list.push({ kind: ask?.[1] ?? '?', tags: ask?.[3] ?? [], text })
      byRow.set(row, list)
    }
    found.records += taken.length
    if (taken.length > 0) fold(folder, runWrite(taken))
    // The rows, on both sides.
    const server = new Map<string, { version: number, value: unknown }>()
    for (const [name, version, hex] of line.rows) {
      const v = valueOf(bytesOf(hex))
      if ('red' in v) {
        found.reds.push(`seed ${seed} batch ${line.b}: check 3, row ${name} does not read: ${v.red}`)
        continue
      }
      server.set(name, { version, value: v.v })
    }
    const keys = new Set([...server.keys(), ...folder.store.keys()])
    const client = new Set(folder.store.keys())
    for (const row of [...keys].sort()) {
      const s = server.get(row)
      const there = client.has(row)
      const cv = there ? folder.store.row(row) : undefined
      let why: string | null = null
      if (s === undefined) why = 'the client holds a row the kernel does not'
      else if (!there) why = 'the kernel holds a row the client does not'
      else {
        why = differ(s.value, cv)
        const ver = folder.store.version(row)
        if (why === null && ver !== versionNumber(0, s.version)) why = `version ${s.version} in the kernel and ${String(ver)} in data`
      }
      if (why === null) {
        split.delete(row)
        continue
      }
      found.differing++
      if (split.has(row)) continue
      const recs = byRow.get(row) ?? []
      const cls = classOf(recs)
      const sp: Split = { seed, batch: line.b, row, cls, why, records: recs.map((r) => r.text), server: s === undefined ? '(none)' : show(s.value), client: there ? show(cv) : '(none)' }
      split.set(row, sp)
      found.splits[cls].push(sp)
    }
  }
  return found
}

/** How many of a run's findings are outside the named classes: reds of checks 1 to 3, and splits of class other. */
export const outside = (f: Found): number => f.reds.length + f.splits.other.length

/** The run's report: each class's count and its first `n` splits, the reds, and the last line. */
export const report = (f: Found, n: number): { lines: string[], ok: boolean } => {
  const lines: string[] = []
  const names: Record<Class, string> = { array: 'below an array (NOTES 50, open: SHELL 7.3 item 16)', proto: "a prototype's name (STATUS, Next item 4: shape-rule.2, slice 4)", other: 'other (a finding)' }
  for (const cls of ['array', 'proto', 'other'] as const) {
    const list = f.splits[cls]
    lines.push(`split ${cls}: ${list.length}, ${names[cls]}`)
    for (const s of list.slice(0, n)) {
      lines.push(`  seed ${s.seed} batch ${s.batch} row ${s.row}: ${s.why}`)
      for (const r of s.records) lines.push(`    record ${r}`)
      lines.push(`    kernel ${s.server}`)
      lines.push(`    client ${s.client}`)
    }
  }
  for (const r of f.reds.slice(0, 20)) lines.push(`red ${r}`)
  if (f.reds.length > 20) lines.push(`red ... ${f.reds.length - 20} more`)
  for (const [m, k] of f.rejects) lines.push(`data refused ${k}: ${m}`)
  lines.push(`rust ${JSON.stringify(f.end)}`)
  const splits = f.splits.array.length + f.splits.proto.length + f.splits.other.length
  const what = `${f.seeds} seeds, ${f.batches} batches, ${f.records} change records folded`
  const ok = splits === 0 && f.reds.length === 0 && f.end !== null
  if (ok) lines.push(`ok codec guard: ${what}, every row the same after every batch`)
  else lines.push(`FAILED codec guard: ${what}; splits below an array ${f.splits.array.length}, a prototype's name ${f.splits.proto.length}, other ${f.splits.other.length}; (row, batch) pairs differing ${f.differing}; reds of checks 1 to 3 ${f.reds.length}${f.end === null ? '; the Rust half printed no end' : ''}`)
  return { lines, ok }
}

const main = (argv: readonly string[]): number => {
  let [from, to] = SEEDS
  let off: string | null = null
  let n = 3
  let plants = false
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]
    if (a === '--seeds') {
      const m = /^(\d+)\.\.(\d+)$/.exec(argv[++i] ?? '')
      if (m === null) throw new Error('codec guard: --seeds a..b')
      from = Number(m[1])
      to = Number(m[2])
    } else if (a === '--off') {
      off = argv[++i] ?? ''
      if (!/^[a-z-]+\.\d+:(?:rust|ts)$/.test(off)) throw new Error('codec guard: --off <id>:rust or <id>:ts')
    } else if (a === '--show') n = Number(argv[++i])
    else if (a === '--plants') plants = true
    else throw new Error(`codec guard: what is ${a}?`)
  }
  const bin = binary()
  if (plants) {
    const base = run(bin, from, to)
    let caught = 0
    const out: string[] = []
    for (const p of ['fold-all.1:rust', 'fold-all.1:ts']) {
      const f = run(bin, from, to, p)
      const yes = outside(f) > outside(base)
      if (yes) caught++
      out.push(`plant ${p}: ${yes ? 'caught' : 'NOT caught'}, ${outside(f)} reds and splits of class other against ${outside(base)} without it`)
    }
    for (const l of out) console.log(l)
    console.log(caught === 2 ? 'ok codec guard plants: 2 of 2 caught' : `FAILED codec guard plants: ${caught} of 2 caught`)
    return caught === 2 ? 0 : 1
  }
  const f = run(bin, from, to, off)
  const r = report(f, n)
  for (const l of r.lines) console.log(l)
  return r.ok ? 0 : 1
}

if (import.meta.url === `file://${process.argv[1]}`) process.exitCode = main(process.argv.slice(2))
