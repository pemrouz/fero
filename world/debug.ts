// The debugger's recordings half (spec/DEBUGGER.md; OPS-04, V5-65): one run opened, every write
// listed by its log position, one write shown hop by hop, the log stepped through from its input,
// and the run or one method call replayed. It is built on the viewer (`view.ts`): the same
// trace, the same hops found by identity; it orders a write's hops by identity and cause, never
// by clocks across servers, and marks hops a hard kill lost instead of failing on them.
//
//   node world/debug.ts <folder> [<command>]
//   node world/debug.ts --dirs <dir>... [--out <folder>] [<command>]
//       <folder> is a world's kept trace (its run.txt) or a real run's folder from io's example
//       trace (s<k>/); --dirs makes that folder from a real run's dirs first (cargo needed).
//   Commands (the first is the default):
//     list [<word>...] [--html <file>]   every write by its log position; words search it
//     show <ref>                         one write's hops
//     step [<ref>]                       commands from the input, one a line: n, p, /<word>...,
//                                        #<n> or a ref, l [<word>...], r, q
//     replay                             each server life replayed: same, or where it differs
//     calls                              each method call replayed alone (a world's `methods`)
//     call <server>/<life>/<link>:<ask>  one call's replay
//   A ref is #<n> (a list line), <resource>/<group>:<index>[.<k>], <slot>:<seq> or
//   <resource>@<slot>:<seq>. Exit 0; 1 for a replay that differs; 2 for a command it cannot run.
import { existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { createInterface } from 'node:readline'
import os from 'node:os'
import path from 'node:path'
import { readBatch } from '../client/src/codec/batch.ts'
import { type LogRecord } from '../client/src/codec/record.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { versionText } from '../client/src/codec/version.ts'
import { codeName } from '../client/src/codec/code.ts'
import { type Path, follow } from './follow.ts'
import { type Arrival, type At, type Write, LOCAL, Trace, ZERO, hex, idOf, joins, pos, readReal, realLives, whereOf, worldSource } from './trace.ts'
import { sealLost } from './view.ts'
import { type SeedTrace, events, faultText, layout, panicText, readTrace } from './tape.ts'
import { ROOT, Sim, loadModule, modulePath } from './wasm.ts'
import { type CallOne, type Draws, replayEachCall, worldTables } from './calls.ts'

/** A digest's tape kind (SHAPES 11.10): not an input. */
const DIGEST = 17
/** A record's epoch: 0 in slice 1 (`row-version.1`), as the viewer sets it. */
const EPOCH = 0

/** One run, opened: its trace as the viewer reads it, and a world's trace and simulator for its replays. */
export interface Opened {
  readonly folder: string
  readonly tr: Trace
  readonly world: { readonly trace: SeedTrace, readonly sim: Sim } | null
}

/** Opens a world's kept trace (it has `run.txt`) or a real run's folder from `io`'s example `trace`. */
export const open = (folder: string): Opened => {
  if (existsSync(path.join(folder, 'run.txt'))) return fromTrace(folder, new Sim(loadModule(modulePath())), readTrace(folder).trace)

  if (existsSync(folder) && readdirSync(folder).some((n) => /^s\d+$/.test(n))) return { folder, tr: readReal(folder), world: null }
  throw new Error(`debug: ${folder} is neither a world's kept trace (no run.txt) nor a real run's trace (no s<k> folder); for a real run's dirs, use --dirs`)
}

/** A world's trace, read already, opened on a simulator: its lives replayed with the run's rule off, as the run had it. */
export const fromTrace = (folder: string, sim: Sim, trace: SeedTrace): Opened => {
  sim.ruleOff(trace.run?.ruleOff ?? null)
  return { folder, tr: new Trace(folder, worldSource(sim, folder, trace)), world: { trace, sim } }
}

/** A real run's dirs made into a trace folder by `io`'s example `trace` (spec/SHELL.md 2.9): its path. */
export const traceDirs = (dirs: readonly string[], out: string | null): string => {
  const at = out ?? mkdtempSync(path.join(os.tmpdir(), 'fero-debug-'))
  const r = spawnSync('cargo', ['run', '-q', '--release', '-p', 'io', '--example', 'trace', '--', '--out', at, ...dirs], { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] })
  const last = r.stdout.trim().split('\n').pop() ?? ''
  if (r.status !== 0 || !last.startsWith('ok trace')) throw new Error(`debug: io's example trace did not end ok: ${last}`)
  return at
}

/** One line of the log, or of the writes not in it. */
export interface Entry {
  /** Its number, from 1, the log's lines first. */
  readonly n: number
  /** Its resource's id (hex) and name (its id where no ask named it). */
  readonly resource: string
  readonly name: string
  /** Its place in the log: group, index and record in the batch; null for a write not in the log. */
  readonly group: number | null
  readonly index: number | null
  readonly k: number | null
  readonly slot: number
  readonly seq: number | null
  readonly version: string | null
  /** `write`, `mark`, `refused <code>`, `nothing`, `call taken`, `skipped`; or `not in the log`. */
  readonly what: string
  readonly key: string
  /** The write's identity (resource, stream, slot, number); null for a skipped record. */
  readonly id: string | null
  /** `<slot>/<number>`, or `-`. */
  readonly attempt: string
  readonly who: string
  readonly outcome: string
  /** Whether some copy applied other bytes at this index. */
  readonly split: boolean
}

/** The log of a run: its lines, then the writes not in it, and each write by its id. */
export interface Log {
  readonly entries: readonly Entry[]
  /** How many of `entries` are the log's own lines. */
  readonly logged: number
  readonly writes: ReadonlyMap<string, Write>
}

/** A step's text: a key part's or path part's, as the user wrote it. */
const stepText = (x: unknown): string => String(x)

/** Why a write's seal is on no tape, when some copy applied its record: the candidate lives, each with its thread, and the evidence, or null when it is sealed. */
export interface Lost { readonly lives: readonly { s: number, l: number, k: number }[], readonly why: string }

/** Section 4: a committed write with no seal on any tape, and the life and thread whose tape's end lost it. */
export const lostOf = (tr: Trace, path: Path): Lost | null => {
  const p = path.placed[0]
  if (p === undefined || path.seals.some((b) => b.key === p.key)) return null
  // Rule 1, the one the viewer's check takes.
  const led = sealLost(tr, path)
  if (led !== null) return { lives: [{ s: led.s, l: led.l, k: led.k }], why: `it led group ${led.group.split(':')[1]} in term ${led.term}; a hard kill loses a tape's last buffer` }
  const quiet = new Map<string, { s: number, l: number, k: number }>()
  for (const a of path.arrivals) {
    if (tr.answersTo(a).length > 0 || (tr.real && !tr.lostEnd(a))) continue
    quiet.set(`${a.s}/${a.l}/${a.k}`, { s: a.s, l: a.l, k: a.k })
  }
  const lives = [...quiet.values()].sort((a, b) => a.s - b.s || a.l - b.l || a.k - b.k)
  if (lives.length > 0) return { lives, why: 'it took a copy and its tape ends with no answer to it' }
  return { lives: [], why: '' }
}

/**
 * Each member id's server (section 3, step 1): server k's id is the one every other server's
 * `HELLO`s name and k's never do. An id that rule does not settle names no server.
 */
const peerIds = new WeakMap<Trace, Map<string, number>>()
const serversOf = (tr: Trace): Map<string, number> => {
  let out = peerIds.get(tr)
  if (out !== undefined) return out
  const seen = new Map<string, Set<number>>()
  for (const [k, id] of tr.members) {
    const s = Number(k.split('/')[0])
    const set = seen.get(id) ?? new Set<number>()
    set.add(s)
    seen.set(id, set)
  }
  out = new Map()
  for (const [id, by] of seen) {
    const not = [...Array(tr.servers).keys()].filter((s) => !by.has(s))
    if (not.length === 1 && by.size === tr.servers - 1) out.set(id, not[0] as number)
  }
  peerIds.set(tr, out)
  return out
}

/** Each server life's first time any hop of the trace shows, to place a forward in its sender's life. */
const starts = new WeakMap<Trace, Map<string, number>>()
const startsOf = (tr: Trace): Map<string, number> => {
  let out = starts.get(tr)
  if (out !== undefined) return out
  out = new Map()
  const see = (a: At): void => {
    const k = `${a.s}/${a.l}`
    const t = out?.get(k)
    if (t === undefined || a.t < t) out?.set(k, a.t)
  }
  for (const as of tr.arrivals.values()) for (const a of as) see(a)
  for (const x of tr.answers) see(x)
  for (const bs of tr.seals.values()) for (const b of bs) see(b)
  for (const bs of tr.applies.values()) for (const b of bs) see(b)
  starts.set(tr, out)
  return out
}

/**
 * The direct copy a forward forwards (section 3, step 1): the copy of its number on the server at
 * the other end of its link, on the kernel thread its ask number carries (spec/SHELL.md 2.15: the
 * thread's number times 2^40, and a count; 0 on a server of one thread), in the life of that server
 * that ran at the forward's time; null when none is found.
 */
export const senderOf = (tr: Trace, path: Path, f: Arrival): Arrival | null => {
  const id = tr.members.get(`${f.s}/${f.l}/${f.link}`)
  const s = id === undefined ? undefined : serversOf(tr).get(id)
  if (s === undefined) return null
  const thread = Math.floor(f.ask / 2 ** 40)
  const mine = path.arrivals.filter((a) => a.via !== 'member' && a.s === s && a.k === thread && a.copy === f.copy)
  if (mine.length <= 1) return mine[0] ?? null
  const begun = startsOf(tr)
  const ran = (l: number): boolean => (begun.get(`${s}/${l}`) ?? Infinity) <= f.t && !((begun.get(`${s}/${l + 1}`) ?? Infinity) <= f.t)
  return mine.find((a) => ran(a.l)) ?? null
}

/** A lost hop's words: the candidate lives, each with its thread when it is not thread 0, or none. */
const lostWords = (lost: Lost): string => (lost.lives.length === 0 ? 'none on any tape' : `lost with the end of ${lost.lives.map(whereOf).join(' or ')}'s tape (${lost.why})`)

/** A write the trace names no `Write` for (a deriver's marked write, a copy with no history): made from its first arrival. */
const madeWrite = (tr: Trace, id: string): Write => {
  const [resource, stream, slot, number] = id.split('/') as [string, string, string, string]
  const as = tr.arrivals.get(id) ?? []
  const a = [...as].sort((x, y) => x.t - y.t || x.s - y.s)[0]
  const name = tr.names.get(resource) ?? resource
  const mark = as.some((x) => x.mark)
  const own = as.find((x) => x.via === 'hand-in')
  const who = own !== undefined ? (mark ? `deriver on server ${own.s}` : `server ${own.s}`) : a !== undefined && a.via === 'client' ? `server ${a.s} life ${a.l} link ${a.link}` : '-'
  return { id, stream: BigInt(`0x${stream}`), slot: Number(slot), number, who, process: null, label: `${who}'s write to ${name}`, invoked: a?.t ?? 0, told: null }
}

/** What a write came to: the answer to its latest copy, its history's end, or why there is none. */
const outcomeOf = (path: Path, lost: Lost | null): string => {
  const a = path.answers[0]
  const told = path.w.told
  const said = a !== undefined ? (a.code === 0 ? 'done' : codeName(a.code) ?? `code ${a.code}`)
    : told !== null ? (told.type === 'ok' ? 'done (its history)' : `${told.type} (its history)`)
      : lost !== null && lost.lives.length > 0 ? 'answer lost with a tape\'s end' : 'no answer'
  // A seal a tape's end lost is said on the line, so the log shows where to look (section 4).
  return lost !== null && lost.lives.length > 0 && said !== 'answer lost with a tape\'s end' ? `${said}; its seal lost with a tape's end` : said
}

/** The log of the run (spec/DEBUGGER.md 2): each record of each applied batch, then each write not in it. */
export const logOf = (tr: Trace): Log => {
  const writes = new Map<string, Write>()
  for (const w of tr.writes()) if (!writes.has(w.id)) writes.set(w.id, w)
  const writeOf = (id: string): Write => {
    let w = writes.get(id)
    if (w === undefined) {
      w = madeWrite(tr, id)
      writes.set(id, w)
    }
    return w
  }
  const told = (id: string): { who: string, outcome: string } => {
    const w = writeOf(id)
    const path = follow(tr, w)
    const who = w.lease === true ? `${w.who} (its lease)` : w.who
    return { who, outcome: outcomeOf(path, lostOf(tr, path)) }
  }
  const places: { resource: string, name: string, group: number, index: number, gk: string }[] = []
  for (const gk of tr.applies.keys()) {
    const [g, index] = gk.split('/') as [string, string]
    const [resource, group] = g.split(':') as [string, string]
    places.push({ resource, name: tr.names.get(resource) ?? resource, group: Number(group), index: Number(index), gk })
  }
  places.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0) || (a.resource < b.resource ? -1 : a.resource > b.resource ? 1 : 0) || a.group - b.group || a.index - b.index)
  const entries: Entry[] = []
  const logged = new Set<string>()
  for (const pl of places) {
    const bs = tr.applies.get(pl.gk) ?? []
    const first = bs[0]
    if (first === undefined) continue
    const split = bs.some((b) => b.key !== first.key)
    const batch = readBatch(new Uint8Array(Buffer.from(first.key, 'base64')))
    for (const [k, rec] of batch.records.entries()) {
      const line = recordLine(pl.resource, pl.name, rec)
      if (line.id !== null) logged.add(line.id)
      const said = line.id === null ? { who: '-', outcome: '-' } : told(line.id)
      entries.push({ n: entries.length + 1, resource: pl.resource, name: pl.name, group: pl.group, index: pl.index, k, slot: line.slot, seq: rec.seq, version: versionText(EPOCH, rec.seq), what: line.what, key: line.key, id: line.id, attempt: line.attempt, who: said.who, outcome: said.outcome, split })
    }
  }
  const count = entries.length
  // Every write the trace holds that no copy applied: by its first arrival, in time order.
  const rest = [...new Set([...tr.arrivals.keys(), ...[...writes.values()].map((w) => w.id)])].filter((id) => !logged.has(id) && id.split('/')[0] !== ZERO)
  const firstAt = (id: string): number => Math.min(...(tr.arrivals.get(id) ?? []).map((a) => a.t), writes.get(id)?.invoked ?? Infinity)
  rest.sort((a, b) => firstAt(a) - firstAt(b) || (a < b ? -1 : a > b ? 1 : 0))
  for (const id of rest) {
    const [resource, , slot, number] = id.split('/') as [string, string, string, string]
    const name = tr.names.get(resource) ?? resource
    const said = told(id)
    entries.push({ n: entries.length + 1, resource, name, group: null, index: null, k: null, slot: Number(slot), seq: null, version: null, what: 'not in the log', key: `${name} slot ${slot}`, id, attempt: `${slot}/${number}`, who: said.who, outcome: said.outcome, split: false })
  }
  return { entries, logged: count, writes }
}

/** A record's line parts: what it is, its key, its slot, its write's identity and attempt. */
const recordLine = (resource: string, name: string, rec: LogRecord): { what: string, key: string, slot: number, id: string | null, attempt: string } => {
  const b = rec.body
  if (b.kind === 'change') {
    const slot = slotOfStep(b.change.rows[0] as string | number)
    const field = b.change.path.length > 0 ? `.${b.change.path.map(stepText).join('.')}` : ''
    return { what: 'write', key: `${name}/${b.change.rows.map(stepText).join('/')}${field}`, slot, id: idOf(resource, b.numbers.stream, slot, b.numbers.number), attempt: `${slot}/${b.numbers.number}` }
  }
  if (b.kind === 'mark') return { what: 'mark', key: `${name} slot ${b.slot}`, slot: b.slot, id: idOf(resource, b.numbers.stream, b.slot, b.numbers.number), attempt: `${b.slot}/${b.numbers.number}` }
  if (b.kind === 'outcome') {
    const slot = slotOfStep(b.rows[0] as string | number)
    const o = b.outcome
    const what = o.kind === 'refusal' ? `refused ${codeName(o.code) ?? o.code}` : o.kind === 'nothing' ? 'nothing' : 'call taken'
    return { what, key: `${name}/${b.rows.map(stepText).join('/')}`, slot, id: idOf(resource, b.numbers.stream, slot, b.numbers.number), attempt: `${slot}/${b.numbers.number}` }
  }
  return { what: 'skipped', key: `${name} (code ${b.code})`, slot: 0, id: null, attempt: '-' }
}

/** One log line's text. */
export const lineOf = (e: Entry): string => {
  const place = e.group === null ? '-' : `${e.name}/${e.group} ${e.index}.${e.k}`
  const at = e.seq === null ? '-' : `${e.slot}:${e.seq}`
  const v = e.version === null ? '-' : `v${e.version}`
  return `#${e.n}  ${place}  ${at}  ${v}  ${e.what} ${e.key}  ${e.who}  ${e.outcome}${e.split ? '  (copies differ at this index)' : ''}`
}

/** Whether one search word names a line (spec/DEBUGGER.md 2): part of its key or its outcome, or its version, position, attempt or log place. */
export const matches = (e: Entry, word: string): boolean => {
  const w = word.toLowerCase()
  if (e.key.toLowerCase().includes(w) || e.outcome.toLowerCase().includes(w)) return true
  if (e.version !== null && (w === e.version.toLowerCase() || w === `v${e.version}`.toLowerCase())) return true
  if (e.seq !== null && w === `${e.slot}:${e.seq}`) return true
  if (w === e.attempt.toLowerCase()) return true
  return e.group !== null && w === `${e.name}/${e.group}:${e.index}`.toLowerCase()
}

/** The lines every word names. */
export const search = (log: Log, words: readonly string[]): Entry[] => log.entries.filter((e) => words.every((w) => matches(e, w)))

/** The line a ref names (spec/DEBUGGER.md 3); throws, saying why, when none or two do. */
export const find = (log: Log, ref: string): Entry => {
  const one = (xs: Entry[], what: string): Entry => {
    if (xs.length === 0) throw new Error(`debug: no line is ${what}`)
    if (xs.length > 1 && new Set(xs.map((x) => x.resource)).size > 1) throw new Error(`debug: ${xs.length} lines are ${what}, in ${[...new Set(xs.map((x) => x.name))].join(' and ')}: write <resource>@${ref}`)
    return xs[0] as Entry
  }
  let m = /^#(\d+)$/.exec(ref)
  if (m !== null) return one(log.entries.filter((e) => e.n === Number(m?.[1])), ref)
  m = /^(.+)\/(\d+):(\d+)(?:\.(\d+))?$/.exec(ref)
  if (m !== null) {
    const [, name, group, index, k] = m
    const at = log.entries.filter((e) => e.name === name && e.group === Number(group) && e.index === Number(index))
    if (k !== undefined) return one(at.filter((e) => e.k === Number(k)), ref)
    return one(at.filter((e) => e.id !== null).slice(0, 1).concat(at).slice(0, 1), ref)
  }
  m = /^(?:(.+)@)?(\d+):(\d+)$/.exec(ref)
  if (m !== null) {
    const [, name, slot, seq] = m
    return one(log.entries.filter((e) => (name === undefined || e.name === name) && e.slot === Number(slot) && e.seq === Number(seq)), ref)
  }
  throw new Error(`debug: ${ref} is not a ref: #<n>, <resource>/<group>:<index>[.<k>], <slot>:<seq> or <resource>@<slot>:<seq>`)
}

/** One line of a write's hops: its step (section 3's order), when and where, what, its position, and the hop it came from. */
export interface Step { readonly step: number, readonly at: At | null, readonly t: number | null, readonly who: string, readonly what: string, readonly pos: string, readonly cause?: { s: number, t: number } }

/** A write's hops in section 3's order: by identity and cause, never by time across servers. */
export const steps = (tr: Trace, path: Path): Step[] => {
  const { w } = path
  const p = path.placed[0]
  const out: Step[] = []
  const hop = (step: number, a: At, what: string, at: string, cause?: { s: number, t: number }): Step => ({ step, at: a, t: a.t, who: whereOf(a), what, pos: at, ...(cause === undefined ? {} : { cause }) })
  const none = (step: number, what: string): Step => ({ step, at: null, t: null, who: '-', what, pos: '-' })
  const byPlace = (a: At, b: At): number => a.s - b.s || a.l - b.l || a.k - b.k || a.n - b.n
  // The call: a client's invoke line, or an own ask's first hand-in; a write the trace names no caller for has none.
  if (!tr.real && (w.process !== null || path.arrivals.some((a) => a.via === 'hand-in'))) out.push({ step: 0, at: null, t: w.invoked, who: w.who, what: w.process === null ? 'the call: an own ask in a hand-in' : 'the call (its invoke line)', pos: '-' })
  // 1. Each direct copy by copy number, then its forwards.
  const arrived = (a: Arrival, cause?: Arrival): Step => {
    const how = a.via === 'client' ? `arrives on link ${a.link} (a client's)` : a.via === 'member' ? `is forwarded on link ${a.link} (a member's)` : 'goes down in a hand-in'
    return hop(1, a, `the ask ${how}: ask ${a.ask}, copy ${a.copy}, input ${a.n}`, '-', cause === undefined || cause.s === a.s ? undefined : { s: cause.s, t: cause.t })
  }
  const direct = path.arrivals.filter((a) => a.via !== 'member').sort((a, b) => a.copy - b.copy || byPlace(a, b))
  const forwards = path.arrivals.filter((a) => a.via === 'member').sort((a, b) => a.copy - b.copy || byPlace(a, b))
  const used = new Set<Arrival>()
  for (const d of direct) {
    out.push(arrived(d))
    for (const f of forwards) {
      if (used.has(f) || senderOf(tr, path, f) !== d) continue
      used.add(f)
      out.push(arrived(f, d))
    }
  }
  for (const f of forwards) if (!used.has(f)) out.push(arrived(f))
  if (path.arrivals.length === 0) out.push(none(1, 'the ask arrives: none'))
  // 2. Sealed; 3. the leader's own entry. A seal no tape holds is lost (section 4).
  const lost = lostOf(tr, path)
  const seals = [...path.seals].sort(byPlace)
  const seal = p === undefined ? undefined : seals.find((b) => b.key === p.key)
  for (const b of seals) out.push(hop(2, b, `judged and sealed in a batch of group ${b.group.split(':')[1]}${p !== undefined && b.key === p.key ? `, committed at index ${p.index}` : ': no copy applied it'}`, p !== undefined && b.key === p.key ? pos(p) : '-'))
  if (lost !== null) out.push(none(2, `judged and sealed: ${lostWords(lost)}`))
  else if (seals.length === 0) out.push(none(2, 'judged and sealed: none'))
  const a = path.appended
  if (a !== null) out.push(hop(3, a, `on the leader's disk: appended at index ${a.index}`, pos(p)))
  else out.push(none(3, `on the leader's disk: ${lost !== null ? lostWords(lost) : 'none'}`))
  // 4. Each copy's commit and fold: the sealing server first, then the others by number.
  const lead = seal?.s ?? lost?.lives[0]?.s ?? -1
  const servers = [...new Set(path.applies.map((x) => x.s))].sort((x, y) => (x === lead ? -1 : y === lead ? 1 : x - y))
  for (const s of servers) {
    const mine = path.applies.filter((x) => x.s === s).sort(byPlace)
    const x = mine[0]
    if (x === undefined) continue
    const cause = seal !== undefined && seal.s !== s ? { s: seal.s, t: seal.t } : undefined
    const c = path.commits.find((f) => f.s === s && f.l === x.l)
    if (c !== undefined) out.push(hop(4, c, `committed: a commit fact at index ${c.index}`, pos(p), cause))
    out.push(hop(4, x, `folded: applied at index ${x.index}${mine.length > 1 ? ` (and ${mine.length - 1} more times in later lives)` : ''}`, pos(p), cause))
  }
  if (path.applies.length === 0) out.push(none(4, 'committed and folded: none'))
  // 5. Each forward's answer, then the latest copy's, then the history's line.
  const fa = path.forwards.flatMap((f) => f.answers).sort(byPlace)
  for (const x of fa) out.push(hop(5, x, `the leader answers the forward on link ${x.link}: ${codeText(x.code)}`, pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq })))
  const latest = path.latest
  const forwarded = fa.find((x) => latest !== null && x.s !== latest.s && forwardsOf(tr, path, latest).some((f) => joins(x, f)))
  for (const x of path.answers) out.push(hop(5, x, `the answer: ${x.link >= LOCAL ? `a kind 9 item on local link ${x.link - LOCAL}` : `an ANSWER on link ${x.link}`} to ask ${x.ask}, ${codeText(x.code)}`, pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq }), forwarded === undefined ? undefined : { s: forwarded.s, t: forwarded.t }))
  if (path.answers.length === 0) out.push(none(5, `the answer: ${lost !== null && lost.lives.length > 0 ? lostWords(lost) : 'none'}`))
  if (w.process !== null) out.push(w.told === null ? { step: 5, at: null, t: null, who: w.who, what: tr.lines === null ? 'no history in the trace' : 'told: none', pos: '-' } : { step: 5, at: null, t: w.told.at, who: w.who, what: `told ${w.told.type} (its history line)`, pos: '-' })
  // 6. Each other client's DELTA or picture and callback, then the deriver's hops.
  if (path.second.every((x) => x.sub === null)) out.push({ step: 6, at: null, t: null, who: '-', what: tr.real ? 'the second client: no client link but the writer\'s has a SUB of the resource on the slot' : tr.lines === null ? 'the second client: no history in the trace' : 'the second client: no client but the writer has a SUB of the resource on the slot', pos: '-' })
  for (const x of path.second) {
    if (x.sub === null) continue
    const sb = x.sub
    out.push(x.hit === null ? { step: 6, at: null, t: null, who: x.who, what: `its SUB ${sb.sub} on server ${sb.s} life ${sb.l} link ${sb.link}: no DELTA or picture holds it`, pos: '-' } : hop(6, x.hit, `${x.picture ? 'a picture' : 'a DELTA'} ${tr.real ? 'leaves' : `to ${x.who}`} on link ${x.hit.link}, sub ${x.hit.sub}`, pos(x.hit)))
    if (!tr.real && x.why === null) out.push(x.callback === null ? { step: 6, at: null, t: null, who: x.who, what: 'its callback: none', pos: '-' } : { step: 6, at: null, t: x.callback.at, who: x.who, what: 'its callback (a commit line)', pos: pos(x.callback.positions?.find((q) => q.slot === w.slot)) })
  }
  for (const d of path.deriver) out.push(typeof d === 'string' ? { step: 6, at: null, t: null, who: '-', what: d, pos: '-' } : { step: 6, at: null, t: d.t, who: d.who, what: d.what, pos: d.pos })
  return out
}

/** The forwards of one direct copy: member arrivals whose sender it is. */
const forwardsOf = (tr: Trace, path: Path, a: Arrival): Arrival[] => path.arrivals.filter((f) => f.via === 'member' && senderOf(tr, path, f) === a)

const codeText = (code: number): string => (code === 0 ? 'done' : `${codeName(code) ?? 'code'} (${code})`)

/** A write's lines: a head, then a line a hop, each time on its own server's clock, with the clock note (section 3). */
export const show = (o: Opened, log: Log, e: Entry): string[] => {
  const { tr } = o
  const head = [lineOf(e)]
  if (e.id === null) return [...head, 'a record the reader steps over: no write to follow']
  const w = log.writes.get(e.id) ?? madeWrite(tr, e.id)
  const path = follow(tr, w)
  head.push(`the write: ${w.label}, attempt ${w.stream.toString(16).padStart(16, '0')} slot ${w.slot} number ${w.number}`)
  head.push(tr.real ? 'times: each server\'s own clock, in ms from the run\'s first tick' : 'times: the world\'s clock, in ms from its start, as each server\'s tape last told it')
  for (const g of tr.gaps) head.push(`gap: ${g}`)
  for (const x of tr.ends) head.push(`a lost end: ${x}`)
  // A place on a thread that is not thread 0 is longer to say.
  const wide = tr.several ? 24 : 18
  return [...head, ...steps(tr, path).map((h) => {
    const t = h.t === null ? '     -' : String(h.t).padStart(6)
    return `${t} ms  ${h.who.padEnd(wide)}  ${h.what}  ${h.pos}${noteOf(h)}`
  })]
}

/** Section 3's clock note: where a hop's own clock reads earlier than its cause's on another server. */
export const noteOf = (h: Step): string => (h.cause !== undefined && h.t !== null && h.t < h.cause.t ? `  (this clock reads ${h.cause.t - h.t} ms before its cause's on server ${h.cause.s})` : '')

/** A life's inputs, and how many kernel threads took them when it is more than one. */
const inputsOf = (tapes: readonly Uint8Array[]): string => {
  const n = tapes.reduce((sum, tape) => sum + events(tape).filter((ev) => ev.kind !== DIGEST).length, 0)
  return `${n} inputs${tapes.length === 1 ? '' : ` on ${tapes.length} threads`}`
}

/**
 * Each server life replayed (spec/DEBUGGER.md 6): a line a life, and the counts. A life is the same
 * when each of its threads' tapes is and their line calls join again into the life's (spec/SHELL.md
 * 2.15); else its line names the first thread that differs.
 */
export const replayRun = (o: Opened): { lines: string[], lives: number, same: number } => {
  const lines: string[] = []
  let lives = 0, same = 0
  if (o.world !== null) {
    const { trace, sim } = o.world
    const run = trace.run
    if (run === undefined) throw new Error('debug: the trace has no run.txt')
    for (const [s, t] of trace.entries()) {
      for (const [i, tapes] of t.tapes.entries()) {
        lives++
        const cell = sim.replayCell()
        let differs: string | null
        try {
          const r = sim.replayViews(run, s, i + 1, tapes.length, layout({ tapes: [tapes], journal: t.journal }))
          differs = typeof r === 'string' ? r : null
        } catch (e) {
          const text = panicText(sim)
          if (text === '') throw e
          differs = faultText(sim.replayAt(cell), text)
          sim.fresh()
          sim.ruleOff(run.ruleOff)
        }
        if (differs === null) same++
        lines.push(`server ${s} life ${i + 1}: ${differs ?? `same (${inputsOf(tapes)})`}`)
      }
    }
    return { lines, lives, same }
  }
  for (const name of readdirSync(o.folder).filter((n) => /^s\d+$/.test(n)).sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)))) {
    const dir = path.join(o.folder, name)
    const said = (file: string): string | null => (existsSync(path.join(dir, file)) ? readFileSync(path.join(dir, file), 'utf8').trim() : null)
    for (const { l, ks } of realLives(dir)) {
      lives++
      const gone = ks.map((k) => ({ k, why: said(`${l}-${k}.gap`) })).find((x) => x.why !== null)
      const gap = gone === undefined ? said(`${l}.gap`) : `${gone.k === 0 ? '' : `thread ${gone.k}: `}${gone.why}`
      if (gap !== null) {
        lines.push(`server ${name.slice(1)} life ${l}: ${gap}`)
        continue
      }
      same++
      const end = said(`${l}.end`)
      lines.push(`server ${name.slice(1)} life ${l}: same (${inputsOf(ks.map((k) => new Uint8Array(readFileSync(path.join(dir, `${l}-${k}.tape`)))))}, replayed by io's example trace${end === null ? '' : `; ${end}`})`)
    }
  }
  return { lines, lives, same }
}

/** Why a run's calls cannot be replayed here, or null when they can (spec/DEBUGGER.md 6). */
export const noCalls = (o: Opened): string | null => {
  if (o.world === null) return 'a real run\'s calls are not replayed yet: its main thread steps in turns no tape shows, and a call\'s ctx ids are not built (server/DESIGN.md J12, world.5); both come with slice 4\'s API'
  const config = o.world.trace.run?.config
  return config === 'methods' ? null : `calls are replayed on a world's methods traces alone (spec/RECORDER.md 2.8); this one is ${config}`
}

/** Every call of a world's `methods` trace replayed alone, each with its own result (RECORDER 2.8). */
export const replayCallsOf = async (o: Opened): Promise<CallOne[]> => {
  const why = noCalls(o)
  if (why !== null || o.world === null) throw new Error(`debug: ${why}`)
  const { install, uninstall, worldOn } = await import('../client/src/world.ts')
  let bytes: ((into: Uint8Array) => void) | null = null
  // A world of its own for the replay's clients, taken away again at the end.
  const mine = !worldOn()
  if (mine) {
    install({
      now: () => 0,
      fill: (into) => {
        if (bytes === null) throw new Error('debug: seeded bytes drawn outside a call\'s client')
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
  const { PROJECT } = await import('./wasm.ts')
  try {
    return await replayEachCall({ sim: o.world.sim, draws, tables: worldTables, makeClient: (opts) => new Client({ ...opts, project: PROJECT }) }, o.world.trace)
  } finally {
    if (mine) uninstall()
  }
}

/** One call's line. */
export const callLine = (c: CallOne): string => `${c.server}/${c.life}/${c.link}:${c.ask}  ${c.what}  ${c.differs === null ? `same (${c.entries} hand-ins, ${c.asks} own asks)` : c.differs}`

/** The page (spec/DEBUGGER.md 7): the log, a search box, each write's hops folded under its line. One file, nothing outside it. */
export const pageOf = (o: Opened, log: Log): string => {
  const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
  const words = (e: Entry): string => [e.key, e.version === null ? '' : `v${e.version}`, e.seq === null ? '' : `${e.slot}:${e.seq}`, e.attempt, e.group === null ? '' : `${e.name}/${e.group}:${e.index}`, e.who, e.outcome, e.what].join(' ').toLowerCase()
  const rows = log.entries.map((e) => `<details data-s="${esc(words(e))}"><summary>${esc(lineOf(e))}</summary><pre>${esc(show(o, log, e).slice(1).join('\n'))}</pre></details>`)
  const script = 'const q=document.getElementById("q");q.addEventListener("input",()=>{const ws=q.value.toLowerCase().split(/\\s+/).filter(Boolean);for(const d of document.querySelectorAll("details[data-s]"))d.hidden=!ws.every((w)=>d.dataset.s.includes(w))})'
  const title = `debug ${o.folder}`
  return `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><title>${esc(title)}</title>\n<style>body{font:13px monospace;margin:2em}summary{cursor:pointer;white-space:pre}pre{margin:0 0 .5em 2em}input{font:inherit;width:40em}</style></head>\n<body><h1>${esc(title)}</h1>\n<p>${log.logged} lines in the log, ${log.entries.length - log.logged} writes not in it. Search by key, version, position, attempt or log place:</p>\n<input id="q" placeholder="orders/o12 v11 2885:1">\n${rows.join('\n')}\n<script>${script}</script>\n</body></html>\n`
}

/** A stepping session (spec/DEBUGGER.md 5): where it is in the log. */
export class Stepper {
  readonly o: Opened
  readonly log: Log
  at = 0
  constructor(o: Opened, log: Log) {
    this.o = o
    this.log = log
  }

  /** The current line and its hops. */
  here(): string[] {
    const e = this.log.entries[this.at]
    return e === undefined ? ['the log is empty'] : show(this.o, this.log, e)
  }

  /** One command's output; null for `q`. */
  command(line: string): string[] | null {
    const c = line.trim()
    const n = this.log.entries.length
    if (c === 'q') return null
    if (c === '') return []
    if (c === 'n' || c === 'p') {
      const to = this.at + (c === 'n' ? 1 : -1)
      if (to < 0 || to >= n) return [`at the log's ${c === 'n' ? 'end' : 'start'}`]
      this.at = to
      return this.here()
    }
    if (c.startsWith('/')) {
      const words = c.slice(1).trim().split(/\s+/).filter((x) => x !== '')
      for (let k = 1; k <= n; k++) {
        const e = this.log.entries[(this.at + k) % n] as Entry
        if (words.every((w) => matches(e, w))) {
          this.at = e.n - 1
          return this.here()
        }
      }
      return [`no line matches ${words.join(' ')}`]
    }
    if (c === 'l' || c.startsWith('l ')) return search(this.log, c.slice(1).trim().split(/\s+/).filter((x) => x !== '')).map(lineOf)
    if (c === 'r') {
      const r = replayRun(this.o)
      return [...r.lines, r.same === r.lives ? `ok debug replay: ${r.lives} lives same` : `FAIL debug replay: ${r.lives - r.same} of ${r.lives} lives differ`]
    }
    try {
      this.at = find(this.log, c).n - 1
      return this.here()
    } catch (e) {
      return [`${e instanceof Error ? e.message : String(e)}; commands: n, p, /<word>..., #<n> or a ref, l [<word>...], r, q`]
    }
  }
}

const COMMANDS = new Set(['list', 'show', 'step', 'replay', 'calls', 'call'])

export const main = async (argv: readonly string[], input: AsyncIterable<string> | null = null): Promise<number> => {
  const say = (s: string): void => { console.log(s) }
  let folder: string | null = null
  let k = 0
  try {
    if (argv[0] === '--dirs') {
      const dirs: string[] = []
      let out: string | null = null
      for (k = 1; k < argv.length && !COMMANDS.has(argv[k] as string); k++) {
        if (argv[k] === '--out') out = argv[++k] ?? null
        else dirs.push(argv[k] as string)
      }
      if (dirs.length === 0) throw new Error('debug: --dirs names a real run\'s dirs')
      folder = traceDirs(dirs, out)
      say(`debug: the dirs made into ${folder}`)
    } else {
      folder = argv[0] ?? null
      k = 1
    }
    if (folder === null || folder.startsWith('--')) {
      say('node world/debug.ts <folder> [list [<word>...] [--html <file>] | show <ref> | step [<ref>] | replay | calls | call <s>/<l>/<link>:<ask>]')
      say('node world/debug.ts --dirs <dir>... [--out <folder>] [<command>]')
      return 2
    }
    const rest = argv.slice(k)
    const command = rest[0] ?? 'list'
    const args = rest.slice(1)
    const o = open(folder)
    if (command === 'replay') {
      const r = replayRun(o)
      for (const l of r.lines) say(l)
      say(r.same === r.lives ? `ok debug replay: ${r.lives} lives same` : `FAIL debug replay: ${r.lives - r.same} of ${r.lives} lives differ`)
      return r.same === r.lives ? 0 : 1
    }
    if (command === 'calls' || command === 'call') {
      const why = noCalls(o)
      if (why !== null) {
        say(`debug: ${why}`)
        return 2
      }
      const calls = await replayCallsOf(o)
      const want = command === 'call' ? args[0] : undefined
      if (command === 'call' && (want === undefined || !/^\d+\/\d+\/\d+:\d+$/.test(want))) throw new Error('debug: call takes <server>/<life>/<link>:<ask>, as calls lists it')
      const chosen = want === undefined ? calls : calls.filter((c) => `${c.server}/${c.life}/${c.link}:${c.ask}` === want)
      if (want !== undefined && chosen.length === 0) throw new Error(`debug: no call ${want} on this trace`)
      for (const c of chosen) say(callLine(c))
      if (want === undefined) say(`${calls.length} calls, ${calls.filter((c) => c.differs === null).length} same`)
      return chosen.every((c) => c.differs === null) ? 0 : 1
    }
    const log = logOf(o.tr)
    if (command === 'list') {
      let html: string | null = null
      const words: string[] = []
      for (let j = 0; j < args.length; j++) {
        if (args[j] === '--html') html = args[++j] ?? null
        else words.push(args[j] as string)
      }
      const lines = search(log, words)
      for (const e of lines) say(lineOf(e))
      say(`${lines.length} of ${log.entries.length} lines (${log.logged} in the log, ${log.entries.length - log.logged} writes not in it)`)
      if (html !== null) writeFileSync(html, pageOf(o, log))
      return 0
    }
    if (command === 'show') {
      if (args[0] === undefined) throw new Error('debug: show takes a ref')
      for (const l of show(o, log, find(log, args[0]))) say(l)
      return 0
    }
    if (command === 'step') {
      const s = new Stepper(o, log)
      if (args[0] !== undefined) s.at = find(log, args[0]).n - 1
      for (const l of s.here()) say(l)
      const lines = input ?? createInterface({ input: process.stdin, terminal: false })
      for await (const line of lines) {
        const out = s.command(line)
        if (out === null) break
        for (const l of out) say(l)
      }
      return 0
    }
    say(`debug: what is ${command}? list, show, step, replay, calls or call`)
    return 2
  } catch (e) {
    say(e instanceof Error ? e.message : String(e))
    return 2
  }
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'debug.ts')) {
  process.exitCode = await main(process.argv.slice(2))
}
